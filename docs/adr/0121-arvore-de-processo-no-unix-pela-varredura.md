# ADR-0121 — Árvore de processo no Unix: contagem e encerramento pela varredura

**Status:** Aceito — implementado; verificado ao vivo no Linux (X11, Debian 13) em instância de teste isolada; macOS só por compilação
**Data:** 2026-12-01
**Relacionados:** [ADR-0033](0033-job-object-encerramento-de-processo.md), [ADR-0034](0034-deteccao-de-processo-ativo-para-confirmacao.md), [ADR-0093](0093-medicao-de-processos-do-gerenciador.md), [ADR-0102](0102-fechar-o-terminal-parado-ao-restaurar-na-janela-atual.md)

## Contexto

O ADR-0033 resolveu no Windows o processo que sobrevive ao fechamento da aba e deixou o Unix como dívida certa ("Riscos"): fora do Windows, `ProcessGroup::process_count()` devolvia sempre `1` e `kill_tree()` não fazia nada. O motivo registrado era não haver ambiente Unix para verificar.

Na verificação no Linux de 2026-12-01 (Debian 13, X11, bash), a dívida foi reproduzida ao vivo. O teste: rodar `nohup sleep 991 >/dev/null 2>&1 & disown; sleep 992 & setsid sleep 993 &` e fechar a aba com `Ctrl+Shift+W`. O resultado:

1. A aba fechou **sem confirmar**, embora houvesse três processos além do shell (a contagem do ADR-0034 era `1`).
2. `sleep 991` (o do `nohup` com `disown`) e `sleep 993` (o do `setsid`) **sobreviveram**. Só o `sleep 992` morreu, pelo `SIGHUP` que o bash repassa aos próprios jobs quando o PTY o mata.

A mesma limitação valia para o fechamento do terminal parado (ADR-0102 §3).

Depois da primeira correção apareceu um segundo defeito, também reproduzido ao vivo. Fechando a **última** aba, o processo do `nohup … & disown` continuava sobrevivendo. `close_tab_unconditionally` descartava o `ShutdownWait` do painel, a janela fechava sem abas e o app saía antes de a thread de observação rodar `kill_tree`. No Windows o Job morre junto com o processo (`KILL_ON_JOB_CLOSE`) e esconde isso; no Unix não há equivalente.

## Decisão

1. **Fora do Windows, a varredura é a fonte única.** O código de `process_count` é o do Windows, sem a lista do Job: `members(&System)`, que é o critério único do ADR-0093 §2 (raiz mais `descendants_of`). `refreshed_system` deixa de ser só do Windows.
2. **`kill_tree` no Unix mata os descendentes, folhas primeiro, com `SIGKILL`** (`sysinfo::Process::kill`), e poupa a raiz, como no Windows (quem mata a raiz é o PTY, ADR-0033 §2). Não há `unsafe` nem crate novo.
3. **No Unix, a árvore morre antes da raiz.** `PtyBackend::kill` chama `kill_tree` **antes** de `pty.kill()`. Quando um processo morre, o kernel reparenta os filhos dele na hora (para o init ou para o subreaper), e a varredura a partir da raiz deixa de achá-los. No Windows a ordem não muda: o Job fecha primeiro e a varredura vem depois.
4. **`setsid`/`killpg` foram descartados.** Um grupo de processos não alcança quem saiu dele (`setsid`, `nohup … & disown` num shell com controle de job), que é exatamente o caso reproduzido. A varredura já existe, é multiplataforma e é o critério do gerenciador de tarefas.
5. **A janela espera pelos painéis que já fechou.** `WindowState::closing` guarda os `ShutdownWait` dos painéis fechados (aba ou painel) até a confirmação chegar (`ShutdownWait::is_done`, podado a cada fechamento). Fechar a janela espera por eles junto com os dos painéis vivos, no mesmo ponto e com o mesmo teto de 2 s (`SHUTDOWN_TIMEOUT`) que já existia.
6. **O caminho de saída natural não muda.** `Finish::Ended` continua esquecendo o grupo (`mem::forget`), e um processo que o shell destacou de propósito antes de um `exit` sobrevive, como no Windows.

## Consequências

- O diálogo de fechar aba (ADR-0034) e a proteção do terminal parado (ADR-0102) passam a enxergar processos além do shell no Linux e no macOS. A limitação do ADR-0102 §3 deixa de valer.
- Um processo morto continua sendo contado como zumbi até o shell colhê-lo. bash e zsh colhem no `SIGCHLD`; o `sh` interativo (dash) só no próximo prompt. Consequência aceita: é o mesmo estado que o `ps` mostra.
- O ponto cego que sobra é o do pwsh no Windows (ADR-0033, "Riscos"): um descendente cujo pai intermediário já morreu foi reparentado e não liga mais à raiz. Um `nohup algo &` lançado por um script que já saiu escapa. **O caso mais comum é o próprio `setsid` num shell interativo:** o job em segundo plano já é líder de grupo, então o `setsid` faz fork e sai, e o processo nasce órfão (`PPID 1`) antes de a aba fechar. Visto ao vivo: `setsid sleep 993 &` no bash sobrevive. É escapar de propósito, e o terminal nem o vê como seu, igual ao `gnome-terminal` e ao `xterm`.
- Fechar a última janela pode demorar até a varredura terminar (dezenas de milissegundos com a lista de processos da máquina), limitado pelo teto que já existia.
- Testes de regressão: `crates/porecatu-pty/tests/process_tree.rs`, num binário próprio porque os testes de thread de `job.rs` exigem que o processo de teste não tenha filhos. Também `ShutdownWait::is_done`, em `porecatu-term`.

## Alternativas descartadas

- **`setsid` no spawn e `killpg` no fechamento:** não pega `setsid` nem `disown` (ver Decisão §4), e o `portable-pty` já faz o shell líder de sessão.
- **cgroup por aba (systemd-run --scope):** pegaria até o órfão reparentado, mas depende do systemd e de D-Bus, só existe no Linux e é desproporcional para o caso.
- **`PR_SET_CHILD_SUBREAPER` no Porecatu:** faria o órfão voltar ao Porecatu em vez do init, fechando o ponto cego, mas exige `prctl` (`unsafe` ou um crate novo) e transforma o Porecatu em pai de todo órfão de toda aba, inclusive dos que o usuário quer manter vivos depois de um `exit`.
