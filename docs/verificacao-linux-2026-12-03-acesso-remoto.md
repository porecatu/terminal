# Verificação do acesso remoto no Linux — 2026-12-03 (item 4h)

Continuação de [verificacao-linux-2026-12-03.md](verificacao-linux-2026-12-03.md). Aqui está a evidência do acesso remoto (PRD-025) contra o **app real**, e a medição do custo do espelhamento na main thread com painéis assinados. O que o item deixou de cobrir está no fim.

**Máquina:** a mesma das rodadas anteriores (Debian 13, i7-4700MQ, 8 threads, Intel HD 4600). **Desempenho é relativo a ela.**

## Como foi montado

- **Sessão gráfica:** `kwin_wayland --virtual` próprio (1600×900, socket `wl-kde-test`, `XDG_RUNTIME_DIR` próprio), em `dbus-daemon` de sessão próprio, com `gnome-keyring-daemon` próprio como Secret Service (o cofre do app é o `keyring`, ADR-0073). Input por libei, captura por `spectacle`. A sessão do dono (KWin, Plasma, keyring, `porecatu`) não foi tocada; só PIDs registrados foram encerrados.
- **Relay e celular:** não existe relay nem celular de verdade aqui. O `FakeRelay` e o `PhoneClient` do `porecatu-remote` só existem sob `#[cfg(test)]`, então a verificação usou um teste temporário **dentro do crate** (`live_harness`, `#[ignore]`, **nunca commitado**) que serve o `FakeRelay` numa porta fixa para o app real e faz o papel do celular. Controlado por arquivos (assinar N painéis, cancelar, `ViewTab`, parar). O protocolo é o do `porecatu-protocol` 0.1.0 (rev `76174da`, spec 0.7).
- **QR de verdade:** o convite não foi passado por fora. O app desenhou o QR na tela de configurações, `spectacle` capturou, `zbarimg` decodificou e o harness pareou com o `porecatu://pair?...` decodificado.
- **Binário:** `--release`, num `CARGO_TARGET_DIR` separado, **com instrumentação temporária** no passe de espelhamento (`mirror_remote`, `app_remote.rs`: relógio de parede por passe e por snapshot, gravado em arquivo ao fim). A instrumentação vive num worktree de rascunho (`13c1c0b` + o conserto do `winit`), **descartado** depois; nada dela está no repositório.
- **Configuração isolada:** `PORECATU_CONFIG` e `PORECATU_SESSION` de rascunho, `HOME` e `XDG_DATA_HOME` de rascunho. O `remote_devices.json` da medição é o do rascunho.

## Resultado

| # | O que | Resultado | Evidência |
|---|---|---|---|
| 1 | Sem token: o app mostra o estado "falta o token" e não liga | **Passou** | captura `03-remote-notoken` |
| 2 | Digitar o token e salvar grava no cofre (Secret Service); o app conecta ao relay | **Passou** (ponto vermelho vira verde; o relay vê o host registrado) | `06-after-save` |
| 3 | Reconexão ao relay depois de o relay cair e voltar | **Passou** (o host se registra de novo sozinho). **Tempo da reconexão não medido** | `rc-1` a `rc-8` |
| 4 | "Mostrar QR": o QR aparece, decodifica e é um convite válido | **Passou** | `07-qr` (decodificado por `zbarimg`) |
| 5 | Pareamento: o celular pede, o desktop mostra a confirmação, **Aceitar** conclui | **Passou** (aceito em 0 s; o aparelho entra no `remote_devices.json` com chave, nome, plataforma, `paired_at`, `last_seen`) | `10-pair-dialog`, `11-paired`, `pt-accept-*` |
| 6 | **Recusar** na confirmação | **Passou** (o celular recebe `PairRejected` 1 s depois) | `pt-decline-*` |
| 7 | Confirmação sem resposta expira | **Passou**: o celular recebeu `PairRejected` 117 s depois do diálogo aparecer (a confirmação vale 120 s desde o pedido) | `pt-expire-*` |
| 8 | O convite é de uso único | **Passou**: segundo pareamento com o mesmo QR recebeu `PairRejected { reason: TokenInvalid }` e o socket fechou normalmente | `17-after-second-use` |
| 9 | `max_subscriptions` do `Welcome` | **4**, como no protocolo | `h/welcome.txt` |
| 10 | `ViewTab` do celular marca a aba no desktop **sem trocar a aba ativa** do desktop | **Passou** (indicador na aba; a ativa continuou a mesma; voltou ao limpar com `ViewTab { tab: None }`) | `18-viewtab2`, `19-viewtab-none` |
| 11 | Quatro painéis assinados recebem diffs (`GridDiff`) com ACK em janela de 2 | **Passou** (≈2300 diffs em 28 s no flood, ≈900 em 194 s no build) | tabela de medição |
| 12 | **Sem Secret Service** no D-Bus: o app avisa e não liga | **Passou** (ver abaixo) | `20-nosecrets`, `21-crop`, `22-crop` |
| 13 | O app sobrevive a saída intensa com painéis assinados | **Falhou antes do conserto** (defeito abaixo); **passou depois**: 0 mortes em 20 rodadas | seção do defeito |

**Sem Secret Service (item 12).** Subi um `dbus-daemon` sem diretório de serviços (`busctl list | grep -ci secrets` = 0) e o app nele. Em Configurações → Acesso remoto: ponto vermelho com a dica "Failed: vault unavailable", campo do token **desabilitado**, botão "Mostrar QR" **desabilitado**, nenhum travamento nem crash. O aviso ao lado do campo (`remote.token_unavailable`, "System vault unavailable: remote access does not turn on without it.") **aparece cortado com reticências** na largura em que a tela abre ("System vault unavailable: remote access does not turn on ..."), e passar o mouse não mostra tooltip com o texto inteiro (`22-crop`). Não tentei alargar a janela, então **não sei** se ela cabe numa largura maior; é uma observação de aparência, não um defeito provado.

## Defeito: o app morria sozinho no Wayland sob saída intensa

- **Sintoma:** com quatro painéis rodando `seq 25000000`, o processo saía sozinho com `Error: ExitFailure(1)` (`EventLoopError::ExitFailure(1)`), **3 de 3 vezes**, com e sem painel assinado. Não é do acesso remoto.
- **Causa (provada por leitura do código e por contador):** em `pump_events` do `winit` 0.30.13 (Wayland), `self.connection.flush().is_err()` ligava `set_exit_code(1)`. `WouldBlock` (`EAGAIN`) do `flush` não é erro: é o socket cheio porque o compositor ainda não leu tudo, e os pedidos continuam no buffer. O `calloop-wayland-source` do mesmo `winit` já trata `WouldBlock` como benigno. Um contador temporário registrou ≥1 `WouldBlock` tolerado nas rodadas com o conserto.
- **Conserto:** `vendor/winit`, `pump_events`: só erro que não seja `WouldBlock` encerra o loop. `vendor/winit-0.30.13-porecatu.patch` regerado e conferido (aplicado sobre o crate publicado, o resultado é idêntico ao `vendor/winit`).
- **Validação:** com o conserto, **0 mortes** em 20 rodadas seguidas com a mesma carga que matou 3 de 3 (8 de uma bateria de sondagem e 12 da medição de custo). Não há teste automatizado: o trecho é do event loop do `winit` e só roda com um compositor Wayland de verdade; a regressão é verificável ao vivo, não por `cargo test`.
- **Não sei:** se o KWin do desktop real (com GPU, mais rápido para ler o socket) chega a disparar o `WouldBlock`. No KWin virtual, sem GPU, dispara.

## Medição: custo do espelhamento na main thread com painéis assinados

**Pergunta (do roadmap):** assinar painéis do celular deixa a main thread mais ocupada? **Método:** A/B **intercalado** (ABBA, ordem trocada entre blocos), com e sem 4 painéis assinados, na mesma instância; CPU da main thread por `/proc/PID/task/PID/stat`, CPU por thread, RSS, e (só com assinatura) o tempo de relógio de cada passe do espelhamento e de cada snapshot. Duas cargas: **flood** (`seq 25000000` nos quatro painéis, ≈28 s) e **`cargo build -p porecatu-term` nos quatro painéis, do zero** (`--offline`, `CARGO_TARGET_DIR` próprio por painel, ≈194 s). Rodadas do `cargo` só valem com `cargo` saindo com 0 nos quatro painéis (conferido em cada uma; uma primeira série foi **descartada** porque o `rustup` do `HOME` de rascunho falhava, e refeita com `RUSTUP_HOME`/`CARGO_HOME` apontando para os reais).

### Flood (3 rodadas por condição; ordem 0, 4, 4, 0, 0, 4)

| Condição | CPU da main thread | Duração | Passes do espelhamento | Diffs ao celular |
|---|---|---|---|---|
| sem assinatura | **67,4 %** (66,7; 68,2; 67,2) | 28,6 s | — | — |
| 4 painéis assinados | **66,3 %** (66,2; 66,4; 66,4) | 28,3 s | ≈22 por s, ≈80 quadros por s | ≈2300 por rodada |

Tempo de relógio de um passe (4 painéis): **média ≈3,2 ms**, mediana ≈2,5 ms, p95 ≈8,5 ms, **p99 ≈12–13 ms**, máximo 17–22 ms; por painel, snapshot de ≈0,62–0,66 ms em média. O espelhamento ocupou **≈7 %** do tempo de relógio. A CPU da thread `porecatu-remote` foi ≈0,45 s por rodada, contra ≈72 s do processo.

### `cargo build` nos quatro painéis (3 rodadas por condição; ordem 0, 4, 4, 0, 0, 4)

| Condição | CPU da main thread | Duração | Passes do espelhamento | Diffs ao celular |
|---|---|---|---|---|
| sem assinatura | **13,6 %** (13,5; 14,1; 13,2) | 194,3 s | — | — |
| 4 painéis assinados | **13,9 %** (13,8; 13,8; 14,0) | 194,6 s | ≈4,6 por s | ≈900–920 por rodada |

Passe: **média ≈4,1–4,4 ms**, p95 ≈17–18 ms, **p99 ≈22–25 ms**, máximo 33–37 ms; snapshot por painel ≈0,68–0,76 ms. Espelhamento: **≈2 %** do tempo de relógio.

### O que a medição diz e o que não diz

- **Diz:** a diferença de CPU da main thread entre assinar e não assinar está **dentro do ruído** nas duas cargas (−1,1 ponto no flood, +0,3 no build; a variação entre rodadas da mesma condição é de ≈1 ponto). A duração das cargas também não mudou. O passe passa de 33 ms (o orçamento de um quadro a 30 quadros por s) **só em casos raros**: p99 de ≈12–13 ms no flood, ≈22–25 ms no build, máximo de 37 ms **uma vez por rodada ou menos**.
- **Não diz:** a **latência e a taxa de quadros da interface** com e sem assinatura **não foram medidas** (só CPU e tempo do passe). Os máximos de 33–37 ms no build são **tempo de relógio**, que mistura trabalho, espera pelo `Mutex` do motor (`snapshot_live_into` o toma) e preempção do escalonador numa máquina de 8 threads com `cargo` rodando; **não separei** essas parcelas (é hipótese que o grosso do cauda seja disputa de CPU, não trabalho do passe). Foram 3 rodadas por condição e uma máquina: serve para dizer que não há custo grande, não para cravar um custo pequeno.

## O que ficou sem verificar neste item

- Relay e celular **reais** (Expo, aparelho): tudo foi contra o `FakeRelay` em `ws://127.0.0.1`. **TLS (`wss://`) com raízes do sistema não foi exercitado.**
- Tempo da reconexão automática (só vi que ela acontece).
- Latência/taxa de quadros da UI com assinatura (acima).
- Leitor de tela no diálogo de pareamento e no QR; macOS e Windows.
- Se o conserto do `winit` é necessário no KWin real do desktop (acima).
- Se o aviso cortado (item 12) tem outra aparência com a janela de configurações mais larga.

## Desvios de processo

Edições dos arquivos de rascunho (worktree da instrumentação, scripts) foram feitas, em parte, com `cat >>`, `sed` e `python` em vez de `Write`/`Edit`; nada disso foi commitado. A edição de `vendor/README.md` e do `CHANGELOG.md` do defeito também passou por um script `python` (o resultado foi relido e conferido com `git diff`). As demais edições do repositório foram por `Edit`/`Write`.
