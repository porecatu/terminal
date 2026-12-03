# ADR-0126 — Gerenciador de mosaico: só o botão de fechar; e o editor de perfil que não deixa a tela subir no X11

**Status:** Aceito — implementado; verificado ao vivo no i3 (X11, Debian 13); aval visual do dono **dado** (2026-12-02, só no i3)
**Data:** 2026-12-02
**Relacionados:** [ADR-0027](0027-controles-de-janela-e-resize-proprios.md), [ADR-0080](0080-editor-de-perfil-em-janela-propria.md), [ADR-0124](0124-modalidade-logica-das-janelas-de-terminal.md), [ADR-0125](0125-tela-de-configuracoes-como-dialogo-modal-no-linux.md)
**Revê:** [ADR-0080](0080-editor-de-perfil-em-janela-propria.md) (**parcial**: §2, a modalidade fora do Windows deixa de ser só lógica no X11)

## Contexto

Três pedidos do dono, achados usando o app no i3 (X11, mosaico):

1. **O editor de perfil "pisca" ao clicar na tela de configurações de baixo.** A tela de configurações não pisca ao clicar na janela de terminal. Medido com `xprop -spy _NET_CLIENT_LIST_STACKING`: o clique na tela chegava ao i3, que a **focava e subia** acima do editor (as duas são flutuantes, por serem `_NET_WM_WINDOW_TYPE_DIALOG`); ~50 ms depois o app descartava o clique e devolvia o foco ao editor, que subia de novo. O editor sumia nesse intervalo. A janela de terminal não tem o problema porque é de mosaico: o i3 não a sobe por cima de janela flutuante, então só o foco oscila.
2. **O botão de fechar do editor de perfil mostra a mão** (`CursorIcon::Pointer`), e o resto do app — a tela de configurações e as janelas de terminal — mostra a seta sobre os botões de janela.
3. **Num gerenciador de mosaico, minimizar e maximizar não têm efeito** (o i3 ignora o estado de maximizada de janela flutuante e não esconde janela de mosaico), e os dois botões só ocupam a barra.

## Decisão

### 1. No X11, a tela deixa de ser alvo do ponteiro enquanto o editor existe

`SettingsWindow::set_enabled`, o gancho da modalidade do SO que só o Windows usava (`EnableWindow`), passa a fazer, num X11 (`RawWindowHandle::Xlib`/`Xcb`), `Window::set_cursor_hittest(enabled)`: a região de entrada da tela fica vazia enquanto o editor está aberto (`XShapeCombineRectangles`, `ShapeInput`) e volta inteira quando ele fecha. O clique atravessa para a janela de terminal de baixo — que o descarta e traz o editor à frente (ADR-0124), exatamente o caminho da tela sobre o terminal, sem subir nada na pilha. O portão lógico (`editor_modal::gate`) continua: é a defesa onde o hit-test não existe. **Wayland fica de fora**: lá a modalidade é do compositor (`xdg_dialog_v1`, ADR-0125), e a região de entrada vazia mudaria o que o Mutter entrega.

> **Revisão (2026-12-03, verificação do sway, [relatório](../verificacao-linux-2026-12-03-mosaico.md)):** a exclusão do Wayland valia para compositores que honram o `xdg_dialog_v1` (Mutter, KWin). O **sway** o ignora e levanta a janela clicada sobre a filha, o que enterrava o editor de perfil sob a tela. A região de entrada vazia passa a valer também no **Wayland sob gerenciador de mosaico** (`tiling_wm::is_tiling`), por `editor_modal::screen_drops_pointer`; no Wayland fora do mosaico segue como acima. Verificado ao vivo num sway `headless`, A/B contra o binário anterior.

### 2. Botão de fechar do editor de perfil com a seta

`ProfileEditorWindow::cursor_for` deixa de receber o botão de janela: só o rodapé (OK, Cancelar) e os controles do formulário têm a mão. É o que `SettingsWindow::cursor_for` já fazia.

### 3. Mosaico: só o botão de fechar

`TabBarStyle::window_buttons_close_only`, sem chave no TOML, vem de `tiling_wm::is_tiling()`, calculado **uma vez por processo** (`OnceLock`):

- **Ambiente:** `I3SOCK`, `SWAYSOCK`, `HYPRLAND_INSTANCE_SIGNATURE` ou `NIRI_SOCKET` definidos; ou um nome da lista em `XDG_CURRENT_DESKTOP` (separado por `:`), `XDG_SESSION_DESKTOP` ou `DESKTOP_SESSION`.
- **X11:** o nome que o gerenciador publica na janela raiz (`_NET_SUPPORTING_WM_CHECK` → `_NET_WM_NAME`), lido por uma conexão `x11rb::RustConnection` (Rust seguro, sem `unsafe`) — é o caso do i3 iniciado por `startx`, sem variável nenhuma.
- **A lista** (`tiling_wm::TILING`): i3, sway, bspwm, awesome, dwm, xmonad, qtile, herbstluftwm, spectrwm, leftwm, ratpoison, stumpwm, notion, wmii, hyprland, niri, river, dwl, regolith. Casa igual ou com sufixo `-…` (`i3-gnome`); nunca por prefixo solto (`i3status`).
- Qualquer falha é "não é mosaico": os botões ficam. Windows e macOS nunca são. Nos testes é sempre `false`, para a geometria não depender da máquina.

Com a flag ligada, `tab_bar::window_controls_width` é **uma** largura de botão (46px), `window_button_rect` não muda (o de fechar continua colado na borda), `point_in_window_button_of` e `paint_window_buttons_of` ignoram os outros dois (`tab_bar::window_button_is_shown`), e a árvore de acessibilidade os omite. Como a zona fixa à direita (devices · sessões · configurações) e a trilha são medidas a partir de `window_controls_width`, os botões de sessões e de configurações chegam ao de fechar e a trilha ganha 92px. O cabeçalho da tela de configurações usa a mesma função e perde os dois também. As ações com atalho (`window.minimize`, `window.maximize`) não mudam.

## Alternativas recusadas

- **Descartar o clique na tela e devolver o foco ao editor** (o que existia): o gerenciador sobe a janela antes de o app saber. É o defeito.
- **`WM_HINTS.input = false` na tela**, para o gerenciador não lhe dar foco: o `winit` não expõe, e `unsafe`/`x11rb` na janela do `winit` fora do patch do ADR-0125 não vale um defeito de ~50 ms.
- **Chave `[appearance.window_controls] hide_in_tiling`:** adiada. A detecção só erra para o lado seguro (os botões ficam) e uma chave nova exige as três pontas da tela de configurações e do tema. Se um dono de gerenciador híbrido pedir, entra depois.
- **Detectar mosaico por `_NET_SUPPORTING_WM_CHECK` com `x11-dl`/`xcb` cru:** exigiria `unsafe`. `x11rb::RustConnection` já estava no grafo (`winit`, `arboard`), MIT OR Apache-2.0, compatível com a GPLv3.

## Riscos e mitigação

| Risco | Probabilidade | Impacto | Mitigação |
|---|---|---|---|
| Gerenciador de mosaico fora da lista | Média | Baixo: os botões continuam, como antes | Lista em um lugar só (`tiling_wm::TILING`), com teste por nome |
| Gerenciador de janelas flutuantes que bate na lista (`awesome` em layout flutuante) | Baixa | Baixo: sem minimizar e maximizar pelo botão | O atalho do catálogo continua; chave de config se alguém pedir |
| Xwayland sob GNOME: a raiz traz o nome do Mutter | Baixa | Nenhum: não é da lista | Teste de nome (`Mutter`, `GNOME Shell`) |
| A região de entrada vazia da tela perdura se o editor for destruído sem `set_enabled(true)` | Baixa | A tela não recebe clique | `close_profile_editor` é o único caminho que destrói o editor e reabilita antes; fechar a tela fecha o editor antes (ADR-0080 §6) |
