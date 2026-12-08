# ADR-0124 — Modalidade lógica das janelas de terminal fora do Windows

**Status:** Aceito — implementado; verificado por teste automatizado e ao vivo num `gnome-shell --headless` 48 (Wayland); X11, macOS e GNOME físico não
**Data:** 2026-12-01
**Relacionados:** [ADR-0059](0059-janela-de-configuracoes.md), [ADR-0080](0080-editor-de-perfil-em-janela-propria.md), [ADR-0091](0091-arraste-entre-janelas.md)
**Revê:** [ADR-0064](0064-janela-de-configuracoes-modal.md) (**parcial**: §4, "Só Windows" — a modalidade sobre as janelas de terminal passa a valer em toda plataforma, lógica fora do Windows) · [ADR-0110](0110-mascara-de-modal-nas-janelas-bloqueadas.md) (**parcial**: §1, a máscara nas janelas de terminal deixa de ser só do Windows)

## Contexto

No Windows, a tela de configurações é modal sobre as janelas de terminal: o `EnableWindow` do SO as desabilita ([ADR-0064](0064-janela-de-configuracoes-modal.md) §2), um clique nelas traz a tela para a frente, e a máscara do [ADR-0110](0110-mascara-de-modal-nas-janelas-bloqueadas.md) as escurece. Nas outras plataformas nada disso acontecia: o `winit` 0.30 não expõe janela dona nem desabilitar janela, e o ADR-0110 recusou escurecer uma janela que continua recebendo entrada ("tornar a modalidade lógica nelas é outra decisão, sem pedido").

Nos testes de plataforma de 2026-12-01, no GNOME (Wayland), o dono do produto pediu o comportamento do Windows também no Linux: as janelas de terminal escurecidas e sem aceitar clique nem foco enquanto a tela de configurações (ou o editor de perfil, sobre ela) estiver aberta.

O editor de perfil já tinha esse caminho para a tela de configurações: fora do Windows, a modalidade é **lógica** — a tela descarta o input enquanto o editor existe e um clique traz o editor para a frente (`settings::editor_modal::gate`, ADR-0080 §2).

## Decisão

**Enquanto a tela de configurações está aberta, as janelas de terminal ficam bloqueadas em toda plataforma: pelo SO no Windows, logicamente nas outras. A máscara do ADR-0110 as cobre em todas.**

### 1. O portão

`terminal_modal::gate`, função pura sobre o `WindowEvent`, decide no topo de `App::window_event`, depois do adaptador de acessibilidade e antes de qualquer handler de janela de terminal:

- **Descartados:** teclado (`KeyboardInput`, `Ime`), ponteiro (`MouseInput`, `MouseWheel`, `CursorMoved`, toque e gestos), arquivo arrastado e `CloseRequested`.
- **Passam:** pintura, tamanho, posição, escala, perda de foco, modificadores e `CursorLeft` — a janela continua se desenhando e com o estado certo por baixo da máscara.
- **`CursorMoved` descartado apaga o hover** (`WindowState::cursor_left`): nada acende sob a máscara.
- **E mostra a seta** (`WindowState::show_blocked_cursor`). O portão descarta o movimento, e nada mais escolheria o ícone: a janela ficava com o que tinha ao ser bloqueada (a mão do botão de configurações, uma seta de redimensionar), diferente do Windows, onde a janela desabilitada mostra a seta. A seta é posta **uma vez por bloqueio** (`WindowState::blocked_cursor_shown`, zerado ao abrir e ao fechar a tela por `set_terminal_windows_enabled`) e também ao abrir a tela, para o ponteiro parado sobre a janela. Mesma regra, e mesma flag, para a tela atrás do editor de perfil (`editor_modal::Gate::Discard::show_arrow`, `SettingsWindow::show_blocked_cursor`). Verificação ao vivo no Linux pendente.
- **Clique (press) e `CloseRequested` trazem a modal de cima para a frente** — o editor de perfil, se aberto (ele bloqueia a tela também), senão a tela (`SettingsWindow::bring_modal_to_front`). `Alt+F4` ou o fechar do compositor não fecham a janela de terminal: no Windows a janela desabilitada também não o recebe, e fechá-la deixaria a tela sem a janela de onde veio, com pendências (ADR-0064 §2).
- **`Focused(true)`** roda como sempre (ordem de foco, cursor) e, depois, entrega o foco à modal de cima, como uma janela desabilitada faz no Windows.

No Windows o portão fica desligado (`!cfg!(windows)`): o SO já bloqueia, e o comportamento lá não muda.

### 2. O que a janela tinha na mão é solto ao abrir a tela

O release que uma janela de terminal espera não passa pelo portão. Ao abrir a tela, toda janela de terminal solta o que a perda de foco solta — botão apertado, arraste (e o arraste entre janelas), menus, popovers, tooltip, hover — por `App::release_window_input`, a mesma função que `Focused(false)` agora chama. Sem isso, um botão apertado na hora em que a tela abriu ficaria preso, contra a regra de que o release sempre chega.

### 3. Máscara em toda plataforma

`modal_mask::terminal_windows_blocked` deixa de exigir Windows. Cor, camada e fade são os do ADR-0110, sem mudança.

### 4. Limite do Wayland

No Wayland o `focus_window` do `winit` 0.30.13 não faz nada (o protocolo só ativa janela com um token de ativação de um evento de input do próprio app). Então o clique numa janela de terminal bloqueada **não traz** a tela para a frente lá: a janela é bloqueada e escurecida, e a tela é alcançada pelo `Alt+Tab` ou pela visão geral. No X11 o `focus_window` é o `_NET_ACTIVE_WINDOW` e funciona; no macOS, o `makeKeyAndOrderFront`.

A tela continua sem dono fora do Windows (o `winit` 0.30 não define `WM_TRANSIENT_FOR` no X11 nem `xdg_toplevel.set_parent` no Wayland): o gerenciador pode deixá-la atrás da janela de terminal.

> **Revisão ([ADR-0125](0125-tela-de-configuracoes-como-dialogo-modal-no-linux.md)):** o dono reprovou o limite no GNOME físico — o clique e o `Alt+Tab` davam o foco à janela de terminal. A tela passa a ser diálogo modal da janela de origem (e o editor de perfil, da tela), por `xdg_toplevel.set_parent` + `xdg_dialog_v1.set_modal` no Wayland e `WM_TRANSIENT_FOR` + `_NET_WM_STATE_MODAL` no X11, num patch mínimo do `winit` vendorizado; o Mutter entrega o foco à modal. O portão e a máscara continuam.

## Alternativas consideradas

### Dona de verdade no X11 e no Wayland

> **Revisão ([ADR-0125](0125-tela-de-configuracoes-como-dialogo-modal-no-linux.md)):** adotada, por patch do `winit` (sem crate novo e sem `unsafe`), não por fala do protocolo por fora.

`WM_TRANSIENT_FOR` com `_NET_WM_STATE_MODAL` (X11) ou `xdg_toplevel.set_parent` (Wayland) deixariam o compositor manter a tela à frente da janela de terminal e, no GNOME, presa a ela. Nenhuma das duas está no `winit` 0.30: exigiria falar o protocolo por fora, com um crate novo (`x11rb` direto, ou `wayland-client` sobre o handle cru, que pede `unsafe`). Recusada por ora; volta quando o `winit` expuser a janela pai.

### `request_user_attention` no clique, no Wayland

O `winit` pede ativação por `xdg_activation` sem serial de input; o GNOME responde com a notificação "está pronto", não com o foco. Uma notificação por clique seria ruído. Recusada.

### Bloquear só a janela de origem

Mesmo motivo do ADR-0064 §2: outra janela de terminal poderia encerrar o app por baixo da tela.

## Consequências

### Positivas

- O mesmo comportamento do Windows: janela de terminal escurecida e sem agir enquanto a tela está aberta.
- A mesma ideia do editor de perfil sobre a tela; nenhuma cor, dimensão ou dependência nova.

### Negativas

- Não dá mais para olhar o terminal (rolar, copiar um valor) com a tela aberta fora do Windows — a consequência que o ADR-0064 já registrava para o Windows.
- O encerramento adiado do ADR-0059 §2 (fechar a última janela de terminal com pendências) fica inalcançável pela interface também fora do Windows; continua pelo celular (acesso remoto) e por `app.quit` vindo de fora.
- No Wayland, a tela atrás de uma janela de terminal bloqueada só volta pelo `Alt+Tab` ou pela visão geral.

### Riscos

- Evento de entrada novo do `winit` passa pelo portão por padrão (`_ => Pass`): a cada subida, conferir a lista.
- X11 e macOS só por compilação e pelo teste do portão.
- No Wayland, a modalidade depende de a janela coberta não travar o processo. A tela de configurações costuma cobrir a janela de terminal inteira, e a máscara (fade), o cursor vazado da perda de foco e a saída do PTY pedem quadro a ela. Sem `Window::pre_present_notify`, o present dessa janela coberta esperava para sempre um frame callback que o Mutter não manda, e o app inteiro congelava ("não está respondendo"). Isso já acontecia antes deste ADR, só com o redraw que abrir a tela pede; foi corrigido junto: `WindowSurface::render` recebe um `pre_present` chamado logo antes do present, e as três janelas avisam o `winit` por ele ([descobertas](../descobertas.md#descobertas-na-verificação-ao-vivo-no-linux)).

## Verificação

Teste do portão (`terminal_modal`, cinco casos) e, ao vivo, num `gnome-shell --headless` 48 (Wayland, Mutter de verdade, input e captura pelas APIs do próprio Mutter): com a tela aberta, a janela de terminal ativada pela visão geral aparece escurecida e não recebe texto digitado, clique no `+` nem `Alt+F4`; com o editor de perfil aberto, a tela e a janela de terminal ficam escurecidas, e cancelar o editor tira só a máscara da tela; com a tela na frente cobrindo a janela de terminal, dez linhas escritas no PTY dela não congelam o app, e aparecem ao fechar a tela; fechar a tela tira a máscara e o terminal volta a aceitar entrada. A tela **não** vem para a frente no clique (limite da §4). **Não verificado:** X11 (o `focus_window` lá), macOS, GNOME físico, KDE, aval visual do dono.
