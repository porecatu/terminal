# Verificação no Linux — 2026-12-03

Terceira rodada de verificação no Linux, depois da de 2026-12-01 e da de 2026-12-02 (`1f5de68`). O que foi visto, o que foi corrigido e o que continua dívida estão em [roadmap.md](roadmap.md#verificação-ao-vivo-no-linux); este arquivo guarda a evidência.

**Máquina:** a mesma de antes (Debian 13, Intel Core i7-4700MQ, Haswell, 8 threads, Intel HD 4600). Métrica de desempenho é relativa a ela. **Sessão do dono:** KDE Plasma 6.3 em Wayland (`kwin_wayland` 6.3.6), não mais o i3 das rodadas anteriores.

**Como o KDE foi testado:** em um `kwin_wayland --virtual` próprio (saída virtual 1600×900), em D-Bus de sessão próprio, com `XDG_CONFIG_HOME`/`XDG_DATA_HOME` de rascunho, sem tocar nas janelas do dono. Input nativo Wayland por libei (`org.kde.KWin.EIS.RemoteDesktop.connectToEIS`, cliente em Python/`ctypes`), captura pelo `spectacle`, estado de janela por script do KWin. O `.desktop` e o ícone foram para o `XDG_DATA_HOME` de rascunho, o que dispensa `dpkg -i`. Binário: `cargo build --release` num `--target-dir` separado (`target/pkg-verif`).

## Resultado

| # | Item | Ambiente | Resultado | Evidência |
|---|---|---|---|---|
| 1 | SIGSEGV dos testes de `porecatu-render` em paralelo | Mesa/Haswell, Vulkan (Lavapipe) | **Reproduzido (2 em 36 rodadas, só em software com carga); a queda é dentro do loader Vulkan; causa não isolada** | Seção "Tarefa 1" abaixo |
| 2 | `cargo build --workspace`, `clippy -D warnings`, `fmt --check`, `cargo test --workspace`, `verify-docs.py` | Linux | **Passou** (3538 testes, 0 falhas) | Seção "Tarefa 2" |
| 2 | 8 rodadas da suíte completa sob carga | Linux, 8 laços de CPU | **7 passaram, 1 falhou**: um teste temporal de `porecatu-ssh`, **frágil, não defeito** | Seção "Tarefa 2" (0/30 isolado, 2/12 crate em paralelo, 0/10 com 1 thread) |
| 3 | `Terminal::set_scrollback_lines` sem chamador em `porecatu-ui` | código | **Confirmado** (só `porecatu-term` e testes a chamam) | `grep -rn set_scrollback_lines crates src` |
| 3 | `CSI n S` fazia `dropped` contar a menos num lote grande | `porecatu-term` | **Defeito corrigido e verificado** (`8c27b1b`) | Seção "Tarefa 3" |
| 3 | Estado real do ADR-0116 no git | git | **O texto está defasado**: o código entrou nos commits `2c405df` e `c335296`; o ADR segue "Proposto" por falta de aval visual | `git log`, `git status` limpo |
| 3 | Versão do protocolo (0.5 no roadmap, 0.6 no CLAUDE.md) | `Cargo.toml` | **Os dois estavam errados: é a 0.7** (`e1df8bf`) | `rev 76174da`, commit `f1209ca` |
| 4a | KDE Plasma Wayland: abrir; `app_id` e `.desktop`; decoração própria | KWin 6.3.6 virtual | **Passou** | Seção "KDE" |
| 4a | KDE: mover, maximizar, restaurar, redimensionar | idem | **Passou** | idem |
| 4a | KDE: clipboard nos dois sentidos, nativo (data-control) | idem | **Passou** | idem |
| 4a | KDE: tela de configurações modal (clique e `Alt+Tab`) | idem | **Passou** | idem |
| 4a | KDE: fonte do chrome lida do `kdeglobals` | idem | **Passou** (razão de tamanho confere) | idem |
| 4a | KDE: escala fracionária | idem, 1,25 | **Passou** | idem |
| 4b | GNOME 48 headless, regressão | `gnome-shell` 48.7 `--headless` privado, entrada e captura pelo Mutter, Wayland nativo e Xwayland | **Passou**, sem defeito do app; o clique direto na janela de terminal sob a tela acoplada e o descarte de ponteiro **não** foram vistos | [verificacao-linux-2026-12-03-gnome.md](verificacao-linux-2026-12-03-gnome.md) |
| 4c | i3 (X11), regressão com `picom` | i3 de rascunho em Xephyr aninhado no KWin virtual (sem GPU), `picom` em `xrender` ligado e desligado | **Passou** nos itens 1 a 5, sem defeito do app; **não** é o i3 real do dono, e o cursor do botão de fechar do editor não foi verificado | [verificacao-linux-2026-12-03-i3.md](verificacao-linux-2026-12-03-i3.md) |
| 4d | Outro gerenciador de mosaico (sway real em `headless`, bspwm em Xephyr) | `sway` privado (`pixman`, `grim`, `wtype` e um cliente de ponteiro de rascunho) e `bspwm` num Xephyr aninhado no KWin virtual | **Passou**, **com um defeito do app achado e corrigido** (no sway o editor de perfil ficava enterrado pela tela de configurações); o arraste entre janelas no Wayland segue sem atravessar, como dito | [verificacao-linux-2026-12-03-mosaico.md](verificacao-linux-2026-12-03-mosaico.md) |
| 4e | Teclas mortas, `Compose`, IME (`ibus`, `fcitx5`) | `Xephyr` aninhado, `xdotool`, `ibus` e `fcitx5` de rascunho | **Parcial**: teclas mortas e `Compose` passaram no X11, **com um defeito do app achado e corrigido** (texto composto ia ao PTY com um campo em foco); **IME não verificável aqui** (`ibus-anthy` e `fcitx5-mozc` não compõem nem em `xev`); Wayland não feito | [verificacao-linux-2026-12-03-teclado-ime.md](verificacao-linux-2026-12-03-teclado-ime.md) |
| 4f | Acessibilidade: gerenciador de tarefas, popover de sessões, grupo "Acesso remoto" | KDE virtual, AT-SPI privado | **Passou** (árvore legível, sem segredo exposto) | Seção "Acessibilidade" |
| 4f | Acessibilidade: botão de aparelhos conectados; Orca | — | **Não verificado**: o botão não existe com o acesso remoto desligado; Orca não foi exercitado | idem |
| 4g | SSH: keyboard-interactive; segredo com D-Bus lento | KWin virtual, servidor `russh` descartável só com keyboard-interactive, `sshd` sem root, keyring preso com `SIGSTOP` | **Passou**, sem defeito achado; **observação** (a gravação do segredo segura a sessão aberta) e dois pontos sem verificar | [verificacao-linux-2026-12-03-ssh.md](verificacao-linux-2026-12-03-ssh.md) |
| 4h | Acesso remoto contra relay falso; custo da main thread | KWin virtual, relay e celular falsos (teste temporário no crate) | **Passou**, com um **defeito achado e consertado** (o app morria sozinho no Wayland sob saída intensa, `winit`); custo da main thread **medido**, dentro do ruído | [verificacao-linux-2026-12-03-acesso-remoto.md](verificacao-linux-2026-12-03-acesso-remoto.md) |
| 5 | `.deb` gerado como no `release.yml` | cargo-deb 3.8.0 | **Passou** | Seção "Empacotamento" |
| 5 | Dependências do `.deb` contra o que o app abre | `/proc/<pid>/maps`, Wayland | **Passou** para Wayland; X11 não coberto | idem |
| 5 | AppImage como no `release.yml` | appimagetool 1.9.1 | **Passou** (roda, acha os idiomas sem `PORECATU_LOCALES`) | idem |
| 5 | `lintian` | — | **Não verificável**: não está instalado | idem |
| 5 | `dpkg -i` real | — | **Bloqueado: precisa de aprovação** (`sudo`) | "O que depende do usuário" |

## Tarefa 1: o SIGSEGV dos testes de render

O roadmap dizia "ambiente, não código, até prova em contrário". O backtrace mostra a queda **dentro do loader Vulkan**, o que não aponta para código do Porecatu, mas a causa exata dentro do Mesa/loader **não foi isolada**; "ambiente" continua sendo a leitura mais provável, não uma conclusão provada. Logs de cada rodada em `/tmp/claude-1000/s/647615924515/scratchpad/t1/` (`summary.txt`, `gdb-1.log`, `ab-summary.txt`).

**Taxa de queda** (binário de testes de `porecatu-render`, 158 testes; cada "rodada" é uma execução completa):

| Modo | Paralelo (padrão) | `--test-threads=1` |
|---|---|---|
| padrão | 0/15 | 0/5 |
| `LIBGL_ALWAYS_SOFTWARE=1` | 0/15 | 0/5 |
| `WGPU_BACKEND=gl` | 0/15 | 0/5 |
| padrão, 8 laços de CPU | 0/15 | 0/5 |
| software, 8 laços de CPU | **1/10** | — |
| software, carga, sob `gdb` | **1/1** | — |
| A/B software, carga, debug | 0/25 | — |
| A/B software, carga, **release** | 0/25 | — |

A queda só apareceu em software com a máquina carregada, e é rara (cerca de 2 em 36 rodadas nessa condição). `WGPU_BACKEND` não muda nada, como as descobertas já diziam (`Instance::default()` não a lê).

**Backtrace** (`gdb -batch`, `bt`; log em `scratchpad/t1/gdb-1.log`): `SIGSEGV` na thread `image::gpu_test`, dentro de `libvulkan.so.1`:

```
#0-#2  libvulkan.so.1 (sem símbolos)
#3  ash::extensions_generated::ext::debug_utils::Device::set_debug_utils_object_name
#4  wgpu_hal::vulkan::DeviceShared::set_object_name<Pipeline>
#5  wgpu_hal::vulkan::device::create_render_pipeline
...
#13 porecatu_render::quad::QuadShared::new     (quad.rs:272)
#14 porecatu_render::image::gpu_tests::Harness::new   (image.rs:642)
```

O `coredumpctl` não tem entradas (`No coredumps found`).

**Causa provável:** cada teste de GPU cria a própria `wgpu::Instance::default()`, o adaptador e o device (`blur.rs:777`, `segment.rs:459`, `image.rs:627`), todos ao mesmo tempo nas threads de teste; a queda é dentro do loader Vulkan, no `vkSetDebugUtilsObjectNameEXT`, com várias instâncias Vulkan (Lavapipe) vivas no mesmo processo. Isso é compatível com corrida no loader ou no Lavapipe, **não** com `unsafe` do Porecatu (`unsafe_code = "deny"`). O `debug_utils` só é carregado com as flags de debug do `wgpu`, que `Instance::default()` liga em build de debug (`InstanceFlags::from_build_config`): o A/B debug contra release (0/25 nos dois) **não discriminou**, porque a taxa é baixa demais; a hipótese do debug-utils fica **não provada**.

**O CI do GitHub Actions está exposto?** Não dá para afirmar. O `ci.yml` instala só `libgl1-mesa-dev` e roda `cargo test --workspace --locked`, em build de debug; se o runner não tiver driver Vulkan nem GL utilizável, o teste pula ("sem adapter wgpu nesta máquina"), e se tiver Lavapipe a exposição é a mesma daqui. Não há evidência de falha no CI, e nenhuma da queda sem carga. **Nenhuma mudança de CI foi proposta ou feita**: `--test-threads=1` num passo ou serializar a criação do device seriam mitigações baratas, mas só se a queda aparecer no CI.

## Tarefa 2: suíte completa

Sem carga, depois da correção do `dropped`:

| Comando | Resultado |
|---|---|
| `cargo build --workspace` | passou |
| `cargo clippy --all-targets --all-features -- -D warnings` | passou |
| `cargo fmt --all --check` | passou |
| `cargo test --workspace` | passou, 3538 testes, 0 falhas |
| `python scripts/verify-docs.py` | passou ("Tudo certo", 49 valores batem) |

**Oito rodadas sob carga** (8 laços de CPU em paralelo na máquina de 8 threads, `cargo test --workspace --no-fail-fast`, 11 a 16 minutos cada; resumo em `/tmp/claude-1000/s/647615924515/scratchpad/suite8/summary.txt`): **7 passaram e 1 falhou** (a rodada 4). A falha foi um único teste:

`tests::time_spent_on_the_host_key_question_does_not_count_against_the_connect_timeout`, em `porecatu-ssh` (`crates/porecatu-ssh/src/tests.rs:1375`, `assertion failed: read_until(&channel, "patient").contains("patient")`), o crate que roda antes do `porecatu-ui`, como o roadmap descrevia.

**Veredito: teste frágil, não defeito do produto.**

- O teste dá 2 s de `connect_timeout` real para TCP, troca de chaves e o fim do handshake, e simula um usuário que demora 2,5 s na pergunta. `within_budget` (`task.rs:157`) desconta só o tempo em que a pergunta está aberta (`waiting.is_waiting()`); o resto é relógio, e sob CPU saturada o handshake estoura os 2 s. O comentário do próprio teste registra que com 400 ms ele já falhava "de vez em quando" e que foi subido para 2 s.
- Taxa de falha medida no binário do crate com a mesma carga de fundo (logs em `/tmp/claude-1000/s/647615924515/scratchpad/flaky/`):

  | Condição | Falhas |
  |---|---|
  | teste isolado | 0/30 |
  | crate inteiro em paralelo (118 testes) | 2/12, sempre este teste |
  | crate inteiro com `--test-threads=1` | 0/10 |

  A falha só aparece quando os testes disputam CPU entre si e com a carga, que é a assinatura de starvação do handshake, não de lógica.
- **Não alterei o teste.** Folgar o orçamento (por exemplo `BUDGET` de 6 s e `DECIDING` de 6,5 s) é uma linha, mas não é correção de defeito; fica para o dono decidir.
- **Cobertura da afirmação:** a causa é inferida do código e da taxa de falha sob carga; não instrumentei o handshake para medir quanto ele demorou na rodada que falhou.

## Tarefa 3: pontas soltas

- **`set_scrollback_lines`.** Definida em `Terminal` (`porecatu-term/src/terminal.rs:397`) e no motor; chamada só pelo teste `scrollback_info.rs`. Nenhum chamador em `porecatu-ui`. Consequência (inferida da leitura, não medida): trocar `scrollback.lines` na configuração não chega aos terminais já abertos pelo hot reload.
- **`CSI n S` e `dropped`.** Pode, sim. `CSI n S` rola até `rows` linhas em 3 bytes ou mais, então um lote de 4096 bytes (o buffer de `read_loop`) empurra mais que a folga `HISTORY_SLACK` (4096) ao histórico, e o `alacritty_terminal` perde as excedentes sem contá-las. O próprio comentário do código descrevia isso como limitação aceita ("só subconta"). Teste que reproduz (`dropped_is_exact_for_a_chunk_of_csi_s_scrolls`, diferencial: o lote de 1024 repetições de `ESC [ 5 S` inteiro contra o mesmo byte a byte): **antes `dropped = 4592`, esperado `5616`**; depois, igual. Correção: `feed` parte o lote em pedaços que nunca empurram mais que a folga (`advance_accounted`, no máximo `rows / 4` linhas por byte); o parser guarda estado entre chamadas, então partir no meio de uma sequência é seguro. Commit `8c27b1b`.
- **ADR-0116.** O código **está** no git (`2c405df`, `c335296`; o `git status` está limpo). O que falta é o aval visual do dono, por isso o ADR segue "Proposto". O título do roadmap ("implementado, sem commit") e a linha de status do ADR ("implementado localmente, sem commit") estão defasados quanto ao commit. Não foram alterados aqui: o status "Proposto" é decisão do dono.
- **Versão do protocolo.** O `Cargo.toml` de `porecatu-remote` aponta o `rev` `76174dae…`, o commit da especificação **0.7** (`new-tab` com `group: null`, ADR-0114, commit `f1209ca`). O roadmap dizia 0.5 e o CLAUDE.md dizia 0.6 e `a52fbb1`. Corrigidos no commit `e1df8bf`. A versão que o **app Remote** fala não foi verificada (repositório externo); o ADR-0114 diz que os três sobem juntos.

## KDE Plasma, Wayland (item 4a)

KWin 6.3.6, saída virtual 1600×900, escala 1. Capturas em `/tmp/claude-1000/s/647615924515/scratchpad/kde/shots/` (rascunho, não versionado).

| Verificação | Evidência |
|---|---|
| Abre nativo em Wayland, sem barra de título do KWin | `kde-01-open.png`; o app só tinha sockets para o D-Bus privado e para o `wl-kde-test`, nenhum para o X11 (`ss -xp`) |
| `app_id` e `.desktop` | script do KWin: `resourceClass: porecatu`, `desktopFileName: porecatu` |
| Mover pela barra | arrasto de +100/+100: de `[400,150]` para `[500,250]` |
| Maximizar | `[0,0,1600,900]` (`kde-02-maximized.png`); restaurar pelo mesmo botão volta a `[500,250,800,600]` |
| Redimensionar | arrasto do canto de +150/+30: `[500,250,950,630]` |
| Clipboard app → fora | duplo clique em `CLIPTEST123`, `Ctrl+Shift+C`, `wl-paste` devolveu `CLIPTEST123` |
| Clipboard fora → app | `wl-copy FROMOUTSIDE456`, `Ctrl+Shift+V`: o texto chegou ao prompt (`kde-04-paste.png`) |
| Tela de configurações modal | o KWin a reporta `modal=True`, `transient=True`, mãe `bash`; depois de clicar na janela de terminal e de 3 `Alt+Tab` com um terceiro app (`foot` de teste) no ciclo, a tela ficou ativa e a janela de terminal nunca ficou acima dela nem ativa (`kde-05-settings.png`); fechar a tela devolve o foco ao terminal |
| Fonte do chrome (ADR-0123) | `kdeglobals` de rascunho; largura da tinta do rótulo "bash": sem arquivo 28 px, 10 pt (13,33 px) 28 px, 14 pt (18,67 px) 39 px; razão 39/28 = 1,39 para 14/10 = 1,4 |
| Escala fracionária 1,25 | saída lógica 1280×720, janela do app 800×600 lógicos; tinta do rótulo 49×18 px físicos (esperado 39×14 × 1,25 = 48,75×17,5), bordas nítidas na ampliação (`scale-1.25.png`) |

O `Alt+Tab` com só duas janelas não prova nada (um KWin pelado pode não fazer nada); o controle foi o terceiro app, cujo ciclo foi observado.

**Não coberto no KDE:** KDE em X11, a sessão física com teclado e mouse reais, o clique no "x" do terminal com a tela aberta (o portão de entrada do `terminal_modal::gate` não foi isolado do bloqueio do compositor: como o KWin entrega a entrada à modal, os dois efeitos se somam), escala 1,5 e 2,0, e "aval visual do dono" de qualquer coisa.

## Acessibilidade (item 4f)

AT-SPI num barramento **privado** (`IsEnabled = true` só nele), lido por `pyatspi`; árvore em `scratchpad/kde/` (saídas de `a11y_dump.py`).

- **Gerenciador de tarefas:** `[toggle button] 'Task manager' {pressed}` e `[panel] 'Task manager'` com `[level bar]` de CPU, memória e disco (`'CPU, 0%'`, `'Memory, 4.0 MB'`, `'Disk, 0 B/s'`), `[tree table] 'Process list'` com linhas legíveis (`'bash, PID 173568, CPU 0%, memory 4.0 MB, disk 0 B/s'`) e `[toggle button] 'Monitor in the background'`.
- **Popover de sessões:** `[menu]` com `[menu item] 'Save this window…' {focused}` e `[menu item] 'no saved sessions'` (lista vazia; com sessões salvas não foi lido).
- **Grupo "Acesso remoto":** `[list item] 'Remote access' {selected}` e `[scroll pane] 'Options panel: Remote access'` com `[toggle button] 'Remote access'`, `[entry] 'Relay address'` (a descrição traz `Status: Off`), `[password text] 'Relay token'` (descrição "No token stored…", sem valor), `[combo box] 'Pair a device'`, `[button] 'Recreate identity'` e os botões do rodapé. Observação: "Pair a device" é exposto como `combo box`.
- **Botão de aparelhos conectados:** ausente da árvore com `[remote] enabled = false`; só se vê com o acesso remoto ligado (item 4h, não executado).
- **Orca:** não exercitado.

## Empacotamento (tarefa 5)

- **`.deb`:** `cargo deb --no-build` (cargo-deb 3.8.0) sobre o binário `--release` de `target/pkg-verif`, 9 456 356 bytes (`target/pkg-verif/porecatu_0.10.2-1_amd64.deb`, SHA-256 começando em `f6d96c04`). `dpkg-deb -I`: `Depends: libc6 (>= 2.39), libegl1 | libvulkan1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon-x11-0, libxkbcommon0`; `Recommends: libvulkan1, libegl1, libwayland-client0, libwayland-cursor0, libwayland-egl1`. `dpkg-deb -c`: binário, `.desktop`, ícone, as duas licenças de fonte, os temas e os cinco idiomas em `usr/share/porecatu/locales/`. Sem `lintian` (não instalado), a verificação de lint não foi feita.
- **Dependências contra o que o app abre:** `ldd` do binário liga só `libc`, `libm` e `libgcc_s`. No app vivo em Wayland (`/proc/<pid>/maps` mapeado por `dpkg -S`), o que foi aberto por `dlopen` diretamente (`libxkbcommon0`, `libx11-xcb1`, `libwayland-client0`, `libwayland-egl1`, `libvulkan1`, `libegl1`) está em `Depends` ou `Recommends`; o resto é transitivo do Mesa; nenhuma biblioteca mapeada ficou sem pacote. **Não coberto:** os caminhos só de X11 (`libxkbcommon-x11-0`, `libxcursor1`, `libxi6`) e `libwayland-cursor0`, que esta sessão não carregou; `strace -e openat` não foi usado.
- **AppImage:** `appimagetool` 1.9.1 baixado com o SHA-256 pinado no `release.yml`, AppDir montado com os mesmos passos (14 932 472 bytes). Lançado no KDE virtual **sem** `PORECATU_LOCALES`: a interface mostrou os nomes por extenso (`'Task manager'`, `'Saved sessions'`, `'Settings'`), ou seja, os idiomas saíram de `../share/porecatu/locales` dentro do AppImage.

## O que não foi feito nesta rodada

Estes itens **não foram executados**; nenhum está verificado. Cada um precisa do que está dito.

- **4b, GNOME 48 headless:** foi **executado depois**, no mesmo dia, e deixou de estar aqui: ver [verificacao-linux-2026-12-03-gnome.md](verificacao-linux-2026-12-03-gnome.md). Segue sem ver a sessão GNOME física, o descarte de ponteiro na janela de terminal sob a tela e o pisca do editor de perfil no X11.
- **4c, i3 (X11) com e sem `picom`:** foi **executado depois**, no mesmo dia, num Xephyr aninhado no KWin virtual, e deixou de estar aqui: ver [verificacao-linux-2026-12-03-i3.md](verificacao-linux-2026-12-03-i3.md). Segue sem ver o i3 real do dono, o `picom` com `glx`, o caminho com GPU no X11 e o destaque em escala 1,33 e 2,0.
- **4d, sway real ou bspwm:** foi **executado depois**, no mesmo dia, e deixou de estar aqui: ver [verificacao-linux-2026-12-03-mosaico.md](verificacao-linux-2026-12-03-mosaico.md). Segue sem ver o sway numa sessão com seat físico, Hyprland, river, niri e os demais, vários monitores e escala fracionária.
- **4e, teclado e IME:** foi **executado depois, em parte**, no mesmo dia: ver [verificacao-linux-2026-12-03-teclado-ime.md](verificacao-linux-2026-12-03-teclado-ime.md). Segue sem ver o **Wayland** (`text-input-v3`), um **IME compondo de verdade** (preedit e candidatos; o `ibus-anthy` e o `fcitx5-mozc` não compuseram nem em `xev` neste ambiente), o teclado ABNT2 físico e as teclas mortas nos campos das janelas de configurações e de editor de perfil.
- **4g, SSH com keyboard-interactive e D-Bus lento:** foi **executado depois**, no mesmo dia, e deixou de estar aqui: ver [verificacao-linux-2026-12-03-ssh.md](verificacao-linux-2026-12-03-ssh.md). Segue sem ver o sucesso de keyboard-interactive contra o OpenSSH real (precisa de credencial real) e o campo visível.
- **4h, acesso remoto:** foi **executado depois**, no mesmo dia, e deixou de estar aqui: ver [verificacao-linux-2026-12-03-acesso-remoto.md](verificacao-linux-2026-12-03-acesso-remoto.md). Segue sem ver o relay e o celular reais, TLS, o tempo da reconexão e o leitor de tela.

## O que o ambiente de teste fez na sessão do dono

Isto precisa estar escrito, porque a verificação deixou uma marca na sessão real.

1. **`at-spi/bus_0` da sessão real foi substituído.** O primeiro bus privado de teste compartilhava `XDG_RUNTIME_DIR=/run/user/1000` com a sessão do dono; o KWin virtual fez o bus ativar um segundo `at-spi-bus-launcher`, cujo `dbus-daemon` fez bind no **mesmo** caminho `/run/user/1000/at-spi/bus_0` (PID 2263, do dono, a partir das 10:38). Derrubei os três processos meus às 11:41 e o socket saiu do disco: **o caminho agora não existe**, embora o `dbus-daemon` do dono continue de pé, preso a um socket sem nome. Com `org.a11y.Status IsEnabled = false` (lido, somente leitura) nenhum app estava usando a acessibilidade, mas um leitor de tela ligado agora não conseguiria conectar. **Não reiniciei nenhum serviço do dono.** O dono rodou `systemctl --user restart at-spi-dbus-bus.service` às 12:09; conferido depois (somente leitura): `/run/user/1000/at-spi/bus_0` existe de novo, pertence a um `dbus-daemon` novo (PID 189795), o `org.a11y.Bus` devolve esse caminho e `kwin_wayland`/`plasmashell` seguem os mesmos. **Reparado.**
2. **Serviços ativados pelo meu bus usaram a `HOME` real.** No script de subida, o `dbus-daemon` foi iniciado antes dos `export` de `XDG_CONFIG_HOME`/`XDG_DATA_HOME`, então `dconf-service`, `gnome-keyring-daemon`, `xdg-desktop-portal-*` e `gvfsd` herdaram a `HOME` do dono. Auditoria da home real: `login.keyring` e `user.keystore` **não foram tocados** (mtime de 1º/dez); o único arquivo de estado compatível com um serviço meu é `~/.config/dconf/user` (mtime 11:42:30, um segundo depois de o meu `dconf-service` subir), com conteúdo íntegro (24 linhas: tema, cursor, leitor de tela). **Não consigo provar de quem foi a escrita**; pode ter sido o `dconf-service` do próprio dono. O resto do que mudou em `.cache` e `.local` (System Settings, miniaturas, `kactivitymanagerd`) é atividade do dono.
3. **O que foi corrigido:** a partir do segundo bus, `XDG_RUNTIME_DIR` é `/tmp/xdg-verif` (nada em `/run/user/1000`, conferido) e o script passou a exportar antes de subir o bus. Tudo o que o meu bus ativou foi encerrado, e o lado do dono (`kwin_wayland` 2143, `plasmashell` 2309, `porecatu` 3393, `dconf-service` 2299) segue intacto. O `DISPLAY=:0` herdado na primeira execução do app não chegou a ser usado: o app não abriu conexão com o X11 do dono.

## O que depende do usuário

- **Instalar o `.deb` de verdade** (precisa de `sudo`; nada foi instalado). Com o arquivo gerado nesta rodada:

  ```bash
  sudo dpkg -i /home/claude/Projetos/porecatu/target/pkg-verif/porecatu_0.10.2-1_amd64.deb
  sudo apt-get install -f          # só se faltar dependência
  ```

  Conferir: a entrada "Porecatu" no menu de aplicativos com o ícone; abrir por ela e ver o ícone na barra de tarefas; `porecatu` abre sem `PORECATU_LOCALES` e mostra texto, não identificadores; depois `sudo dpkg -r porecatu` e conferir que a entrada de menu e `/usr/share/porecatu` somem.
- **Aval visual do dono** de tudo que continua pendente (inclusive a tela modal acoplada à janela de terminal no KDE).

## O que continua sem como verificar sem hardware

Vários monitores e DPI misto; teclado ABNT2 físico; Vulkan de hardware (a Haswell não tem); acesso remoto de ponta a ponta (relay e celular reais); KDE na sessão física, com dispositivo de entrada de verdade.
