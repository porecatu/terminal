# ADR-0125 — Tela de configurações como diálogo modal no Linux, por patch do winit

**Status:** Aceito — implementado; verificado ao vivo num `gnome-shell --headless` 48 (Wayland e Xwayland); i3, KDE, sway e GNOME físico não
**Data:** 2026-12-02
**Relacionados:** [ADR-0059](0059-janela-de-configuracoes.md), [ADR-0064](0064-janela-de-configuracoes-modal.md), [ADR-0080](0080-editor-de-perfil-em-janela-propria.md), [ADR-0124](0124-modalidade-logica-das-janelas-de-terminal.md)
**Revê:** [ADR-0124](0124-modalidade-logica-das-janelas-de-terminal.md) (**parcial**: §4, "Limite do Wayland", e a alternativa "Dona de verdade no X11 e no Wayland", recusada lá)

## Contexto

O [ADR-0124](0124-modalidade-logica-das-janelas-de-terminal.md) tornou as janelas de terminal logicamente bloqueadas fora do Windows enquanto a tela de configurações está aberta: o portão descarta teclado, ponteiro e fechar, e um clique, um fechar ou o ganho de foco pedem `focus_window` da modal de cima. No Wayland esse pedido não faz nada (§4), e o ADR aceitou o limite: a janela de terminal fica escurecida, mas **ganha o foco** pelo clique ou pelo `Alt+Tab`, e a tela só volta pelo `Alt+Tab` de novo.

Em 2026-12-02, no GNOME (Wayland) físico, o dono testou e reprovou: "se eu dou Alt+Tab ou clico na janela inferior, ela ganha foco (não deveria, a janela superior é modal)".

Por que o `winit` 0.30.13 não consegue, conferido no código dos dois lados:

- **Ativação.** O Mutter 48 só aceita um token de `xdg_activation_v1` que traga `seat` e `serial` de um input recente (`token_can_activate`, `meta-wayland-activation.c`); sem eles, a janela só é marcada como pedindo atenção. O `winit` nunca chama `set_serial` (nem em `request_user_attention`, nem em `request_activation_token`), e não ativa uma janela existente com token — só na criação.
- **Janela pai.** O `winit` não chama `xdg_toplevel.set_parent` nem tem o protocolo `xdg-dialog`. O ponteiro cru do `xdg_toplevel` que ele expõe (`WindowExtWayland::xdg_toplevel`) só serve com `unsafe`, que o projeto nega sem exceção.

O Mutter, por sua vez, já faz o que o dono pede para um diálogo **modal** com pai: `meta_window_focus` troca a janela pelo seu transiente modal (`get_modal_transient`, seguindo a cadeia), então clique, `Alt+Tab` e visão geral entregam o foco à modal. É o comportamento dos diálogos GTK no GNOME.

## Decisão

**A tela de configurações é declarada diálogo modal da janela de terminal de onde veio, e o editor de perfil, da tela — `xdg_toplevel.set_parent` + `xdg_dialog_v1.set_modal` no Wayland, `WM_TRANSIENT_FOR` + `_NET_WM_STATE_MODAL` no X11 — por um patch mínimo do `winit` 0.30.13, vendorizado em `vendor/winit`.**

### 1. O patch

`vendor/winit` é o crate publicado com um acréscimo, entrando por `[patch.crates-io]` (fora do workspace, por `exclude`): o trait `winit::platform::modal::WindowExtModal` com `set_modal_parent(&self, parent: &Window)`. No Wayland, liga o global `xdg_wm_dialog_v1` (o `wayland-protocols` que o `winit` já traz, com a feature `staging`), cria o `xdg_dialog_v1` da janela no primeiro uso e o destrói no `Drop`. No X11, grava `WM_TRANSIENT_FOR` e acrescenta `_NET_WM_STATE_MODAL` à propriedade (antes do mapeamento) e pela mensagem EWMH (depois). Nada mais muda no crate; o diff inteiro fica em `vendor/winit-0.30.13-porecatu.patch` e o procedimento de subida em [`vendor/README.md`](../../vendor/README.md). O código do patch é do `winit` (Apache-2.0) e leva essa licença, para poder subir ao upstream como está.

Nenhum `unsafe` no projeto: o patch usa os objetos do próprio `winit` e do `smithay-client-toolkit`, pela API segura do `wayland-client`. Nenhuma dependência nova no grafo: `wayland-protocols`, `x11rb` e o `smithay-client-toolkit` já vinham pelo `winit`.

### 2. Onde o app chama

`settings::set_modal_parent(child, parent)`, só nos sistemas em que o `winit` tem X11/Wayland, logo depois de criar a janela e antes do primeiro present (no Wayland, a janela só aparece no primeiro buffer; no X11, ela nasce invisível):

- em `create_settings_window`, com a janela de terminal de origem como pai;
- em `create_profile_editor_window`, com a tela como pai. A cadeia terminal → tela → editor é a que o Mutter percorre: com o editor aberto, o foco pedido pela janela de terminal ou pela tela vai ao editor.

No Windows a dona continua sendo o `with_owner_window` do [ADR-0064](0064-janela-de-configuracoes-modal.md); no macOS nada muda.

### 3. O que fica do ADR-0124

O portão, a máscara e o `bring_modal_to_front` continuam: a modalidade do compositor é um **pedido** (o protocolo diz que filtrar a entrada do pai é trabalho do cliente), e compositor que a ignore — ou uma janela de terminal que não seja a de origem — continua bloqueado pelo portão.

## Alternativas consideradas

### Token de ativação com serial, também por patch

Guardar o serial do último clique/tecla e usá-lo num token para ativar a tela. Resolveria o clique, mas não o `Alt+Tab` (o foco chega pela troca do compositor, sem input na janela), e dependeria de cada compositor aceitar o serial de outra superfície. O diálogo modal é o que o compositor já sabe tratar inteiro. Recusada.

### Esperar o `winit` 0.31

O 0.31 ainda não saiu estável e não tem janela pai no Wayland. O defeito é de hoje. Recusada.

### Recriar a janela da tela com `with_activation_token`

Ativaria a tela, mas reconstruindo janela, surface e estado a cada clique, e de novo só com token válido. Recusada.

### Wayland cru com `wayland-client` sobre o ponteiro do `winit`

Exige `unsafe` (`Backend::from_foreign_display`, `ObjectId::from_ptr`). Recusada pela regra do projeto.

## Consequências

### Positivas

- No GNOME, Wayland e X11: clicar na janela de terminal, dar `Alt+Tab` vindo de outro app ou escolhê-la na visão geral deixam o foco na tela (ou no editor de perfil); a tela fica sempre acima da janela de origem.
- No X11, o gerenciador recebe a informação certa (transiente e modal), além do tipo diálogo que a tela já declarava.

### Negativas

- Um crate vendorizado: subir o `winit` passa a exigir reaplicar o patch (`vendor/README.md`), junto com o `accesskit_winit` e a conferência da captura implícita que a subida já pedia.
- O GNOME (com `attach-modal-dialogs`, o padrão) **acopla** o diálogo modal à janela pai: a tela abre centrada sobre a janela de terminal, move junto com ela e não se arrasta sozinha. É o comportamento dos diálogos do próprio GNOME; muda a aparência no GNOME, e o aval visual do dono está pendente.
- Só a janela de origem é pai: com várias janelas de terminal, clicar numa que não é a de origem ainda lhe dá o foco do compositor (o portão do ADR-0124 continua descartando a entrada). Um `xdg_toplevel` tem um pai só.

### Riscos

- `xdg-dialog` é protocolo *staging*. Compositor sem ele (sway, por exemplo) recebe só o `set_parent`: a tela fica acima da janela de terminal, sem a modalidade, e vale o limite do ADR-0124 §4.
- O patch toca o `Drop` da janela Wayland do `winit`; um erro de protocolo ali derrubaria o app. O `xdg_dialog_v1` é destruído antes do `xdg_toplevel`, que é a ordem que o protocolo pede.

## Verificação

Num `gnome-shell --headless` 48 próprio (Mutter de verdade, input e captura pelas APIs do Mutter, como em [descobertas](../descobertas.md#descobertas-na-verificação-ao-vivo-no-linux)), com a janela de terminal maximizada e a tela aberta sobre ela, **antes e depois** da correção (A/B, mesma máquina, mesmo shell):

- **Wayland nativo.** Clique na janela de terminal: a tela continua por cima e a seta para baixo seguinte muda o grupo selecionado **nela**. `Alt+Tab` vindo da calculadora do GNOME: a digitação cai no campo do editor de perfil aberto sobre a tela. Clique na janela de terminal e na tela com o editor aberto: a digitação cai no editor. Fechar o editor e a tela: a janela de terminal volta a aceitar texto. Sem a correção, o clique levava a janela de terminal para a frente, cobrindo a tela.
- **X11 (Xwayland do mesmo shell).** As mesmas teclas chegam à tela depois do clique na janela de terminal; `xprop` mostra `WM_TRANSIENT_FOR` apontando a janela de terminal e `_NET_WM_STATE_MODAL`.

**Não verificado:** GNOME físico; aval visual do dono para o diálogo acoplado. (O KDE foi visto num KWin virtual, o i3 num X aninhado e o sway num `headless` em 2026-12-03; no sway o `xdg_dialog_v1` é ignorado e o editor de perfil era enterrado pela tela, o que o [ADR-0126](0126-gerenciador-de-mosaico-e-editor-de-perfil-no-x11.md) revisto resolve com a região de entrada vazia também no Wayland sob mosaico.)
