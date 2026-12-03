# Verificação do GNOME 48 headless no Linux — 2026-12-03 (item 4b)

Continuação de [verificacao-linux-2026-12-03.md](verificacao-linux-2026-12-03.md). Aqui está a regressão do que mudou desde a última verificação no GNOME 48 headless: botões de janela, `tiling_wm`, tela de configurações e editor de perfil como diálogos modais, e o `pre_present_notify` (janela coberta não congela o app).

**Isto não é a sessão GNOME de ninguém.** É um `gnome-shell --headless` com monitor virtual e entrada virtual do Mutter, como nas rodadas anteriores. O que ele não cobre está em "O que ficou sem verificar".

**Máquina:** a mesma das rodadas anteriores (Debian 13, i7-4700MQ, Haswell, 8 threads, Intel HD 4600). Desempenho é relativo a ela.

## Como foi montado

- **GNOME:** `gnome-shell` 48.7 `--headless --wayland --virtual-monitor 1600x900`, socket `wl-gnome-test`, `XDG_RUNTIME_DIR=/tmp/xdg-verif-gnome` (700, apagado no fim), `HOME` e `XDG_*` de rascunho, `dbus-daemon` próprio, `pipewire` e `wireplumber` próprios. Nada da sessão KDE do dono foi tocado (o `kwin_wayland`, o `plasmashell`, o `porecatu` e o chaveiro dele ficaram como estavam).
- **Entrada:** `org.gnome.Mutter.RemoteDesktop` (ponteiro absoluto, teclas por código evdev, modificadores por código: Ctrl 29, Alt 56). **Captura:** `org.gnome.Mutter.ScreenCast` lido por `pipewiresrc` (GStreamer). Um servidor de rascunho (`gnome_server.py`) recebe os comandos num socket Unix.
- **Binário:** `--release`, sem instrumentação, construído no `HEAD` `de7b627` (inclui a correção do `WouldBlock` do `winit`; os commits seguintes só tocam docs). `PORECATU_CONFIG`, `PORECATU_SESSION` e `PORECATU_LOCALES` de rascunho (`[profiles] detect = false`, `[remote] enabled = false`).
- **Wayland nativo:** `WAYLAND_DISPLAY=wl-gnome-test`. **Xwayland:** `WINIT_UNIX_BACKEND=x11` com `DISPLAY` do Xwayland que o próprio `gnome-shell` sobe sob demanda (`:2`; o processo nasceu depois do primeiro cliente X, filho do `gnome-shell` privado).
- **Arrumação inicial:** o GNOME mostrou o diálogo "Bem-vindo ao Debian" e a visão geral por cima da janela; dispensei os dois antes de começar.

## O que mudou no código desde a última verificação do GNOME

`git diff 1f5de68..HEAD` fora de docs: **`crates/porecatu-term/src/engine.rs`** (contagem de linhas descartadas em lote de CSI; sem relação com janela), **`vendor/winit/.../wayland/event_loop/mod.rs`** e o patch (o `WouldBlock` do `flush` do Wayland deixa de ser fatal), mais teste e changelog. **Nenhum commit desde então tocou** os botões de janela, o `tiling_wm`, o editor de perfil nem o `pre_present_notify`; o risco de regressão deles está no que já existia em `1f5de68`, que é o que foi exercitado abaixo.

## Resultado

| # | O que | Resultado | Evidência |
|---|---|---|---|
| 1 | **Xwayland:** barra da janela de terminal com **minimizar, maximizar e fechar** (o GNOME não é gerenciador de mosaico, então `tiling_wm::is_tiling` é falso e os três ficam) | **Passou** | `shots/24-x11-start.png` |
| 1 | Maximizar e restaurar pelos botões | **Passou** | `shots/25-x11-maximized.png`, `shots/26-x11-restored.png` |
| 1 | Minimizar pelo botão; a janela volta pela miniatura da visão geral | **Passou** | `shots/27-x11-minimized.png`, `shots/28-x11-overview-min.png`, `shots/29-x11-restored-from-min.png` |
| 1 | Fechar pelo botão (uma aba só): a janela some e o processo termina, sem pânico no log | **Passou** | `shots/39-x11-close.png`, `out/app-x1.log` (só o aviso do Mesa) |
| 2 | **Xwayland:** "+ Local profile" abre o editor como diálogo sobre a tela; o clique em "Shell" na tela **não** muda a página; `Alt+Tab` deixa o editor na frente | **Passou** | `shots/31-x11-editor.png`, `shots/32-x11-editor-modal-probe.png` |
| 2 | Validação do editor: identificador inválido e programa vazio bloqueiam o OK com a mensagem na linha | **Passou** | `shots/33-x11-editor-ok.png`, `shots/34-x11-editor-ok2.png` |
| 2 | OK cria o perfil na lista; o lápis reabre o editor com os dados; Cancelar volta sem mudar | **Passou** | `shots/35-x11-editor-saved.png`, `shots/36-x11-edit-existing.png`, `shots/37-x11-after-cancel.png` |
| 3 | **Wayland nativo:** com a tela aberta, o GNOME **acopla a tela à janela de terminal** (arrastar a tela leva o terminal junto, escondido atrás dela; a visão geral mostra uma janela só) | **Visto** (aval visual continua do dono) | `shots/04-settings-moved.png`, `shots/07-settings-closed.png`, `shots/08-overview-with-settings.png` |
| 3 | Clique no desktop e `Alt+Tab` com a tela aberta: a tela continua na frente | **Passou** | `shots/05-after-click-bg.png`, `shots/06-after-alttab.png` |
| 3 | Ativar o app pelo dock, na visão geral, entrega o foco **à tela**: `Tab` e `Enter` mudaram o foco e abriram a lista de idiomas da tela | **Passou** | `shots/09-after-dock-activate.png`, `shots/10-after-keys.png` |
| 3 | A janela de terminal **descarta** teclado: depois de fechar a tela, o prompt está igual (sem linha nova do `Enter`, sem `Tab`) | **Passou** | `shots/11-terminal-after.png` |
| 4 | **Janela coberta, Wayland nativo:** `yes \| head -n 400000` com o terminal **totalmente coberto por uma segunda janela maximizada**; ao descobrir, a janela mostra o fim da saída (`FIN_42`) e responde a um `echo` (`RESP_3`); o processo seguiu vivo | **Passou** | `shots/13-w2-maximized.png`, `shots/14-w1-revealed.png`, `shots/15-w1-responsive.png` |
| 4 | Mesma saída com o terminal **coberto pela tela de configurações**; a tela respondeu ao clique ("Shell") durante a janela de tempo da saída; ao fechar, `FIN_49` | **Passou** | `shots/17-settings-during-flood.png`, `shots/18-w1-after-settings-flood.png` |
| 4 | Mesma saída com o terminal coberto pela tela **e pelo editor de perfil**; o editor aceitou digitação e, ao fechar tudo, `FIN_64` | **Passou** | `shots/22-editor-during-flood.png`, `shots/23-w1-after-editor-flood.png` |
| 5 | Falhas | **Nenhuma do app** | log do app só com o aviso do Mesa ("Haswell Vulkan support is incomplete") |

**Nenhum defeito do app foi achado neste item; nenhum commit de correção.**

## Limites do que foi provado

- **O clique direto na janela de terminal com a tela aberta não foi feito.** A tela (900×640) é maior que a janela de terminal (800×600) e o GNOME as acopla, então não há ponto da janela de terminal à mostra para clicar. Substituí por: `Alt+Tab`, ativação pelo dock na visão geral e teclado, e o descarte do teclado na janela de terminal foi visto no prompt dela. Isso mostra que o Mutter entrega foco e `Alt+Tab` à modal e que a janela de terminal não recebe tecla; **não** mostra o descarte de **ponteiro** na janela de terminal (o portão `terminal_modal::gate`), que continua só por teste.
- **A janela coberta e a saída intensa:** no Haswell, 400 mil linhas levam poucos segundos (o tempo de CPU do app cresceu 4 s → 10 s → 17 s nas três execuções). O clique na tela e a digitação no editor caíram **perto do fim ou depois do fim** da saída, não necessariamente no meio. O que a rodada prova é que o app **não congelou, não morreu** (a regressão antiga do `pre_present_notify` seria um congelamento) e que a janela coberta mostrou o estado final ao reaparecer. **Não medi** se o Mutter parou de mandar `frame callbacks` à janela coberta.
- **`attach-modal-dialogs`:** o `gsettings get org.gnome.mutter attach-modal-dialogs` do ambiente de rascunho respondeu `false` e, mesmo assim, a tela se moveu junto com o terminal. Não investiguei por que (a chave pode não ser lida pelo `gnome-shell` privado, ou o Mutter acopla o diálogo modal do `xdg_dialog_v1` por conta própria). Não mudei a chave.
- **Xwayland com janela coberta:** não repeti. O `pre_present_notify` é do caminho Wayland.
- **O pisca do editor no X11** (o que o commit `1f5de68` consertou) não se vê em captura parada; ficou sem avaliação.

## Ruído do ambiente (não é do app)

- O log do `gnome-shell` headless vem poluído de avisos do `nouveau` e do `libgstva`; nenhum fatal.
- O GNOME mostra o diálogo de boas-vindas e a visão geral na primeira subida, por cima da janela do app.
- O fluxo de captura do ScreenCast morre quando a configuração do monitor muda; nenhuma mudança foi feita.

## O que ficou sem verificar

- A **sessão GNOME física** (teclado e mouse reais, GPU de hardware, vários monitores, escala fracionária).
- O **aval visual do dono** da tela acoplada à janela de terminal (continua pendente, como no [ADR-0125](adr/0125-tela-de-configuracoes-como-dialogo-modal-no-linux.md)).
- O descarte de **ponteiro** na janela de terminal com a tela aberta, no GNOME (só por teste).
- O pisca do editor de perfil no X11, e o cursor (seta) sobre o botão de fechar do editor.
