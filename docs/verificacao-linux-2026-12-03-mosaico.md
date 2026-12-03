# Verificação de outros gerenciadores de mosaico no Linux — 2026-12-03 (item 4d)

Continuação de [verificacao-linux-2026-12-03.md](verificacao-linux-2026-12-03.md). Aqui estão o **sway** (Wayland nativo, um `sway` real em modo `headless`) e o **bspwm** (X11, num Xephyr), as duas lacunas que o item 4c (i3) deixou: o i3 só prova o X11, e o ADR-0126 desenhou o botão único de fechar, a tela sem região de entrada e o clipboard pensando também no Wayland.

**Isto não é a sessão de mosaico de ninguém.** São instâncias de rascunho, com entrada virtual. O que elas não cobrem está em "O que ficou sem verificar".

**Máquina:** a mesma das rodadas anteriores (Debian 13, i7-4700MQ, Haswell, Intel HD 4600). Sem GPU de hardware útil: o app desenhou em software ("No GPU acceleration" nas capturas), então desempenho aqui não diz nada sobre uma máquina com GPU.

## Como foi montado

- **sway:** `sway` real com `WLR_BACKENDS=headless` e `WLR_RENDERER=pixman`, `XDG_RUNTIME_DIR=/tmp/xdg-verif-mosaico` (700, apagado no fim), `HOME` e `XDG_*` de rascunho, `dbus-daemon` próprio, socket de IPC próprio. Janelas de 1280×800. **Captura:** `grim`. **Teclado:** `wtype`. **Ponteiro:** o `sway` não tem comando de mouse e nenhum pacote do tipo estava instalado, então escrevi um cliente de rascunho do protocolo `wlr-virtual-pointer` (`vptr`, em Rust, num diretório de rascunho fora do repositório, com `target` próprio). Ele só fala com o compositor privado.
- **bspwm:** `Xephyr` em `:21` (1280×800), aninhado no Xwayland do KWin virtual da rodada anterior (nunca no `:0` do dono), com um `bspwm` de rascunho (`bspwmrc` próprio) dentro; `xdotool` para ponteiro e teclado (global, sem passar pela proteção de foco), captura por `import -window root`.
- **Binário:** `--release`, sem instrumentação. A linha de base ("antes") é o binário que já estava construído em `target/ssh-verif` (16:08 do mesmo dia, anterior a qualquer mudança deste item); para o defeito abaixo, um segundo, com a correção, em `--target-dir target/mosaico-verif`. `PORECATU_CONFIG`, `PORECATU_SESSION` e `PORECATU_LOCALES` de rascunho.
- **Reconhecimento do mosaico:** no sway por `SWAYSOCK`/`XDG_CURRENT_DESKTOP=sway`; no bspwm pelo nome do WM na raiz do X11 (`bspwm`). Controle negativo: com as variáveis tiradas do ambiente, a janela ganha minimizar, maximizar e fechar (`shots/22-negative-control.png`, janela do meio).

## Resultado

| # | O que | Resultado | Evidência |
|---|---|---|---|
| 1 | **sway, Wayland nativo:** `is_tiling` verdadeiro; a barra desenha só o **botão de fechar** e a trilha se recompõe; o fechar fecha a janela e o processo termina | **Passou** | `shots/01-s1.png` |
| 1 | Controle negativo (sem as variáveis de ambiente): minimizar, maximizar e fechar aparecem | **Passou** | `shots/22-negative-control.png` |
| 2 | **sway:** com a tela de configurações aberta, clicar e digitar na janela de terminal: a janela descarta o teclado (o prompt não muda) e o ponteiro | **Passou** (ponteiro: ver "Limites") | `shots/03-click-terminal-type.png`, `shots/06-discard-with-settings.png`; controle sem tela em `shots/04-control-typing.png` |
| 2 | Fechada a tela, o terminal volta a aceitar teclado; "+" com a tela aberta não cria aba, sem a tela cria | **Passou** | `shots/07-after-close-settings.png`, `shots/08-plus-with-settings.png`, `shots/09-after-plus-settings-closed.png`, `shots/10-plus-control.png` |
| 3 | **sway, editor de perfil sobre a tela:** clicar na tela com o editor aberto **enterra o editor** (a tela sobe sobre o filho; o sway ignora o `xdg_dialog_v1` modal); com a tela enterrando, o editor some atrás e não há como alcançá-lo pelo mouse | **Defeito do app** (ver abaixo) | `shots/11-editor.png`, `shots/12-click-settings-with-editor.png`, `shots/13-stuck-attempts.png`, `shots/14-recovered-editor.png` |
| 3 | Mesmo cenário **com a correção**: o clique na tela atravessa para a janela de baixo, o editor continua na frente e aceita digitação | **Passou** | `shots/40-fixed-click-settings.png`, `shots/41-fixed-type-editor.png` |
| 4 | **sway, clipboard Wayland** (data-control) nos dois sentidos: o que o `wl-copy` põe, o app cola; o que o app copia, o `wl-paste` lê | **Passou** | `shots/15-clip-in.png`, `shots/16-clip-out.png` |
| 5 | **sway, duas janelas:** arrastar uma aba para fora da barra, no Wayland, **não atravessa janelas** (como o CLAUDE.md já dizia) e não destaca nem transfere | **Visto**, como esperado | `shots/17-two-windows.png`, `shots/18-drag-attempt.png` |
| 5 | **sway:** popover "Mover para janela…" pelo menu da aba move a aba para a outra janela | **Passou** | `shots/19-tab-menu.png`, `shots/20-move-popover.png`, `shots/21-after-move.png` |
| 6 | **bspwm, X11:** `is_tiling` verdadeiro (nome do WM na raiz); só o botão de fechar; tela de configurações descarta teclado e ponteiro da janela de terminal; "+" com a tela aberta não cria aba | **Passou** | `shots/30-bspwm-start.png`, `shots/31-bspwm-settings.png`, `shots/32-bspwm-discard.png`, `shots/33-bspwm-control.png` |
| 6 | **bspwm:** editor de perfil sobre a tela; o clique na tela atravessa (região de entrada vazia, `XShape`) e o editor continua na frente | **Passou** (sem correção: o X11 já tinha o `set_cursor_hittest`) | `shots/34-bspwm-editor.png`, `shots/35-bspwm-click-settings.png` |
| 6 | **bspwm, duas janelas:** arrastar aba para a outra janela (X11 tem a captura implícita do `winit`) | **Passou** | `shots/36-bspwm-two-windows.png`, `shots/37-bspwm-drag.png` |

## Defeito achado e corrigido

**No sway (e em qualquer compositor de mosaico no Wayland que ignore o `xdg_dialog_v1`), o editor de perfil ficava enterrado pela tela de configurações.** A correção do ADR-0126 (`set_cursor_hittest(false)` na tela enquanto o editor existe) só valia no X11; no Wayland a modalidade era deixada ao compositor (ADR-0125). O Mutter e o KWin honram o `set_modal`; o sway não: ele trata as duas como janelas flutuantes soltas e **levanta a que recebeu o clique sobre a filha**. Resultado: um clique na tela com o editor aberto (inclusive o foco que o clique dá) subia a tela sobre o editor, e o editor, sem botão de janela e sem como se alcançar, ficava atrás dela até a tela ser fechada.

A correção (`crates/porecatu-ui/src/settings/editor_modal.rs`, `screen_drops_pointer`, e `settings/window.rs`, `SettingsWindow::set_enabled`): a região de entrada vazia (`set_cursor_hittest`) vale no X11 **e** no Wayland sob gerenciador de mosaico (`tiling_wm::is_tiling`); no Wayland fora de um mosaico (GNOME e KDE, que honram o `set_modal`) segue como era, sem mexer. No Wayland o `winit` implementa o `set_cursor_hittest(false)` com uma região de entrada vazia da superfície. Teste: `the_screen_drops_the_pointer_on_x11_and_on_a_tiling_wayland_only` (as seis combinações). Verificação A/B ao vivo: com o binário da linha de base o clique na tela enterra o editor (`shots/12`, `13`); com o binário corrigido o editor segue na frente (`shots/40`, `41`).

## Limites do que foi provado

- **O descarte de ponteiro** na janela de terminal com a tela aberta foi visto pelo efeito (o "+" não criou aba e o clique não mudou o foco), não por um contador do portão; no sway, o clique sintético do `vptr` nunca se confundiu com um clique em botão do chrome porque as posições foram conferidas na captura antes.
- **O arraste entre janelas no Wayland** foi visto só na sua falha esperada: nada foi destacado nem transferido. Não há nada para consertar: a captura implícita do `winit` não existe no Wayland.
- **Sem GPU de hardware:** o sway aqui desenha por `pixman` e o app por software; a transparência da janela, o acrílico e o desempenho não foram avaliados.
- **Hyprland, river, niri, Wayfire, awesome, xmonad, dwm, herbstluftwm, qtile:** não executados. O `is_tiling` no Wayland vem de variável de ambiente (`SWAYSOCK`, `HYPRLAND_INSTANCE_SIGNATURE`, `NIRI_SOCKET`, `XDG_CURRENT_DESKTOP`…), sem nome de WM para conferir; **quanto a esses, só vale o que a lista de marcadores diz**.
- **O sway aqui é `headless`**: sem seat físico, sem teclado nem mouse reais, sem vários monitores, sem escala fracionária.

## Desvios do roteiro

- O cliente de ponteiro `vptr` foi escrito porque o ambiente não tinha nenhum e instalar pacote exige aprovação. Ele vive no rascunho, fora do repositório, e só fala com o `sway` privado. Um erro de compilação dele (`ButtonState` contra `WEnum`) foi corrigido com um `python` de uma regex no arquivo de rascunho, em vez de `Edit` (só rascunho).
- Meu primeiro clique de teste do `vptr` caiu no botão de fechar e fechou o app; relancei. Serviu também de confirmação do botão de fechar.
- O `wtype` perde a primeira tecla e manda o `Return` em separado; resolvi com uma invocação só, com `-k Shift_L -s 300` na frente.

## O que ficou sem verificar

- Sway numa **sessão real**, com seat físico; Hyprland, river, niri e os demais acima.
- O botão de fechar e a recomposição da barra num WM de mosaico com **vários monitores** e **escala fracionária**.
- Aval visual do dono da barra com só o botão de fechar fora do i3 (o aval dado em 2026-12-02 é só do i3).
