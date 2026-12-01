// SPDX-License-Identifier: GPL-3.0-or-later

//! Encerramento robusto de árvore de processos (ADR-0033, ADR-0035-bis --
//! ver a nota abaixo sobre a varredura complementar). No Windows,
//! [`ProcessGroup`] combina duas técnicas:
//!
//! 1. Um **Job Object** com `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: fechar o
//!    último handle do Job mata instantaneamente todo processo que
//!    **propagou** a associação ao Job -- sem varrer nada, o kernel já
//!    mantém essa lista. É o caminho rápido, e cobre `cmd.exe` e o
//!    Windows PowerShell (5.1) inteiros.
//! 2. Uma **varredura da árvore de processos do SO** (`sysinfo`), a partir
//!    do PID do processo raiz, usada como complemento -- **não
//!    substituto** -- do Job. Achado na investigação do relato do
//!    usuário: com **PowerShell 7 (pwsh)** como shell, os descendentes
//!    (`cmd.exe`/`node.exe` de um `npm start`, por exemplo) **nunca**
//!    entram no Job, mesmo com a árvore de processos do SO
//!    (`ParentProcessId`) inteiramente correta -- confirmado com
//!    `Get-CimInstance Win32_Process`, subindo a cadeia até o `pwsh.exe`
//!    raiz sem um único elo quebrado. A causa exata a nível de syscall
//!    não foi fechada (precisaria de rastreamento de API tipo Process
//!    Monitor); o fato empírico, reproduzido, é que o Job sozinho
//!    sub-conta e sub-mata nesse shell -- que é o **default preferido**
//!    do Porecatu quando instalado (`resolve_default_shell`).
//!
//! A varredura roda **uma vez** por chamada, disparada pelo fechamento
//! pedido pelo usuário, pela consulta de contagem (ADR-0034) ou -- terceira
//! origem, ADR-0093 -- pela amostragem a 1 Hz do gerenciador de tarefas
//! (`stats.rs`), que só existe enquanto algum gerenciador está aberto. Nunca
//! roda para decidir "qual processo é o de primeiro plano" (isso continua
//! sendo `TermModes`, ADR-0017). Alvo (`root_pid`) e gatilho já são
//! conhecidos sem ambiguidade; isto não é a varredura que o
//! ADR-0005/ADR-0008/ADR-0017 rejeitaram para fins de *detecção*.
//!
//! O critério de pertença ("este processo é desta aba") é uma função só,
//! [`ProcessGroup::members`], usada pela contagem, pelo fechamento e pelo
//! gerenciador (ADR-0093 §2).
//!
//! Fora do Windows não há Job Object: `for_child` guarda só o `root_pid`, e
//! `process_count`/`kill_tree` usam só a varredura (ADR-0121, que paga a
//! dívida Unix do ADR-0033). A varredura cobre também quem saiu do grupo de
//! processos do shell (`setsid`, `nohup … & disown`), que um `killpg` não
//! alcançaria. O ponto cego é o mesmo do pwsh no Windows: um descendente
//! cujo pai já morreu foi reparentado e não liga mais à raiz. Por isso, no
//! Unix, `kill_tree` roda **antes** de a raiz morrer (`PtyBackend::kill`,
//! em `porecatu-term`). O PID também serve a [`ProcessGroup::cwd`]
//! (ADR-0038).
//!
//! **Não mora dentro de `PtyHandle`.** `PtyHandle` é vazado de propósito
//! na saída natural do shell (`leak_pty`, em `porecatu-term`) pra não
//! repetir o deadlock do `ClosePseudoConsole` -- se o Job estivesse
//! guardado ali dentro, seria esquecido junto nesse `mem::forget`, e o
//! `KILL_ON_JOB_CLOSE` nunca dispararia: o mesmo bug que este módulo
//! existe pra corrigir, só que reimplementado. Por isso [`spawn`](crate::spawn)
//! devolve `ProcessGroup` **separado** do `PtyHandle`: quem chama decide,
//! por caminho de saída, se mata a árvore (`kill_tree`, no fechamento
//! pedido pelo usuário) ou esquece (`mem::forget`, preservando um
//! processo que o shell tenha deliberadamente destacado, ex. `start /b
//! algo & exit`).

use portable_pty::Child;
use std::collections::HashSet;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::Arc;

/// Conjunto de processos descendentes de um shell spawnado. `Clone` barato
/// (`root_pid` é `Copy`, o Job é um `Arc`) -- é assim que a mesma
/// referência chega tanto ao lado da UI (consulta de contagem, ADR-0034)
/// quanto à thread de observação do PTY (kill, ADR-0033) sem que nenhum
/// dos dois seja "dono único" do Job.
#[derive(Debug, Clone)]
pub struct ProcessGroup {
    root_pid: u32,
    #[cfg(windows)]
    job: Option<Arc<win32job::Job>>,
}

impl ProcessGroup {
    /// `root_pid` vem de `child.process_id()` -- sem ele não há como
    /// varrer descendentes nem contar, então é a única falha que impede
    /// `ProcessGroup` de existir. O Job em si é best-effort: falha em
    /// criá-lo ou atribuí-lo (`create_job_for`) degrada para `job: None`,
    /// sem impedir a construção -- a varredura por `sysinfo` continua
    /// funcionando (mais lenta que o Job, mas funcional) mesmo sem ele.
    #[cfg(windows)]
    pub fn for_child(child: &dyn Child) -> Option<Self> {
        let root_pid = child.process_id()?;
        let job = Self::create_job_for(child);
        Some(Self { root_pid, job })
    }

    #[cfg(windows)]
    fn create_job_for(child: &dyn Child) -> Option<Arc<win32job::Job>> {
        let mut info = win32job::ExtendedLimitInfo::new();
        info.limit_kill_on_job_close();
        let job = match win32job::Job::create_with_limit_info(&info) {
            Ok(job) => job,
            Err(err) => {
                eprintln!("porecatu: Job Object não criado, killtree só por varredura: {err}");
                return None;
            }
        };
        let Some(handle) = child.as_raw_handle() else {
            eprintln!("porecatu: handle do processo ausente, killtree só por varredura");
            return None;
        };
        if let Err(err) = job.assign_process(handle as isize) {
            eprintln!("porecatu: processo não atribuído ao Job, killtree só por varredura: {err}");
            return None;
        }
        Some(Arc::new(job))
    }

    /// Sem Job Object fora do Windows -- só o `root_pid`: `process_count`,
    /// `kill_tree` e [`Self::cwd`] partem dele pela varredura (ADR-0121).
    #[cfg(not(windows))]
    pub fn for_child(child: &dyn Child) -> Option<Self> {
        let root_pid = child.process_id()?;
        Some(Self { root_pid })
    }

    /// Test-only: a group rooted at an arbitrary PID, without spawning a PTY.
    /// Only the Linux thread tests use it, so it exists only there.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn for_root_pid(root_pid: u32) -> Self {
        Self { root_pid }
    }

    /// RF-3.10/ADR-0038: fallback de `cwd` quando a aba nunca recebeu OSC 7
    /// -- consulta **pontual** a este PID via `sysinfo`, nunca a lista
    /// inteira de processos da máquina. Chamado só na gravação da sessão
    /// (RF-3.3, já debounced), nunca por frame nem em laço -- com OSC 7
    /// presente, o chamador nem chega a invocar isto.
    ///
    /// Não existe no Windows: a rejeição do PEB pelo ADR-0005 continua de
    /// pé, e não muda por estar dentro de uma dependência -- ausência da
    /// função é erro de compilação, não decisão em runtime.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn cwd(&self) -> Option<PathBuf> {
        // `System::new` é falível desde o sysinfo 0.40: sem ele, sem fallback.
        let mut system = sysinfo::System::new().ok()?;
        let pid = sysinfo::Pid::from_u32(self.root_pid);
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[pid]),
            false,
            sysinfo::ProcessRefreshKind::nothing()
                .with_cwd(sysinfo::UpdateKind::Always)
                .without_tasks(),
        );
        system.process(pid)?.cwd().map(PathBuf::from)
    }

    /// Quantos processos estão vivos na árvore agora -- inclui o shell
    /// raiz. **União** de duas fontes, porque cada uma tem um ponto cego
    /// que a outra cobre:
    ///
    /// - A lista do Job (`query_process_id_list`) inclui todo processo
    ///   que alguma vez propagou a associação, **mesmo que o pai
    ///   intermediário já tenha morrido** -- é como um `cmd /c start /b
    ///   algo` sobrevive sozinho depois de o `cmd.exe` que o lançou sair
    ///   (membresia de Job é permanente, não depende do pai continuar
    ///   vivo). Mas não vê nada que nunca entrou no Job (pwsh).
    /// - A varredura por `sysinfo` (`descendants_of`) vê qualquer
    ///   descendente **cuja cadeia de ancestrais até `root_pid` esteja
    ///   inteira viva agora** -- é o que cobre pwsh, mas não alcança um
    ///   descendente cujo pai direto já morreu (o link fica quebrado:
    ///   processo morto não aparece em `system.processes()` pra ligar o
    ///   neto ao avô).
    ///
    /// Juntas cobrem os dois casos reais: shell que propaga corretamente
    /// (cmd.exe, PowerShell 5.1) e shell que não propaga (pwsh 7) --
    /// desde que, neste último caso, a cadeia esteja viva no momento da
    /// consulta (é o que acontece com um `npm start`/servidor de longa
    /// duração em primeiro plano: shell, `cmd.exe` do `npm.cmd`, `node`
    /// do `npm-cli.js` e o `node` do servidor ficam vivos juntos).
    ///
    /// Fora do Windows, sem Job, é só a varredura (ADR-0121).
    pub fn process_count(&self) -> usize {
        match refreshed_system() {
            Some(system) => self.members(&system).len(),
            // Sem a varredura do SO (`System::new` falhou) ficam só o raiz e
            // a lista do Job -- degradação, não erro.
            None => self.base_members().len(),
        }
    }

    /// O PID do processo raiz do painel (o shell). O gerenciador de tarefas
    /// o usa para recusar o encerramento do shell (ADR-0093 §7).
    pub fn root_pid(&self) -> u32 {
        self.root_pid
    }

    /// Critério único de pertença (ADR-0093 §2): os PIDs vivos desta árvore,
    /// **raiz incluída**. No Windows é a união da raiz, da lista do Job e da
    /// varredura (`descendants_of`) -- ver [`Self::process_count`] para o
    /// porquê de cada fonte. Fora do Windows, sem Job, é a raiz e a
    /// varredura. O chamador entrega o `System` já atualizado (a lista de
    /// processos, ao menos); esta função não varre nada por conta própria.
    ///
    /// `pub(crate)` de propósito: o tipo do `sysinfo` não atravessa a
    /// fronteira do crate (CLAUDE.md).
    pub(crate) fn members(&self, system: &sysinfo::System) -> HashSet<u32> {
        let mut pids = self.base_members();
        for pid in descendants_of(system, sysinfo::Pid::from_u32(self.root_pid)) {
            pids.insert(pid.as_u32());
        }
        pids
    }

    /// A parte do critério que não precisa de varredura: a raiz e, no
    /// Windows, a lista do Job.
    fn base_members(&self) -> HashSet<u32> {
        let mut pids = HashSet::new();
        pids.insert(self.root_pid);
        #[cfg(windows)]
        if let Some(job) = &self.job
            && let Ok(list) = job.query_process_id_list()
        {
            pids.extend(list.into_iter().map(|pid| pid as u32));
        }
        pids
    }

    /// Mata a árvore inteira: fecha o handle do Job primeiro (mata na
    /// hora quem propagou a associação -- inclusive quem sobreviveu ao
    /// próprio pai intermediário, ex. `start /b`) e, na sequência, mata
    /// qualquer descendente ainda vivo que a varredura por `sysinfo`
    /// encontrar (cobre pwsh, cuja cadeia costuma estar inteira viva no
    /// momento do fechamento -- ver `process_count`).
    #[cfg(windows)]
    pub fn kill_tree(mut self) {
        drop(self.job.take());
        let Some(system) = refreshed_system() else {
            return;
        };
        // Com o Job já fechado, `members` é a raiz mais a varredura. A raiz
        // fica de fora: quem a mata é o `kill` do próprio PTY (ADR-0033 §2).
        for pid in self.members(&system) {
            if pid == self.root_pid {
                continue;
            }
            if let Some(process) = system.process(sysinfo::Pid::from_u32(pid)) {
                let _ = process.kill();
            }
        }
    }

    /// Unix (ADR-0121): mata os descendentes vivos, folhas primeiro, com
    /// `SIGKILL`. A raiz fica de fora, como no Windows. Tem de rodar
    /// **antes** de a raiz morrer: o órfão é reparentado na hora e a
    /// varredura a partir da raiz deixa de achá-lo (`PtyBackend::kill`).
    #[cfg(not(windows))]
    pub fn kill_tree(self) {
        let Some(system) = refreshed_system() else {
            return;
        };
        let root = sysinfo::Pid::from_u32(self.root_pid);
        for pid in descendants_of(&system, root).into_iter().rev() {
            if let Some(process) = system.process(pid) {
                let _ = process.kill();
            }
        }
    }
}

fn refreshed_system() -> Option<sysinfo::System> {
    // `System::new` é falível desde o sysinfo 0.40.
    let mut system = sysinfo::System::new().ok()?;
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    Some(system)
}

/// Todos os descendentes de `root` (não inclui `root`), varrendo a lista
/// de processos do SO **uma vez** (`system` já veio atualizado) --
/// `O(processos do sistema)`, aceitável porque só roda no fechamento de
/// aba, na consulta de contagem ou na amostragem a 1 Hz do gerenciador de
/// tarefas (ADR-0093), nunca em laço apertado.
///
/// A ordem devolvida tem todo pai **antes** dos próprios filhos; percorrida
/// ao contrário, dá as folhas primeiro (usado ao encerrar, ADR-0093 §7).
pub(crate) fn descendants_of(system: &sysinfo::System, root: sysinfo::Pid) -> Vec<sysinfo::Pid> {
    let mut children_of: std::collections::HashMap<sysinfo::Pid, Vec<sysinfo::Pid>> =
        std::collections::HashMap::new();
    for (pid, process) in system.processes() {
        // On Linux `sysinfo` lists every thread as a process whose parent is
        // the thread group leader, and whose RSS is the whole process's. A
        // thread is not a process of the tab: counting it multiplies memory
        // and CPU by the number of threads. `thread_kind` is `None` elsewhere.
        if process.thread_kind().is_some() {
            continue;
        }
        if let Some(parent) = process.parent() {
            children_of.entry(parent).or_default().push(*pid);
        }
    }
    let mut result = Vec::new();
    let mut frontier = vec![root];
    while let Some(pid) = frontier.pop() {
        if let Some(children) = children_of.get(&pid) {
            for &child in children {
                result.push(child);
                frontier.push(child);
            }
        }
    }
    result
}

/// Suporte de teste compartilhado com `stats.rs` (ADR-0093 §8): sobe um shell
/// interativo real sob ConPTY.
#[cfg(all(test, windows))]
pub(crate) mod test_support {
    use super::ProcessGroup;
    use crate::spawn::{PtySize, SpawnConfig};

    fn size() -> PtySize {
        PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    /// Sobe `program` interativo (sem `/c`/`-Command` -- igual ao spawn
    /// real de uma aba), responde ao DSR de posição de cursor que o
    /// ConPTY manda no handshake (sem isso o shell fica preso esperando
    /// uma resposta que nunca chega, mesma nota de `tests/spawn.rs`), e
    /// escreve `command` assim que `prompt_marker` aparecer na saída --
    /// reage dentro do mesmo ciclo de leitura, sem precisar de um segundo
    /// `writer` (só dá pra tomar um, `take_writer` é de uso único).
    pub(crate) fn spawn_interactive_and_run(
        program: &str,
        cwd: Option<std::path::PathBuf>,
        prompt_marker: &'static str,
        command: &'static str,
    ) -> (crate::spawn::PtyHandle, ProcessGroup) {
        use std::io::{Read, Write};

        let config = SpawnConfig {
            program: Some(program.to_string()),
            args: Vec::new(),
            env: Vec::new(),
            cwd,
            size: size(),
        };
        let (handle, group) = crate::spawn::spawn(config).expect("spawn deve funcionar");
        let group = group.expect("ProcessGroup deve ser criado em Windows");

        let mut reader = handle.reader().expect("reader");
        let mut writer = handle.writer().expect("writer");
        const DSR: &[u8] = b"\x1b[6n";
        const DSR_REPLY: &[u8] = b"\x1b[1;1R";
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut all = Vec::new();
            let mut answered_dsr = false;
            let mut sent_command = false;
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        all.extend_from_slice(&buf[..n]);
                        if !answered_dsr && all.windows(DSR.len()).any(|w| w == DSR) {
                            let _ = writer.write_all(DSR_REPLY);
                            let _ = writer.flush();
                            answered_dsr = true;
                        }
                        if !sent_command && String::from_utf8_lossy(&all).contains(prompt_marker) {
                            let _ = writer.write_all(command.as_bytes());
                            let _ = writer.write_all(b"\r\n");
                            let _ = writer.flush();
                            sent_command = true;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        (handle, group)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::test_support::spawn_interactive_and_run;
    use super::*;

    /// Sobe um shell interativo real (sem UI/janela/foco -- só processo)
    /// e roda um comando em primeiro plano (`ping`, no lugar de um `npm
    /// start`/servidor de longa duração) que fica vivo enquanto o shell
    /// espera -- exatamente o padrão real de uma aba do Porecatu, ao
    /// contrário de um `cmd /c start /b` que desanexa e mata a cadeia
    /// junto com o `/c` que sai na hora (achado desta investigação: isso
    /// não é o cenário real, e o teardown do console do ConPTY pode matar
    /// o processo desanexado antes mesmo de medir). Confirma que
    /// `kill_tree` mata **os dois** -- shell e comando -- e que não
    /// bloqueia por mais que um instante (a evidência empírica de "não é
    /// `ClosePseudoConsole`" que a investigação da F4 pediu).
    #[test]
    fn kill_tree_kills_the_whole_tree_via_job() {
        // `cmd.exe` explícito, não `resolve_default_shell` -- este teste
        // valida a mecânica do killtree com um shell que propaga
        // corretamente a associação ao Job (cmd.exe e Windows PowerShell
        // 5.1 propagam; PowerShell 7/pwsh não -- ver o teste seguinte e a
        // nota do módulo).
        let (mut handle, group) =
            spawn_interactive_and_run("cmd.exe", None, ">", "ping -n 30 127.0.0.1");

        // Espera o `ping` subir como filho direto do `cmd.exe` antes de
        // medir a contagem -- polling com prazo generoso em vez de um
        // sleep fixo, que falseia sob CI contido/lento (a mesma técnica de
        // `tests/cwd.rs`). O prazo conta desde o spawn, então inclui a
        // subida do shell até o prompt: generoso porque sai assim que o
        // `ping` aparece.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut count_before = group.process_count();
        while count_before < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            count_before = group.process_count();
        }
        assert!(
            count_before >= 2,
            "esperava shell + ping, contou {count_before}"
        );

        let start = std::time::Instant::now();
        group.kill_tree();
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "kill_tree não pode bloquear como o ClosePseudoConsole -- levou {elapsed:?}"
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut exited = handle.try_wait().ok().flatten().is_some();
        while !exited && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            exited = handle.try_wait().ok().flatten().is_some();
        }
        assert!(exited, "shell raiz deveria ter morrido a tempo");
    }

    /// A reprodução real do relato do usuário: PowerShell 7 (`pwsh.exe`)
    /// interativo rodando um comando de longa duração em primeiro plano
    /// (`ping`, aqui no lugar de `npm start`) -- exatamente como pwsh fica
    /// bloqueado esperando um `npm start` interativo. Garante que
    /// `kill_tree` mata o descendente **de qualquer jeito**, tenha ele
    /// entrado no Job ou não -- é essa garantia (não uma reprodução exata
    /// da brecha) que importa em qualquer ambiente. A brecha em si (Job
    /// nunca vendo o descendente) foi reproduzida com pwsh instalado via
    /// MSIX/Microsoft Store num Windows 11 local, subindo a cadeia via
    /// `Get-CimInstance Win32_Process` a partir do `node.exe` de um `npm
    /// start` real -- cada elo de pai-filho até o `pwsh.exe` raiz estava
    /// correto, mas nenhum desses processos aparecia na lista do Job.
    /// **Ambiente-dependente**: um pwsh instalado por outro meio (ex.
    /// winget/MSI num runner de CI) pode propagar a associação
    /// normalmente -- o teste registra isso via `eprintln!`, sem falhar
    /// por causa disso.
    #[test]
    fn kill_tree_kills_descendants_that_never_joined_the_job() {
        // Requer `pwsh` instalado -- se não estiver, pula (mesmo padrão
        // de degradação do resto do módulo: ambiente sem a ferramenta não
        // é uma falha do código).
        if !crate::shell::search_path("pwsh.exe") {
            eprintln!("pwsh.exe não encontrado, pulando teste");
            return;
        }
        let (mut handle, group) =
            spawn_interactive_and_run("pwsh.exe", None, "PS ", "ping -n 30 127.0.0.1");

        // Polling com prazo generoso em vez de um sleep fixo -- mesma
        // técnica do teste anterior e de `tests/cwd.rs`, evita falso
        // negativo sob CI contido/lento. O prazo conta desde o spawn e
        // inclui a subida a frio do `pwsh` até o prompt, que num runner de
        // CI Windows já passou de 5s (CI de `main` no merge do #84).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let root_pid = group.root_pid;
        let mut descendants_before: Vec<sysinfo::Pid> = descendants_of(
            &refreshed_system().expect("sysinfo"),
            sysinfo::Pid::from_u32(root_pid),
        );
        while descendants_before.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            descendants_before = descendants_of(
                &refreshed_system().expect("sysinfo"),
                sysinfo::Pid::from_u32(root_pid),
            );
        }
        assert!(
            !descendants_before.is_empty(),
            "esperava o `ping` vivo como descendente antes de matar"
        );
        // Diagnóstico, não requisito: a investigação original (MSIX/Store
        // pwsh 7.6.5 num Windows 11 local) achou o Job sempre cego a esse
        // descendente. Runners de CI, com pwsh instalado por outro meio
        // (winget/MSI, não a Store), podem propagar a associação
        // normalmente -- o achado é uma característica **daquela**
        // instalação de pwsh, não uma garantia universal do binário.
        // O que este teste precisa garantir, em qualquer ambiente, é que
        // `kill_tree` mata o descendente de qualquer jeito (a asserção
        // logo abaixo) -- por isso a contagem une as duas fontes em vez
        // de confiar só numa.
        let job_pids: Vec<u32> = group
            .job
            .as_ref()
            .and_then(|j| j.query_process_id_list().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|pid| pid as u32)
            .collect();
        let job_missed_someone = descendants_before
            .iter()
            .any(|pid| !job_pids.contains(&pid.as_u32()));
        eprintln!(
            "job_pids={job_pids:?} descendants_before={descendants_before:?} \
             job_missed_someone={job_missed_someone} (achado original: true; \
             `false` aqui só significa que este pwsh específico propaga)"
        );

        group.kill_tree();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        for pid in &descendants_before {
            let mut alive = refreshed_system().expect("sysinfo").process(*pid).is_some();
            while alive && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(50));
                alive = refreshed_system().expect("sysinfo").process(*pid).is_some();
            }
            assert!(
                !alive,
                "pid {pid} deveria ter morrido com kill_tree, mas sobreviveu a tempo"
            );
        }

        let mut exited = handle.try_wait().ok().flatten().is_some();
        while !exited && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
            exited = handle.try_wait().ok().flatten().is_some();
        }
        assert!(exited, "pwsh raiz deveria ter morrido a tempo");
    }

    /// Falha de atribuição não deve entrar em pânico -- degrada para
    /// `job: None`, e `ProcessGroup` continua existindo (a varredura por
    /// `sysinfo` não depende do Job).
    #[test]
    fn for_child_degrades_gracefully_on_invalid_handle() {
        struct FakeChild;
        impl std::fmt::Debug for FakeChild {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "FakeChild")
            }
        }
        impl portable_pty::ChildKiller for FakeChild {
            fn kill(&mut self) -> std::io::Result<()> {
                Ok(())
            }
            fn clone_killer(&self) -> Box<dyn portable_pty::ChildKiller + Send + Sync> {
                Box::new(FakeChild)
            }
        }
        impl portable_pty::Child for FakeChild {
            fn try_wait(&mut self) -> std::io::Result<Option<portable_pty::ExitStatus>> {
                Ok(None)
            }
            fn wait(&mut self) -> std::io::Result<portable_pty::ExitStatus> {
                unreachable!("não chamado neste teste")
            }
            fn process_id(&self) -> Option<u32> {
                Some(std::process::id())
            }
            fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
                None
            }
        }

        let group = ProcessGroup::for_child(&FakeChild).expect("root_pid presente");
        assert!(group.job.is_none(), "sem handle, o Job não deveria existir");
        // A contagem ainda funciona via sysinfo, usando o PID do processo
        // de teste em si como raiz -- conta ao menos ele mesmo. Não
        // assume exatamente 1: outros testes deste binário rodam em
        // paralelo por padrão (`cargo test`) e podem ter spawnado shells
        // reais como filhos do processo de teste no instante da medição.
        assert!(group.process_count() >= 1);
    }

    /// Sem `process_id()`, não há `root_pid` -- `ProcessGroup` não pode
    /// existir de jeito nenhum (nem Job, nem varredura têm o que rastrear).
    #[test]
    fn for_child_without_pid_returns_none() {
        struct NoPidChild;
        impl std::fmt::Debug for NoPidChild {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "NoPidChild")
            }
        }
        impl portable_pty::ChildKiller for NoPidChild {
            fn kill(&mut self) -> std::io::Result<()> {
                Ok(())
            }
            fn clone_killer(&self) -> Box<dyn portable_pty::ChildKiller + Send + Sync> {
                Box::new(NoPidChild)
            }
        }
        impl portable_pty::Child for NoPidChild {
            fn try_wait(&mut self) -> std::io::Result<Option<portable_pty::ExitStatus>> {
                Ok(None)
            }
            fn wait(&mut self) -> std::io::Result<portable_pty::ExitStatus> {
                unreachable!("não chamado neste teste")
            }
            fn process_id(&self) -> Option<u32> {
                None
            }
            fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
                None
            }
        }

        assert!(ProcessGroup::for_child(&NoPidChild).is_none());
    }
}

/// Linux: `sysinfo` lists threads as processes (parent = thread group
/// leader, RSS = whole process). They must never count as members.
#[cfg(all(test, target_os = "linux"))]
mod linux_thread_tests {
    use super::*;
    use crate::stats::{SampleRequest, Sampler, SamplerRequest};
    use std::sync::mpsc;
    use std::time::Duration;

    /// Keeps `count` extra threads alive until dropped.
    struct Threads {
        stop: mpsc::Sender<()>,
        joins: Vec<std::thread::JoinHandle<()>>,
    }

    fn spawn_threads(count: usize) -> Threads {
        let (stop, rx) = mpsc::channel::<()>();
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
        let joins = (0..count)
            .map(|_| {
                let rx = rx.clone();
                std::thread::spawn(move || {
                    let _ = rx.lock().map(|rx| rx.recv_timeout(Duration::from_secs(30)));
                })
            })
            .collect();
        Threads { stop, joins }
    }

    impl Drop for Threads {
        fn drop(&mut self) {
            for _ in &self.joins {
                let _ = self.stop.send(());
            }
            for join in self.joins.drain(..) {
                let _ = join.join();
            }
        }
    }

    #[test]
    fn threads_are_not_descendants_even_when_listed_by_sysinfo() {
        let _threads = spawn_threads(4);
        let mut system = sysinfo::System::new().expect("system");
        // The default kind includes tasks: threads show up as processes.
        system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let me = sysinfo::Pid::from_u32(std::process::id());
        let thread_listed = system
            .processes()
            .values()
            .any(|p| p.thread_kind().is_some());
        assert!(thread_listed, "the premise: sysinfo lists threads");
        assert!(descendants_of(&system, me).is_empty());
    }

    #[test]
    fn a_sample_counts_a_multithreaded_process_once() {
        let _threads = spawn_threads(8);
        let me = std::process::id();
        let (tx, rx) = mpsc::channel();
        let sampler = Sampler::<u32>::spawn(move |result| {
            let _ = tx.send(result);
        })
        .expect("sampler thread");
        sampler
            .send(SamplerRequest::Sample(SampleRequest {
                seq: 1,
                roots: vec![(0, ProcessGroup::for_root_pid(me))],
            }))
            .expect("send");
        let result = rx.recv_timeout(Duration::from_secs(30)).expect("result");
        let (_, stats) = &result.panes[0];
        assert_eq!(stats.len(), 1, "only the process, never its threads");
        assert_eq!(stats[0].pid, me);
    }
}
