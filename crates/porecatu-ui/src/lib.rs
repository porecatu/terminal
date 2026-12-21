// SPDX-License-Identifier: GPL-3.0-or-later

// O registro de mensagens (`messages.rs`) é uma macro que se chama uma vez por
// entrada; com ~200 frases ela passa do limite padrão de 128.
#![recursion_limit = "512"]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use porecatu_core::{
    Action, Direction as PaneDirection, GroupId, PaneId, Side, SplitAxis, TabId, UnpinTarget,
    Workspace,
};
use porecatu_locale::Catalog;

use messages::msg;
use porecatu_config::ResolvedProfile;
use porecatu_render::{Color, Frame, GpuContext, Layer, Rect, TextMeasurer, WindowSurface};
use porecatu_session::named::{EntryStatus, NamedSessionEntry};
use porecatu_term::{
    Answer, BackendSpec, DEFAULT_SEARCH_LINES_PER_STEP, EndReason, GridSnapshot, HyperlinkSpan,
    Liveness, Modifiers, MouseReporting, PromptKind, PtySize, SpawnConfig, TermEvent, TermModes,
    TermNotice, TermParams, TermScroll, Terminal,
};
use winit::application::ApplicationHandler;
use winit::event::{
    ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Fullscreen, Window, WindowAttributes, WindowId};

mod access;
mod acrylic;
mod animation;
mod app_cross_drag;
mod app_field_menu;
mod app_icon;
mod app_key_edit;
mod app_move_to_window;
mod app_named_append;
mod app_reconnect;
mod app_remote;
mod app_task_manager;
mod app_transfer;
mod background_image;
mod box_glyphs;
mod chrome;
mod clipboard;
mod context_menu;
mod crash_log;
mod cross_window;
mod cursor_blink;
mod devices_popover;
mod dialog;
mod field_clipboard;
mod field_menu;
mod git;
mod group_editor;
mod group_menu;
mod hyperlink;
mod input;
mod keymap;
mod language;
mod masked_field;
mod messages;
mod modal_mask;
mod move_to_group;
mod move_to_window;
mod notice_queue;
mod overlay;
mod paint;
mod palette;
mod panes;
mod pinned;
mod pinned_icon;
mod profile_detect;
mod profile_menu;
mod profile_spawn;
mod prompt_queue;
mod reconnect;
mod reload;
mod remote;
mod rename;
mod search_bar;
mod secret_dialog;
mod selection;
mod session_picker;
mod session_writer;
mod settings;
mod shell_integration;
mod status_bar;
mod tab_bar;
mod task_manager;
mod terminal_menu;
mod terminal_modal;
mod text_field;
mod tiling_wm;
mod titlebar;
mod toggle;
mod tooltip;
mod trace;
mod warning;

use animation::AnimationClock;
use app_cross_drag::{CrossDrag, IncomingDrag};
use app_move_to_window::{GroupActionOutcome, MoveToWindowState};
use app_transfer::TransferPayload;
use chrome::{DragGhost, GhostSource, GroupDragGhost};
use clipboard::SystemClipboard;
use context_menu::{ContextMenu, MenuAction};
use devices_popover::{DeviceEntry, DevicesOutcome, DevicesPopover};
use dialog::{ConfirmDialog, DialogAction, DialogButton, HostKeyFacts};
use field_clipboard::{edit_field_key, paste_into_masked};
use field_menu::FieldContextMenu;
use group_editor::{EditorRegion, GroupEditor};
use group_menu::{GroupAction, GroupContextMenu};
use input::ClickTracker;
use keymap::Chord;
use move_to_group::{MoveTarget, MoveToGroupPopover};
use move_to_window::MoveToWindowPopover;
use paint::CellMetrics;
use porecatu_core::GroupColor;
use profile_menu::{ProfileMenu, ProfileMenuTarget, ProfileRowKind};
use reload::{ConfigReload, LanguageReload, Reload};
use rename::RenameState;
use search_bar::{SearchBarHit, SearchBarState};
use selection::Selection;
use session_picker::{
    Highlight as SessionHighlight, Mode as SessionMode, PickerOutcome, SessionPicker,
};
use session_writer::SessionScheduler;
use settings::SettingsWindow;
use tab_bar::{DragDrop, DropOp, TabBarHit, TabBarStyle};
use terminal_menu::{
    TerminalContextMenu, TerminalMenuAction, TerminalMenuItem, terminal_menu_items,
};
use text_field::TextFieldState;
use tooltip::{Hover, HoverKey};
use warning::{Severity, WarningStack};

/// Janela de tempo entre um clique e o próximo pra contar como duplo
/// clique. Nasceu só para a pílula (RF-2.22: "abrir o editor por duplo
/// clique no rótulo"), e desde o ADR-0027 serve também a drag region da
/// barra (duplo clique maximiza/restaura a janela, `WindowState::
/// resolve_titlebar_click_or_drag`) -- por isso o nome neutro. Mesmo
/// valor e mesma nota de procedência de `input::MULTI_CLICK_THRESHOLD` --
/// convenção comum de SO, não token de design.
const DOUBLE_CLICK_THRESHOLD: std::time::Duration = std::time::Duration::from_millis(500);

/// `cfg!(target_os = "macos")` como valor comum, não atributo -- mesmo
/// padrão de `WindowState::is_secondary_bar_click`. Centraliza a
/// checagem de plataforma que o ADR-0027 espalha por `tab_bar`/`chrome`/
/// `titlebar` (semáforo nativo vs. botões de janela nossos).
fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// ADR-0053 §6: painel focado da aba `tab` -- toda aba tem exatamente um
/// painel até a etapa 4 ligar o gesto de split, então isto é sempre "o
/// runtime a consultar" para quem só conhece `TabId`. Função livre, pela
/// mesma razão de `terminal_menu_context_items` logo abaixo: alguns
/// chamadores precisam dela com um campo de `state` diferente de
/// `workspace` já emprestado (`&mut` ou `&`) no mesmo escopo, e um método
/// pediria o `state` inteiro.
fn focused_pane(workspace: &Workspace, tab: TabId) -> Option<PaneId> {
    Some(workspace.tab(tab)?.panes().focused_id())
}

/// Itens do menu de contexto do terminal, resolvidos do estado ao vivo do
/// painel (o focado da aba de `menu.tab`, ADR-0053 §6 -- a etapa 4 é quem
/// vai endereçar o menu a um painel específico) e da célula sob
/// `menu.anchor` (RF-11.14/RF-11.15) -- mesmo padrão de
/// `group_menu::group_action_items`: recomputado a cada
/// abertura/navegação/pintura, nunca guardado no `TerminalContextMenu`
/// (nota do módulo `terminal_menu.rs`). Função livre, não método de
/// `App`/`WindowState`, porque os dois às vezes precisam ser chamados com
/// `state.panes` já emprestado por outro campo do mesmo `state`.
fn terminal_menu_context_items(
    panes: &HashMap<(TabId, PaneId), PaneRuntime>,
    tab: TabId,
    style: &TabBarStyle,
    cell_metrics: CellMetrics,
    pane_rect: Rect,
    pane: PaneId,
    anchor: (f32, f32),
) -> Vec<TerminalMenuItem> {
    let Some(rt) = panes.get(&(tab, pane)) else {
        return terminal_menu_items(false, false);
    };
    let has_selection = rt.terminal.selection_text().is_some();
    let content = paint::pane_content_rect(pane_rect, style);
    let (content_x, content_y) = input::logical_point_in_content(anchor, (content.x, content.y));
    let cell = input::cell_at(
        content_x,
        content_y,
        cell_metrics,
        rt.snapshot.rows.max(MIN_GRID),
        rt.snapshot.cols.max(MIN_GRID),
    );
    let over_link = hyperlink::uri_at(&rt.snapshot, cell.row, cell.col).is_some();
    terminal_menu_items(has_selection, over_link)
}

/// Espec. §2.19: "limiar de 4px de movimento" -- abaixo disso o gesto é
/// clique (RF-1.13), não arraste.
const DRAG_THRESHOLD_PX: f32 = 4.0;
/// Espec. §2.19: "cursor a menos de 30px de uma ponta da trilha rola
/// naquela direção". A cadência real é "uma aba a cada .15s" -- simplificado
/// pra andar por evento de `CursorMoved` dentro da zona, não por intervalo
/// de tempo real (ver a nota completa na Etapa 5, `docs/arquitetura.md`).
const DRAG_EDGE_ZONE_PX: f32 = 30.0;
const DRAG_AUTOSCROLL_STEP_PX: f32 = 12.0;

/// ADR-0015: deslocamento de cascata da janela nova em relação à que a
/// criou, em pixels físicos.
const NEW_WINDOW_CASCADE_PX: i32 = 30;

/// Posição em cascata (ADR-0015; ADR-0054 §6 item 1, RF-14.12): desloca
/// [`NEW_WINDOW_CASCADE_PX`] em X e Y a partir de `origin_position`,
/// grampeada aos limites de `origin_monitor` para a janela nova (do
/// tamanho `new_window_size`) não vazar dele. Pura -- usada por
/// [`App::open_window`] (janela comum, tamanho da própria origem) e por
/// [`App::open_window_from_session`] com `WindowPlacement::CascadeFrom`
/// (sessão nomeada, tamanho gravado no arquivo).
fn cascade_position(
    origin_position: (i32, i32),
    new_window_size: (u32, u32),
    origin_monitor: Option<((i32, i32), (u32, u32))>,
) -> (i32, i32) {
    let mut x = origin_position.0 + NEW_WINDOW_CASCADE_PX;
    let mut y = origin_position.1 + NEW_WINDOW_CASCADE_PX;
    if let Some((mon_pos, mon_size)) = origin_monitor {
        let max_x = mon_pos.0 + mon_size.0 as i32 - new_window_size.0 as i32;
        let max_y = mon_pos.1 + mon_size.1 as i32 - new_window_size.1 as i32;
        x = x.clamp(mon_pos.0, max_x.max(mon_pos.0));
        y = y.clamp(mon_pos.1, max_y.max(mon_pos.1));
    }
    (x, y)
}

#[cfg(test)]
mod cascade_position_tests {
    use super::cascade_position;

    #[test]
    fn offsets_by_the_cascade_amount() {
        assert_eq!(
            cascade_position((100, 100), (400, 300), Some(((0, 0), (800, 600)))),
            (130, 130)
        );
    }

    #[test]
    fn clamps_to_the_origin_monitor_so_the_new_window_never_leaks_out() {
        // Origem perto da borda direita/inferior: sem grampear, a nova
        // janela (400x300) vazaria do monitor (800x600).
        assert_eq!(
            cascade_position((750, 550), (400, 300), Some(((0, 0), (800, 600)))),
            (400, 300)
        );
    }

    #[test]
    fn without_a_monitor_just_offsets() {
        assert_eq!(
            cascade_position((10, 20), (400, 300), None),
            (
                10 + super::NEW_WINDOW_CASCADE_PX,
                20 + super::NEW_WINDOW_CASCADE_PX
            )
        );
    }
}

/// A janela precisa de surface com canal alfa quando alguma das duas
/// opacidades pede translucidez. Decidido na criação (winit e `wgpu` não
/// trocam isso depois): mudar de 1.0 para menos com o app aberto vale na
/// próxima janela.
///
/// Com imagem da janela configurada, o terminal translúcido mostra a imagem,
/// nunca o desktop (revisão do ADR-0062 §4): só `[appearance.window] opacity`
/// pede composição com o que está atrás.
fn wants_transparent(config: &porecatu_config::Config) -> bool {
    config.appearance.window.opacity < 1.0
        || (config.terminal.background_opacity < 1.0 && !window_image_configured(config))
}

/// A janela pediu translucidez ([`wants_transparent`]) mas a surface não
/// compõe com o desktop: o app abre opaco e as opacidades não têm efeito.
/// É o que o backend GL do `wgpu` faz hoje (só declara `Opaque`), então o
/// aviso existe para o usuário não ficar sem saber por quê (ADR-0120).
fn opaque_fallback(wants_transparent: bool, surface_transparent: bool) -> bool {
    wants_transparent && !surface_transparent
}

/// `[appearance.window.background_image] path` não está vazio. Critério da
/// configuração, não do estado de carga: uma imagem que falhou ou ainda
/// carrega decide igual a uma pronta, para que toda janela -- a que nasceu
/// opaca e a que nasceu transparente -- desenhe o terminal do mesmo jeito.
fn window_image_configured(config: &porecatu_config::Config) -> bool {
    !config
        .appearance
        .window
        .background_image
        .path
        .trim()
        .is_empty()
}

/// O fundo translúcido do terminal fura até o desktop (`Primitive::Backdrop`)
/// só numa surface que compõe com ele **e** sem imagem da janela. Com
/// imagem, o furo deixaria o desktop voltar na medida em que a imagem é
/// translúcida -- e só nas janelas que nasceram transparentes, enquanto as
/// opacas mostravam a imagem sobre o fundo da janela (revisão do ADR-0062 §4).
fn backdrop_punch(surface_transparent: bool, window_image_configured: bool) -> bool {
    surface_transparent && !window_image_configured
}

#[cfg(test)]
mod transparency_tests {
    use super::{backdrop_punch, opaque_fallback, wants_transparent, window_image_configured};

    fn config(window: f64, terminal: f64, image: &str) -> porecatu_config::Config {
        let mut config = porecatu_config::Config::default();
        config.appearance.window.opacity = window;
        config.terminal.background_opacity = terminal;
        config.appearance.window.background_image.path = image.to_string();
        config
    }

    #[test]
    fn a_translucent_terminal_wants_a_transparent_surface_only_without_a_window_image() {
        assert!(!wants_transparent(&config(1.0, 1.0, "")));
        assert!(wants_transparent(&config(1.0, 0.5, "")));
        assert!(!wants_transparent(&config(1.0, 0.5, "fundo.png")));
    }

    #[test]
    fn the_window_opacity_always_wants_a_transparent_surface() {
        assert!(wants_transparent(&config(0.8, 1.0, "")));
        assert!(wants_transparent(&config(0.8, 0.5, "fundo.png")));
    }

    #[test]
    fn the_opaque_fallback_only_exists_when_translucency_was_asked_and_refused() {
        assert!(opaque_fallback(true, false));
        assert!(!opaque_fallback(true, true));
        assert!(!opaque_fallback(false, false));
        assert!(!opaque_fallback(false, true));
    }

    #[test]
    fn a_blank_path_is_no_window_image() {
        assert!(!window_image_configured(&config(1.0, 1.0, "")));
        assert!(!window_image_configured(&config(1.0, 1.0, "   ")));
        assert!(window_image_configured(&config(1.0, 1.0, "~/fundo.jpg")));
    }

    /// A janela que nasceu transparente, com imagem, desenha o quadro como a
    /// que nasceu opaca: sem furo até o desktop.
    #[test]
    fn the_window_image_turns_the_punch_off_even_on_a_transparent_surface() {
        assert!(backdrop_punch(true, false));
        assert!(!backdrop_punch(true, true));
        assert!(!backdrop_punch(false, false));
        assert!(!backdrop_punch(false, true));
    }
}

/// The desktop file id (`packaging/linux/porecatu.desktop`), used as the
/// Wayland `app_id` and the X11 `WM_CLASS` of every window.
#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
const APP_ID: &str = "porecatu";

/// Atributos comuns a toda janela do Porecatu (ADR-0027: sem decoração
/// nativa fora do macOS, onde o semáforo continua nativo). Compartilhado
/// por [`App::open_window`] e [`App::open_window_from_session`] -- cada
/// um soma por cima só a geometria que decide sozinho (cascata da
/// origem, ou a gravada na sessão).
fn base_window_attributes(transparent: bool) -> WindowAttributes {
    #[allow(unused_mut)]
    let mut attributes = Window::default_attributes()
        .with_title("Porecatu")
        .with_window_icon(Some(app_icon::load()))
        .with_decorations(false)
        // Surface com canal alfa (`[appearance.window] opacity`, `[terminal]
        // background_opacity`): decidido na criação, não troca depois.
        .with_transparent(transparent)
        // ADR-0043 §1: o adaptador `accesskit_winit` tem de ser criado
        // antes da primeira exibição da janela (`panic` se já visível) --
        // `create_window_with_attributes` cria a janela invisível, monta o
        // adaptador, e só então chama `window.set_visible(true)`.
        .with_visible(false);
    // Wayland `app_id` and X11 `WM_CLASS`: the name of `porecatu.desktop`,
    // which is how the compositor and the dock tie the window to its icon and
    // name, and what a window rule (sway, i3) matches. Without it winit leaves
    // the Wayland `app_id` empty (found on Linux, in a nested sway); on X11 it
    // used the executable name, which is the same today.
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        use winit::platform::wayland::WindowAttributesExtWayland;
        attributes = attributes.with_name(APP_ID, APP_ID);
    }
    // macOS: decorations volta a `true` -- o semáforo nativo (traffic
    // lights) é o controle de janela do ADR-0027 lá, não botões nossos
    // (ver `chrome::paint`/`tab_bar::left_inset`).
    // `with_titlebar_transparent`/`with_title_hidden`/
    // `with_fullsize_content_view` estendem nosso conteúdo por baixo da
    // titlebar nativa (que fica invisível, exceto o semáforo) -- é o
    // mesmo truque de app nativo "sem titlebar visível, com semáforo",
    // não decorations=false.
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowAttributesExtMacOS;
        attributes = attributes
            .with_decorations(true)
            .with_titlebar_transparent(true)
            .with_title_hidden(true)
            .with_fullsize_content_view(true);
    }
    attributes
}

/// ADR-0022, tabela de consumidores -- as únicas duas durações que o
/// relógio de animação usa.
const COLLAPSE_REFLOW_DURATION: std::time::Duration = std::time::Duration::from_millis(150);
const GROUP_CREATE_REFLOW_DURATION: std::time::Duration = std::time::Duration::from_millis(180);
/// ADR-0087 §5: the pinned boxes slide as the drag opens or closes the gap,
/// with the `.15s` transition of the spec §1.10 (the same `.15s` as
/// `COLLAPSE_REFLOW_DURATION`, a third consumer of the animation clock).
const PINNED_SLIDE_DURATION: std::time::Duration = std::time::Duration::from_millis(150);

/// `cursor_position` de um cursor fora da janela ([`WindowState::cursor_left`]):
/// longe de todo botão, aba e célula, então nenhum hover casa com ele. Fica
/// na faixa da barra (`in_bar` só olha `y <` altura), o que tira a grade do
/// caminho -- nada de sublinhado de link sob um cursor que não está lá.
const CURSOR_OUTSIDE: (f64, f64) = (-1.0e6, -1.0e6);

/// Estado do arraste na barra (espec §2.19/§2.19.1, RF-1.15/RF-1.16/
/// RF-2.18/RF-2.19, F3 etapa 6). `TabPressed`/`GroupPressed` são o meio-
/// caminho entre o clique que já ativou a aba (ou vai decidir colapso/
/// duplo clique, no caso da pílula) e o arraste de verdade -- existem só
/// pra medir o limiar de 4px antes de comprometer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    Idle,
    TabPressed {
        tab: TabId,
        start: (f32, f32),
        /// Deslocamento (em coordenadas de tela) entre o ponto do clique e
        /// o canto esquerdo da aba -- onde dentro da aba o usuário
        /// "segurou". Constante durante o arraste inteiro, mesmo que a
        /// trilha role (o fantasma segue o cursor, não o conteúdo).
        grab_offset: f32,
    },
    TabDragging {
        tab: TabId,
        grab_offset: f32,
        /// Alvo calculado no último redraw (`tab_bar::drag_target`,
        /// ADR-0021 §4) -- o que `lib.rs` aplica de verdade ao `Workspace`
        /// se o usuário soltar dentro da barra.
        target: DragDrop,
    },
    /// Arraste do rótulo do grupo (espec §2.19.1, RF-2.19): o fantasma é só
    /// a pílula, e o clique-e-espera nela ainda não decidiu entre colapso/
    /// duplo clique (`handle_pill_click`, resolvido em `finish_drag` se
    /// nunca virar `GroupDragging`).
    GroupPressed {
        group: GroupId,
        start: (f32, f32),
        grab_offset: f32,
    },
    GroupDragging {
        group: GroupId,
        grab_offset: f32,
        /// Mesma convenção de `tab_bar::group_drag_target_index`.
        preview_index: usize,
    },
    /// Arraste do divisor entre painéis (ADR-0053 §7/§8, RF-6.13/RF-6.14).
    /// **Duas simplificações contra o arraste de aba**: sem clone do
    /// `Workspace` (o que muda é um `ratio`, e não há "soltar fora" que
    /// precise descartar algo) e sem `AnimationClock` (a cadência é a dos
    /// eventos de mouse, como a seleção de texto). O `path` (ADR-0053 §7 --
    /// `porecatu_core::pane::Side`) é a mesma travessia de
    /// `panes::dividers`, então o alvo nunca discorda de onde o cursor
    /// pegou o divisor.
    PaneDividerPressed {
        tab: TabId,
        path: [Side; panes::MAX_DEPTH],
        depth: usize,
        axis: SplitAxis,
        start: (f32, f32),
    },
    /// **Reencaixa o PTY a cada quadro** (ADR-0053 §8), não só ao soltar --
    /// ver o comentário de `resize_to`. `container`/`axis` vêm do mesmo
    /// `PaneDivider` que armou o gesto; recalculados a cada `CursorMoved`
    /// não fariam sentido (a árvore de painéis não muda durante o arraste),
    /// mas guardá-los evita reconsultar `panes::dividers` a cada quadro só
    /// para descobrir de novo o que já se sabe desde o press.
    PaneDividerDragging {
        tab: TabId,
        path: [Side; panes::MAX_DEPTH],
        depth: usize,
        axis: SplitAxis,
        container: Rect,
    },
}

/// Grade mínima -- uma célula em cada direção, no pior caso de janela
/// minúscula ou métrica de fonte falhando.
const MIN_GRID: usize = 1;

/// Piso do intervalo do piscar: `blink_interval_ms = 0` viraria um redraw por
/// volta do event loop, o oposto do render damage-driven (ADR-0007).
const MIN_CURSOR_BLINK_MS: u64 = 50;

/// Evento de usuário do event loop -- o mesmo caminho serve os fatos que
/// só podem chegar de fora da main thread (ADR-0007): aba suja, recarga de
/// config pronta, e evento do adaptador de acessibilidade (ADR-0043 §1).
/// Sem `Clone`/`PartialEq`: `accesskit_winit::Event` não os implementa, e
/// nada aqui precisava deles antes.
#[derive(Debug)]
enum Wakeup {
    /// Um painel ficou sujo e precisa de redraw. Carrega `(WindowId, TabId)`
    /// desde a F1 (ADR-0015): com mais de uma janela, `TabId` sozinho não
    /// diz qual `Workspace` sujou -- os contadores são por janela. Ganhou
    /// `PaneId` na etapa 3 do ADR-0053, pela mesma razão um nível abaixo:
    /// os `PaneId` são por aba, e o evento sozinho não diz qual painel
    /// sujou -- sem ele o sintoma é o painel errado redesenhando.
    TabDirty {
        window: WindowId,
        tab: TabId,
        pane: PaneId,
    },
    /// A thread do watcher (F4 etapa 4, ADR-0030) já leu e parseou o
    /// arquivo -- nunca um caminho para a main thread abrir --, e, quando o
    /// idioma mudou, já montou o catálogo (ADR-0056 §9): uma recarga, um
    /// evento. `Box` porque `ConfigReload::Loaded` carrega uma `Config`
    /// inteira, bem maior que `TabDirty`.
    ConfigReloaded(Box<Reload>),
    /// Evento do adaptador `accesskit_winit` (ADR-0043 §1): árvore inicial
    /// pedida, ação de um leitor de tela, ou desativação -- roteado por
    /// `App::handle_accesskit_event`. Chega pela mesma `EventLoopProxy`
    /// porque `Adapter::with_event_loop_proxy` exige `T: From<Event>`.
    AccessKit(accesskit_winit::Event),
    /// Uma consulta ao remoto do Git terminou (PRD-013, ADR-0052 §3/§5):
    /// dado chaveado por repositório, nunca um comando pra mostrar algo
    /// -- `apply_git_query_result` só guarda no mapa do processo. **Sem**
    /// `Box`, ao contrário de `ConfigReloaded`: `size_of::<Wakeup>()` já
    /// é 80 bytes por causa de `AccessKit(accesskit_winit::Event)`
    /// (também 80 bytes, sem `Box`), e `RemoteQueryResult` mede 72 --
    /// caber dentro do que a variante mais larga já reserva não custa
    /// nada, medido antes de decidir (CLAUDE.md, comentário de `Wakeup`).
    GitQueryResult(git::RemoteQueryResult),
    /// Uma integração (`pull --ff-only`) terminou (PRD-013, ADR-0052 §9,
    /// RF-13.13/RF-13.14): sucesso ou falha com a mensagem do `git`.
    /// **Sem** `Box`, mesma verificação de `GitQueryResult` acima --
    /// `RemoteIntegrationResult` não passa dos 56 bytes (`PathBuf` mais um
    /// enum com `String`), bem dentro dos 80 que `AccessKit` já reserva.
    GitIntegrationResult(git::RemoteIntegrationResult),
    /// The shell detection finished (ADR-0070 §5): data, never a command.
    /// `App::apply_detected_profiles` keeps it and refreshes an open menu.
    ProfilesDetected(Vec<profile_detect::DetectedProfile>),
    /// A thread de carga da imagem de fundo terminou (PRD-017, ADR-0061 §7):
    /// dado chaveado por caminho, `mtime` e tamanho -- `App::
    /// apply_background_image_result` o descarta se a chave já não é a
    /// atual. `Box` porque `BackgroundImageResult` (chave com `PathBuf`,
    /// mais `Result<DecodedImage, _>`) passa dos 80 bytes que `AccessKit` já
    /// reserva -- medido em `the_image_result_does_not_widen_wakeup`, que reprova
    /// se a conta mudar.
    BackgroundImageLoaded(Box<background_image::BackgroundImageResult>),
    /// The thread that resolves pinned-tab icons finished one (ADR-0088 §4):
    /// data keyed by `PinnedKey`, never a command --
    /// `App::apply_pinned_icon_result` drops it if the entry is not open
    /// anymore. `Box` for the same reason as the variant above (the decoded
    /// bytes plus a `PathBuf`).
    PinnedIconResolved(Box<pinned_icon::PinnedIconResult>),
    /// The sampler thread answered a request (PRD-024, ADR-0093 §5/§6): data
    /// keyed by `(WindowId, TabId, PaneId)`, never a command --
    /// `App::apply_process_sample` drops the answer whose `seq` is not the
    /// last one sent and, per window, the keys whose window or tab is gone.
    /// `Box` for the same reason as the two variants above: the vectors of
    /// `ProcessStat` plus the `Instant` pass the 80 bytes `AccessKit` already
    /// reserves; `the_image_result_does_not_widen_wakeup` covers it.
    ProcessSample(Box<porecatu_term::SampleResult<app_reconnect::PaneKey>>),
    /// The remote access host (the network side, ADR-0104 section 3) told the
    /// main thread something: data, never a command -- `App::apply_remote_event`
    /// keeps it in `App::remote` or answers it. `Box` like the variants above:
    /// `RemoteEvent` carries strings, vectors and protocol messages;
    /// `the_image_result_does_not_widen_wakeup` covers it.
    Remote(Box<porecatu_remote::RemoteEvent>),
    /// What a short thread that talked to the OS vault found or did for the
    /// remote access group of the settings screen (ADR-0108 section 1): data,
    /// never a command -- `App::apply_remote_vault` keeps it in the screen.
    /// `Box` like the variants above; `the_image_result_does_not_widen_wakeup`
    /// covers it.
    RemoteVault(Box<app_remote::VaultReport>),
}

impl From<accesskit_winit::Event> for Wakeup {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// ADR-0051 §1: distingue aba restaurada de aba nova no ponto exato em que
/// o `Terminal` é spawnado -- parâmetro, não campo inferido, para que o
/// compilador force uma decisão em todo ponto de chamada de
/// `WindowState::spawn_tab_runtime`. Só `Restored` e `Pinned` podem produzir
/// `pending_project_command`/`pending_project_notice` (RF-12.12).
///
/// `Pinned` (ADR-0086 §5) é a abertura de uma aba fixada no arranque: o
/// `cwd` gravado e o SSH dormente valem como em `Restored`, ela sobe sempre
/// (nunca espera `lazy_restore`) e o `.porecatu` dela dispensa
/// `trusted_paths` -- fixar é o gesto de confiança (`Trust::Pinned`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpawnOrigin {
    New,
    Restored,
    Pinned,
}

impl SpawnOrigin {
    /// Quem autoriza a leitura do `.porecatu` desta origem (ADR-0086 §6): a
    /// allowlist para uma aba restaurada, a própria fixada para uma fixada.
    /// `New` nunca chega a `resolve_project_file` (RF-12.12), mas cai na
    /// regra mais estrita.
    fn project_trust(self) -> porecatu_config::Trust {
        match self {
            SpawnOrigin::Pinned => porecatu_config::Trust::Pinned,
            SpawnOrigin::New | SpawnOrigin::Restored => porecatu_config::Trust::Allowlist,
        }
    }

    /// RF-20.33: um painel SSH que volta de uma restauração ou da abertura
    /// de uma fixada nunca conecta sozinho.
    fn starts_ssh_dormant(self) -> bool {
        matches!(self, SpawnOrigin::Restored | SpawnOrigin::Pinned)
    }
}

/// ADR-0051 §6. Some quando o comando é escrito -- é o que garante "uma vez
/// por aba" (RF-12.9) sem um segundo booleano para desincronizar.
struct PendingProjectCommand {
    command: String,
    first_output_at: Option<Instant>,
    last_output_at: Option<Instant>,
    give_up_at: Instant,
}

/// Silêncio do PTY que separa "o prompt terminou de desenhar" de "o ConPTY
/// ainda está reemitindo a tela" (ADR-0051 §6).
const PROJECT_COMMAND_QUIET: Duration = Duration::from_millis(300);
/// Teto a partir do spawn. Sem ele, um shell que nunca cala nunca recebe.
const PROJECT_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

/// The `(window, tab, pane)` a pane's wakeup is delivered to (ADR-0090 §2).
/// Three integers, copied under the lock by the reader thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PaneAddress {
    window: WindowId,
    tab: TabId,
    pane: PaneId,
}

/// Builds the wakeup closure for `Terminal::spawn`: on every call it reads the
/// **current** address from `cell` and hands it to `send` (ADR-0090 §2). The
/// address is never captured by value, so a pane that changes window keeps
/// waking the right one. Shared by both `spawn_*` so the closure is not
/// duplicated.
fn wakeup_closure(
    cell: Arc<Mutex<PaneAddress>>,
    send: impl Fn(PaneAddress) + Send + Sync + 'static,
) -> impl Fn() + Send + Sync + 'static {
    move || {
        let address = *cell.lock().unwrap_or_else(PoisonError::into_inner);
        send(address);
    }
}

/// Estado de execução de um painel (ADR-0053 §6, desceu de aba para cá): o
/// `Terminal` (motor+PTY+threads) e o snapshot reusado entre frames. Vive
/// fora de `porecatu_core::Pane`, que é domínio puro sem I/O
/// (docs/arquitetura.md seção 4) -- a fronteira entre os dois é exatamente
/// `PaneId`. Todo o conteúdo já era por terminal antes desta etapa, não
/// por aba -- a troca é de chave do mapa (`WindowState::panes`), não de
/// forma.
struct PaneRuntime {
    /// Where the reader thread's wakeup is addressed (ADR-0090 §2). Shared
    /// with the closure handed to `Terminal::spawn`; the main thread rewrites
    /// it when the pane moves to another window or tab id.
    address: Arc<Mutex<PaneAddress>>,
    terminal: Terminal,
    snapshot: GridSnapshot,
    /// `cwd` já resolvido (RF-3.10) que foi de fato usado no `SpawnConfig`
    /// deste painel -- terceiro degrau da precedência do ADR-0038 §2
    /// (depois de `Pane::cwd`/OSC 7 e de `Terminal::cwd_fallback`/
    /// `ProcessGroup`), consultado só na gravação da sessão. Guardado aqui
    /// porque `porecatu_core::Pane` não guarda o `cwd` de spawn -- só o
    /// que OSC 7 reporta.
    spawn_cwd: Option<PathBuf>,
    /// `true` depois do primeiro `TermEvent::Cwd` desta instância (RF-3.1,
    /// ADR-0039 §2). Diferente de `porecatu_core::Pane::cwd().is_some()`:
    /// um painel novo herda `cwd` do de origem (RF-6.3) sem nunca ter
    /// recebido OSC 7 -- este campo só o sinal de verdade, nunca herdado.
    received_osc7: bool,
    /// `Instant` do primeiro `Wakeup::TabDirty` deste painel -- "o shell
    /// desenhou alguma coisa", aproximação de "prompt pronto" (mesmo
    /// sinal de `App::mark_first_pty_output`, por painel em vez de por
    /// processo). Base do gatilho temporal do convite no Windows: contar
    /// os 3s a partir do *spawn* dispara cedo demais em shell com
    /// startup lento (perfil grande, antivírus, unidade de rede) mesmo
    /// com a integração corretamente configurada -- contar a partir da
    /// primeira saída de verdade não tem esse falso-positivo, e `None`
    /// (shell ainda não desenhou nada) não agenda nem expira o convite.
    /// Só existe no Windows porque só lá o gatilho é temporal; fora dele
    /// o gatilho é o fallback do ADR-0038, consultado na gravação.
    #[cfg(windows)]
    first_output_at: Option<Instant>,
    /// ADR-0051 §6: comando do `.porecatu` à espera do momento certo de
    /// escrita. Só populado por painel `Restored` (RF-12.12).
    pending_project_command: Option<PendingProjectCommand>,
    /// ADR-0051 §5: caminho de um `.porecatu` achado em diretório não
    /// autorizado, à espera da nota. Drenado por `App`, que é quem sabe se a
    /// nota desta execução já foi escrita.
    pending_project_notice: Option<PathBuf>,
    /// `Some(host)` num painel SSH (ADR-0072 §6): é o que as notas e o diálogo
    /// de host desconhecido citam. `None` num painel local.
    ssh_host: Option<String>,
    /// `usuário@host` de um painel SSH: o que a barra de status mostra no lugar
    /// do nome do shell (RF-20.21).
    ssh_target: Option<String>,
    /// O diretório **do servidor** que o OSC 7 informou, só com o host do
    /// perfil (RF-20.21). Vive aqui e **nunca** em `Pane::cwd`: é daí que saem
    /// o `cwd` herdado por `tab.new`, o fallback de `cwd` e o que a sessão
    /// grava, e nenhum deles pode ver um caminho remoto (RF-20.22, RF-20.32).
    remote_cwd: Option<PathBuf>,
    /// Painel SSH restaurado que ainda espera o primeiro gesto do usuário
    /// (RF-20.33): o motor existe e mostra a nota, nenhum backend roda. Só
    /// `WindowState::connect_dormant_pane` desliga isto.
    dormant: bool,
    /// O que abre a conexão deste painel SSH, para a reconexão refazê-la
    /// (ADR-0076 §3): destino, métodos, chave. A conexão e o tamanho são
    /// preenchidos a cada tentativa. `None` num painel local.
    ssh_spawn: Option<porecatu_term::SshSpawn>,
    /// O painel está num ciclo de reconexão (ADR-0076 §4): a conexão conta como
    /// **aberta** para o RF-20.25, mesmo com o backend que caiu já encerrado.
    reconnecting: bool,
    /// The SSH shell opened (`TermEvent::Connected`); cleared when the
    /// connection is started again (`reattach`). Only the remote access reads
    /// it, to tell `Connecting` from `Running` (PRD-025 RF-25.17).
    connected: bool,
    /// The backend ended because the **link** was lost or never opened
    /// (`remote::tree::link_dropped`), not because the remote shell ended.
    /// Written where the pane becomes `Exited`; read by the remote access to
    /// say `Disconnected`.
    link_dropped: bool,
}

impl PaneRuntime {
    /// Rewrites the wakeup address (ADR-0090 §2): the next wakeup from the
    /// reader thread goes to the new window/tab/pane.
    fn set_address(&self, address: PaneAddress) {
        *self.address.lock().unwrap_or_else(PoisonError::into_inner) = address;
    }

    /// A atividade do painel para a confirmação de fechar. Num ciclo de
    /// reconexão a conexão conta como aberta (ADR-0076 §4).
    fn liveness(&self) -> Liveness {
        if self.reconnecting {
            Liveness::OpenConnection
        } else {
            self.terminal.liveness()
        }
    }

    /// RF-3.10/ADR-0038 §2: o `cwd` que a gravação (sessão, sessão nomeada,
    /// retrato de fixada) usa para este painel quando ele **não** recebeu
    /// OSC 7 de verdade -- `received_osc7` é o sinal, não `Tab::cwd()`, que
    /// uma aba nova já herda. Com OSC 7 confirmado, `None`: não sobrescreve.
    /// Sem confirmação, o fallback do terminal (`ProcessGroup::cwd` fora do
    /// Windows) ou o `cwd` de spawn. Uma só definição para os três
    /// gravadores.
    fn session_cwd_fallback(&self) -> Option<PathBuf> {
        if self.received_osc7 {
            None
        } else {
            self.terminal
                .cwd_fallback()
                .or_else(|| self.spawn_cwd.clone())
        }
    }
}

#[cfg(test)]
mod pane_runtime_map_key_tests {
    use super::*;

    /// Mesmo comando trivial de `porecatu-term/tests/terminal.rs` -- só
    /// precisamos de um `Terminal` de verdade porque o tipo não tem
    /// construtor mais barato; o conteúdo da saída não importa aqui.
    fn spawn_trivial_terminal() -> Terminal {
        let (program, args) = if cfg!(target_os = "windows") {
            (
                Some("cmd.exe".to_string()),
                vec!["/C".to_string(), "echo hello".to_string()],
            )
        } else {
            (
                Some("/bin/sh".to_string()),
                vec!["-c".to_string(), "echo hello".to_string()],
            )
        };
        Terminal::spawn(
            BackendSpec::Local(SpawnConfig {
                program,
                args,
                env: Vec::new(),
                cwd: None,
                size: PtySize {
                    rows: 24,
                    cols: 80,
                    pixel_width: 0,
                    pixel_height: 0,
                },
            }),
            TermParams::default(),
            || {},
        )
        .expect("spawn falhou")
    }

    pub(crate) fn pane_runtime(spawn_cwd: Option<PathBuf>) -> PaneRuntime {
        PaneRuntime {
            address: Arc::new(Mutex::new(PaneAddress {
                window: WindowId::dummy(),
                tab: TabId::new(0),
                pane: PaneId::new(0),
            })),
            terminal: spawn_trivial_terminal(),
            snapshot: GridSnapshot::default(),
            spawn_cwd,
            received_osc7: false,
            #[cfg(windows)]
            first_output_at: None,
            pending_project_command: None,
            pending_project_notice: None,
            ssh_host: None,
            ssh_target: None,
            remote_cwd: None,
            dormant: false,
            ssh_spawn: None,
            reconnecting: false,
            connected: false,
            link_dropped: false,
        }
    }

    /// ADR-0090 §2: the wakeup closure reads the address from the shared cell
    /// on every call, so rewriting the cell redirects the next wakeup; the
    /// `PaneRuntime::set_address` writes the very same cell.
    #[test]
    fn wakeup_closure_follows_the_address_cell() {
        use std::sync::mpsc;

        let first = PaneAddress {
            window: WindowId::dummy(),
            tab: TabId::new(1),
            pane: PaneId::new(0),
        };
        let moved = PaneAddress {
            window: WindowId::dummy(),
            tab: TabId::new(7),
            pane: PaneId::new(0),
        };
        let runtime = pane_runtime(None);
        runtime.set_address(first);

        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let wakeup = wakeup_closure(Arc::clone(&runtime.address), move |a| {
            let _ = tx.lock().unwrap().send(a);
        });

        wakeup();
        assert_eq!(rx.try_recv(), Ok(first));

        runtime.set_address(moved);
        wakeup();
        assert_eq!(rx.try_recv(), Ok(moved));
        assert_ne!(first, moved);
    }

    /// Regressão do bug relatado ao vivo: duas abas diferentes têm cada
    /// uma um painel `PaneId(0)` (o `PaneId` só é único **dentro** da
    /// árvore de uma aba -- RF-6.25, doc de `id.rs`). Antes desta correção
    /// `WindowState.panes` era `HashMap<PaneId, PaneRuntime>`, cobrindo a
    /// janela inteira: inserir o painel da aba 2 colidia com o da aba 1 na
    /// mesma chave, e fechar a aba 2 removia o runtime que na prática era
    /// compartilhado -- a aba 1 ficava sem terminal. A chave composta
    /// `(TabId, PaneId)` é o escopo de unicidade correto; este teste falha
    /// se alguém voltar a usar `PaneId` puro como chave do mapa.
    #[test]
    fn closing_a_tab_never_removes_another_tabs_pane_with_the_same_pane_id() {
        let tab1 = TabId::new(1);
        let tab2 = TabId::new(2);
        let pane = PaneId::new(0);

        let mut panes: HashMap<(TabId, PaneId), PaneRuntime> = HashMap::new();
        panes.insert((tab1, pane), pane_runtime(Some(PathBuf::from("/tab1"))));
        panes.insert((tab2, pane), pane_runtime(Some(PathBuf::from("/tab2"))));
        assert_eq!(panes.len(), 2, "as duas entradas não podem colidir");

        // Mesmo passo de `WindowState::close_tab_unconditionally` ao
        // fechar a aba 2.
        assert!(panes.remove(&(tab2, pane)).is_some());

        let remaining = panes
            .get(&(tab1, pane))
            .expect("o painel da aba 1 precisa sobreviver ao fechamento da aba 2");
        assert_eq!(remaining.spawn_cwd, Some(PathBuf::from("/tab1")));
    }
}

/// Altura da barra de abas, em pixels lógicos -- não depende de estado de
/// janela nenhum, só do estilo (`TabBarStyle::from_config`, um por
/// processo em `App::style`).
fn bar_height(style: &TabBarStyle) -> f32 {
    chrome::bar_height(style)
}

/// Altura da barra de status, em pixels lógicos -- `0.0` quando ela está
/// desligada (ADR-0048 §6). Irmã de [`bar_height`] e, como ela, **fonte
/// única**: as duas entram juntas em `paint::terminal_box_rect`, e é o par
/// delas que define a área útil do terminal.
fn status_bar_height(style: &TabBarStyle) -> f32 {
    status_bar::height(style)
}

/// Linhas/colunas a partir de um retângulo de conteúdo qualquer e da
/// métrica de célula já medida (ADR-0053 §5): deixou de ser "da janela"
/// para ser "de um retângulo" -- quem chama já resolveu qual quadro
/// interessa, o da aba inteira ou o de um painel depois de
/// `panes::layout`.
fn grid_size_for_rect(content: Rect, cell_metrics: CellMetrics) -> (usize, usize) {
    let cols = ((content.width / cell_metrics.width) as usize).max(MIN_GRID);
    let rows = ((content.height / cell_metrics.height) as usize).max(MIN_GRID);
    (rows, cols)
}

/// O tamanho que a janela relata serve para redimensionar a grade? Não com
/// ela minimizada: o Windows relata o tamanho do ícone minimizado (160×28
/// numa janela que estava maximizada, 0×0 em outros casos), e
/// `grid_size_for_rect` levaria toda aba a uma linha de ~19 colunas. Ir a
/// isso e voltar não é sem perda: o ConPTY guarda a tela de 1×19 e, ao
/// voltar ao tamanho real, repinta a grade a partir dela -- o texto some,
/// sobra o fim do prompt cortado à esquerda e o cursor vai para o topo.
/// Minimizada, a grade fica como estava; o `Resized` da restauração (já
/// com `is_minimized() == false`) traz o tamanho real.
pub(crate) fn window_size_is_usable(width: u32, height: u32, minimized: Option<bool>) -> bool {
    width > 0 && height > 0 && minimized != Some(true)
}

/// The size worth remembering as the window's "normal" one (PRD-022
/// decision 4): only a window that is not minimized, not maximized and not
/// fullscreen, with a usable size.
fn normal_size_to_remember(
    size: winit::dpi::PhysicalSize<u32>,
    minimized: Option<bool>,
    occupies_whole_screen: bool,
) -> Option<winit::dpi::PhysicalSize<u32>> {
    (!occupies_whole_screen && window_size_is_usable(size.width, size.height, minimized))
        .then_some(size)
}

/// The size a window detached from this one opens with (ADR-0091 §5): the
/// current inner size when the window is normal, the last normal one
/// otherwise; `None` when there is none (the platform default applies).
fn detach_size_for(
    occupies_whole_screen: bool,
    inner_size: winit::dpi::PhysicalSize<u32>,
    last_normal_size: Option<winit::dpi::PhysicalSize<u32>>,
) -> Option<winit::dpi::PhysicalSize<u32>> {
    if occupies_whole_screen {
        last_normal_size
    } else {
        Some(inner_size)
    }
}

#[cfg(test)]
mod window_size_tests {
    use super::{detach_size_for, normal_size_to_remember, window_size_is_usable};
    use winit::dpi::PhysicalSize;

    #[test]
    fn only_a_normal_window_remembers_its_size() {
        let size = PhysicalSize::new(800, 600);
        assert_eq!(
            normal_size_to_remember(size, Some(false), false),
            Some(size)
        );
        assert_eq!(normal_size_to_remember(size, None, false), Some(size));
        assert_eq!(normal_size_to_remember(size, Some(false), true), None);
        assert_eq!(normal_size_to_remember(size, Some(true), false), None);
        assert_eq!(
            normal_size_to_remember(PhysicalSize::new(0, 600), Some(false), false),
            None
        );
    }

    #[test]
    fn detach_size_uses_the_last_normal_size_when_maximized() {
        let inner = PhysicalSize::new(1920, 1080);
        let normal = PhysicalSize::new(900, 700);
        assert_eq!(detach_size_for(false, inner, Some(normal)), Some(inner));
        assert_eq!(detach_size_for(false, inner, None), Some(inner));
        assert_eq!(detach_size_for(true, inner, Some(normal)), Some(normal));
        assert_eq!(detach_size_for(true, inner, None), None);
    }

    #[test]
    fn minimized_or_zero_size_is_not_usable() {
        assert!(!window_size_is_usable(0, 0, None));
        assert!(!window_size_is_usable(0, 600, Some(false)));
        assert!(!window_size_is_usable(800, 0, Some(false)));
        // Tamanho do ícone de uma janela maximizada que foi minimizada.
        assert!(!window_size_is_usable(160, 28, Some(true)));
    }

    #[test]
    fn normal_size_is_usable() {
        assert!(window_size_is_usable(800, 600, Some(false)));
        assert!(window_size_is_usable(800, 600, None));
    }
}

/// RF-6.4/RF-6.14: `pane_rect` comporta o mínimo de `[panes]`? Calculado
/// com a mesma `grid_size_for_rect`/`pane_content_rect` que o spawn e o
/// resize de verdade usam -- nunca uma conta paralela (é a régua explícita
/// do prompt desta etapa), senão o gate poderia discordar do tamanho que o
/// painel de fato recebe.
fn pane_meets_minimum(
    pane_rect: Rect,
    style: &TabBarStyle,
    cell_metrics: CellMetrics,
    panes_config: &porecatu_config::Panes,
) -> bool {
    let content = paint::pane_content_rect(pane_rect, style);
    let (rows, cols) = grid_size_for_rect(content, cell_metrics);
    cols >= panes_config.min_columns as usize && rows >= panes_config.min_rows as usize
}

/// RF-6.4: todo painel de `layout` comporta o mínimo -- usado para
/// recusar um split (ou parar um arraste) antes de aplicá-lo de verdade.
/// Checa a lista inteira, não só os dois painéis que acabaram de mudar de
/// tamanho: mais barato que descobrir quais dois são, e correto do mesmo
/// jeito -- painéis que não mudaram de retângulo continuam dentro do
/// mínimo se já estavam.
fn all_panes_meet_minimum(
    layout: &[(PaneId, Rect)],
    style: &TabBarStyle,
    cell_metrics: CellMetrics,
    panes_config: &porecatu_config::Panes,
) -> bool {
    layout
        .iter()
        .all(|(_, rect)| pane_meets_minimum(*rect, style, cell_metrics, panes_config))
}

/// RF-6.14: intervalo de `ratio` em que os dois lados de `container`
/// (dividido em `axis`) continuam comportando `[panes] min_columns`/
/// `min_rows` -- o arraste clampa a este intervalo, "o divisor para quando
/// um dos vizinhos chega ao limite". Álgebra linear direta (`split_rect` de
/// `panes.rs` é linear em `ratio`), não busca: `first`/`second` em pixels
/// são funções lineares de `ratio`, então o mínimo de cada lado vira um
/// limite de `ratio` fechado, sem iterar candidatos.
fn divider_ratio_bounds(
    container: Rect,
    axis: SplitAxis,
    gap: f32,
    style: &TabBarStyle,
    cell_metrics: CellMetrics,
    panes_config: &porecatu_config::Panes,
) -> (f32, f32) {
    let padding = style.terminal_frame_padding;
    let (available, min_pane_px) = match axis {
        SplitAxis::Vertical => (
            (container.width - gap).max(1.0),
            panes_config.min_columns as f32 * cell_metrics.width + 2.0 * padding,
        ),
        SplitAxis::Horizontal => (
            (container.height - gap).max(1.0),
            panes_config.min_rows as f32 * cell_metrics.height + 2.0 * padding,
        ),
    };
    // `.min(0.5)`: se o container inteiro não comporta duas vezes o
    // mínimo (não devia acontecer -- `all_panes_meet_minimum` já recusou
    // o split que criaria isto -- mas a janela pode ter encolhido depois),
    // trava no meio em vez de produzir um intervalo invertido.
    let min_ratio = (min_pane_px / available).min(0.5);
    (min_ratio, 1.0 - min_ratio)
}

/// Arredonda a métrica de célula para que a origem de toda coluna
/// (`col as f32 * width`) caia num pixel **físico** inteiro depois da
/// conversão de `WindowSurface` (que multiplica por `scale`, ADR-0018).
///
/// Sem isto, `width`/`height` saem fracionários da medição em ponto
/// flutuante (`measure_mono_cell`) -- a Iosevka Fixed a 14.5px não bate
/// pixel inteiro -- e cada coluna começa numa fração de pixel física
/// diferente. O `glyphon`/`cosmic-text` cacheia glyph rasterizado por
/// posição subpixel; posições fracionárias distintas por coluna produzem
/// caixas delimitadoras que não se encostam perfeitamente, e a
/// antialiasing de cada glyph deixa uma costura de 1px entre caracteres --
/// visível em qualquer programa que desenhe grade cheia (`btop`, o
/// `claude` CLI). Arredondar a célula para o pixel físico garante que toda
/// coluna comece exatamente onde a anterior termina, sem resto.
pub(crate) fn snap_cell_metrics_to_pixel_grid(width: f32, height: f32, scale: f32) -> CellMetrics {
    let physical_width = (width * scale).round().max(1.0);
    let physical_height = (height * scale).round().max(1.0);
    CellMetrics {
        width: physical_width / scale,
        height: physical_height / scale,
    }
}

/// `[general] startup_directory` (RF-1.1) -- `"home"` cai em
/// `dirs::home_dir()` (mesmo fallback de antes desta etapa); qualquer outro
/// valor é o caminho literal. Sem validação de existência/absolutidade
/// aqui: um caminho ruim vira "aba nova sem `cwd`" no pior caso (o SO
/// decide, tipicamente o diretório do processo), não um crash.
fn resolve_startup_directory(value: &str) -> Option<PathBuf> {
    if value == "home" {
        dirs::home_dir()
    } else {
        Some(PathBuf::from(value))
    }
}

/// Converte `[terminal.cursor] shape` (`porecatu_config::CursorShape`,
/// RF-5.22) para o enum equivalente do snapshot (`porecatu_term::
/// CursorShape`) -- a mesma tradução de "vocabulário da config" para
/// "vocabulário do motor" que `TabBarStyle::from_config`/`ResolvedPalette::
/// from_config` fazem para chrome.
fn cursor_shape_from_config(shape: porecatu_config::CursorShape) -> porecatu_term::CursorShape {
    match shape {
        porecatu_config::CursorShape::Block => porecatu_term::CursorShape::Block,
        porecatu_config::CursorShape::Beam => porecatu_term::CursorShape::Beam,
        porecatu_config::CursorShape::Underline => porecatu_term::CursorShape::Underline,
    }
}

/// Monta `TermParams` a partir de `Config` -- `porecatu-term` nunca importa
/// `porecatu-config` (docs/arquitetura.md seção 4.2), então esta tradução
/// mora aqui, não lá. Chamado uma vez em `App::new`; hot reload (F4 etapa 4)
/// reconstrói e reaplica.
fn term_params_from_config(config: &porecatu_config::Config) -> TermParams {
    let scrollback = &config.terminal.scrollback;
    let selection = &config.terminal.selection;
    let cursor = &config.terminal.cursor;
    let clipboard = &config.terminal.clipboard;
    TermParams {
        scrollback_lines: scrollback.lines as usize,
        word_separators: selection.word_separators.clone(),
        default_cursor_shape: cursor_shape_from_config(cursor.shape),
        cursor_blinking: cursor.blink,
        osc52_read: clipboard.osc52_read,
        osc52_write: clipboard.osc52_write,
        clipboard_write_max_bytes: clipboard.osc52_max_bytes as usize,
    }
}

/// Cor do grupo da aba ativa, se ela tiver uma -- usado por `[terminal.
/// cursor] follows_group_color` (RF-5.22 comentário do TOML: "cursor e
/// prompt assumem a cor do grupo da aba"). `None` sobre run implícito (sem
/// `GroupColor`) ou sem aba ativa -- quem chama cai para `term_pal.cursor`.
fn active_group_color(workspace: &Workspace, pal: &palette::ResolvedPalette) -> Option<Color> {
    let tab = workspace.active_tab()?;
    let group_id = workspace.group_of_tab(tab)?;
    let color = workspace.group(group_id)?.color()?;
    Some(pal.group_color(color))
}

/// Monta `FontFamilies` a partir de `Config` -- `porecatu-render` não pode
/// depender de `porecatu-config` (regra de dependência, CLAUDE.md), então a
/// família desce como parâmetro simples. `mono` vem de `[terminal.font]`
/// (RF-5.1/5.2/5.6), e `sans` também: a fonte do chrome é a do terminal
/// (ADR-0026 na face, ADR-0065 na chave -- não há mais como divergir).
fn font_families_from_config(config: &porecatu_config::Config) -> porecatu_render::FontFamilies {
    let font = &config.terminal.font;
    porecatu_render::FontFamilies {
        mono: font.family.clone(),
        mono_fallback: font.fallback.clone(),
        sans: font.family.clone(),
        mono_letter_spacing_em: font.letter_spacing as f32,
    }
}

/// Conteúdo de referência do arquivo de config (RF-11.27) -- o mesmo que
/// `docs/config/porecatu.example.toml`, embutido no binário para criar o
/// arquivo do usuário quando ele ainda não existe. Mesmo padrão de
/// `shell_integration::REFERENCE_MD` (`include_str!` de um documento em
/// `docs/`, sem duplicar o conteúdo).
const EXAMPLE_CONFIG_TOML: &str = include_str!("../../../docs/config/porecatu.example.toml");

/// Por que uma sessão nomeada não foi gravada: a janela sumiu antes, ou a
/// gravação falhou (`SaveError`). A frase é de `messages` (ADR-0056 §2).
#[derive(Debug)]
pub(crate) enum SaveNamedFailure {
    WindowNotFound,
    Save(porecatu_session::named::SaveError),
}

/// Garante que `path` existe, criando-o a partir do exemplo embutido se
/// ainda não existir (RF-11.27: "decida e registre" -- criar a partir do
/// exemplo é a opção óbvia, o usuário vê os defaults comentados em vez de
/// um arquivo vazio ou um erro), e que os dois temas embutidos estão ao
/// lado dele (ADR-0067). Separada de `open_config_file` para ser
/// testável sem `opener` -- testar a chamada real abriria um programa de
/// verdade na máquina que roda `cargo test`.
fn ensure_config_file_exists(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, EXAMPLE_CONFIG_TOML)?;
    }
    match path.parent() {
        Some(dir) => write_missing_theme_files(dir),
        None => Ok(()),
    }
}

/// Grava em `dir` os arquivos dos temas embutidos que ainda não existem
/// (ADR-0067) -- nunca sobrescreve: um `thm_default.toml` ali é do usuário.
fn write_missing_theme_files(dir: &Path) -> std::io::Result<()> {
    for (file_name, text) in porecatu_config::BUILT_IN_THEME_FILES {
        let path = dir.join(file_name);
        if !path.exists() {
            std::fs::write(path, text)?;
        }
    }
    Ok(())
}

/// RF-11.27: abre o arquivo de config no editor padrão do sistema --
/// `opener::open` (o mesmo wrapper que a etapa 3 do F6 adotou para URI),
/// nunca um `unsafe` novo nem uma string de shell montada com o caminho.
/// Sem `config_path` resolvido (rara: falha da API de diretórios da
/// plataforma), avisa e desiste.
fn open_config_file(
    config_path: Option<&Path>,
    warnings: &mut WarningStack,
    catalog: &Catalog,
    now: Instant,
) {
    let Some(path) = config_path else {
        warnings.push(
            Severity::Warning,
            msg::notice::config_path_unresolved::title(catalog),
            msg::notice::config_path_unresolved::body(catalog),
            now,
        );
        return;
    };
    if let Err(err) = ensure_config_file_exists(path) {
        warnings.push(
            Severity::Warning,
            msg::notice::config_create_failed::title(catalog),
            messages::os_cause(&err),
            now,
        );
        return;
    }
    if let Err(err) = opener::open(path) {
        warnings.push(
            Severity::Warning,
            msg::notice::config_open_failed::title(catalog),
            messages::os_cause(&err),
            now,
        );
    }
}

#[cfg(test)]
mod ensure_config_file_exists_tests {
    use super::*;

    fn scratch_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "porecatu-ui-test-{}-{}-{name}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn missing_file_is_created_from_the_embedded_example() {
        let path = scratch_path("missing.toml");
        assert!(!path.exists());
        ensure_config_file_exists(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert_eq!(written, EXAMPLE_CONFIG_TOML);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn existing_file_is_left_untouched() {
        let path = scratch_path("existing.toml");
        std::fs::write(&path, "conteúdo do usuário, não o exemplo").unwrap();
        ensure_config_file_exists(&path).unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "conteúdo do usuário, não o exemplo");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn missing_parent_directory_is_created() {
        let path = scratch_path("nested").join("porecatu.toml");
        ensure_config_file_exists(&path).unwrap();
        assert!(path.exists());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn built_in_theme_files_are_written_beside_the_config() {
        let dir = scratch_path("themes");
        let path = dir.join("porecatu.toml");
        ensure_config_file_exists(&path).unwrap();
        for (file_name, text) in porecatu_config::BUILT_IN_THEME_FILES {
            assert_eq!(std::fs::read_to_string(dir.join(file_name)).unwrap(), text);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn existing_theme_file_is_left_untouched() {
        let dir = scratch_path("theme-kept");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("thm_default.toml"), "meu tema").unwrap();
        ensure_config_file_exists(&dir.join("porecatu.toml")).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("thm_default.toml")).unwrap(),
            "meu tema"
        );
        assert!(dir.join("thm_default_light.toml").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Como `App::open_window_from_session` posiciona a janela (ADR-0054 §6):
/// `Saved` é o comportamento de hoje (arranque, RF-3.11) -- geometria e
/// monitor gravados. `CascadeFrom` é a sessão nomeada (RF-14.12): tamanho
/// gravado, posição em cascata a partir da janela de onde o gesto partiu,
/// grampeada no monitor dela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowPlacement {
    Saved,
    /// `App::restore_named_session` (always `Some`) and
    /// `App::restore_named_session_remote` (`None` when no terminal window
    /// exists, ADR-0113 §3: the saved size, the position left to the OS).
    CascadeFrom(Option<WindowId>),
}

/// ADR-0113 §3: whether a window born by `App::open_window_from_session`
/// takes the focus of the OS. `Focus` is today's behaviour (startup and the
/// sessions popover); `Background` is the phone's: the window appears
/// without activation (`with_active(false)`, which makes winit show it with
/// `SW_SHOWNOACTIVATE` on Windows) and goes to the **back** of the focus
/// order, where a window nobody focused belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowActivation {
    Focus,
    Background,
}

/// Why a named session could not be read for a restore (ADR-0113 §3, step
/// 1). Carries what the desktop notice needs; the phone only needs to know
/// it failed (`session-unreadable`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RestoreFailure {
    /// The file was corrupt and was moved aside to this path.
    Corrupt(PathBuf),
    /// Saved by a newer version of the app; the file stays as it was.
    NewerSchema { found: u32, supported: u32 },
    /// Anything else: unreadable, missing, or not exactly one window.
    Unreadable,
}

/// ADR-0113 §3, step 1: reads the one window of a named session. The
/// `.corrupt` quarantine happens inside `load_named`, as before.
fn load_named_window(file: &Path) -> Result<porecatu_session::WindowV1, RestoreFailure> {
    let porecatu_session::LoadOutcome { session, notices } =
        porecatu_session::named::load_named(file);
    if let Some(mut session) = session
        && session.windows.len() == 1
    {
        return Ok(session.windows.swap_remove(0));
    }
    Err(match notices.into_iter().next() {
        Some(porecatu_session::Notice::Corrupt(path)) => RestoreFailure::Corrupt(path),
        Some(porecatu_session::Notice::NewerSchema { found, supported }) => {
            RestoreFailure::NewerSchema { found, supported }
        }
        None => RestoreFailure::Unreadable,
    })
}

/// Uma superfície do app que desenha um quadro: janela de terminal ou a de
/// configurações. É o que `App::for_each_surface` entrega, e só tem as
/// operações que as duas têm em comum -- o que é de uma só fica fora.
enum Surface<'a> {
    Terminal(&'a mut WindowState),
    Settings(&'a mut SettingsWindow),
}

impl Surface<'_> {
    fn request_redraw(&self) {
        match self {
            Surface::Terminal(state) => state.window.request_redraw(),
            Surface::Settings(settings) => settings.request_redraw(),
        }
    }

    /// Troca de idioma (ADR-0056 §9): duas janelas, um catálogo.
    fn set_catalog(&mut self, catalog: &Arc<Catalog>) {
        match self {
            Surface::Terminal(state) => state.catalog = Arc::clone(catalog),
            Surface::Settings(settings) => settings.set_catalog(catalog),
        }
    }
}

/// O que `WindowState::handle_tab_action_key` não pode resolver sozinho --
/// `window.new`/`window.close` (ADR-0015) tocam outras janelas, então
/// precisam voltar pra `App`. `WindowEmptied` é o mesmo caso: fechar a
/// última aba sem grupo nenhum e sem aba solta nenhuma sobrando fecha a
/// janela sozinha (pedido do usuário) -- `close_window_unconditionally`
/// só `App` tem.
enum ActionOutcome {
    Handled,
    OpenWindow,
    CloseWindowRequested,
    WindowEmptied,
    /// `config.reload` (ADR-0003, F4 etapa 5): o `Arc<Config>` e o watcher
    /// são do processo, não da janela -- só `App` sabe relê-lo.
    ReloadConfig,
    /// `settings.open` (RF-16.1, ADR-0059 §6): a janela de configurações é
    /// do processo, não de uma janela de terminal -- e o caminho do arquivo
    /// só `App` tem. Também é o que a engrenagem dispara.
    OpenSettings,
    /// `font.increase`/`decrease`/`reset` (RF-5.9, F4 etapa 6): a métrica
    /// de célula é do processo (ADR-0015), então só `App` recalcula e
    /// redimensiona todos os PTYs.
    Zoom(Zoom),
    /// `theme.cycle` (RF-5.21, F4 etapa 6): o ciclo é do processo
    /// (ADR-0031 §4), não da janela.
    CycleTheme,
    /// `session.save_named`/`session.open_list` (ADR-0054 §7, ADR-0055
    /// §3, PRD-014). `edit_name = true` para `save_named` (campo de nome
    /// já em foco, RF-14.2); `false` para `open_list` (primeira linha
    /// realçada, RF-14.7).
    OpenSessionPicker {
        edit_name: bool,
    },
    /// `ssh.reconnect` (ADR-0076 §5): o ciclo de reconexão é do processo, não
    /// da janela.
    SshReconnect,
    /// `tab.toggle_pin` (ADR-0086 §7): a lista de fixadas e o `pinned.json`
    /// são do processo, não da janela.
    TogglePin,
    /// `tab.move_left`/`tab.move_right` com uma fixada ativa mudaram a ordem
    /// da zona: a lista do processo precisa seguir e ser gravada (RF-21.11,
    /// ADR-0086 §3).
    PinnedReordered,
    /// `tab.move_to_window`/`group.move_to_window` (PRD-022 RF-22.24): the
    /// rows of the popover are the other windows, which only `App` sees.
    OpenMoveToWindow {
        group: bool,
    },
    /// `task_manager.toggle` (PRD-024 RF-24.1, ADR-0095 §8): the task manager
    /// and the process sampler belong to the process/`App` (ADR-0093 §4,
    /// ADR-0095 §2), not to the window state that resolves the key.
    ToggleTaskManager,
    /// `remote.*` (PRD-025 RF-25.15, ADR-0107 §7): remote access belongs to
    /// the process/`App`, not to the window state that resolves the key.
    Remote(RemoteAction),
    Unhandled,
}

/// The three `remote.*` actions (ADR-0107 §7), all aimed at the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemoteAction {
    Toggle,
    Pair,
    DisconnectAll,
}

/// As três ações de zoom (RF-5.9) -- `font.increase`/`decrease`/`reset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zoom {
    Increase,
    Decrease,
    Reset,
}

/// Resultado de fechar uma aba por um caminho que pode ou não precisar de
/// confirmação (RF-1.6: tela alternativa ou reporte de mouse ligado pede
/// diálogo antes). `Closed { window_empty }` usa o mesmo contrato de
/// `WindowState::close_tab_unconditionally`: `true` quando não sobrou
/// grupo nenhum nem aba solta nenhuma, e quem chama fecha a janela.
#[allow(clippy::large_enum_variant)] // the outcome is built and consumed at once, never stored
enum TabCloseOutcome {
    Dialog(ConfirmDialog),
    Closed { window_empty: bool },
}

/// O que `WindowState::handle_group_editor_key` não pode resolver sozinho:
/// `Enter` na lista de ações pode disparar `group.new_tab` (precisa de
/// `cell_metrics`/`proxy`, que só `App` tem) -- as outras duas ações da
/// lista (`ToggleCollapse`/`Dissolve`) e as duas do campo/faixa
/// (`Rename`/`SetColor`) já se resolvem dentro do método.
enum GroupEditorOutcome {
    None,
    Action(GroupId, GroupAction),
}

/// O que `WindowState::handle_bar_click` não pode resolver sozinho: o
/// botão "+" de um grupo (pedido do usuário, fora da espec.) pede
/// `open_tab`, que precisa de `cell_metrics`/`proxy`/`startup_directory`
/// -- só `App` tem.
enum NewTabRequest {
    None,
    InGroup(GroupId),
    /// "+" ao fim da trilha, fora de qualquer wrapper.
    Ungrouped,
    /// Secondary click on a `+`: the profile menu hangs from `anchor` (window
    /// coordinates). `App` builds the rows, which need the config and keymap.
    OpenProfileMenu {
        target: ProfileMenuTarget,
        anchor: Rect,
    },
}

/// Onde uma aba nova nasce. As três origens querem coisas diferentes:
/// seguir a aba ativa levaria a aba nova para dentro do grupo dela, que é
/// certo para `tab.new` e errado para os dois botões da trilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NewTabTarget {
    /// `tab.new`/`window.new` (RF-1.1, ADR-0020 §1): o grupo da aba ativa.
    ActiveGroup,
    /// `group.new_tab` (RF-2.8/RF-2.22): fim de um grupo específico -- o
    /// "+" que fica dentro do wrapper do grupo.
    Group(GroupId),
    /// "+" ao fim da trilha: fim da barra, fora de qualquer grupo
    /// explícito.
    Ungrouped,
}

/// O botão ou item de overlay que um press esquerdo pode armar (ADR-0081).
/// Cada variante guarda o que identifica o alvo, para o release conferir que
/// o cursor ainda está sobre o mesmo. Campo de texto e clique fora não estão
/// aqui: agem no press.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OverlayTarget {
    Dialog(DialogButton),
    /// A caixa "Lembrar" do diálogo de segredo.
    DialogRemember,
    ContextMenu(usize),
    GroupMenu(usize),
    ProfileMenu(usize),
    TerminalMenu(usize),
    /// An item of the right-click menu of a text field (ADR-0115 §7).
    FieldMenu(usize),
    /// An item of the row menu of the task manager (PRD-024).
    TaskMenu(usize),
    /// Um swatch ou uma ação do editor de grupo (nunca o campo de nome).
    GroupEditor(overlay::GroupEditorHit),
    MoveToGroup(usize),
    /// A row of the "Move to window..." popover (PRD-022 RF-22.21).
    MoveToWindow(usize),
    /// Item de salvar (navegando), linha ou `X` do popover de sessões.
    Session(overlay::SessionPickerHit),
    /// A "Disconnect" or one of the two items of the popover of the connected
    /// devices (PRD-025 RF-25.13).
    Devices(devices_popover::DevicesTarget),
    WarningClose(usize),
    /// Fechar, regex, anterior ou próximo da barra de busca.
    Search(SearchBarHit),
    /// O indicador ahead/behind da barra de status.
    GitIndicator,
}

/// Estado por janela (ADR-0015: "um `Workspace` independente por janela").
/// `App` guarda um `HashMap<WindowId, WindowState>`; o que não varia por
/// janela (GPU do processo, diretório de início, métricas de célula --
/// DPI-independentes em pixels lógicos) fica em `App`.
struct WindowState {
    window: Arc<Window>,
    window_surface: WindowSurface,
    /// Pixels físicos por pixel lógico (`window.scale_factor()`). A grade,
    /// a barra de abas e o `Frame` trabalham em lógico; só `WindowSurface`
    /// converte para físico, no único ponto que o ADR-0018 permite.
    scale: f32,
    logical_width: f32,
    logical_height: f32,
    workspace: Workspace,
    /// ADR-0053 §6: mapa por `(TabId, PaneId)` -- `PaneId` só é único
    /// **dentro** da árvore de uma aba (RF-6.25, doc de `id.rs`), então
    /// duas abas diferentes têm cada uma um painel `PaneId(0)`. Um mapa por
    /// `PaneId` puro, cobrindo a janela inteira, colidia as duas: fechar
    /// uma aba removia o runtime que na prática era compartilhado com
    /// outra. Chave composta é o escopo de unicidade correto.
    panes: HashMap<(TabId, PaneId), PaneRuntime>,
    /// ADR-0121: confirmações de encerramento dos painéis que esta janela já
    /// fechou e que ainda não chegaram. Fechar a janela espera por elas junto
    /// com as dos painéis vivos: sem isso, fechar a última aba encerrava o
    /// app antes de a thread de observação matar a árvore do painel, e no
    /// Unix (sem Job Object) os processos destacados sobreviviam.
    closing: Vec<porecatu_term::ShutdownWait>,
    /// RF-1.18: a tab was just opened and activated, or the window changed
    /// size, and the track scrolls to the active tab on the next frame.
    /// `open_tab` and `resize_to` have no `GpuContext` to measure the
    /// track; `redraw` has. Without this a tab born next to an active tab at
    /// the right edge of the view stayed out of it (found on Linux).
    reveal_active_pending: bool,
    /// Estado corrente dos modificadores, mantido via `ModifiersChanged`
    /// -- o `KeyEvent` do `winit` não carrega isso junto.
    modifiers: Modifiers,
    /// Última posição conhecida do cursor, em pixels físicos -- `winit` só
    /// manda a posição em `CursorMoved`, não em `MouseInput`.
    cursor_position: (f64, f64),
    /// Botão pressionado no momento, se algum -- decide se `CursorMoved`
    /// é arraste (estende seleção / reporta modo 1002) ou movimento livre.
    mouse_button_down: Option<MouseButton>,
    /// Botão de janela (ADR-0027) sob o press esquerdo: o press só arma, e
    /// o release sobre o mesmo botão é que dispara
    /// (`tab_bar::window_button_release`).
    pressed_window_button: Option<tab_bar::WindowButtonHit>,
    /// Botão de aparelhos/sessões/configurações armado pelo press; dispara no
    /// release.
    pressed_zone_button: Option<tab_bar::ZoneButtonHit>,
    // "+" (de grupo ou de aba solta) ou botão de fechar de aba armado pelo
    // press: a ação só dispara no release sobre o mesmo botão, como nos
    // botões de sessões/configurações.
    pressed_bar_button: Option<tab_bar::TabBarHit>,
    /// O botão ou item de overlay sob o press esquerdo (ADR-0081): o press só
    /// arma, e o release sobre o mesmo alvo é que age.
    armed_overlay: Option<OverlayTarget>,
    /// O press foi de um overlay (armou ou fechou/focou): o release
    /// correspondente não chega ao terminal.
    overlay_press_consumed: bool,
    /// The arrow is already showing over this window while the settings screen
    /// blocks it (ADR-0124): set once by `show_blocked_cursor`, cleared when the
    /// screen opens or closes (`set_terminal_windows_enabled`).
    blocked_cursor_shown: bool,
    click_tracker: ClickTracker,
    /// Modo de captura do ADR-0008 passo 1 -- rename inline (RF-1.8).
    rename: RenameState,
    /// Deslocamento horizontal da trilha (espec §2.18) -- saturado a cada
    /// redraw por `tab_bar::overflow_state`, nunca lido cru fora dali.
    scroll_offset: f32,
    /// A rolagem da trilha como o último `tab_bar::overflow_state` a deixou
    /// (ADR-0118): se há botões de rolagem e se cada um tem para onde rolar.
    /// Só o `update_overflow` escreve; hover, clique e tooltip leem.
    bar_overflow: tab_bar::Overflow,
    /// Arraste de reordenação em andamento (espec §2.19), se algum.
    drag: Drag,
    /// The **other** selected tabs a tab drag carries along (RF-22.17,
    /// ADR-0091 §6), in the visual order of the track, the grabbed tab (the
    /// one in `drag`) not included. Empty is the drag of one tab alone. Set
    /// whenever `Drag::TabPressed` is armed, and emptied whenever `drag` goes
    /// back to `Idle` (`finish_drag`, `Esc`).
    drag_block: Vec<TabId>,
    /// A drag from **another** window has the cursor over the bar of this one
    /// (ADR-0091 §3): what it carries, the cursor in this window's logical
    /// coordinates, and the target the last redraw resolved. Written and
    /// cleared only by `App` (`cross_drag_moved`, `cancel_cross_drag`).
    incoming: Option<IncomingDrag>,
    /// On the **origin**: the ghost is over the bar of another window, so this
    /// bar draws only the hole of what is being dragged (ADR-0091 §3).
    drag_elsewhere: bool,
    /// Relógio de animação (ADR-0022) -- reflui da trilha ao colapsar/
    /// expandir (`.15s`, `toggle_group_collapse`) e ao formar grupo
    /// (RF-2.5, `.18s`, `action_group_create`).
    animations: AnimationClock,
    /// ADR-0110: the mask over this window while the settings screen blocks
    /// it (ADR-0064), synced at each redraw.
    modal_mask: modal_mask::ModalMask,
    /// Hover/tooltip do ADR-0019 -- RF-1.10, título truncado da aba.
    hover: Hover,
    /// Aviso do app (ADR-0014 canal 1, RF-10.15/RF-10.16).
    warnings: WarningStack,
    /// Diálogo de confirmação em andamento (ADR-0014, RF-10.18), no máximo
    /// um por janela -- "modal é por janela, não por app".
    dialog: Option<ConfirmDialog>,
    /// O campo mascarado do diálogo de segredo (ADR-0075 §2): o único pedaço
    /// dele que não é dado puro (`ConfirmDialog` é `Clone`). Existe **só**
    /// enquanto `dialog` é um `DialogAction::Secret`; cai (e é zerado) com ele.
    secret_field: Option<masked_field::MaskedFieldState>,
    /// Menu de contexto de aba em andamento (ADR-0014 §2.16, RF-10.19).
    context_menu: Option<ContextMenu>,
    /// Menu de contexto de grupo (RF-2.22, ADR-0023) -- mutuamente
    /// exclusivo com `context_menu`/`group_editor`/`move_to_group`
    /// (`close_all_popovers`).
    group_context_menu: Option<GroupContextMenu>,
    /// Profile menu (ADR-0070 §6): the context menu anchored on a `+`.
    profile_menu: Option<ProfileMenu>,
    /// The panes' tab badges need recomputing (ADR-0070 §7): after a spawn, a
    /// restore (starts `true`) or a config reload.
    profile_badges_dirty: bool,
    /// Perguntas de um backend que esperam o usuário chegar ao painel
    /// (ADR-0075 §4).
    pending_prompts: prompt_queue::PendingPrompts,
    /// Avisos do app que esperam o usuário chegar ao painel: o que antes era
    /// nota no grid do terminal virou diálogo modal.
    notices: notice_queue::PendingNotices,
    /// Avisos vivos que o usuário fechou: não reabrem a cada atualização
    /// (a reconexão atualiza a cada tentativa), só no estado final.
    dismissed_notices: Vec<dialog::NoticeSlot>,
    /// Menu de contexto do terminal (PRD-011 RF-11.14, ADR-0042 §9) --
    /// mesma exclusão mútua de `close_all_popovers`.
    terminal_context_menu: Option<TerminalContextMenu>,
    /// Right-click menu of a text field of this window (ADR-0115 §7,
    /// RF-10.31): the fourth context menu, wired like the terminal one. Its
    /// target is only a name (`MainField`), resolved to the live field at
    /// every use, so it never outlives the surface that owns the field
    /// (`app_field_menu`).
    field_context_menu: Option<FieldContextMenu<app_field_menu::MainField>>,
    /// Editor de grupo (ADR-0023), o quinto widget de chrome.
    group_editor: Option<GroupEditor>,
    /// Popover de destino do `tab.move_to_group` (RF-2.20, ADR-0023 §4).
    move_to_group: Option<MoveToGroupPopover>,
    /// Popover "Mover para janela..." (PRD-022 RF-22.21, ADR-0090 §6) with
    /// what it moves, decided when it opened. Same mutual exclusion of
    /// `close_all_popovers`.
    move_to_window: Option<MoveToWindowState>,
    /// Popover de sessões nomeadas (PRD-014, ADR-0054, ADR-0055), sétimo
    /// widget de chrome -- mesma exclusão mútua de `close_all_popovers`.
    session_picker: Option<SessionPicker>,
    /// The phones with an open session (PRD-025 RF-25.12): a copy of
    /// `RemoteState::clients` that `App` keeps current (`sync_connected_devices`),
    /// because the window does not know the remote access. Non-empty is "the
    /// button of the connected devices exists" -- the **one** answer every
    /// geometry call of the bar takes ([`WindowState::devices_button`]).
    connected_devices: Vec<DeviceEntry>,
    /// The names of the phones viewing each tab of this window, in the order
    /// they arrived (PRD-025 RF-25.30, ADR-0112 §1): `App` projects it from
    /// `RemoteState` the way it does `connected_devices`, because the window
    /// does not know the remote access. Empty by default; a tab with no entry
    /// (or an empty list) is viewed by nobody. Read by the painting, the
    /// tooltip and the accessibility tree; never saved.
    remote_viewers: HashMap<TabId, Vec<String>>,
    /// The popover of the connected-devices button (ADR-0108 section 4); the
    /// same mutual exclusion of `close_all_popovers`. Closes by itself when
    /// the last device goes (`set_connected_devices`).
    devices_popover: Option<DevicesPopover>,
    /// Último clique numa pílula, pra detectar o duplo clique do RF-2.22 --
    /// mesmo padrão de `input::ClickTracker`, mas escopado à pílula (que
    /// não passa pelo roteamento de mouse do terminal).
    last_pill_click: Option<(GroupId, Instant)>,
    /// Seleção múltipla da barra (ADR-0021) -- efêmera como `rename`,
    /// `drag` e `hover`, ao lado dos quais fica; não persistida.
    selection: Selection,
    /// Último clique na drag region da barra (ADR-0027), pra detectar o
    /// duplo clique que maximiza/restaura -- mesmo padrão de
    /// `last_pill_click`, mas sem `GroupId`: a drag region não tem alvo,
    /// só posição no tempo. Resolvido no *press*, não no *release* --
    /// `Window::drag_window()` entrega o gesto ao loop modal não-client
    /// do SO assim que chamado, sem garantia de vermos o
    /// `MouseInput::Released` de volta depois.
    last_titlebar_click: Option<Instant>,
    /// `WindowEvent::Focused` -- RF-5.24 (`unfocused_hollow`): o cursor sai
    /// vazado quando a janela não tem foco. `true` no nascimento: `winit`
    /// não garante um `Focused(true)` inicial em toda plataforma, e a
    /// janela recém-criada tipicamente já nasce em primeiro plano.
    focused: bool,
    /// Fase do piscar do cursor do painel focado (RF-5.22 `blink`).
    cursor_blink: cursor_blink::CursorBlink,
    /// RF-3.2 (ADR-0036): `true` quando alguma mudança estrutural desta
    /// janela ainda não entrou no debounce de gravação da sessão (`App::
    /// session`). Drenado a cada volta do event loop em
    /// `schedule_next_wake` -- nunca lido fora dali. `App` decide se
    /// aquilo vira de fato um agendamento (RF-3.6, `enabled = false`
    /// nunca marca dirty no scheduler); esta janela só registra o fato.
    session_dirty: bool,
    /// Última geometria (e monitor) vista com a janela exibida, para a
    /// sessão não gravar a de janela minimizada -- ver
    /// [`session_writer::session_placement`]. Atualizada em `Moved`/
    /// `Resized`, só fora do estado minimizado.
    last_shown_placement: Option<session_writer::Placement>,
    /// Last size seen with the window neither minimized, maximized nor
    /// fullscreen (PRD-022 decision 4): what a window detached from a
    /// maximized one opens with. `None` until a normal size is seen.
    last_normal_size: Option<winit::dpi::PhysicalSize<u32>>,
    /// Quadros extras a desenhar depois de reconfigurar a surface. No
    /// Windows o primeiro present depois de `configure` pode não chegar à
    /// tela (mesma causa do `settle_frames` da janela de configurações):
    /// restaurar uma janela minimizada a deixava preta até o mouse passar
    /// por cima. O render é damage-driven, então nada pede o segundo sozinho.
    settle_frames: u8,
    /// PRD-025 (ADR-0105 section 3): the panes whose grid size was just
    /// handed to `Terminal::resize`. A size change is a change of the screen
    /// the phone mirrors, but `WindowState` does not know the remote access:
    /// `App` drains this on every turn of the event loop
    /// (`App::drain_remote_resizes`) and marks the subscribed ones dirty.
    remote_resized: Vec<(TabId, PaneId)>,
    /// Barra de busca (ADR-0041), o sexto widget de chrome -- estado
    /// efêmero de janela, amarrado à aba em que foi aberta (mesma
    /// classificação de `selection`, ADR-0041 §8). `redraw` fecha sozinha
    /// se a aba ativa mudar.
    search: Option<search_bar::SearchBarState>,
    /// ADR-0095 §1: `Some` = the content area shows the task manager instead
    /// of the active tab's panes. A window mode: never saved (RF-24.6), so
    /// every constructor starts it `None` (startup, new window, named-session
    /// window and detached window all open on the terminal).
    task_manager: Option<task_manager::TaskManagerView>,
    /// ADR-0095 §1: the chart history of this window. Survives closing the
    /// mode (RF-24.12) and goes away with the window.
    task_manager_history: task_manager::TaskManagerHistory,
    /// ADR-0095 §2: set by a click that activates a tab of the bar or a
    /// pinned box -- even one that is already active, the one case the
    /// "active tab changed" check cannot see. Taken (cleared) at the end of
    /// every window event by `App::task_manager_guard_end`.
    task_manager_tab_click: bool,
    /// Cache da branch do repositório da aba ativa (ADR-0049). `RefCell`
    /// porque `status_bar_content` toma `&self` -- a alternativa seria
    /// `&mut self` num caminho que só lê estado, e propagá-lo até o
    /// `redraw` por causa de um `stat`.
    git: std::cell::RefCell<git::GitInfo>,
    /// Adaptador de acessibilidade (ADR-0043 §1) -- um por janela, sempre
    /// presente (não `Option`: a construção não falha, só exige a janela
    /// ainda invisível, garantido por `create_window_with_attributes`).
    /// `update_if_active` só chama a função de montagem da árvore quando
    /// há cliente de leitor de tela de fato conectado -- sem isso, custo
    /// zero (§3).
    access_adapter: accesskit_winit::Adapter,
    /// PRD-000/etapa 6 da F6: `Instant` do último `KeyboardInput` pressionado
    /// nesta janela, atrás de `PORECATU_TRACE` -- `redraw` consome e reporta
    /// o intervalo até a submissão do frame ("latência de tecla até
    /// pixel"). `None` sempre que a variável não está setada (`dispatch_
    /// keyboard_input` só escreve aqui depois de conferir `trace::enabled`).
    key_trace_pending: Option<Instant>,
    /// ADR-0050: `true` quando a janela estava maximizada ao entrar em
    /// tela cheia -- no Windows, pedir fullscreen borderless sem antes
    /// desmaximizar deixa o estilo `WS_MAXIMIZE` vivo, que briga com o
    /// `SetWindowPos` do `winit` (a taskbar acha que a janela foi pra tela
    /// cheia, o retângulo não muda de verdade). Restaura a maximização ao
    /// sair, em vez de devolver uma janela "restaurada" que o usuário não
    /// pediu.
    fullscreen_restore_maximized: bool,
    /// O mesmo `Arc<Catalog>` do processo (`App::catalog`), para os métodos
    /// da janela que empilham aviso ou escrevem nota sem ter o `App` à mão.
    /// Uma troca de idioma atualiza toda janela junto com o `App`
    /// (`App::apply_language_reload`).
    catalog: Arc<Catalog>,
}

/// Reduz o fim de uma sessão ao que o tratamento de hoje entende: se fecha
/// o painel (`true`) ou o deixa aberto com nota, e o código dessa nota.
/// Só `Exited` é produzido por enquanto; as outras razões (SSH, ADR-0071
/// §3) recebem o tratamento de saída com código ≠ 0 -- painel aberto, com
/// nota -- até quem as produz definir o seu.
fn exit_outcome(reason: &EndReason) -> (bool, u32) {
    match reason {
        EndReason::Exited { success, code } => (*success, *code),
        // ADR-0071 §3: o servidor encerrou com código 0 e sem sinal -- é o
        // `exit` de sempre, e o painel fecha. Com código ≠ 0, com sinal, ou
        // sem nenhum dos dois, fica aberto com a nota.
        EndReason::RemoteEnded {
            code: Some(0),
            signal: None,
        } => (true, 0),
        // Um sinal com código 0 (ou nenhum código) não é saída limpa: o
        // painel marca ≠ 0 para nunca parecer um `exit` bem-sucedido.
        EndReason::RemoteEnded { code, .. } => (false, code.filter(|code| *code != 0).unwrap_or(1)),
        // `Lost` e `Failed` não são saída de processo nenhuma: a aba fica
        // aberta com a nota da causa. Uma conexão que caiu sozinha nunca chega
        // aqui: é do ciclo de reconexão (`app_reconnect.rs`, ADR-0076), que só
        // devolve o painel a este caminho ao desistir.
        EndReason::Lost { .. } | EndReason::Failed { .. } => (false, 1),
    }
}

/// RF-1.9: the text typed as a tab title, trimmed; blank clears the custom
/// title (`None`, back to the automatic one). The inline rename and the remote
/// `rename-tab` share it.
fn normalized_title(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// O `cwd` local de um painel: o dele, a menos que seja SSH -- o diretório de
/// um servidor nunca é um diretório desta máquina (RF-20.22).
fn local_cwd(remote: bool, tab_cwd: Option<&PathBuf>) -> Option<PathBuf> {
    if remote { None } else { tab_cwd.cloned() }
}

/// O `cwd` herdado por `tab.new`/`window.new` (ADR-0017 item 1): o local da aba
/// ativa e, sem ele, o `startup_directory` -- que é também o que uma aba SSH
/// dá, por não ter diretório local (RF-20.22).
fn inherited_cwd(local: Option<PathBuf>, startup_directory: &Option<PathBuf>) -> Option<PathBuf> {
    local.or_else(|| startup_directory.clone())
}

/// A nota que abre um painel SSH: a de conectando, ou -- num painel restaurado
/// que espera o gesto (RF-20.33) -- a que diz como conectar.
fn ssh_start_note(catalog: &Catalog, dormant: bool, host: &str, name: &str) -> String {
    if dormant {
        messages::ssh_dormant_note(catalog, name)
    } else {
        messages::ssh_connecting_note(catalog, host)
    }
}

/// RF-20.25, ADR-0034, ADR-0071 §6: o que o `Terminal` diz estar vivo conta
/// como "tem algo a perder" para a confirmação de fechamento -- processo extra
/// no PTY **e** conexão SSH aberta, **do canal deste painel**. `Idle` é o
/// painel local só com o shell, o SSH já encerrado e o dormente.
fn liveness_needs_confirmation(liveness: Liveness) -> bool {
    match liveness {
        Liveness::Idle => false,
        Liveness::ExtraProcesses | Liveness::OpenConnection => true,
    }
}

/// RF-1.6 (ADR-0017, ADR-0034): decide se `tab.close`/o botão de fechar
/// devem confirmar antes de fechar -- dois sinais em OU, ambos atrás da
/// config `confirm_close_with_process`. Função livre e pura (sem
/// `Terminal`/`WindowState`), testável isoladamente nos quatro
/// quadrantes de `TermModes`/`has_extra_processes`.
fn should_confirm_tab_close(
    confirm_close_with_process: bool,
    modes: TermModes,
    has_extra_processes: bool,
) -> bool {
    confirm_close_with_process
        && (modes.alt_screen
            || modes.mouse_reporting != MouseReporting::None
            || has_extra_processes)
}

/// ADR-0053 §10: fechar a aba pergunta se **qualquer** painel dela tem algo a
/// perder. Cada painel entra com o que o `Terminal` dele diz -- e `Liveness`
/// é **por canal** (ADR-0071 §6): dois painéis na mesma conexão, um com o
/// shell remoto já encerrado, e só o outro pesa.
fn any_pane_needs_confirmation(
    confirm_close_with_process: bool,
    panes: impl IntoIterator<Item = (TermModes, Liveness)>,
) -> bool {
    panes.into_iter().any(|(modes, liveness)| {
        should_confirm_tab_close(
            confirm_close_with_process,
            modes,
            liveness_needs_confirmation(liveness),
        )
    })
}

/// ADR-0034 §6, ADR-0037 §3: decide se `window.close`/`app.quit` devem
/// confirmar. `significant_tab_count` já vem contado sem aba `NotStarted`
/// (`request_close_window` conta `state.panes`, o mapa de `PaneRuntime`) --
/// função livre e pura, testável sem `WindowState`. ADR-0053 §10: com o
/// mapa virando de painéis, esse `len()` conta painéis, não abas, e
/// continua sendo a pergunta certa ("quantos terminais vivos há nesta
/// janela") só porque toda aba tem exatamente um painel até a etapa 4
/// ligar o gesto de split -- registrado aqui de propósito, para não
/// repetir a dívida que a F5 já pagou uma vez com `tabs.len()`.
fn window_close_needs_confirmation(significant_tab_count: usize, any_tab_busy: bool) -> bool {
    significant_tab_count > 1 || any_tab_busy
}

/// RF-3.14/RF-3.16 (ADR-0036 §5): texto do aviso de recuperação de sessão
/// (canal 1, ADR-0014) para cada `Notice` que `porecatu_session::load`
/// pode devolver -- puro, sem `WindowState`, só a tradução de dado para
/// texto.
fn session_notice_text(catalog: &Catalog, notice: &porecatu_session::Notice) -> (String, String) {
    match notice {
        porecatu_session::Notice::Corrupt(path) => (
            msg::notice::session_corrupt::title(catalog),
            msg::notice::session_corrupt::body(catalog, path.display()),
        ),
        porecatu_session::Notice::NewerSchema { found, supported } => (
            msg::notice::session_newer::title(catalog),
            msg::notice::session_newer::body(catalog, found, supported),
        ),
    }
}

#[cfg(test)]
mod session_notice_text_tests {
    use super::*;

    #[test]
    fn corrupt_notice_names_the_preserved_path() {
        let notice = porecatu_session::Notice::Corrupt("session.json.corrupt".into());
        let (title, body) = session_notice_text(&messages::test_support::pt_br(), &notice);
        assert_eq!(title, "Sessão anterior corrompida");
        assert!(body.contains("session.json.corrupt"));
        let (title, body) = session_notice_text(&messages::test_support::en_us(), &notice);
        assert_eq!(title, "Previous session corrupted");
        assert!(body.contains("session.json.corrupt"));
    }

    #[test]
    fn newer_schema_notice_names_both_versions() {
        let notice = porecatu_session::Notice::NewerSchema {
            found: 99,
            supported: 1,
        };
        let (title, body) = session_notice_text(&messages::test_support::pt_br(), &notice);
        assert_eq!(title, "Sessão de uma versão mais nova");
        assert!(body.contains("99"));
        assert!(body.contains('1'));
        let (title, _) = session_notice_text(&messages::test_support::en_us(), &notice);
        assert_eq!(title, "Session from a newer version");
    }
}

/// RF-14.5/RF-14.17 (ADR-0054 §5, "a pergunta 'já existe?' não é da
/// API"): pura, testável sem `App`/`WindowState` -- `submit_named_session`
/// só interpreta o resultado (abre diálogo, avisa, ou grava direto).
/// `entries` é a lista que o popover já tem na mão (RF-14.18: nunca uma
/// releitura do disco aqui).
#[derive(Debug, Clone, PartialEq)]
enum NameSubmitDecision {
    /// Sem colisão: grava direto.
    Save,
    /// Colisão com uma entrada que pode ser sobrescrita (`Ok` ou
    /// `Unreadable`) -- pede confirmação antes.
    Overwrite(NamedSessionEntry),
    /// Colisão com `NewerSchema` (RF-14.17): nunca sobrescreve, vira
    /// aviso.
    Blocked(NamedSessionEntry),
}

fn decide_named_session_submit(entries: &[NamedSessionEntry], name: &str) -> NameSubmitDecision {
    let target = porecatu_session::named::normalize_name(name);
    match entries
        .iter()
        .find(|entry| porecatu_session::named::normalize_name(&entry.name) == target)
    {
        None => NameSubmitDecision::Save,
        Some(entry) if matches!(entry.status, EntryStatus::NewerSchema { .. }) => {
            NameSubmitDecision::Blocked(entry.clone())
        }
        Some(entry) => NameSubmitDecision::Overwrite(entry.clone()),
    }
}

#[cfg(test)]
mod decide_named_session_submit_tests {
    use super::*;

    fn entry(name: &str, status: EntryStatus) -> NamedSessionEntry {
        NamedSessionEntry {
            name: name.to_string(),
            file: PathBuf::from(format!("{name}.json")),
            saved_at: Some(1),
            status,
        }
    }

    #[test]
    fn no_collision_saves_directly() {
        let entries = vec![entry("infra", EntryStatus::Ok)];
        assert_eq!(
            decide_named_session_submit(&entries, "api"),
            NameSubmitDecision::Save
        );
    }

    #[test]
    fn collision_case_and_space_insensitive_asks_to_overwrite() {
        let entries = vec![entry("Infra", EntryStatus::Ok)];
        assert_eq!(
            decide_named_session_submit(&entries, "  infra  "),
            NameSubmitDecision::Overwrite(entry("Infra", EntryStatus::Ok))
        );
    }

    #[test]
    fn collision_with_unreadable_entry_still_offers_overwrite() {
        let entries = vec![entry("quebrada", EntryStatus::Unreadable)];
        assert_eq!(
            decide_named_session_submit(&entries, "quebrada"),
            NameSubmitDecision::Overwrite(entry("quebrada", EntryStatus::Unreadable))
        );
    }

    #[test]
    fn collision_with_newer_schema_is_blocked_not_overwrite() {
        let entries = vec![entry("futuro", EntryStatus::NewerSchema { found: 99 })];
        assert_eq!(
            decide_named_session_submit(&entries, "futuro"),
            NameSubmitDecision::Blocked(entry("futuro", EntryStatus::NewerSchema { found: 99 }))
        );
    }
}

/// A "garantia de terminal mínimo" de `open_window_from_session`: uma janela
/// restaurada sem nenhuma aba abre uma nova. Conta as fixadas (ADR-0086 §5):
/// `visual_order()` as inclui, então uma janela que só tinha fixadas -- já
/// abertas quando esta pergunta é feita -- não ganha uma aba extra a cada
/// arranque.
fn window_needs_a_minimum_tab(workspace: &porecatu_core::Workspace) -> bool {
    workspace.visual_order().next().is_none()
}

#[cfg(test)]
mod window_needs_a_minimum_tab_tests {
    use super::*;

    #[test]
    fn an_empty_workspace_needs_one() {
        assert!(window_needs_a_minimum_tab(&porecatu_core::Workspace::new()));
    }

    /// ADR-0086 §5: só fixadas, nenhuma na trilha -- não precisa.
    #[test]
    fn a_workspace_with_only_pinned_tabs_does_not() {
        let mut ws = porecatu_core::Workspace::new();
        ws.insert_pinned_tab_with_panes(porecatu_core::PaneTree::new("zsh"), 0);
        assert_eq!(ws.track_order().count(), 0);
        assert!(!window_needs_a_minimum_tab(&ws));
    }

    #[test]
    fn a_workspace_with_a_track_tab_does_not() {
        let mut ws = porecatu_core::Workspace::new();
        ws.append_tab("zsh", None);
        assert!(!window_needs_a_minimum_tab(&ws));
    }
}

#[cfg(test)]
mod pinned_notice_text_tests {
    use super::*;

    #[test]
    fn corrupt_names_the_preserved_file() {
        let notice = pinned::PinnedLoadNotice::Corrupt(PathBuf::from("/state/pinned.json.corrupt"));
        let (title, body) = pinned_notice_text(&messages::test_support::pt_br(), &notice);
        assert!(title.contains("fixadas"), "{title}");
        assert!(body.contains("pinned.json.corrupt"), "{body}");
        let (title, _) = pinned_notice_text(&messages::test_support::en_us(), &notice);
        assert!(title.contains("Pinned"), "{title}");
    }

    #[test]
    fn newer_schema_says_both_versions() {
        let notice = pinned::PinnedLoadNotice::NewerSchema {
            found: 7,
            supported: 1,
        };
        let (_, body) = pinned_notice_text(&messages::test_support::pt_br(), &notice);
        assert!(body.contains('7') && body.contains('1'), "{body}");
    }
}

#[cfg(test)]
mod window_close_needs_confirmation_tests {
    use super::*;

    #[test]
    fn single_quiet_tab_never_confirms() {
        assert!(!window_close_needs_confirmation(1, false));
    }

    /// ADR-0037 §3: janela só com abas `NotStarted` tem contagem
    /// significativa zero -- não confirma por "mais de uma aba", mesmo
    /// que o `Workspace` tenha dez.
    #[test]
    fn zero_significant_tabs_never_confirms_by_count() {
        assert!(!window_close_needs_confirmation(0, false));
    }

    #[test]
    fn more_than_one_significant_tab_confirms() {
        assert!(window_close_needs_confirmation(2, false));
    }

    #[test]
    fn a_single_busy_tab_confirms() {
        assert!(window_close_needs_confirmation(1, true));
    }
}

/// RF-3.1 (ADR-0039 §4): três desligamentos independentes decidem se vale
/// a pena procurar o gatilho -- dispensa definitiva, convite já escolhido
/// nesta execução ("uma vez"), ou a config desligando antes de qualquer
/// detecção. Função livre e pura, testável sem `App`.
fn shell_integration_invite_eligible(
    dismissed: bool,
    claimed: bool,
    suggest_enabled: bool,
) -> bool {
    suggest_enabled && !dismissed && !claimed
}

/// RF-3.1 (ADR-0038 §5, ADR-0039 §2): gatilho fora do Windows. Uma aba
/// que já recebeu OSC 7 nunca dispara, mesmo que o fallback (que quem
/// chama já pode ter consultado) diga outra coisa -- o sinal de verdade é
/// `received_osc7`, não o valor do fallback em si. Sem OSC 7, um
/// fallback que devolve um `cwd` diferente do de spawn prova que o
/// diretório mudou e o app só soube pelo caminho caro.
fn fallback_reveals_missing_osc7(
    received_osc7: bool,
    fallback: Option<&std::path::Path>,
    spawn_cwd: Option<&std::path::Path>,
) -> bool {
    !received_osc7 && fallback.is_some_and(|f| Some(f) != spawn_cwd)
}

/// RF-3.1 (ADR-0039 §2), gatilho temporal do Windows: a aba produziu a
/// primeira saída (`first_output_at`, aproximação de "prompt pronto") há
/// `interval` sem nenhum `TermEvent::Cwd`. `None` (shell ainda não
/// desenhou nada) nunca expira -- um shell de startup lento não pode
/// disparar o convite antes de ter tido a chance de emitir OSC 7. Só
/// existe no Windows -- fora dele o gatilho é
/// `fallback_reveals_missing_osc7`, e esta função ficaria sem chamador
/// (`dead_code` do clippy, que só aparece no CI de Linux/macOS).
#[cfg(windows)]
fn windows_invite_timeout_due(
    received_osc7: bool,
    first_output_at: Option<Instant>,
    now: Instant,
    interval: Duration,
) -> bool {
    !received_osc7 && first_output_at.is_some_and(|t| now >= t + interval)
}

/// RF-3.1 (ADR-0039 §1): "não escrever com a tela alternativa ativa" --
/// só essas duas saídas, sem meio-termo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShellIntegrationNoteTiming {
    WriteNow,
    Defer,
}

fn shell_integration_note_timing(alt_screen_active: bool) -> ShellIntegrationNoteTiming {
    if alt_screen_active {
        ShellIntegrationNoteTiming::Defer
    } else {
        ShellIntegrationNoteTiming::WriteNow
    }
}

/// RF-12.12/RF-12.13/RF-12.14 (ADR-0051 §1, ADR-0086 §6): só uma aba
/// `Restored` ou `Pinned`, com o `cwd` gravado ainda existente, é candidata
/// a ter um `.porecatu` procurado -- pura, testável sem `Terminal`/PTY
/// reais. Aba `New` nunca produz candidato aqui, o que garante RF-12.12
/// (aba nova/`cd` não disparam) antes mesmo de
/// `porecatu_config::resolve_project_file` ser chamado. Se a candidata é
/// autorizada pela allowlist ou pela fixada é `SpawnOrigin::project_trust`.
fn project_file_candidate_dir(
    origin: SpawnOrigin,
    cwd_exists: bool,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    (matches!(origin, SpawnOrigin::Restored | SpawnOrigin::Pinned) && cwd_exists)
        .then(|| cwd.map(Path::to_path_buf))
        .flatten()
}

/// ADR-0051 §6: decide se um `PendingProjectCommand` já pode ser escrito.
/// Função livre e pura -- `now` vem de fora, nunca `Instant::now()` daqui,
/// pelo mesmo motivo do `shell_integration_note_timing` acima.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectCommandTiming {
    Wait,
    WriteNow,
    GiveUp,
}

fn project_command_timing(
    pending: &PendingProjectCommand,
    now: Instant,
    alt_screen_active: bool,
) -> ProjectCommandTiming {
    // O teto vence tudo, inclusive tela alternativa: sem ele, uma aba presa
    // em tela alternativa para sempre nunca desiste do pendente.
    if now >= pending.give_up_at {
        return ProjectCommandTiming::GiveUp;
    }
    let Some(last_output_at) = pending.last_output_at else {
        return ProjectCommandTiming::Wait; // o shell nem falou ainda
    };
    if alt_screen_active {
        return ProjectCommandTiming::Wait;
    }
    if now.duration_since(last_output_at) >= PROJECT_COMMAND_QUIET {
        ProjectCommandTiming::WriteNow
    } else {
        ProjectCommandTiming::Wait
    }
}

/// Monta os bytes do script do `.porecatu` para `Terminal::write` (ADR-0051
/// §6, RF-12.8): uma linha por vez, cada uma terminada em `\r` -- o mesmo
/// byte que `input::handle_keyboard_input` manda no Enter, para que o shell
/// veja exatamente o que veria de alguém digitando.
fn project_command_bytes(command: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in command.lines() {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\r');
    }
    bytes
}

/// Aviso informativo do app: o diálogo que substitui a nota no grid.
fn info_dialog(catalog: &Catalog, text: &str) -> ConfirmDialog {
    ConfirmDialog::notice(catalog, msg::dialog::notice::title(catalog), text)
}

/// ADR-0051 §5: texto da nota de `.porecatu` não autorizado -- três linhas,
/// terminando em `\r\n` (`Terminal::inject_note` não normaliza `\n` cru, ver
/// `shell_integration::invite_text`). `path` é o `.porecatu` em si
/// (`ProjectFileOutcome::Untrusted`); a nota fala do diretório que o contém,
/// que é o que entraria em `trusted_paths`.
fn project_file_notice_text(catalog: &Catalog, path: &Path) -> String {
    let dir = path.parent().unwrap_or(path);
    let toml_value = dir.to_string_lossy().replace('\\', "/");
    let text = msg::note::project_file_untrusted(
        catalog,
        porecatu_config::PROJECT_FILE_NAME,
        dir.display(),
        toml_value,
    );
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// ADR-0051 §5 (RF-12.6): "uma vez por execução, não por aba" -- dado se a
/// nota já foi reclamada nesta execução e se esta aba tem um pendente,
/// decide se ela escreve agora e o próximo valor de `claimed`. Pura, para
/// testar sem `Terminal`: `check_project_file_notice` chama isto por aba,
/// na ordem de iteração, e drena o pendente de toda aba de qualquer jeito
/// (escrevendo ou não).
fn project_file_notice_write_decision(claimed: bool, has_pending: bool) -> (bool, bool) {
    let write = has_pending && !claimed;
    let next_claimed = claimed || write;
    (write, next_claimed)
}

#[cfg(test)]
mod shell_integration_trigger_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn eligible_when_all_three_gates_are_open() {
        assert!(shell_integration_invite_eligible(false, false, true));
    }

    #[test]
    fn dismissed_forever_is_never_eligible_again() {
        assert!(!shell_integration_invite_eligible(true, false, true));
    }

    /// RF-3.1: "uma vez por execução, não por aba" -- depois de escolhido,
    /// nenhuma outra aba dispara de novo nesta execução.
    #[test]
    fn already_claimed_this_run_is_not_eligible_again() {
        assert!(!shell_integration_invite_eligible(false, true, true));
    }

    #[test]
    fn suggest_shell_integration_false_disables_before_any_detection() {
        assert!(!shell_integration_invite_eligible(false, false, false));
    }

    /// Este é o teste mais importante da etapa: quem já tem OSC 7 nunca
    /// dispara, mesmo que o fallback (chamado por quem quer que seja)
    /// devolva outra coisa.
    #[test]
    fn a_tab_with_osc7_never_triggers_via_the_fallback() {
        assert!(!fallback_reveals_missing_osc7(
            true,
            Some(Path::new("/outro")),
            Some(Path::new("/spawn")),
        ));
    }

    #[test]
    fn fallback_matching_spawn_cwd_does_not_trigger() {
        assert!(!fallback_reveals_missing_osc7(
            false,
            Some(Path::new("/home/ana")),
            Some(Path::new("/home/ana")),
        ));
    }

    #[test]
    fn fallback_diverging_from_spawn_cwd_triggers() {
        assert!(fallback_reveals_missing_osc7(
            false,
            Some(Path::new("/home/ana/projeto")),
            Some(Path::new("/home/ana")),
        ));
    }

    #[test]
    fn no_fallback_available_does_not_trigger() {
        assert!(!fallback_reveals_missing_osc7(
            false,
            None,
            Some(Path::new("/home/ana"))
        ));
    }

    #[test]
    #[cfg(windows)]
    fn windows_timeout_does_not_fire_before_the_interval() {
        let first_output_at = Instant::now();
        let now = first_output_at + Duration::from_secs(1);
        assert!(!windows_invite_timeout_due(
            false,
            Some(first_output_at),
            now,
            Duration::from_secs(3)
        ));
    }

    #[test]
    #[cfg(windows)]
    fn windows_timeout_fires_once_the_interval_elapses() {
        let first_output_at = Instant::now();
        let now = first_output_at + Duration::from_secs(3);
        assert!(windows_invite_timeout_due(
            false,
            Some(first_output_at),
            now,
            Duration::from_secs(3)
        ));
    }

    /// Aba que recebeu OSC 7 entre o agendamento e o despertar não
    /// dispara mais, mesmo já vencido o intervalo.
    #[test]
    #[cfg(windows)]
    fn windows_timeout_never_fires_once_osc7_arrived() {
        let first_output_at = Instant::now();
        let now = first_output_at + Duration::from_secs(999);
        assert!(!windows_invite_timeout_due(
            true,
            Some(first_output_at),
            now,
            Duration::from_secs(3)
        ));
    }

    /// Bug corrigido: contar a partir do spawn (em vez da primeira saída
    /// de verdade) disparava o convite cedo demais num shell de startup
    /// lento. Sem `first_output_at` (nada desenhado ainda), o convite não
    /// pode vencer -- não importa quanto tempo tenha passado.
    #[test]
    #[cfg(windows)]
    fn windows_timeout_never_fires_before_any_output() {
        let now = Instant::now() + Duration::from_secs(999);
        assert!(!windows_invite_timeout_due(
            false,
            None,
            now,
            Duration::from_secs(3)
        ));
    }

    #[test]
    fn nothing_is_written_while_the_alternate_screen_is_active() {
        assert_eq!(
            shell_integration_note_timing(true),
            ShellIntegrationNoteTiming::Defer
        );
    }

    #[test]
    fn the_note_writes_right_away_on_the_primary_screen() {
        assert_eq!(
            shell_integration_note_timing(false),
            ShellIntegrationNoteTiming::WriteNow
        );
    }
}

#[cfg(test)]
mod project_file_candidate_dir_tests {
    use super::*;

    /// RF-12.12: é o teste que impede a regressão mais provável desta
    /// etapa -- aba nova nunca vira candidata, mesmo com `.porecatu`
    /// presente e o diretório autorizado (o que `resolve_project_file`
    /// decidiria depois nunca chega a ser consultado).
    #[test]
    fn new_tab_origin_never_produces_a_candidate() {
        assert_eq!(
            project_file_candidate_dir(SpawnOrigin::New, true, Some(Path::new("/projetos/api"))),
            None
        );
    }

    #[test]
    fn restored_tab_with_existing_cwd_is_a_candidate() {
        assert_eq!(
            project_file_candidate_dir(
                SpawnOrigin::Restored,
                true,
                Some(Path::new("/projetos/api"))
            ),
            Some(PathBuf::from("/projetos/api"))
        );
    }

    /// RF-12.14: diretório gravado que sumiu não procura nada.
    #[test]
    fn missing_cwd_produces_no_candidate_even_when_restored() {
        assert_eq!(
            project_file_candidate_dir(
                SpawnOrigin::Restored,
                false,
                Some(Path::new("/projetos/api"))
            ),
            None
        );
    }

    #[test]
    fn no_cwd_at_all_produces_no_candidate() {
        assert_eq!(
            project_file_candidate_dir(SpawnOrigin::Restored, true, None),
            None
        );
    }

    /// ADR-0086 §6: a fixada aberta no arranque é candidata, como a restaurada.
    #[test]
    fn pinned_tab_with_existing_cwd_is_a_candidate() {
        assert_eq!(
            project_file_candidate_dir(SpawnOrigin::Pinned, true, Some(Path::new("/projetos/api"))),
            Some(PathBuf::from("/projetos/api"))
        );
    }

    /// RF-21.30/RF-12.14: o diretório da fixada que sumiu não procura nada.
    #[test]
    fn pinned_tab_with_missing_cwd_produces_no_candidate() {
        assert_eq!(
            project_file_candidate_dir(
                SpawnOrigin::Pinned,
                false,
                Some(Path::new("/projetos/api"))
            ),
            None
        );
        assert_eq!(
            project_file_candidate_dir(SpawnOrigin::Pinned, true, None),
            None
        );
    }

    /// ADR-0086 §6: só a fixada dispensa `trusted_paths`; a restaurada (e a
    /// nova, que nem chega lá) continua na allowlist.
    #[test]
    fn only_a_pinned_origin_skips_the_allowlist() {
        assert_eq!(
            SpawnOrigin::Pinned.project_trust(),
            porecatu_config::Trust::Pinned
        );
        assert_eq!(
            SpawnOrigin::Restored.project_trust(),
            porecatu_config::Trust::Allowlist
        );
        assert_eq!(
            SpawnOrigin::New.project_trust(),
            porecatu_config::Trust::Allowlist
        );
    }

    /// RF-20.33 / RF-21.15: SSH volta dormente na restauração e na fixada.
    #[test]
    fn restored_and_pinned_ssh_panes_start_dormant_but_new_ones_connect() {
        assert!(SpawnOrigin::Restored.starts_ssh_dormant());
        assert!(SpawnOrigin::Pinned.starts_ssh_dormant());
        assert!(!SpawnOrigin::New.starts_ssh_dormant());
    }
}

#[cfg(test)]
mod project_command_timing_tests {
    use super::*;

    fn pending_at(now: Instant) -> PendingProjectCommand {
        PendingProjectCommand {
            command: "npm run dev".to_owned(),
            first_output_at: None,
            last_output_at: None,
            give_up_at: now + PROJECT_COMMAND_TIMEOUT,
        }
    }

    #[test]
    fn no_output_yet_waits() {
        let now = Instant::now();
        let pending = pending_at(now);
        assert_eq!(
            project_command_timing(&pending, now, false),
            ProjectCommandTiming::Wait
        );
    }

    #[test]
    fn insufficient_quiet_waits() {
        let now = Instant::now();
        let mut pending = pending_at(now);
        pending.first_output_at = Some(now);
        pending.last_output_at = Some(now);
        let later = now + Duration::from_millis(100);
        assert_eq!(
            project_command_timing(&pending, later, false),
            ProjectCommandTiming::Wait
        );
    }

    #[test]
    fn quiet_interval_elapsed_writes_now() {
        let now = Instant::now();
        let mut pending = pending_at(now);
        pending.first_output_at = Some(now);
        pending.last_output_at = Some(now);
        let later = now + PROJECT_COMMAND_QUIET;
        assert_eq!(
            project_command_timing(&pending, later, false),
            ProjectCommandTiming::WriteNow
        );
    }

    #[test]
    fn alternate_screen_holds_back_even_with_quiet_elapsed() {
        let now = Instant::now();
        let mut pending = pending_at(now);
        pending.first_output_at = Some(now);
        pending.last_output_at = Some(now);
        let later = now + PROJECT_COMMAND_QUIET;
        assert_eq!(
            project_command_timing(&pending, later, true),
            ProjectCommandTiming::Wait
        );
    }

    #[test]
    fn expired_deadline_gives_up_even_on_the_alternate_screen() {
        let now = Instant::now();
        let mut pending = pending_at(now);
        pending.first_output_at = Some(now);
        pending.last_output_at = Some(now);
        let later = pending.give_up_at;
        assert_eq!(
            project_command_timing(&pending, later, true),
            ProjectCommandTiming::GiveUp
        );
    }

    #[test]
    fn expired_deadline_gives_up_even_without_any_output() {
        let now = Instant::now();
        let pending = pending_at(now);
        let later = pending.give_up_at;
        assert_eq!(
            project_command_timing(&pending, later, false),
            ProjectCommandTiming::GiveUp
        );
    }
}

#[cfg(test)]
mod project_command_bytes_tests {
    use super::*;

    #[test]
    fn each_line_ends_in_carriage_return() {
        let bytes = project_command_bytes("nvm use\nnpm run dev");
        assert_eq!(bytes, b"nvm use\rnpm run dev\r");
    }

    #[test]
    fn blank_line_in_the_middle_survives() {
        let bytes = project_command_bytes("first\n\nsecond");
        assert_eq!(bytes, b"first\r\rsecond\r");
    }
}

#[cfg(test)]
mod project_file_notice_text_tests {
    use super::*;

    #[test]
    fn names_the_directory_and_the_config_line() {
        let path = Path::new("/home/ana/projetos/api/.porecatu");
        for catalog in [
            messages::test_support::pt_br(),
            messages::test_support::en_us(),
        ] {
            let text = project_file_notice_text(&catalog, path);
            assert!(text.contains("/home/ana/projetos/api"));
            assert!(text.contains("trusted_paths"));
            assert!(text.contains("[project_file]"));
        }
    }

    #[test]
    fn no_bare_newline_ever_reaches_inject_note() {
        let path = Path::new("/home/ana/projetos/api/.porecatu");
        let text = project_file_notice_text(&messages::test_support::pt_br(), path);
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                assert_eq!(
                    text.as_bytes()[index - 1],
                    b'\r',
                    "quebra de linha crua em {index}"
                );
            }
        }
    }
}

#[cfg(test)]
mod project_file_notice_write_decision_tests {
    use super::*;

    /// RF-12.6: a primeira aba com pendente, na execução, escreve e
    /// reclama a nota.
    #[test]
    fn first_pending_notice_writes_and_claims() {
        assert_eq!(
            project_file_notice_write_decision(false, true),
            (true, true)
        );
    }

    /// RF-12.6 ("uma vez por execução, não uma por aba"): uma segunda aba
    /// com pendente, depois que a primeira já reclamou, não escreve de
    /// novo -- é o teste que corresponde ao cenário "duas abas produzem
    /// uma nota, não duas".
    #[test]
    fn second_pending_notice_in_the_same_run_does_not_write_again() {
        assert_eq!(
            project_file_notice_write_decision(true, true),
            (false, true)
        );
    }

    #[test]
    fn no_pending_notice_never_writes() {
        assert_eq!(
            project_file_notice_write_decision(false, false),
            (false, false)
        );
    }
}

#[cfg(test)]
mod should_confirm_tab_close_tests {
    use super::*;

    fn quiet_modes() -> TermModes {
        TermModes::default()
    }

    #[test]
    fn quiet_terminal_without_extra_process_never_confirms() {
        assert!(!should_confirm_tab_close(true, quiet_modes(), false));
    }

    #[test]
    fn alt_screen_confirms() {
        let modes = TermModes {
            alt_screen: true,
            ..quiet_modes()
        };
        assert!(should_confirm_tab_close(true, modes, false));
    }

    #[test]
    fn extra_process_confirms_even_without_alt_screen() {
        assert!(should_confirm_tab_close(true, quiet_modes(), true));
    }

    #[test]
    fn both_signals_together_still_confirms_once() {
        let modes = TermModes {
            alt_screen: true,
            ..quiet_modes()
        };
        assert!(should_confirm_tab_close(true, modes, true));
    }

    #[test]
    fn config_disabled_suppresses_both_signals() {
        let modes = TermModes {
            alt_screen: true,
            ..quiet_modes()
        };
        assert!(!should_confirm_tab_close(false, modes, true));
    }

    /// RF-20.22: `tab.new` a partir de uma aba SSH abre o padrão no
    /// `startup_directory`; a partir de uma aba local, herda o diretório dela.
    #[test]
    fn a_new_tab_from_an_ssh_tab_starts_in_the_startup_directory() {
        let startup = Some(PathBuf::from("/home/me"));
        let tab_cwd = PathBuf::from("/work/project");

        let from_local = inherited_cwd(local_cwd(false, Some(&tab_cwd)), &startup);
        let from_ssh = inherited_cwd(local_cwd(true, Some(&tab_cwd)), &startup);
        assert_eq!(from_local, Some(tab_cwd.clone()));
        assert_eq!(from_ssh, startup);
        // No startup directory either: the OS decides, never the remote path.
        assert_eq!(inherited_cwd(local_cwd(true, Some(&tab_cwd)), &None), None);
    }

    /// RF-20.25: a conexão aberta confirma como o processo extra, atrás da
    /// mesma chave -- e o painel SSH já encerrado, o dormente e o local só com
    /// o shell, não.
    #[test]
    fn every_liveness_has_its_confirmation_decision() {
        let table = [
            (Liveness::Idle, false),
            (Liveness::ExtraProcesses, true),
            (Liveness::OpenConnection, true),
        ];
        for (liveness, confirms) in table {
            assert_eq!(liveness_needs_confirmation(liveness), confirms);
            assert_eq!(
                should_confirm_tab_close(
                    true,
                    quiet_modes(),
                    liveness_needs_confirmation(liveness)
                ),
                confirms,
                "{liveness:?}"
            );
            // `confirm_close_with_process = false` silences all of them.
            assert!(!should_confirm_tab_close(
                false,
                quiet_modes(),
                liveness_needs_confirmation(liveness)
            ));
        }
    }

    /// ADR-0071 §6: o painel cujo shell remoto saiu fecha sem perguntar mesmo
    /// com a conexão viva por causa do outro. O estado do canal é simulado:
    /// a conexão compartilhada ainda não existe (prompt 14).
    #[test]
    fn with_two_panes_on_one_connection_only_the_open_channel_weighs() {
        let ended = (quiet_modes(), Liveness::Idle);
        let open = (quiet_modes(), Liveness::OpenConnection);
        // The pane that closes alone: its own channel decides.
        assert!(!any_pane_needs_confirmation(true, [ended]));
        assert!(any_pane_needs_confirmation(true, [open]));
        // The tab with both: the open channel is enough, whatever the order.
        assert!(any_pane_needs_confirmation(true, [ended, open]));
        assert!(any_pane_needs_confirmation(true, [open, ended]));
        // Both ended (or never started): nothing to lose.
        assert!(!any_pane_needs_confirmation(true, [ended, ended]));
        // A busy local pane next to an ended SSH one still asks.
        let busy_local = (quiet_modes(), Liveness::ExtraProcesses);
        assert!(any_pane_needs_confirmation(true, [ended, busy_local]));
        assert!(!any_pane_needs_confirmation(false, [open, busy_local]));
        assert!(!any_pane_needs_confirmation(true, []));
    }

    #[test]
    fn exited_keeps_its_own_success_and_code() {
        let ok = EndReason::Exited {
            success: true,
            code: 0,
        };
        let bad = EndReason::Exited {
            success: false,
            code: 3,
        };
        assert_eq!(exit_outcome(&ok), (true, 0));
        assert_eq!(exit_outcome(&bad), (false, 3));
    }

    /// ADR-0071 §3: o servidor encerrou com código 0 e sem sinal, o `exit` de
    /// sempre -- o painel fecha como o de um shell local.
    #[test]
    fn a_clean_remote_exit_closes_the_pane_like_a_local_one() {
        let clean = EndReason::RemoteEnded {
            code: Some(0),
            signal: None,
        };
        assert_eq!(exit_outcome(&clean), (true, 0));
    }

    #[test]
    fn a_remote_exit_with_a_code_a_signal_or_nothing_keeps_the_pane_open() {
        let with_code = EndReason::RemoteEnded {
            code: Some(3),
            signal: None,
        };
        let by_signal = EndReason::RemoteEnded {
            code: None,
            signal: Some("TERM".into()),
        };
        // A signal next to a "0" is still not a clean exit.
        let signal_and_zero = EndReason::RemoteEnded {
            code: Some(0),
            signal: Some("KILL".into()),
        };
        let closed_by_the_server = EndReason::RemoteEnded {
            code: None,
            signal: None,
        };
        assert_eq!(exit_outcome(&with_code), (false, 3));
        assert_eq!(exit_outcome(&by_signal), (false, 1));
        assert_eq!(exit_outcome(&signal_and_zero), (false, 1));
        assert_eq!(exit_outcome(&closed_by_the_server), (false, 1));
    }

    #[test]
    fn a_lost_or_failed_connection_keeps_the_pane_open_with_the_cause_as_a_note() {
        use porecatu_term::{FailCause, LostCause};
        let lost = EndReason::Lost {
            cause: LostCause::Transport,
        };
        let failed = EndReason::Failed {
            cause: FailCause::Refused,
        };
        assert_eq!(exit_outcome(&lost), (false, 1));
        assert_eq!(exit_outcome(&failed), (false, 1));
    }

    /// RF-20.26, ADR-0071 §3: a tabela inteira, do fim da sessão ao destino da
    /// aba -- só o `exit` limpo (local ou do servidor) fecha. `Lost` e todo
    /// `Failed` ficam abertos com nota, e nenhum deles reconecta aqui.
    #[test]
    fn the_whole_table_of_end_reasons_decides_closed_or_kept() {
        use porecatu_term::{FailCause, LostCause};
        let remote = |code, signal: Option<&str>| EndReason::RemoteEnded {
            code,
            signal: signal.map(str::to_owned),
        };
        let mut table = vec![
            (
                EndReason::Exited {
                    success: true,
                    code: 0,
                },
                true,
            ),
            (
                EndReason::Exited {
                    success: false,
                    code: 1,
                },
                false,
            ),
            (remote(Some(0), None), true),
            (remote(Some(3), None), false),
            (remote(None, Some("HUP")), false),
            (remote(Some(0), Some("HUP")), false),
            (remote(None, None), false),
        ];
        for cause in [
            LostCause::KeepaliveTimeout,
            LostCause::Transport,
            LostCause::ServerDisconnect,
        ] {
            table.push((EndReason::Lost { cause }, false));
        }
        for cause in [
            FailCause::Refused,
            FailCause::Timeout,
            FailCause::AuthRejected,
            FailCause::AuthCancelled,
            FailCause::AuthUnsupported,
            FailCause::KeyUnreadable,
            FailCause::HostKeyRejectedByUser,
            FailCause::ChannelRefused,
            FailCause::Runtime,
        ] {
            table.push((EndReason::Failed { cause }, false));
        }
        for (reason, closes) in table {
            assert_eq!(exit_outcome(&reason).0, closes, "{reason:?}");
        }
    }
}

impl WindowState {
    /// Algum overlay modal está aberto: o press seguinte é todo dele, aja ou
    /// só feche (dialog, menus, editor de grupo, popovers).
    fn modal_overlay_open(&self) -> bool {
        self.dialog.is_some()
            || self.context_menu.is_some()
            || self.group_context_menu.is_some()
            || self.profile_menu.is_some()
            || self.terminal_context_menu.is_some()
            || self.field_context_menu.is_some()
            || self.group_editor.is_some()
            || self.move_to_group.is_some()
            || self.move_to_window.is_some()
            || self.session_picker.is_some()
            || self.devices_popover.is_some()
            // PRD-024: o menu da linha do gerenciador de tarefas é um menu
            // de contexto como os outros.
            || self
                .task_manager
                .as_ref()
                .is_some_and(|view| view.menu.is_some())
    }

    /// O release que fecha um press de overlay: consome a marca, e o chamador
    /// o descarta ou o cumpre (`armed_overlay`).
    fn take_overlay_release(&mut self) -> bool {
        std::mem::take(&mut self.overlay_press_consumed)
    }

    fn new(
        window: Arc<Window>,
        window_surface: WindowSurface,
        scale: f32,
        access_adapter: accesskit_winit::Adapter,
        catalog: Arc<Catalog>,
    ) -> Self {
        let size = window.inner_size();
        let last_normal_size = normal_size_to_remember(
            size,
            window.is_minimized(),
            window.is_maximized() || window.fullscreen().is_some(),
        );
        Self {
            window,
            window_surface,
            scale,
            focused: true,
            cursor_blink: cursor_blink::CursorBlink::new(Instant::now()),
            logical_width: size.width as f32 / scale,
            logical_height: size.height as f32 / scale,
            workspace: Workspace::new(),
            panes: HashMap::new(),
            closing: Vec::new(),
            reveal_active_pending: false,
            modifiers: Modifiers::NONE,
            cursor_position: (0.0, 0.0),
            mouse_button_down: None,
            pressed_window_button: None,
            pressed_zone_button: None,
            pressed_bar_button: None,
            armed_overlay: None,
            overlay_press_consumed: false,
            blocked_cursor_shown: false,
            click_tracker: ClickTracker::default(),
            rename: RenameState::Idle,
            scroll_offset: 0.0,
            bar_overflow: tab_bar::Overflow::default(),
            drag: Drag::Idle,
            drag_block: Vec::new(),
            incoming: None,
            drag_elsewhere: false,
            animations: AnimationClock::default(),
            modal_mask: modal_mask::ModalMask::default(),
            hover: Hover::default(),
            warnings: WarningStack::default(),
            dialog: None,
            secret_field: None,
            context_menu: None,
            group_context_menu: None,
            profile_menu: None,
            profile_badges_dirty: true,
            pending_prompts: prompt_queue::PendingPrompts::default(),
            notices: notice_queue::PendingNotices::default(),
            dismissed_notices: Vec::new(),
            terminal_context_menu: None,
            field_context_menu: None,
            group_editor: None,
            move_to_group: None,
            move_to_window: None,
            session_picker: None,
            connected_devices: Vec::new(),
            remote_viewers: HashMap::new(),
            devices_popover: None,
            last_pill_click: None,
            selection: Selection::default(),
            last_titlebar_click: None,
            session_dirty: false,
            last_shown_placement: None,
            last_normal_size,
            settle_frames: 1,
            remote_resized: Vec::new(),
            search: None,
            task_manager: None,
            task_manager_history: task_manager::TaskManagerHistory::default(),
            task_manager_tab_click: false,
            git: std::cell::RefCell::new(git::GitInfo::default()),
            access_adapter,
            key_trace_pending: None,
            fullscreen_restore_maximized: false,
            catalog,
        }
    }

    /// ADR-0043 §2/§3: monta a árvore desta janela a partir das mesmas
    /// funções puras de layout que produzem o desenho (`access::
    /// build_tree`) e entrega via `update_if_active` -- a função de
    /// montagem só roda se houver cliente de acessibilidade conectado
    /// (o fechamento `move` é avaliado dentro de `update_if_active`,
    /// nunca antes). Todos os campos de `self` que a árvore lê são
    /// emprestados aqui, nunca `self` inteiro -- é o que permite
    /// `self.access_adapter` (mutável) e o resto de `self` (imutável)
    /// coexistirem no mesmo `match`/closure.
    #[allow(clippy::too_many_arguments)]
    fn refresh_access_tree(
        &mut self,
        style: &TabBarStyle,
        home: Option<&Path>,
        measurer: &mut TextMeasurer,
        git_remotes: &HashMap<PathBuf, git::RemoteEntry>,
        catalog: &Catalog,
        language: &str,
        background_monitoring: bool,
    ) {
        // ADR-0048 §11: a árvore é projeção do mesmo layout que o pintor
        // consome. Montado aqui fora do `update_if_active` porque o
        // fechamento é `move` e o `measurer` já viaja nele -- o custo é
        // montar cinco strings curtas, sem syscall nenhuma (RF-9.8), e
        // isto roda por mudança de estado, não por frame.
        // ADR-0115 §7: the field menu, from the live field, added over the
        // finished tree (it has its own ids, `access::add_field_menu`).
        self.drop_stale_field_menu();
        let field_menu = self.field_context_menu.and_then(|menu| {
            self.field_menu_items(menu.target)
                .map(|items| (menu.highlighted(), items))
        });
        let status_bar_layout = (status_bar::height(style) > 0.0).then(|| {
            let content = self.status_bar_content(home, git_remotes);
            status_bar::layout_status_bar(
                &content,
                style,
                self.logical_width,
                self.logical_height,
                measurer,
            )
        });
        // ADR-0053 §13: mesma função pura que posiciona os painéis
        // (`panes::layout`), consultada só pela ordem que ela produz --
        // `access.rs` não recebe `Rect` nenhum (a árvore já não carrega
        // `bounds` por nó, ver o comentário do topo do módulo).
        let active_pane_order: Option<Vec<PaneId>> = self
            .active_pane_layout(style)
            .map(|layout| layout.into_iter().map(|(id, _)| id).collect());
        let workspace = &self.workspace;
        let warnings = &self.warnings;
        let dialog = &self.dialog;
        let context_menu = &self.context_menu;
        let group_context_menu = &self.group_context_menu;
        let profile_menu = &self.profile_menu;
        let terminal_context_menu = &self.terminal_context_menu;
        let group_editor = &self.group_editor;
        let move_to_group = &self.move_to_group;
        let move_to_window = self.move_to_window.as_ref().map(|(_, popover)| popover);
        let session_picker = &self.session_picker;
        let devices = &self.connected_devices;
        let remote_viewers = &self.remote_viewers;
        let search = &self.search;
        // ADR-0095 §10: with the task manager open the tree carries the list
        // (every row, in view or not) instead of the panes. Built outside the
        // closure like the status bar layout: the closure only runs with a
        // client connected, and this only with the mode on.
        let task_rows = self.task_manager_rows();
        let task_menu = self
            .task_manager
            .as_ref()
            .and_then(|view| view.menu)
            .and_then(|menu| {
                self.open_task_menu_items()
                    .map(|items| (menu.highlighted(), items))
            });
        let task_manager_access =
            self.task_manager
                .as_ref()
                .map(|view| access::TaskManagerAccess {
                    rows: &task_rows,
                    selection: view.selection,
                    latest: self.task_manager_history.latest(),
                    menu: task_menu,
                    background_monitoring,
                });
        self.access_adapter.update_if_active(move || {
            let mut update = access::build_tree(
                workspace,
                warnings,
                dialog,
                context_menu,
                group_context_menu,
                profile_menu,
                terminal_context_menu,
                group_editor,
                move_to_group,
                move_to_window,
                session_picker,
                search,
                status_bar_layout.as_ref(),
                active_pane_order.as_deref(),
                task_manager_access.as_ref(),
                devices,
                remote_viewers,
                style,
                catalog,
                language,
                measurer,
            );
            if let Some((highlighted, items)) = &field_menu {
                access::add_field_menu(&mut update, *highlighted, items, catalog);
            }
            update
        });
    }

    /// Ponto único de decisão de RF-3.2 para operações de `Workspace`: os
    /// chamadores de método mutante passam por aqui em vez de cada um
    /// decidir se a operação conta como mudança estrutural. Ativar aba
    /// conta (RF-3.2, "trocar a aba ativa"), então até `next_tab`/
    /// `prev_tab`/`activate_navigable_index` passam por cá -- não só
    /// `close_tab`/`group_tabs` e afins.
    fn touch_workspace<T>(&mut self, f: impl FnOnce(&mut Workspace) -> T) -> T {
        let result = f(&mut self.workspace);
        self.session_dirty = true;
        result
    }

    /// Segundo (e último) ponto de entrada de RF-3.2, para o que muda a
    /// sessão sem passar por um método de `Workspace`: título customizado
    /// via `tab_mut` (`commit_rename`), `cwd`/`Exited` via `TermEvent`
    /// (`App::user_event`), e geometria da janela (`WindowEvent::Moved`/
    /// `Resized`, `App::window_event`).
    fn mark_session_dirty(&mut self) {
        self.session_dirty = true;
    }

    /// `Moved`/`Resized`: guarda a geometria atual se a janela está
    /// exibida. Minimizada, mantém a anterior.
    fn remember_shown_placement(&mut self) {
        if self.window.is_minimized() != Some(true) {
            self.last_shown_placement = Some((
                session_writer::window_geometry(&self.window),
                session_writer::window_monitor(&self.window),
            ));
        }
    }

    /// `Resized`: remembers `size` as the "normal" one when the window is
    /// neither minimized, maximized nor fullscreen (PRD-022 decision 4).
    fn remember_normal_size(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        if let Some(size) = normal_size_to_remember(
            size,
            self.window.is_minimized(),
            self.occupies_the_whole_screen(),
        ) {
            self.last_normal_size = Some(size);
        }
    }

    /// The size a window detached from this one opens with (ADR-0091 §5).
    fn detach_size(&self) -> Option<winit::dpi::PhysicalSize<u32>> {
        detach_size_for(
            self.occupies_the_whole_screen(),
            self.window.inner_size(),
            self.last_normal_size,
        )
    }

    /// Geometria e monitor que a sessão grava desta janela.
    fn session_placement(&self) -> session_writer::Placement {
        session_writer::session_placement(
            self.window.is_minimized(),
            self.last_shown_placement.as_ref(),
            || {
                (
                    session_writer::window_geometry(&self.window),
                    session_writer::window_monitor(&self.window),
                )
            },
        )
    }

    /// The `pinned.json` snapshot of `tab` (RF-21.9), with the same `cwd`
    /// fallback the session uses. Built **before** the tab moves into the zone
    /// by the pin gesture, and **after** the runtimes arrived by a transfer
    /// that pins (ADR-0090 §5).
    fn pinned_snapshot(&self, tab: TabId) -> Option<porecatu_session::TabV1> {
        let panes = &self.panes;
        self.workspace.tab(tab).map(|t| {
            session_writer::pinned_tab_v1(t, |tab_id, pane_id| {
                panes
                    .get(&(tab_id, pane_id))
                    .and_then(PaneRuntime::session_cwd_fallback)
            })
        })
    }

    /// Fecha os cinco widgets da camada popover (ADR-0023: "abrir
    /// qualquer um dos dois fecha o outro, num ponto só do código" --
    /// estendido ao popover de sessões pelo ADR-0055 §2) -- chamado antes
    /// de abrir qualquer um deles, garantindo que nunca coexistem.
    fn close_all_popovers(&mut self) {
        self.context_menu = None;
        self.group_context_menu = None;
        self.profile_menu = None;
        self.terminal_context_menu = None;
        self.field_context_menu = None;
        self.group_editor = None;
        self.move_to_group = None;
        self.move_to_window = None;
        self.session_picker = None;
        self.devices_popover = None;
        // PRD-024: exclusão mútua com o menu da linha do gerenciador.
        if let Some(view) = self.task_manager.as_mut() {
            view.menu = None;
        }
    }

    /// Informa o resultado de agir sobre um hyperlink (RF-11.12/RF-11.13)
    /// pelo canal 1 de aviso (ADR-0014) -- abrir/revelar com sucesso é
    /// silencioso (o handler do sistema ou o gerenciador de arquivos já é
    /// a confirmação visível); as três outras saídas precisam de aviso,
    /// porque senão o clique parece não ter feito nada. Recusa e falha ao
    /// revelar copiam o URI (ADR-0042 §4, mesma vala do esquema recusado
    /// -- "nunca cai no handler por extensão como fallback").
    fn report_link_outcome(&mut self, outcome: hyperlink::LinkOutcome, uri: &str, now: Instant) {
        match outcome {
            hyperlink::LinkOutcome::Opened | hyperlink::LinkOutcome::Revealed => {}
            hyperlink::LinkOutcome::OpenFailed => {
                self.warnings.push(
                    Severity::Warning,
                    msg::notice::link_open_failed::title(&self.catalog),
                    uri.to_string(),
                    now,
                );
            }
            hyperlink::LinkOutcome::RevealFailed => {
                clipboard::copy(uri);
                self.warnings.push(
                    Severity::Warning,
                    msg::notice::link_reveal_failed::title(&self.catalog),
                    msg::notice::link_reveal_failed::body(&self.catalog, uri),
                    now,
                );
            }
            hyperlink::LinkOutcome::Refused { normalized_scheme } => {
                clipboard::copy(uri);
                self.warnings.push(
                    Severity::Info,
                    msg::notice::link_refused::title(&self.catalog),
                    msg::notice::link_refused::body(&self.catalog, normalized_scheme),
                    now,
                );
            }
        }
    }

    /// `cwd` herdado por `tab.new`/`window.new` (ADR-0017 item 1, ADR-0015):
    /// aba ativa -> diretório de início do app -> nenhum (o SO decide,
    /// tipicamente home).
    fn resolve_new_tab_cwd(&self, startup_directory: &Option<PathBuf>) -> Option<PathBuf> {
        inherited_cwd(
            self.workspace
                .active_tab()
                .and_then(|id| self.local_cwd_of(id)),
            startup_directory,
        )
    }

    /// O `cwd` **local** da aba (do painel focado), ou `None` quando esse painel
    /// é SSH -- o diretório de um servidor nunca é herdado como local
    /// (RF-20.22). O remoto nem passa por `Tab::cwd` (ver `remote_cwd`); isto
    /// é a segunda trava, para um `cwd` herdado antes de o perfil ser SSH.
    fn local_cwd_of(&self, id: TabId) -> Option<PathBuf> {
        let tab = self.workspace.tab(id)?;
        let remote = self
            .panes
            .get(&(id, tab.panes().focused_id()))
            .is_some_and(|rt| rt.ssh_host.is_some());
        local_cwd(remote, tab.cwd())
    }

    /// `cwd` herdado por `group.new_tab` (RF-2.8): a última aba **do grupo
    /// alvo**, não a aba ativa da janela -- diferente de
    /// [`Self::resolve_new_tab_cwd`], porque `group.new_tab` sempre agrega
    /// em `group`, mesmo com a aba ativa em outro grupo (mesma regra de
    /// `open_tab`/`NewTabTarget::Group`). Pedido do usuário. Cai para a
    /// resolução de `tab.new` se o grupo não tiver aba com `cwd` conhecido.
    fn resolve_group_new_tab_cwd(
        &self,
        group: GroupId,
        startup_directory: &Option<PathBuf>,
    ) -> Option<PathBuf> {
        self.workspace
            .group(group)
            .and_then(|g| g.tabs().last())
            .and_then(|&id| self.local_cwd_of(id))
            .or_else(|| self.resolve_new_tab_cwd(startup_directory))
    }

    /// The `cwd` a tab created at `target` inherits: one decision for every
    /// gesture that creates a tab (`tab.new`, the `+` buttons, the profile
    /// menu) and for the remote access (PRD-025, ADR-0107 section 1).
    fn new_tab_cwd(
        &self,
        target: NewTabTarget,
        startup_directory: &Option<PathBuf>,
    ) -> Option<PathBuf> {
        match target {
            NewTabTarget::Group(group) => self.resolve_group_new_tab_cwd(group, startup_directory),
            NewTabTarget::ActiveGroup | NewTabTarget::Ungrouped => {
                self.resolve_new_tab_cwd(startup_directory)
            }
        }
    }

    /// Linhas/colunas do quadro inteiro da aba (sem subdividir por
    /// painel) -- usado por quem ainda não precisa da árvore de uma aba
    /// específica (ex.: `spawn_tab_runtime`, sempre chamado para a
    /// primeira folha de uma árvore nova, que já é o quadro inteiro).
    fn grid_size(&self, cell_metrics: CellMetrics, style: &TabBarStyle) -> (usize, usize) {
        let content = paint::terminal_content_rect(
            style,
            bar_height(style),
            status_bar_height(style),
            self.logical_width,
            self.logical_height,
        );
        grid_size_for_rect(content, cell_metrics)
    }

    /// RF-1.18: rola a trilha o mínimo necessário para que a aba ativa
    /// fique visível -- alinha à borda esquerda se ela está à esquerda da
    /// janela visível, à direita se está à direita, nunca centraliza
    /// (espec §2.18: "centralizar move mais que o necessário").
    fn ensure_active_tab_visible(&mut self, gpu: &mut GpuContext, style: &TabBarStyle) {
        let Some(active) = self.workspace.active_tab() else {
            return;
        };
        let layout = tab_bar::fit_width(
            &self.workspace,
            style,
            self.logical_width,
            gpu.text_measurer(),
            is_macos(),
        );
        // A pinned tab is not in the track layout: `tab_rect` is `None` and
        // the track stays where it is -- the zone never scrolls and is always
        // in view (ADR-0087 §3, RF-1.18).
        let Some(rect) = tab_bar::tab_rect(&layout, active) else {
            return;
        };
        let trilha_width = tab_bar::trilha_width(
            style,
            self.logical_width,
            is_macos(),
            self.workspace.pinned().len(),
            self.devices_button(),
        );
        // ADR-0118: com a trilha estourada os botões de rolagem tomam
        // `inset` px de cada ponta da janela, e a aba tem de caber entre eles.
        // O estado é atualizado antes, para o recuo da passagem de "cabe" para
        // "estoura" não se somar ao ajuste feito aqui.
        let inset = self.update_overflow(style, &layout, trilha_width).inset;
        let window_start = self.scroll_offset + inset;
        let window_end = self.scroll_offset + trilha_width - inset;
        if rect.x < window_start {
            self.scroll_offset = rect.x - inset;
        } else if rect.x + rect.width > window_end {
            self.scroll_offset = rect.x + rect.width - trilha_width + inset;
        }
    }

    /// Satura `scroll_offset` contra a trilha e guarda o resultado em
    /// `bar_overflow` (ADR-0118). Um só lugar, para a transição "cabe" ->
    /// "estoura" (que recua o deslocamento) acontecer uma vez só.
    fn update_overflow(
        &mut self,
        style: &TabBarStyle,
        layout: &tab_bar::TabBarLayout,
        trilha_width: f32,
    ) -> tab_bar::Overflow {
        let overflow = tab_bar::overflow_state(
            style,
            layout,
            trilha_width,
            self.scroll_offset,
            self.bar_overflow.scrollable(),
        );
        self.scroll_offset = overflow.scroll_offset;
        self.bar_overflow = overflow;
        overflow
    }

    /// O botão fixo da barra sob `point` (tela, lógico): os de rolagem da
    /// trilha -- só os que têm para onde rolar -- e depois os da zona fixa.
    fn zone_button_at(
        &self,
        style: &TabBarStyle,
        point: (f32, f32),
    ) -> Option<tab_bar::ZoneButtonHit> {
        let bar_h = bar_height(style);
        let devices = self.devices_button();
        tab_bar::point_in_scroll_button(
            style,
            self.logical_width,
            bar_h,
            is_macos(),
            self.workspace.pinned().len(),
            devices,
            self.bar_overflow,
            point,
        )
        .filter(|&dir| self.bar_overflow.can_scroll(dir))
        .map(tab_bar::ScrollDir::hit)
        .or_else(|| {
            tab_bar::point_in_zone_button(
                style,
                self.logical_width,
                bar_h,
                is_macos(),
                devices,
                point,
            )
        })
    }

    /// O ponto cai sobre um botão de rolagem da trilha, mesmo apagado
    /// (ADR-0118): o pixel é do botão, não da aba que está por baixo.
    fn over_scroll_button(&self, style: &TabBarStyle, point: (f32, f32)) -> bool {
        tab_bar::point_in_scroll_button(
            style,
            self.logical_width,
            bar_height(style),
            is_macos(),
            self.workspace.pinned().len(),
            self.devices_button(),
            self.bar_overflow,
            point,
        )
        .is_some()
    }

    /// Canto esquerdo, em coordenadas de tela, da pílula de `group` --
    /// posição horizontal do editor de grupo (espec. §2.10: "posicionado
    /// horizontalmente sobre o grupo que está sendo editado"). `0.0` se o
    /// grupo não existe mais (editor prestes a fechar) ou não tem pílula
    /// (grupo implícito -- inatingível aqui, o editor nunca abre sobre
    /// um).
    fn group_pill_screen_x(
        &self,
        group: GroupId,
        gpu: &mut GpuContext,
        style: &TabBarStyle,
    ) -> f32 {
        let layout = tab_bar::fit_width(
            &self.workspace,
            style,
            self.logical_width,
            gpu.text_measurer(),
            is_macos(),
        );
        layout
            .groups
            .iter()
            .find(|g| g.id == group)
            .and_then(|g| g.pill.as_ref())
            .map(|p| {
                p.rect.x + tab_bar::track_shift(style, is_macos(), self.workspace.pinned().len())
                    - self.scroll_offset
            })
            .unwrap_or(0.0)
    }

    /// ADR-0053 §6: o mapa de runtimes é por painel, não por aba. Até a
    /// etapa 4 ligar o gesto de split, toda aba tem exatamente um painel --
    /// então "o runtime desta aba" é sempre "o runtime do painel focado
    /// dela", e é isso que este helper resolve para os chamadores que
    /// ainda só conhecem `TabId` (a maioria, nesta etapa).
    fn focused_pane_of(&self, tab: TabId) -> Option<PaneId> {
        focused_pane(&self.workspace, tab)
    }

    fn pane_runtime(&self, tab: TabId) -> Option<&PaneRuntime> {
        self.panes.get(&(tab, self.focused_pane_of(tab)?))
    }

    fn active_runtime(&self) -> Option<&PaneRuntime> {
        let id = self.workspace.active_tab()?;
        self.pane_runtime(id)
    }

    /// Grava no painel o perfil com que ele está sendo lançado (ADR-0070
    /// §4) -- `None` para o `[shell]`, e é o que a sessão grava -- e o nome
    /// do shell que sobe, que numa restauração pode divergir do gravado.
    fn set_pane_profile(&mut self, tab_id: TabId, pane_id: PaneId, profile: &ResolvedProfile) {
        if let Some(pane) = self
            .workspace
            .tab_mut(tab_id)
            .and_then(|t| t.panes_mut().pane_mut(pane_id))
        {
            pane.set_profile(profile_spawn::pane_profile_id(profile));
            pane.set_shell_name(profile_spawn::display_name(profile));
        }
        self.profile_badges_dirty = true;
    }

    /// Recomputes the badge of every pane from its profile and the config
    /// (ADR-0070 §7). Runs before a frame, only when something changed: a
    /// spawn, a restore or a reload; resolving a profile is too much work to
    /// repeat per frame.
    fn refresh_profile_badges(&mut self, config: &porecatu_config::Config) {
        if !self.profile_badges_dirty {
            return;
        }
        self.profile_badges_dirty = false;
        let tabs: Vec<TabId> = self.workspace.visual_order().collect();
        for id in tabs {
            let Some(tab) = self.workspace.tab_mut(id) else {
                continue;
            };
            for pane in tab.panes_mut().panes_mut() {
                let badge = profile_spawn::badge_to_show(config, pane.profile());
                pane.set_profile_badge(badge);
            }
        }
    }

    /// Cria uma aba, herdando `cwd` (RF-1.1, ADR-0017), e spawna a
    /// `Terminal` dela via [`Self::spawn_tab_runtime`]. Aba nova nasce
    /// sempre `Running` (ADR-0037 §1) -- `spawn_tab_runtime` não muda
    /// estado nenhum, só cria o `PaneRuntime`.
    ///
    /// `activate`: every local gesture activates the new tab (`true`); the
    /// remote `new-tab` asks for `false` (ADR-0111 section 1), which the model
    /// offers as `Workspace::new_tab_with`.
    #[allow(clippy::too_many_arguments)]
    fn open_tab(
        &mut self,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        cwd: Option<PathBuf>,
        now: Instant,
        target: NewTabTarget,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
        startup_directory: &Option<PathBuf>,
        activate: bool,
        profile: Option<&str>,
    ) -> Option<TabId> {
        // ADR-0070 §2: a new tab launches the default profile, unless the
        // user chose one (profile menu, `profile.new_tab_N`).
        let spawn_profile = match profile {
            Some(id) => profile_spawn::chosen_profile(config, id),
            None => profile_spawn::default_profile(config),
        };
        let shell_name = profile_spawn::display_name(&spawn_profile.resolved);
        // A connection has no local directory to start in (RF-20.22).
        let cwd = local_cwd(spawn_profile.resolved.ssh.is_some(), cwd.as_ref());
        let tab_id = match target {
            NewTabTarget::Group(id) => match self.workspace.group(id) {
                Some(g) => {
                    let pos = g.tabs().len();
                    self.touch_workspace(|ws| {
                        ws.new_tab_with(Some(id), shell_name, cwd.clone(), pos, activate)
                    })
                }
                // Grupo que sumiu entre o clique e aqui: cai no caminho
                // de `tab.new`, não num run implícito novo no fim.
                None => {
                    self.touch_workspace(|ws| ws.append_tab_with(shell_name, cwd.clone(), activate))
                }
            },
            NewTabTarget::ActiveGroup => {
                self.touch_workspace(|ws| ws.append_tab_with(shell_name, cwd.clone(), activate))
            }
            NewTabTarget::Ungrouped => self.touch_workspace(|ws| {
                ws.append_ungrouped_tab_with(shell_name, cwd.clone(), activate)
            }),
        };
        if activate {
            self.reveal_active_pending = true;
        }
        self.spawn_tab_runtime(
            tab_id,
            cwd,
            cell_metrics,
            proxy,
            now,
            style,
            term_params,
            &spawn_profile,
            SpawnOrigin::New,
            project_file,
            startup_directory,
        );
        // A spawn that failed took the tab back out of the workspace.
        self.workspace.tab(tab_id).map(|_| tab_id)
    }

    /// Spawna o `Terminal` de uma aba que já existe no `Workspace` --
    /// extraído de `open_tab` (que a cria e spawna no mesmo gesto) para
    /// servir também [`Self::ensure_active_tab_started`] (ADR-0037 §2),
    /// que spawna uma aba `NotStarted` já existente no primeiro foco, e a
    /// restauração de sessão (F5 etapa 4, `App::open_window_from_session`).
    /// Erro de spawn desfaz a aba do `Workspace` e vira aviso do app
    /// (canal 1, ADR-0014) -- sem isso ficaria uma aba sem `Terminal`
    /// nenhum atrás.
    ///
    /// RF-3.10: the saved directory of a restored pane is gone, and the pane
    /// opens in `effective` (the startup directory, or the home when there is
    /// none, as `porecatu-pty` does). The pane records where it really is:
    /// otherwise the status bar, the Git branch and every reader of
    /// `Tab::cwd` kept showing the missing path until an OSC 7 arrived (found
    /// on Linux, where a shell without OSC 7 never corrects it).
    fn forget_missing_cwd(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        missing: Option<&PathBuf>,
        effective: Option<&PathBuf>,
    ) {
        if missing.is_none() {
            return;
        }
        let Some(dir) = effective.cloned().or_else(dirs::home_dir) else {
            return;
        };
        if let Some(tab) = self.workspace.tab_mut(tab_id) {
            tab.set_pane_cwd(pane_id, dir);
        }
    }

    /// RF-3.10 (ADR-0017 §5): o `cwd` é verificado **aqui**, no momento em
    /// que a aba sobe de verdade -- nunca adiantado para toda aba
    /// `NotStarted` de uma restauração, que seria N chamadas de `exists()`
    /// no caminho do start para abas que talvez nunca sejam focadas. Sem o
    /// diretório, a nota entra **antes** de qualquer byte do PTY chegar
    /// (grade ainda em branco: é o que garante "primeira linha", a
    /// posição que o ADR-0017 §5 exige para este fato).
    #[allow(clippy::too_many_arguments)]
    fn spawn_tab_runtime(
        &mut self,
        tab_id: TabId,
        cwd: Option<PathBuf>,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        spawn_profile: &profile_spawn::SpawnProfile,
        origin: SpawnOrigin,
        project_file: &porecatu_config::ProjectFile,
        startup_directory: &Option<PathBuf>,
    ) {
        // ADR-0053 §6: sobe o painel focado da aba -- até a etapa 4 ligar o
        // gesto de split, é sempre o único painel dela.
        let Some(pane_id) = self.workspace.tab(tab_id).map(|t| t.panes().focused_id()) else {
            return;
        };
        let profile = &spawn_profile.resolved;
        // The pane records the profile it is launched with (ADR-0070 §4), so
        // a restored pane whose profile is gone is saved as the default.
        self.set_pane_profile(tab_id, pane_id, profile);
        // A new tab starts in the profile's `cwd` when it has one (it
        // overrides the one inherited from the active tab); a restored tab
        // keeps the directory it was saved in.
        let cwd = match origin {
            SpawnOrigin::New => profile.cwd.clone().or(cwd),
            SpawnOrigin::Restored | SpawnOrigin::Pinned => cwd.or_else(|| profile.cwd.clone()),
        };
        let (rows, cols) = self.grid_size(cell_metrics, style);
        let window_id = self.window.id();
        let tab = tab_id;
        let pane = pane_id;
        let proxy = proxy.clone();
        let cwd_exists = cwd.as_ref().is_none_or(|p| p.is_dir());
        // RF-12.12/RF-12.14 (ADR-0051 §1): calculado **antes** de
        // `resolve_tab_cwd` substituir `cwd` -- veja `project_file_
        // candidate_dir` para a regra em si.
        let project_dir = project_file_candidate_dir(origin, cwd_exists, cwd.as_deref());
        // Cuidado: o shell a considerar é o do perfil que **vai ser lançado
        // agora** (`profile`, de onde `pty_config.program` abaixo sai), nunca
        // `Tab::shell_name()` -- numa aba restaurada aquele valor veio do
        // arquivo de sessão, e os dois podem divergir se o usuário trocou
        // de shell ou editou o perfil entre uma execução e outra.
        // Um painel SSH não lê `.porecatu`: o diretório é do servidor.
        let project_outcome = project_dir
            .as_deref()
            .filter(|_| profile.ssh.is_none())
            .map(|dir| {
                porecatu_config::resolve_project_file(
                    dir,
                    &profile_spawn::display_name(profile),
                    project_file,
                    origin.project_trust(),
                )
            });
        let (cwd, missing_cwd_note) =
            session_writer::resolve_tab_cwd(cwd, cwd_exists, startup_directory);
        self.forget_missing_cwd(tab_id, pane_id, missing_cwd_note.as_ref(), cwd.as_ref());
        let pty_config = SpawnConfig {
            // `None` = detecta automaticamente (`porecatu_pty::spawn` cai em
            // `resolve_default_shell`) -- `program` presente tem
            // precedência total (doc de `SpawnConfig`).
            program: profile.program.clone(),
            args: profile.args.clone(),
            // `[shell.env]` (com o `env` do perfil por cima) é aplicado
            // **depois** do ambiente base (TERM/COLORTERM/...) por
            // `porecatu_pty::spawn` -- a config do usuário pode
            // sobrescrevê-lo (ADR-0012).
            env: profile.env.clone(),
            cwd: cwd.clone(),
            size: PtySize {
                rows: rows as u16,
                cols: cols as u16,
                pixel_width: 0,
                pixel_height: 0,
            },
        };

        let ssh_host = profile.ssh.as_ref().map(|ssh| ssh.host.clone());
        let ssh_name = profile.ssh.as_ref().map(|ssh| ssh.name.clone());
        let ssh_target = profile.ssh.as_ref().map(profile_spawn::ssh_target);
        let ssh_spawn = profile
            .ssh
            .as_ref()
            .map(|ssh| profile_spawn::ssh_spawn(ssh, rows as u16, cols as u16));
        // RF-20.33: a restored (or pinned) SSH pane never connects by itself.
        let dormant = origin.starts_ssh_dormant() && profile.ssh.is_some();
        let spec = match &ssh_spawn {
            Some(_) if dormant => BackendSpec::Dormant {
                rows: rows as u16,
                cols: cols as u16,
            },
            // Aba nova de um perfil SSH: conexão nova, sempre (ADR-0072 §5).
            Some(spawn) => BackendSpec::Ssh(spawn.clone()),
            None => BackendSpec::Local(pty_config),
        };
        let address = Arc::new(Mutex::new(PaneAddress {
            window: window_id,
            tab,
            pane,
        }));
        let wakeup = wakeup_closure(Arc::clone(&address), move |a| {
            let _ = proxy.send_event(Wakeup::TabDirty {
                window: a.window,
                tab: a.tab,
                pane: a.pane,
            });
        });
        match Terminal::spawn(spec, term_params.clone(), wakeup) {
            Ok(terminal) => {
                // O `cwd` local não vale para um servidor remoto.
                if ssh_host.is_none()
                    && let Some(missing) = &missing_cwd_note
                {
                    let text = msg::note::cwd_missing(&self.catalog, missing.display());
                    self.notices
                        .push(tab_id, pane_id, info_dialog(&self.catalog, &text));
                }
                // ADR-0075 §5: o estado da conexão é nota no grid.
                if let (Some(host), Some(name)) = (&ssh_host, &ssh_name) {
                    let text = ssh_start_note(&self.catalog, dormant, host, name);
                    let dialog = if dormant {
                        ConfirmDialog::ssh_dormant(&self.catalog, tab_id, pane_id, &text)
                    } else {
                        ConfirmDialog::ssh_connecting(&self.catalog, tab_id, pane_id, &text)
                    };
                    self.notices.push(tab_id, pane_id, dialog);
                }
                if let Some(id) = &spawn_profile.missing {
                    let text = msg::note::profile_missing(&self.catalog, id);
                    self.notices
                        .push(tab_id, pane_id, info_dialog(&self.catalog, &text));
                }
                // ADR-0051 §5/§6: `Ready` popula o pendente de escrita;
                // `Untrusted` popula o pendente de nota (drenado por
                // `App::check_project_file_notice`, que sabe se a nota desta
                // execução já saiu); `Unreadable` é por aba (RF-12.4), então
                // vira nota na hora, pelo mesmo caminho de `missing_cwd_note`;
                // `Disabled`/`NotFound`/`NoSection` não produzem nada.
                let (pending_project_command, pending_project_notice) = match project_outcome {
                    Some(porecatu_config::ProjectFileOutcome::Ready { command, .. }) => (
                        Some(PendingProjectCommand {
                            command,
                            first_output_at: None,
                            last_output_at: None,
                            give_up_at: now + PROJECT_COMMAND_TIMEOUT,
                        }),
                        None,
                    ),
                    Some(porecatu_config::ProjectFileOutcome::Untrusted { path }) => {
                        (None, Some(path))
                    }
                    Some(porecatu_config::ProjectFileOutcome::Unreadable { path, reason }) => {
                        let text = messages::project_file_unreadable(&self.catalog, &path, &reason);
                        self.notices.push(
                            tab_id,
                            pane_id,
                            ConfirmDialog::error_notice(
                                &self.catalog,
                                msg::dialog::notice::title(&self.catalog),
                                &text,
                            ),
                        );
                        (None, None)
                    }
                    _ => (None, None),
                };
                self.panes.insert(
                    (tab_id, pane_id),
                    PaneRuntime {
                        address,
                        terminal,
                        snapshot: GridSnapshot::default(),
                        spawn_cwd: cwd,
                        // An SSH pane has no local shell to invite to emit
                        // OSC 7, and the session never asks it for a local
                        // directory: it counts as "already has it".
                        received_osc7: ssh_host.is_some(),
                        #[cfg(windows)]
                        first_output_at: None,
                        pending_project_command,
                        pending_project_notice,
                        ssh_host,
                        ssh_target,
                        remote_cwd: None,
                        dormant,
                        ssh_spawn,
                        reconnecting: false,
                        connected: false,
                        link_dropped: false,
                    },
                );
            }
            Err(err) => {
                self.warnings.push(
                    Severity::Error,
                    msg::notice::spawn_failed::title(&self.catalog),
                    messages::terminal_spawn_error(&self.catalog, &err),
                    now,
                );
                self.touch_workspace(|ws| ws.close_tab(tab_id));
            }
        }
        self.sync_window_title();
    }

    /// RF-6.1/RF-6.3: sobe o `Terminal` de `pane_id`, recém-criado por um
    /// split (ou, no caminho de restauração de sessão, um painel que já
    /// existia na árvore gravada). Molde bem mais simples de
    /// [`Self::spawn_tab_runtime`]: nunca considera `.porecatu` (RF-6.24 é
    /// só do painel focado de uma aba restaurada, ADR-0053 §12, e quem
    /// sobe esse é sempre `spawn_tab_runtime`) -- mas **considera**, sim, a
    /// nota de `cwd` ausente (RF-3.10), pelo mesmo `resolve_tab_cwd` puro
    /// de `spawn_tab_runtime`: no split ao vivo o `cwd` herdado do painel
    /// de origem sempre existe (`cwd_exists` dá `true` e o caminho é
    /// idêntico ao anterior), mas o gravado na sessão de um painel
    /// **irmão** (não focado) pode ter sido apagado do disco entre a
    /// gravação e a restauração -- achado ao vivo nesta etapa, verificando
    /// o cenário 9 do PRD-014 com uma sessão nomeada de dois painéis.
    ///
    /// `pane_rect` vem de fora, em vez de `self.pane_box_rect(style,
    /// pane_id)`: aquele helper só enxerga a árvore da aba **ativa**
    /// (`Self::active_pane_layout`), e a restauração de sessão sobe
    /// painéis de abas que ainda não são a ativa da janela (RF-6.23, e
    /// `lazy_restore = false` sobe todas de uma vez).
    #[allow(clippy::too_many_arguments)]
    fn spawn_split_pane_runtime(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        cwd: Option<PathBuf>,
        pane_rect: Rect,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        style: &TabBarStyle,
        term_params: &TermParams,
        spawn_profile: &profile_spawn::SpawnProfile,
        now: Instant,
        startup_directory: &Option<PathBuf>,
        dormant: bool,
        share_connection: Option<porecatu_term::ConnectionId>,
    ) {
        let profile = &spawn_profile.resolved;
        self.set_pane_profile(tab_id, pane_id, profile);
        // The directory inherited from the origin pane (or saved) wins; the
        // profile's `cwd` only fills in when there is none.
        let cwd = cwd.or_else(|| profile.cwd.clone());
        let content = paint::pane_content_rect(pane_rect, style);
        let (rows, cols) = grid_size_for_rect(content, cell_metrics);
        let window_id = self.window.id();
        let proxy = proxy.clone();
        let cwd_exists = cwd.as_ref().is_none_or(|p| p.is_dir());
        let (cwd, missing_cwd_note) =
            session_writer::resolve_tab_cwd(cwd, cwd_exists, startup_directory);
        self.forget_missing_cwd(tab_id, pane_id, missing_cwd_note.as_ref(), cwd.as_ref());
        let pty_config = SpawnConfig {
            program: profile.program.clone(),
            args: profile.args.clone(),
            env: profile.env.clone(),
            cwd: cwd.clone(),
            size: PtySize {
                rows: rows as u16,
                cols: cols as u16,
                pixel_width: 0,
                pixel_height: 0,
            },
        };
        let ssh_host = profile.ssh.as_ref().map(|ssh| ssh.host.clone());
        let ssh_name = profile.ssh.as_ref().map(|ssh| ssh.name.clone());
        let ssh_target = profile.ssh.as_ref().map(profile_spawn::ssh_target);
        let ssh_spawn = profile
            .ssh
            .as_ref()
            .map(|ssh| profile_spawn::ssh_spawn(ssh, rows as u16, cols as u16));
        let spec = match &ssh_spawn {
            Some(_) if dormant => BackendSpec::Dormant {
                rows: rows as u16,
                cols: cols as u16,
            },
            // RF-20.23: dividir um painel SSH abre um canal na **mesma
            // conexão**, sem autenticar de novo. Sem conexão viva para
            // dividir, abre uma própria, como uma aba nova.
            Some(spawn) => {
                let mut spawn = spawn.clone();
                if let Some(id) = share_connection
                    && porecatu_term::connection_is_alive(id)
                {
                    spawn.connection = porecatu_term::Connection::Share(id);
                }
                BackendSpec::Ssh(spawn)
            }
            None => BackendSpec::Local(pty_config),
        };
        let address = Arc::new(Mutex::new(PaneAddress {
            window: window_id,
            tab: tab_id,
            pane: pane_id,
        }));
        let wakeup = wakeup_closure(Arc::clone(&address), move |a| {
            let _ = proxy.send_event(Wakeup::TabDirty {
                window: a.window,
                tab: a.tab,
                pane: a.pane,
            });
        });
        match Terminal::spawn(spec, term_params.clone(), wakeup) {
            Ok(terminal) => {
                if ssh_host.is_none()
                    && let Some(missing) = &missing_cwd_note
                {
                    let text = msg::note::cwd_missing(&self.catalog, missing.display());
                    self.notices
                        .push(tab_id, pane_id, info_dialog(&self.catalog, &text));
                }
                if let (Some(host), Some(name)) = (&ssh_host, &ssh_name) {
                    let text = ssh_start_note(&self.catalog, dormant, host, name);
                    let dialog = if dormant {
                        ConfirmDialog::ssh_dormant(&self.catalog, tab_id, pane_id, &text)
                    } else {
                        ConfirmDialog::ssh_connecting(&self.catalog, tab_id, pane_id, &text)
                    };
                    self.notices.push(tab_id, pane_id, dialog);
                }
                if let Some(id) = &spawn_profile.missing {
                    let text = msg::note::profile_missing(&self.catalog, id);
                    self.notices
                        .push(tab_id, pane_id, info_dialog(&self.catalog, &text));
                }
                self.panes.insert(
                    (tab_id, pane_id),
                    PaneRuntime {
                        address,
                        terminal,
                        snapshot: GridSnapshot::default(),
                        spawn_cwd: cwd,
                        received_osc7: ssh_host.is_some(),
                        #[cfg(windows)]
                        first_output_at: None,
                        pending_project_command: None,
                        pending_project_notice: None,
                        ssh_host,
                        ssh_target,
                        remote_cwd: None,
                        dormant,
                        ssh_spawn,
                        reconnecting: false,
                        connected: false,
                        link_dropped: false,
                    },
                );
            }
            Err(err) => {
                self.warnings.push(
                    Severity::Error,
                    msg::notice::spawn_failed::title(&self.catalog),
                    messages::terminal_spawn_error(&self.catalog, &err),
                    now,
                );
                // Desfaz o split: fechar o painel devolve o espaço ao
                // irmão (`PaneTree::close`), em vez de deixar uma folha
                // sem `PaneRuntime` na árvore.
                if let Some(tab) = self.workspace.tab_mut(tab_id) {
                    tab.panes_mut().close(pane_id);
                }
            }
        }
        self.sync_window_title();
    }

    /// ADR-0092 §5: starts the runtimes of restored tabs -- `SpawnOrigin::Restored`,
    /// saved profile of the focused pane, `cwd` with fallback (RF-3.10), `.porecatu`
    /// once in the focused pane, sibling panes (RF-6.23). The one place for it:
    /// session restore at startup, a named session in a new window and a named
    /// session appended to the current window (PRD-023) all call this. Which
    /// tabs start (eager vs `lazy_restore`) is the caller's decision.
    #[allow(clippy::too_many_arguments)]
    fn start_restored_tabs(
        &mut self,
        ids: &[TabId],
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        startup_directory: &Option<PathBuf>,
        now: Instant,
    ) {
        for &tab_id in ids {
            let cwd = self.workspace.tab(tab_id).and_then(|t| t.cwd().cloned());
            let saved_profile = self
                .workspace
                .tab(tab_id)
                .and_then(|t| t.panes().focused().profile().map(str::to_owned));
            let spawn_profile = profile_spawn::restored_profile(config, saved_profile.as_deref());
            self.spawn_tab_runtime(
                tab_id,
                cwd,
                cell_metrics,
                proxy,
                now,
                style,
                term_params,
                &spawn_profile,
                SpawnOrigin::Restored,
                &config.project_file,
                startup_directory,
            );
            // RF-6.23: sobe todos os painéis da árvore de uma vez, não só
            // o focado -- mesma razão de `Self::ensure_active_tab_started`.
            // Os irmãos primeiro: `start_live_panes` pula os SSH dormentes
            // (RF-20.33), e só os conhece depois de subirem.
            self.spawn_restored_sibling_panes(
                tab_id,
                cell_metrics,
                proxy,
                style,
                term_params,
                config,
                now,
                startup_directory,
            );
        }
    }

    /// RF-6.23: sobe os painéis da árvore de `tab_id` que ainda não têm
    /// `PaneRuntime` -- chamado depois de [`Self::spawn_tab_runtime`], que
    /// já subiu o painel **focado** (o único que considera `.porecatu`,
    /// RF-6.24/ADR-0053 §12). O layout é calculado direto da árvore de
    /// `tab_id`, nunca via [`Self::pane_box_rect`] (que só enxerga a aba
    /// ativa) -- com `lazy_restore = false`, `open_window_from_session`
    /// sobe abas em segundo plano também.
    ///
    /// Serve também as fixadas abertas no arranque (ADR-0086 §5,
    /// `open_pinned_tabs_into`): o irmão nunca é candidato a `.porecatu` (só
    /// o painel focado é, e `spawn_tab_runtime` já o tratou com
    /// `SpawnOrigin::Pinned`), e o `cwd` gravado e o SSH dormente são
    /// exatamente as regras de `Pinned`, então não há origem a passar --
    /// `spawn_split_pane_runtime` não tem o conceito.
    #[allow(clippy::too_many_arguments)]
    fn spawn_restored_sibling_panes(
        &mut self,
        tab_id: TabId,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        now: Instant,
        startup_directory: &Option<PathBuf>,
    ) {
        let Some(tab) = self.workspace.tab(tab_id) else {
            return;
        };
        let focused = tab.panes().focused_id();
        let box_rect = self.active_tab_box_rect(style);
        // ADR-0070 §4: each sibling launches the profile it was saved with,
        // resolved now, when the process starts.
        let siblings: Vec<(PaneId, Option<PathBuf>, Rect, profile_spawn::SpawnProfile)> =
            panes::layout(tab.panes(), box_rect, style)
                .into_iter()
                .filter(|(id, _)| *id != focused)
                .filter_map(|(id, rect)| {
                    tab.panes().pane(id).map(|p| {
                        let profile = profile_spawn::restored_profile(config, p.profile());
                        (id, p.cwd().cloned(), rect, profile)
                    })
                })
                .collect();
        for (pane_id, cwd, pane_rect, spawn_profile) in siblings {
            if self.panes.contains_key(&(tab_id, pane_id)) {
                continue;
            }
            self.spawn_split_pane_runtime(
                tab_id,
                pane_id,
                cwd,
                pane_rect,
                cell_metrics,
                proxy,
                style,
                term_params,
                &spawn_profile,
                now,
                startup_directory,
                // RF-20.33: an SSH sibling waits for its own gesture.
                spawn_profile.resolved.ssh.is_some(),
                None,
            );
        }
    }

    /// RF-6.1/RF-6.2/RF-6.3/RF-6.4: divide o painel focado da aba ativa.
    /// Simula o split numa árvore clonada **antes** de tocar a de
    /// verdade -- barato (só a árvore, sem PTY) -- para recusar (canal 1
    /// do ADR-0014) quando qualquer um dos dois painéis resultantes
    /// ficaria abaixo de `[panes] min_columns`/`min_rows`, calculado com a
    /// mesma `panes::layout` que desenha o vão, nunca uma conta paralela.
    #[allow(clippy::too_many_arguments)]
    fn action_split_pane(
        &mut self,
        axis: SplitAxis,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        panes_config: &porecatu_config::Panes,
        startup_directory: &Option<PathBuf>,
    ) {
        let Some(tab_id) = self.workspace.active_tab() else {
            return;
        };
        let Some(tab) = self.workspace.tab(tab_id) else {
            return;
        };
        let focused = tab.panes().focused_id();
        // RF-7.15/ADR-0070 §2: dividir lança o perfil do painel de origem,
        // `None` (o `[shell]`) inclusive -- nunca consulta o padrão.
        let spawn_profile = profile_spawn::split_profile(config, tab.panes().focused().profile());
        let shell_name = profile_spawn::display_name(&spawn_profile.resolved);
        // RF-6.3: o painel novo herda o `cwd` do painel de origem -- o
        // mesmo valor que a barra de status/o título já mostram para ele.
        let cwd = tab.cwd().cloned();

        let mut trial = tab.panes().clone();
        if trial
            .split(focused, axis, shell_name.clone(), cwd.clone())
            .is_none()
        {
            return;
        }
        let box_rect = self.active_tab_box_rect(style);
        let trial_layout = panes::layout(&trial, box_rect, style);
        if !all_panes_meet_minimum(&trial_layout, style, cell_metrics, panes_config) {
            self.warnings.push(
                Severity::Warning,
                msg::notice::pane_too_small::title(&self.catalog),
                msg::notice::pane_too_small::body(
                    &self.catalog,
                    panes_config.min_columns,
                    panes_config.min_rows,
                ),
                now,
            );
            return;
        }

        let Some(tab) = self.workspace.tab_mut(tab_id) else {
            return;
        };
        let Some(new_pane_id) = tab
            .panes_mut()
            .split(focused, axis, shell_name, cwd.clone())
        else {
            return;
        };
        let new_pane_rect = self.pane_box_rect(style, new_pane_id);
        // RF-20.23: the new pane joins the connection of the one it came from,
        // when that one is a live SSH pane (not dormant, not reconnecting).
        let share_connection = self
            .panes
            .get(&(tab_id, focused))
            .filter(|rt| rt.ssh_spawn.is_some() && !rt.dormant && !rt.reconnecting)
            .and_then(|rt| rt.terminal.connection_id());
        self.spawn_split_pane_runtime(
            tab_id,
            new_pane_id,
            cwd,
            new_pane_rect,
            cell_metrics,
            proxy,
            style,
            term_params,
            &spawn_profile,
            now,
            startup_directory,
            // A split is the user asking for "one more of these": it connects.
            false,
            share_connection,
        );
        // O painel de origem encolheu na árvore, mas o `Terminal` dele já
        // existia antes do split e não sabe disso sozinho -- sem isto, um
        // programa em tela cheia (ex. o Claude Code CLI) continua achando
        // que tem a aba inteira depois de dividida. Mesma varredura que
        // `resize_to`/o arraste do divisor já fazem; redimensionar de novo
        // o painel novo (que `spawn_split_pane_runtime` já subiu no
        // tamanho certo) é barato e não erra nada.
        self.resize_tab_panes(tab_id, cell_metrics, style);
        self.mark_session_dirty();
    }

    /// RF-6.8: move o foco para o vizinho geométrico -- `focus_in_direction`
    /// já existe no core desde a etapa 2. O que é de janela: título e barra
    /// de status seguem o painel focado (RF-6.17/RF-6.19), e trocar de
    /// painel fecha a busca (mesma regra de trocar de aba, conferida a cada
    /// redraw).
    fn action_focus_pane(&mut self, direction: PaneDirection) {
        let Some(tab_id) = self.workspace.active_tab() else {
            return;
        };
        let Some(tab) = self.workspace.tab_mut(tab_id) else {
            return;
        };
        if tab.panes_mut().focus_in_direction(direction) {
            self.sync_window_title();
        }
    }

    /// ADR-0037 §2: o shell sobe no primeiro foco, por qualquer caminho de
    /// ativação -- chamado uma vez por evento de janela, no fim de
    /// [`App::window_event`], depois que qualquer clique/atalho já
    /// ativou a aba no `Workspace`. Sem-op na maioria absoluta das
    /// chamadas (aba ativa já `Running`, ou nenhuma aba ativa) -- só faz
    /// algo quando encontra `NotStarted`, o que a restauração de sessão
    /// (F5 etapa 4, `lazy_restore = true`) agora produz de verdade em toda
    /// aba que não é a ativa de cada janela.
    ///
    /// Roda **antes** de qualquer tecla chegar ao terminal porque é
    /// chamado no mesmo evento que ativou a aba, antes do próximo evento
    /// (`KeyboardInput` seguinte) poder rotear uma tecla para ela -- não
    /// existe janela de tempo em que a aba ativa esteja `NotStarted` e
    /// receba tecla (ADR-0037 §2, risco da tabela).
    #[allow(clippy::too_many_arguments)]
    fn ensure_active_tab_started(
        &mut self,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
        startup_directory: &Option<PathBuf>,
    ) {
        let Some(id) = self.workspace.active_tab() else {
            return;
        };
        self.start_tab(
            id,
            cell_metrics,
            proxy,
            now,
            style,
            term_params,
            config,
            project_file,
            startup_directory,
        );
    }

    /// Starts the tab `id` if it is a `NotStarted` one that has nothing yet:
    /// the body of [`Self::ensure_active_tab_started`] (the tab that became
    /// active, by any path) and of the remote `start-pane` (a tab the phone
    /// asks to start, which **stays** inactive: PRD-025, ADR-0107 section 1).
    /// `true` when it spawned something. Everything it does is on the tab
    /// `id`, never on the active one.
    #[allow(clippy::too_many_arguments)]
    fn start_tab(
        &mut self,
        id: TabId,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
        startup_directory: &Option<PathBuf>,
    ) -> bool {
        let Some(tab) = self.workspace.tab(id) else {
            return false;
        };
        if !tab.is_not_started() {
            return false;
        }
        // RF-20.33: a focused SSH pane stays `NotStarted` in the model after
        // its dormant runtime exists -- the tab has been dealt with already.
        if self.panes.contains_key(&(id, tab.panes().focused_id())) {
            return false;
        }
        let cwd = tab.cwd().cloned();
        // ADR-0070 §4: o perfil é resolvido agora, no primeiro foco -- ele
        // pode ter sido editado entre a restauração e este momento.
        let spawn_profile =
            profile_spawn::restored_profile(config, tab.panes().focused().profile());
        // ADR-0037 §1/ADR-0051 §1: `NotStarted` só é criada pela
        // restauração de sessão -- este caminho é sempre `Restored`.
        self.spawn_tab_runtime(
            id,
            cwd,
            cell_metrics,
            proxy,
            now,
            style,
            term_params,
            &spawn_profile,
            SpawnOrigin::Restored,
            project_file,
            startup_directory,
        );
        // Formaliza a transição no modelo só depois do spawn de verdade --
        // se `spawn_tab_runtime` desfez a aba (erro), `tab_mut` abaixo
        // devolve `None` e não há nada a marcar. RF-6.23: o gatilho
        // continua sendo o foco da aba, mas ele sobe **todos** os painéis
        // dela de uma vez -- `Tab::start()` só formaliza o focado, então
        // cada painel da árvore recebe o próprio `Pane::start()` aqui.
        self.spawn_restored_sibling_panes(
            id,
            cell_metrics,
            proxy,
            style,
            term_params,
            config,
            now,
            startup_directory,
        );
        self.start_live_panes(id);
        // RF-20.33: this is where a dormant SSH pane becomes the active one
        // (`Ctrl+Tab`, `tab.goto_N`, the tab the restore picked). Gaining
        // focus is not a gesture on the pane, and the one decision says so.
        if profile_spawn::gesture_connects(profile_spawn::PaneGesture::Focus)
            && let Some(pane) = self
                .focused_pane_of(id)
                .filter(|pane| self.is_dormant(id, *pane))
        {
            self.connect_dormant_pane(id, pane, config, startup_directory, now);
        }
        true
    }

    /// Formaliza `NotStarted -> Running` em todo painel da aba que ganhou um
    /// processo -- ou seja, em todos menos os SSH dormentes (RF-20.33), que
    /// só `Self::connect_dormant_pane` inicia. Roda **depois** de os painéis
    /// irmãos subirem, para já ver quais ficaram dormentes.
    fn start_live_panes(&mut self, tab_id: TabId) {
        let Some(tab) = self.workspace.tab_mut(tab_id) else {
            return;
        };
        for pane in tab.panes_mut().panes_mut() {
            if !self
                .panes
                .get(&(tab_id, pane.id()))
                .is_some_and(|rt| rt.dormant)
            {
                pane.start();
            }
        }
    }

    fn is_dormant(&self, tab: TabId, pane: PaneId) -> bool {
        self.panes.get(&(tab, pane)).is_some_and(|rt| rt.dormant)
    }

    /// O painel focado da aba ativa, se for um SSH dormente.
    fn dormant_focused_pane(&self) -> Option<(TabId, PaneId)> {
        let tab = self.workspace.active_tab()?;
        let pane = self.focused_pane_of(tab)?;
        self.is_dormant(tab, pane).then_some((tab, pane))
    }

    /// Aba que não tem nenhum processo ainda -- `NotStarted` **e** sem
    /// runtime. Uma aba cujo painel focado é um SSH dormente também é
    /// `NotStarted` no modelo, mas tem runtime (o motor com a nota) e outros
    /// painéis podem ter processo: ela passa pela agregação normal.
    fn tab_has_nothing_running(&self, id: TabId) -> bool {
        self.workspace.tab(id).is_some_and(|t| {
            t.is_not_started() && !self.panes.contains_key(&(id, t.panes().focused_id()))
        })
    }

    /// RF-20.33: o primeiro gesto do usuário sobre um painel SSH restaurado
    /// -- clique nele ou `Enter` com ele focado -- liga o backend ao motor que
    /// já está lá. O perfil é resolvido agora, como em todo spawn
    /// (ADR-0070 §4): se ele deixou de ser SSH desde a restauração, sobe o
    /// que ele é hoje.
    fn connect_dormant_pane(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        config: &porecatu_config::Config,
        startup_directory: &Option<PathBuf>,
        now: Instant,
    ) {
        if !self.is_dormant(tab_id, pane_id) {
            return;
        }
        let saved = self
            .workspace
            .tab(tab_id)
            .and_then(|t| t.panes().pane(pane_id))
            .and_then(|p| p.profile().map(str::to_owned));
        let spawn_profile = profile_spawn::restored_profile(config, saved.as_deref());
        let profile = &spawn_profile.resolved;
        self.set_pane_profile(tab_id, pane_id, profile);
        let Some(runtime) = self.panes.get_mut(&(tab_id, pane_id)) else {
            return;
        };
        let (rows, cols) = match (runtime.snapshot.rows, runtime.snapshot.cols) {
            (0, _) | (_, 0) => (24, 80),
            (rows, cols) => (rows as u16, cols as u16),
        };
        let spec = match &profile.ssh {
            Some(ssh) => BackendSpec::Ssh(profile_spawn::ssh_spawn(ssh, rows, cols)),
            None => BackendSpec::Local(SpawnConfig {
                program: profile.program.clone(),
                args: profile.args.clone(),
                env: profile.env.clone(),
                cwd: profile
                    .cwd
                    .clone()
                    .or_else(|| startup_directory.clone())
                    .filter(|dir| dir.is_dir()),
                size: PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                },
            }),
        };
        match runtime.terminal.reattach(spec) {
            Ok(()) => {
                runtime.dormant = false;
                runtime.ssh_host = profile.ssh.as_ref().map(|ssh| ssh.host.clone());
                runtime.ssh_target = profile.ssh.as_ref().map(profile_spawn::ssh_target);
                runtime.received_osc7 = runtime.ssh_host.is_some();
                runtime.remote_cwd = None;
                if let Some(ssh) = &profile.ssh {
                    let text = messages::ssh_connecting_note(&self.catalog, &ssh.host);
                    // O aviso de "Enter para conectar" cumpriu o papel.
                    self.forget_notice(dialog::NoticeSlot::Dormant(tab_id, pane_id));
                    self.notices.push(
                        tab_id,
                        pane_id,
                        ConfirmDialog::ssh_connecting(&self.catalog, tab_id, pane_id, &text),
                    );
                }
                if let Some(id) = &spawn_profile.missing {
                    let text = msg::note::profile_missing(&self.catalog, id);
                    self.notices
                        .push(tab_id, pane_id, info_dialog(&self.catalog, &text));
                }
                if let Some(pane) = self
                    .workspace
                    .tab_mut(tab_id)
                    .and_then(|t| t.panes_mut().pane_mut(pane_id))
                {
                    pane.start();
                }
                self.mark_session_dirty();
            }
            Err(err) => {
                self.warnings.push(
                    Severity::Error,
                    msg::notice::spawn_failed::title(&self.catalog),
                    messages::terminal_spawn_error(&self.catalog, &err),
                    now,
                );
            }
        }
        self.sync_window_title();
    }

    /// Fecha uma aba sem perguntar: sinaliza o processo sem bloquear
    /// (ADR-0017 item 4 -- `Terminal::close` devolve na hora) e remove do
    /// `Workspace`. Mesmo caminho serve tanto para `tab.close` já
    /// confirmado (ou sem necessidade de confirmar) quanto para o
    /// encerramento natural do processo com código zero (RF-1.3). Devolve
    /// `true` se a janela ficou sem abas -- quem chama decide o que fazer
    /// (fechar a janela, sair do app).
    fn close_tab_unconditionally(&mut self, id: TabId) -> bool {
        if self.rename.editing_tab() == Some(id) {
            self.rename = RenameState::Idle;
        }
        if self.context_menu.is_some_and(|m| m.tab == id) {
            self.context_menu = None;
        }
        // ADR-0021 §2: fechar aba selecionada tira-a da seleção; a ordem
        // precisa ser capturada antes de `workspace.close_tab` -- é nela que
        // "âncora mais próxima" faz sentido.
        let order: Vec<TabId> = self.workspace.visual_order().collect();
        self.selection.remove_tab(id, &order);
        // ADR-0053 §10: fecha todos os painéis da aba, não só o focado --
        // capturado antes de `workspace.close_tab` desfazer a árvore.
        let mut waits = Vec::new();
        if let Some(tab) = self.workspace.tab(id) {
            for pane in tab.panes().leaves_in_order() {
                if let Some(runtime) = self.panes.remove(&(id, pane)) {
                    waits.push(runtime.terminal.close());
                }
            }
        }
        self.track_closing(waits);
        self.touch_workspace(|ws| ws.close_tab(id));
        self.sync_window_title();
        self.workspace.active_tab().is_none()
    }

    /// RF-6.10: fecha `pane_id` sem perguntar, devolvendo o espaço ao
    /// irmão (`PaneTree::close`). **Nunca** chamado para o último painel de
    /// uma aba -- fechar o último é fechar a aba inteira, que é
    /// `close_tab_unconditionally` (`action_close_pane` decide qual dos
    /// dois vale antes de chamar).
    fn close_pane_unconditionally(
        &mut self,
        tab_id: TabId,
        pane_id: PaneId,
        cell_metrics: CellMetrics,
        style: &TabBarStyle,
    ) {
        if let Some(runtime) = self.panes.remove(&(tab_id, pane_id)) {
            self.track_closing([runtime.terminal.close()]);
        }
        if let Some(tab) = self.workspace.tab_mut(tab_id) {
            tab.panes_mut().close(pane_id);
        }
        if self.search.as_ref().is_some_and(|s| s.pane() == pane_id) {
            self.search = None;
        }
        // O irmão que absorveu o espaço (`PaneTree::close`) cresceu na
        // árvore, mas o `Terminal` dele continua no tamanho antigo, menor
        // -- mesma razão do resize que falta em `action_split_pane`.
        self.resize_tab_panes(tab_id, cell_metrics, style);
        self.sync_window_title();
        self.mark_session_dirty();
    }

    /// Keeps the shutdown confirmations of closed panes until they arrive, so
    /// that closing the window can wait for them (ADR-0121). The ones that
    /// already arrived are dropped here: the list never outgrows the panes
    /// still being torn down.
    fn track_closing(&mut self, waits: impl IntoIterator<Item = porecatu_term::ShutdownWait>) {
        self.closing.retain(|wait| !wait.is_done());
        self.closing.extend(waits);
    }

    /// Sincroniza o título da janela do SO com o título da aba ativa
    /// (RF-1.7, já com a precedência do ADR-0017 aplicada por
    /// `Tab::title`). Chamado depois de qualquer mudança que possa afetar
    /// o resultado: nova aba, fechar, ativar, título vindo do processo,
    /// renomear.
    fn sync_window_title(&self) {
        self.window.set_title(self.window_title());
    }

    /// The title the title bar shows: the active tab's, or the app's name.
    /// The remote access sends the same text (PRD-025 RF-25.17).
    fn window_title(&self) -> &str {
        self.workspace
            .active_tab()
            .and_then(|id| self.workspace.tab(id))
            .map(|tab| tab.title())
            .unwrap_or("Porecatu")
    }

    /// A backend question (password, passphrase, host key) of the pane waits
    /// for an answer: queued until the user gets to the pane, or already in
    /// the dialog (ADR-0107 section 6, PRD-025 `AwaitingDesktop`).
    fn prompt_pending(&self, tab: TabId, pane: PaneId) -> bool {
        self.pending_prompts.has_pane(tab, pane)
            || self.dialog.as_ref().is_some_and(|dialog| {
                matches!(
                    dialog.action,
                    DialogAction::HostKey(t, p, _) | DialogAction::Secret(t, p, _)
                        if t == tab && p == pane
                )
            })
    }

    /// Confirma o rename em andamento, se algum (RF-1.8/RF-1.9): buffer
    /// vazio limpa o título customizado (volta ao automático); não-vazio
    /// vira o novo `custom_title`. Chamado por `Enter` e por "blur" --
    /// clicar em outra aba, ou fechar a que está sendo renomeada, também
    /// confirma (espec. §2.5: "Confirma em Enter e no blur").
    fn commit_rename(&mut self) {
        let RenameState::Editing { tab, field } = std::mem::take(&mut self.rename) else {
            return;
        };
        self.set_tab_title(tab, normalized_title(field.text()));
    }

    /// Sets (`Some`) or clears (`None`) the custom title of the tab `id`, and
    /// makes the session and the window title follow. The one place for the
    /// inline rename (`commit_rename`) and the remote `rename-tab`.
    fn set_tab_title(&mut self, id: TabId, title: Option<String>) {
        if let Some(t) = self.workspace.tab_mut(id) {
            t.set_custom_title(title);
            self.mark_session_dirty();
        }
        self.sync_window_title();
    }

    #[allow(clippy::too_many_arguments)]
    fn action_new_tab(
        &mut self,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
    ) {
        if self.rename.editing_tab().is_some() {
            self.commit_rename();
        }
        let cwd = self.new_tab_cwd(NewTabTarget::ActiveGroup, startup_directory);
        self.open_tab(
            cell_metrics,
            proxy,
            cwd,
            now,
            NewTabTarget::ActiveGroup,
            style,
            term_params,
            config,
            project_file,
            startup_directory,
            true,
            None,
        );
    }

    /// `tab.new` e o item "Nova aba": [`Self::action_new_tab`] e, com a ativa
    /// **fixada**, a trilha rola até a aba nova já agora (ADR-0087 §6,
    /// RF-1.18) -- ela nasce num *run* implícito no fim da trilha
    /// (`Workspace::append_tab`). Toda aba aberta e ativada também rola no
    /// próximo quadro (`reveal_active_pending`): a que nasce ao lado de uma
    /// ativa na borda direita da vista também fica fora dela.
    #[allow(clippy::too_many_arguments)]
    fn action_new_tab_revealing(
        &mut self,
        gpu: &mut GpuContext,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
    ) {
        let from_pinned = self
            .workspace
            .active_tab()
            .is_some_and(|id| self.workspace.is_pinned(id));
        self.action_new_tab(
            cell_metrics,
            proxy,
            startup_directory,
            now,
            style,
            term_params,
            config,
            project_file,
        );
        if from_pinned {
            self.ensure_active_tab_visible(gpu, style);
        }
    }

    /// RF-1.6 (ADR-0017, ADR-0034): fechar a aba ativa pede confirmação
    /// quando ela tem tela alternativa/reporte de mouse ligado, **ou**
    /// (Windows, ADR-0034) mais de um processo no Job do shell -- os dois
    /// sinais que o app observa sem varrer a árvore de processos. A chave
    /// `confirm_close_with_process` governa os dois juntos. Sem
    /// confirmação, fecha direto -- e se isso esvaziou a janela (pedido do
    /// usuário), quem chama fecha a janela.
    fn action_close_tab(
        &mut self,
        confirm_close_with_process: bool,
        catalog: &Catalog,
    ) -> Option<TabCloseOutcome> {
        let id = self.workspace.active_tab()?;
        self.close_tab_outcome(id, confirm_close_with_process, catalog)
    }

    /// O que fechar `id` por gesto (`tab.close`, o item do menu, o botão de
    /// fechar) faz primeiro -- um só lugar para os três caminhos, para a
    /// regra do RF-1.6 e a da fixada (RF-21.23) nunca divergirem entre eles.
    ///
    /// Uma aba **fixada** abre sempre o diálogo de fixada, fora de
    /// `confirm_close_with_process`; se ela também confirmaria pelo RF-1.6, a
    /// frase de processo ativo entra no **mesmo** diálogo (ADR-0086 §7). Quem
    /// responde é `App::run_dialog_action` (`ClosePinnedTab`), que também
    /// tira a entrada da lista.
    fn close_tab_outcome(
        &mut self,
        id: TabId,
        confirm_close_with_process: bool,
        catalog: &Catalog,
    ) -> Option<TabCloseOutcome> {
        match self.tab_close_ask(id, confirm_close_with_process)? {
            pinned::CloseAsk::Direct => {
                let window_empty = self.close_tab_unconditionally(id);
                Some(TabCloseOutcome::Closed { window_empty })
            }
            ask => {
                let title = self
                    .workspace
                    .tab(id)
                    .map(|t| t.title().to_string())
                    .unwrap_or_default();
                Some(TabCloseOutcome::Dialog(match ask {
                    pinned::CloseAsk::Pinned { active_process } => {
                        ConfirmDialog::close_pinned_tab(catalog, &title, id, active_process)
                    }
                    _ => ConfirmDialog::close_tab(catalog, &title, id),
                }))
            }
        }
    }

    /// What closing the tab `id` asks first, with no side effect: the one
    /// decision of the three gestures (`tab.close`, the menu item, the close
    /// button) and of the remote `close-tab` (PRD-025, ADR-0107 section 3),
    /// which answers it with a `confirm-request` to the phone instead of a
    /// dialog. `None` for an unknown tab.
    fn tab_close_ask(
        &self,
        id: TabId,
        confirm_close_with_process: bool,
    ) -> Option<pinned::CloseAsk> {
        let pinned = self.workspace.is_pinned(id);
        // ADR-0037 §3: checagem antes da detecção do ADR-0034, não uma
        // exceção dentro dela. Aba `NotStarted` não tem `ProcessGroup`.
        let process_would_confirm = !self.tab_has_nothing_running(id)
            // ADR-0053 §10: fechar a aba pergunta se **qualquer** painel dela
            // tem processo ativo -- não só o focado. Diferente de
            // `action_close_pane`, que fecha um painel só e por isso olha
            // apenas o runtime dele.
            && any_pane_needs_confirmation(
                confirm_close_with_process,
                self.workspace
                    .tab(id)?
                    .panes()
                    .leaves_in_order()
                    .iter()
                    .filter_map(|pane| self.panes.get(&(id, *pane)))
                    .map(|runtime| (runtime.terminal.modes(), runtime.liveness())),
            );
        Some(pinned::close_ask(pinned, process_would_confirm))
    }

    /// Whether closing the pane (not the last of its tab) asks first: RF-1.6
    /// over **that pane's** runtime. A pane with no runtime has nothing to
    /// lose. Shared by `pane.close` and the remote `close-pane`.
    fn pane_close_needs_confirmation(
        &self,
        tab_id: TabId,
        pane_id: PaneId,
        confirm_close_with_process: bool,
    ) -> bool {
        self.panes.get(&(tab_id, pane_id)).is_some_and(|runtime| {
            should_confirm_tab_close(
                confirm_close_with_process,
                runtime.terminal.modes(),
                liveness_needs_confirmation(runtime.liveness()),
            )
        })
    }

    /// RF-6.10: fecha o painel **focado**. Fechar o último painel de uma
    /// aba fecha a aba inteira -- mesmo caminho de `action_close_tab`
    /// (inclusive a confirmação agregada do ADR-0053 §10, porque nesse
    /// caso "fechar o painel" e "fechar a aba" são o mesmo gesto).
    /// Confirmação de um painel que não é o último olha só o runtime
    /// **dele** (RF-1.6 sobre o painel, não a aba).
    fn action_close_pane(
        &mut self,
        confirm_close_with_process: bool,
        cell_metrics: CellMetrics,
        style: &TabBarStyle,
        catalog: &Catalog,
    ) -> Option<TabCloseOutcome> {
        let tab_id = self.workspace.active_tab()?;
        let tab = self.workspace.tab(tab_id)?;
        let pane_id = tab.panes().focused_id();
        if tab.panes().leaves_in_order().len() <= 1 {
            return self.action_close_tab(confirm_close_with_process, catalog);
        }
        self.panes.get(&(tab_id, pane_id))?;
        if self.pane_close_needs_confirmation(tab_id, pane_id, confirm_close_with_process) {
            let title = tab.title().to_string();
            return Some(TabCloseOutcome::Dialog(ConfirmDialog::close_pane(
                catalog, &title, tab_id, pane_id,
            )));
        }
        self.close_pane_unconditionally(tab_id, pane_id, cell_metrics, style);
        Some(TabCloseOutcome::Closed {
            window_empty: false,
        })
    }

    fn action_rename_start(&mut self) {
        let Some(id) = self.workspace.active_tab() else {
            return;
        };
        self.start_rename(id);
    }

    /// Starts the inline rename of `id` (the active tab for `tab.rename`, the
    /// clicked one for the context menu).
    fn start_rename(&mut self, id: TabId) {
        // ADR-0087 §6: uma fixada não tem rótulo onde editar -- `tab.rename`
        // com ela ativa não faz nada.
        if self.workspace.is_pinned(id) {
            return;
        }
        let Some(tab) = self.workspace.tab(id) else {
            return;
        };
        self.rename = RenameState::Editing {
            tab: id,
            field: TextFieldState::selected_all(tab.title()),
        };
    }

    fn action_next_tab(&mut self, gpu: &mut GpuContext, style: &TabBarStyle) {
        self.touch_workspace(|ws| ws.next_tab());
        self.sync_window_title();
        self.ensure_active_tab_visible(gpu, style);
    }

    fn action_prev_tab(&mut self, gpu: &mut GpuContext, style: &TabBarStyle) {
        self.touch_workspace(|ws| ws.prev_tab());
        self.sync_window_title();
        self.ensure_active_tab_visible(gpu, style);
    }

    /// RF-2.21 (`group.next`/`group.prev`): anda de grupo em grupo,
    /// caindo na última aba visitada do destino. O modelo faz o trabalho
    /// (`Workspace::next_group`, ADR-0020 §6); aqui só sobra o que é de
    /// janela -- título e trazer a aba nova para a vista, como em
    /// `tab.next`/`tab.prev`.
    ///
    /// Não há animação: grupo colapsado é pulado, então nada expande nem
    /// colapsa, e a trilha não reflui (ADR-0022 fecha a lista de
    /// consumidores do relógio em dois).
    fn action_group_step(&mut self, delta: isize, gpu: &mut GpuContext, style: &TabBarStyle) {
        let moved = if delta >= 0 {
            self.touch_workspace(Workspace::next_group)
        } else {
            self.touch_workspace(Workspace::prev_group)
        };
        if moved.is_some() {
            self.sync_window_title();
            self.ensure_active_tab_visible(gpu, style);
        }
    }

    /// `tab.goto_N`: índice sobre a ordem **navegável**, não a visual --
    /// aba de grupo colapsado sai da numeração, e colapsar renumera
    /// `Alt+1..9` (deliberado, ADR-0020 §2).
    fn action_goto(&mut self, navigable_index: usize, gpu: &mut GpuContext, style: &TabBarStyle) {
        self.touch_workspace(|ws| ws.activate_navigable_index(navigable_index));
        self.sync_window_title();
        self.ensure_active_tab_visible(gpu, style);
    }

    /// RF-1.17: reordenação por teclado, uma posição por vez, dentro do
    /// próprio grupo (`Workspace::move_tab` nunca move entre grupos --
    /// isso é o arraste/`tab.move_to_group` da etapa 6). Por isso a
    /// posição-alvo vem da ordem *dentro do grupo* da aba ativa, não da
    /// ordem visual da janela inteira -- com mais de um grupo (F3) as duas
    /// divergem.
    ///
    /// Com a ativa **fixada** (RF-21.11, ADR-0086 §1) a reordenação é a da
    /// zona (`Workspace::move_pinned`) e **para na borda**: nunca atravessa
    /// para a trilha. Devolve `true` quando a ordem da zona mudou -- quem
    /// chama leva a nova ordem à lista de fixadas e a grava
    /// ([`App::sync_pinned_order`]); a lista é do processo, não da janela.
    fn action_move_tab(&mut self, delta: isize, gpu: &mut GpuContext, style: &TabBarStyle) -> bool {
        let Some(active) = self.workspace.active_tab() else {
            return false;
        };
        if self.workspace.is_pinned(active) {
            let Some(target) = pinned::zone_move_target(self.workspace.pinned(), active, delta)
            else {
                return false;
            };
            self.touch_workspace(|ws| ws.move_pinned(active, target));
            return true;
        }
        let Some(group_id) = self.workspace.group_of_tab(active) else {
            return false;
        };
        let Some(group) = self.workspace.group(group_id) else {
            return false;
        };
        let order = group.tabs();
        let Some(index) = order.iter().position(|&id| id == active) else {
            return false;
        };
        let Some(target) = index.checked_add_signed(delta) else {
            return false;
        };
        if target >= order.len() {
            return false;
        }
        self.touch_workspace(|ws| ws.move_tab(active, target));
        self.ensure_active_tab_visible(gpu, style);
        false
    }

    /// Passo 1 do ADR-0008 (modo de captura): consome tudo, exceto `Esc` e
    /// `Enter` (que confirmam/cancelam), sem repassar nem pro roteamento de
    /// keybind nem pro terminal. `Ctrl+A`/`Cmd+A`, `Shift+seta`,
    /// `Home`/`End` e o texto digitado (com substituição de seleção) vêm
    /// de `apply_text_field_key` (ADR-0035), compartilhado com o editor de
    /// grupo; copiar, recortar e colar, por `edit_field_key` (ADR-0115).
    fn handle_rename_key(&mut self, event: &KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Enter) => self.commit_rename(),
            Key::Named(NamedKey::Escape) => self.rename = RenameState::Idle,
            Key::Named(NamedKey::Backspace) => self.rename.backspace(),
            _ => {
                if let RenameState::Editing { field, .. } = &mut self.rename {
                    edit_field_key(
                        field,
                        &event.logical_key,
                        event.text.as_deref(),
                        self.modifiers,
                        None,
                        &mut SystemClipboard,
                    );
                }
            }
        }
    }

    /// Composed text -- a dead key or Compose result, an IME commit -- is typed
    /// text. X11 and Wayland deliver it as `Ime::Commit`, never as a key
    /// event, so it follows the keyboard capture chain by hand: it goes where
    /// the same characters would go through `dispatch_keyboard_input`, and the
    /// overlays that swallow keys swallow it. `false`: no mode claimed it, the
    /// terminal gets it (ADR-0008).
    fn commit_text_to_capture(&mut self, text: &str, max_visible_rows: usize) -> bool {
        let chars = || text.chars().filter(|c| !c.is_control());
        if self.field_context_menu.is_some() {
            return true;
        }
        if let Some(dialog) = &mut self.dialog {
            if let Some(field) = self.secret_field.as_mut() {
                for c in chars() {
                    let s = c.to_string();
                    secret_dialog::apply_secret_key(
                        field,
                        dialog,
                        &Key::Character(s.as_str().into()),
                        Some(&s),
                        Modifiers::default(),
                    );
                }
            }
            return true;
        }
        if self.context_menu.is_some()
            || self.group_context_menu.is_some()
            || self.profile_menu.is_some()
            || self.terminal_context_menu.is_some()
            || self.move_to_group.is_some()
            || self.move_to_window.is_some()
            || self.devices_popover.is_some()
        {
            return true;
        }
        if let Some(editor) = &mut self.group_editor {
            if let Some(field) = editor.name_field_mut() {
                for c in chars() {
                    field.insert_char(c);
                }
            }
            return true;
        }
        if let Some(picker) = &mut self.session_picker {
            for c in chars() {
                let s = c.to_string();
                picker.handle_key(
                    &Key::Character(s.as_str().into()),
                    Some(&s),
                    Modifiers::default(),
                    max_visible_rows,
                    &mut SystemClipboard,
                );
            }
            return true;
        }
        if let RenameState::Editing { field, .. } = &mut self.rename {
            for c in chars() {
                field.insert_char(c);
            }
            return true;
        }
        if let Some(search) = self.search.as_mut() {
            let before = search.field().text().to_string();
            for c in chars() {
                search.field_mut().insert_char(c);
            }
            if search.field().text() != before {
                self.restart_search();
            }
            return true;
        }
        false
    }

    /// Captura parcial da busca (ADR-0041 §3): `true` se a tecla foi
    /// reivindicada (quem chama redesenha e para por aqui); `false` deixa
    /// cair pro passo 2 da cadeia -- é o que mantém `F3`/`Ctrl+Shift+F`/
    /// trocar de aba/fechar a janela funcionando com a busca aberta.
    /// `Backspace` entra por fora de `apply_text_field_key` (que não o
    /// trata -- mesma nota de `handle_rename_key`), mas ainda é uma das
    /// "teclas de edição do ADR-0035" que o ADR-0041 §3 reivindica por
    /// categoria.
    fn handle_search_key(&mut self, event: &KeyEvent, cell_metrics: CellMetrics) -> bool {
        if event.state != ElementState::Pressed {
            return false;
        }
        let Some(tab) = self.search.as_ref().map(SearchBarState::tab) else {
            return false;
        };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.search = None;
                true
            }
            Key::Named(NamedKey::Enter) => {
                let forward = !self.modifiers.shift;
                self.advance_search(tab, forward, cell_metrics);
                true
            }
            Key::Named(NamedKey::Backspace) => {
                if let Some(search) = self.search.as_mut() {
                    search.field_mut().backspace();
                }
                self.restart_search();
                true
            }
            _ => {
                let modifiers = self.modifiers;
                let mut consumed = false;
                let mut changed = false;
                if let Some(search) = self.search.as_mut() {
                    // Every clipboard key is consumed here, even without effect
                    // (ADR-0115 §5): `Ctrl+C` never reaches the process.
                    let before = search.field().text().to_string();
                    consumed = edit_field_key(
                        search.field_mut(),
                        &event.logical_key,
                        event.text.as_deref(),
                        modifiers,
                        None,
                        &mut SystemClipboard,
                    );
                    // Copying or moving the cursor must not restart the search.
                    changed = search.field().text() != before;
                }
                if changed {
                    self.restart_search();
                }
                consumed
            }
        }
    }

    /// `search.next`/`search.prev` (RF-11.5), e `Enter`/`Shift+Enter` que
    /// fazem o mesmo sem binding (ADR-0041 §3/§10) -- avança a ocorrência
    /// ativa e rola até ela, reservando a altura da barra (ADR-0041 §1) e
    /// expandindo o grupo se a aba estiver num colapsado (RF-11.9/RF-2.17,
    /// `Workspace::activate_tab` já carrega a regra).
    fn advance_search(&mut self, tab: TabId, forward: bool, cell_metrics: CellMetrics) {
        let Some(search) = self.search.as_mut() else {
            return;
        };
        let Some(occurrence) = search.advance(forward) else {
            return;
        };
        // ADR-0053 §14: o painel da busca -- pode não ser mais o focado por
        // um instante (a troca só fecha a busca no próximo redraw), mas é
        // sempre o que ela varreu.
        let pane = search.pane();
        let Some(rt) = self.panes.get(&(tab, pane)) else {
            return;
        };
        let reserved = search_bar::reserved_rows(cell_metrics.height);
        let delta = search_bar::scroll_delta_to_reveal(
            occurrence.start.line,
            rt.snapshot.scroll_offset,
            rt.snapshot.rows,
            reserved,
        );
        if delta != 0 {
            rt.terminal.scroll(TermScroll::Lines(delta));
        }
        self.touch_workspace(|ws| {
            ws.activate_tab(tab);
        });
    }

    /// Fecha o diálogo sem confirmar -- `Esc`, o botão Cancelar, um clique
    /// fora. Num diálogo de host desconhecido isso **responde `Cancel`** à
    /// pergunta que o abriu (ADR-0075 §3): o backend nunca fica esperando, e
    /// quem não confirmou não confiou. Devolve a ação que dispensar o diálogo
    /// dispara (`ConfirmDialog::dismiss_action`) -- o aviso do código de saída
    /// fecha o painel morto --, que o chamador executa.
    fn dismiss_dialog(&mut self) -> Option<DialogAction> {
        let dialog = self.dialog.take()?;
        let on_dismiss = dialog.dismiss_action();
        // O que foi digitado morre aqui, zerado, sem ir a lugar nenhum.
        self.secret_field = None;
        // Um aviso vivo fechado não reabre a cada atualização.
        if let Some(slot) = dialog.slot
            && !self.dismissed_notices.contains(&slot)
        {
            self.dismissed_notices.push(slot);
        }
        if let DialogAction::HostKey(tab_id, pane_id, prompt_id)
        | DialogAction::Secret(tab_id, pane_id, prompt_id) = dialog.action
            && let Some(runtime) = self.panes.get(&(tab_id, pane_id))
        {
            runtime.terminal.answer(prompt_id, Answer::Cancel);
        }
        on_dismiss
    }

    /// Abre o diálogo da primeira pergunta pendente cujo painel a janela
    /// mostra agora (ADR-0075 §4): aba ativa, painel focado, janela em foco e
    /// nenhum outro diálogo aberto. Chamado a cada volta do laço de eventos,
    /// então "o usuário chegou ao painel" não depende de saber por qual gesto
    /// -- clique, `Ctrl+Tab`, foco de painel, foco da janela.
    fn open_ready_prompt(&mut self, catalog: &Catalog) {
        // Sem diálogo, nenhum texto digitado sobrevive: cai e é zerado.
        if self.dialog.is_none() {
            self.secret_field = None;
        }
        if self.pending_prompts.is_empty() {
            return;
        }
        let active_tab = self.workspace.active_tab();
        let focused_pane = active_tab
            .and_then(|id| self.workspace.tab(id))
            .map(|tab| tab.panes().focused_id());
        let view = prompt_queue::FocusView {
            window_focused: self.focused,
            active_tab,
            focused_pane,
            // O aviso de "conectando" cede à pergunta do backend (chave de
            // host, senha): a conexão espera a resposta, e o aviso esperaria
            // o diálogo fechar.
            dialog_open: self
                .dialog
                .as_ref()
                .is_some_and(|open| !matches!(open.slot, Some(dialog::NoticeSlot::Connecting(..)))),
        };
        let panes = &self.panes;
        let Some(ready) = self
            .pending_prompts
            .take_ready(&view, |tab, pane| panes.contains_key(&(tab, pane)))
        else {
            return;
        };
        match ready.prompt.kind {
            PromptKind::HostKey {
                algorithm,
                fingerprint,
                known_types,
                skipped_lines,
            } => {
                let host = self
                    .panes
                    .get(&(ready.tab, ready.pane))
                    .and_then(|runtime| runtime.ssh_host.clone())
                    .unwrap_or_default();
                let facts = HostKeyFacts {
                    host,
                    algorithm,
                    fingerprint,
                    known_types,
                    skipped_lines,
                };
                self.dialog = Some(ConfirmDialog::host_key(
                    catalog,
                    &facts,
                    DialogAction::HostKey(ready.tab, ready.pane, ready.prompt.id),
                ));
            }
            // ADR-0075 §2: o campo nasce com o foco, a caixa desmarcada.
            PromptKind::Secret {
                label,
                vault_available,
                retry,
            } => {
                self.dialog = Some(ConfirmDialog::secret(
                    catalog,
                    &label,
                    vault_available,
                    retry,
                    DialogAction::Secret(ready.tab, ready.pane, ready.prompt.id),
                ));
                self.secret_field = Some(masked_field::MaskedFieldState::new());
            }
        }
        // Visitar o painel apaga a campainha que a pergunta acendeu.
        self.workspace.activate_tab(ready.tab);
        self.window.request_redraw();
    }

    /// Entrega um aviso do app ao painel `(tab, pane)`. O aviso vivo (com
    /// `slot`) que já está aberto é atualizado no lugar; um que o usuário
    /// fechou não volta até o estado final (`notify_final`); o resto espera na
    /// fila o usuário chegar ao painel.
    fn notify(&mut self, tab: TabId, pane: PaneId, dialog: ConfirmDialog) {
        if let Some(slot) = dialog.slot {
            if self.dismissed_notices.contains(&slot) {
                return;
            }
            if let Some(open) = self.dialog.as_mut()
                && open.slot == Some(slot)
            {
                open.replace_with(dialog);
                self.window.request_redraw();
                return;
            }
        }
        self.notices.push(tab, pane, dialog);
        self.window.request_redraw();
    }

    /// Como `notify`, para o estado final de um aviso vivo: o usuário que o
    /// fechou precisa saber como terminou.
    fn notify_final(&mut self, tab: TabId, pane: PaneId, dialog: ConfirmDialog) {
        if let Some(slot) = dialog.slot {
            self.dismissed_notices
                .retain(|dismissed| *dismissed != slot);
        }
        self.notify(tab, pane, dialog);
    }

    /// O aviso vivo `slot` perdeu o sentido: sai da fila e, se está aberto,
    /// fecha.
    fn forget_notice(&mut self, slot: dialog::NoticeSlot) {
        self.dismissed_notices
            .retain(|dismissed| *dismissed != slot);
        self.notices.forget(slot);
        if self
            .dialog
            .as_ref()
            .is_some_and(|open| open.slot == Some(slot))
        {
            self.dialog = None;
            self.window.request_redraw();
        }
    }

    /// Abre o primeiro aviso cujo painel a janela mostra agora -- mesma regra
    /// das perguntas do backend: janela em foco, aba ativa, painel focado,
    /// nenhum outro diálogo aberto.
    fn open_ready_notice(&mut self) {
        if self.dialog.is_some() || self.notices.is_empty() {
            return;
        }
        let active_tab = self.workspace.active_tab();
        let focused_pane = active_tab
            .and_then(|id| self.workspace.tab(id))
            .map(|tab| tab.panes().focused_id());
        let view = prompt_queue::FocusView {
            window_focused: self.focused,
            active_tab,
            focused_pane,
            dialog_open: false,
        };
        let panes = &self.panes;
        if let Some(ready) = self
            .notices
            .take_ready(&view, |tab, pane| panes.contains_key(&(tab, pane)))
        {
            self.dialog = Some(ready.dialog);
            self.window.request_redraw();
        }
    }

    /// `Enter` aciona o botão focado, `Esc` cancela (RF-10.18); `Left`/
    /// `Right`/`Tab` trocam o foco entre os dois botões. Devolve a ação
    /// resolvida se o usuário confirmou -- `lib.rs` executa de verdade,
    /// porque o diálogo em si não guarda referência pra `Terminal`/`App`.
    fn handle_dialog_key(&mut self, event: &KeyEvent) -> Option<DialogAction> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let Some(dialog) = &mut self.dialog else {
            return None;
        };
        // Diálogo de segredo: o foco anda por campo, caixa e botões, e as
        // teclas de texto vão ao campo mascarado (ADR-0075 §2).
        if let Some(field) = self.secret_field.as_mut() {
            let outcome = secret_dialog::apply_secret_key(
                field,
                dialog,
                &event.logical_key,
                event.text.as_deref(),
                self.modifiers,
            );
            return match outcome {
                secret_dialog::SecretKey::None => None,
                secret_dialog::SecretKey::Cancel => self.dismiss_dialog(),
                secret_dialog::SecretKey::Submit => {
                    // O diálogo e o campo seguem de pé: `run_dialog_action` lê a
                    // caixa "Lembrar", tira o campo e o entrega, movido.
                    Some(dialog.action.clone())
                }
                secret_dialog::SecretKey::Paste => {
                    // O texto da área de transferência não é nosso: é zerado
                    // assim que entra no campo.
                    paste_into_masked(field, &mut SystemClipboard);
                    None
                }
            };
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.dismiss_dialog(),
            Key::Named(NamedKey::Enter) => {
                let focused = dialog.focused();
                let action = dialog.action.clone();
                let discard = dialog.discard_action();
                if focused == DialogButton::Confirm {
                    self.dialog = None;
                    Some(action)
                } else if let (DialogButton::Discard, Some(discard)) = (focused, discard) {
                    self.dialog = None;
                    Some(discard)
                } else {
                    self.dismiss_dialog()
                }
            }
            Key::Named(NamedKey::Tab | NamedKey::ArrowLeft | NamedKey::ArrowRight) => {
                dialog.toggle_focus();
                None
            }
            _ => None,
        }
    }

    /// Navegação por setas, `Enter` aciona, `Esc` fecha (espec §2.16).
    /// Devolve a ação selecionada quando `Enter` aciona um item habilitado.
    fn handle_context_menu_key(&mut self, event: &KeyEvent) -> Option<MenuAction> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let Some(menu) = &mut self.context_menu else {
            return None;
        };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.context_menu = None;
                None
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.move_highlight(-1);
                None
            }
            Key::Named(NamedKey::ArrowDown) => {
                menu.move_highlight(1);
                None
            }
            Key::Named(NamedKey::Enter) => {
                let action = menu.selected();
                self.context_menu = None;
                Some(action)
            }
            _ => None,
        }
    }

    /// Espelha `handle_context_menu_key`, sobre `group_context_menu`.
    fn handle_group_menu_key(&mut self, event: &KeyEvent) -> Option<GroupAction> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let Some(menu) = &mut self.group_context_menu else {
            return None;
        };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.group_context_menu = None;
                None
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.move_highlight(-1);
                None
            }
            Key::Named(NamedKey::ArrowDown) => {
                menu.move_highlight(1);
                None
            }
            Key::Named(NamedKey::Enter) => {
                let action = menu.selected();
                self.group_context_menu = None;
                Some(action)
            }
            _ => None,
        }
    }

    /// Opens the profile menu hanging from `anchor`, closing every other
    /// popover first (ADR-0023).
    fn open_profile_menu(
        &mut self,
        target: ProfileMenuTarget,
        anchor: Rect,
        rows: Vec<profile_menu::ProfileRow>,
        config: &porecatu_config::Config,
        measurer: &mut TextMeasurer,
    ) {
        self.close_all_popovers();
        self.hover.dismiss();
        let width = overlay::profile_menu_width(&rows, config, measurer);
        self.profile_menu = Some(ProfileMenu::new(target, anchor, width, rows));
    }

    /// `profile.open_menu` (RF-7.12): the menu of the group the active tab is
    /// in, hanging from that group's `+`, or from the active tab when the
    /// button is hidden. Nothing happens without an active tab.
    fn action_open_profile_menu(
        &mut self,
        gpu: &mut GpuContext,
        style: &TabBarStyle,
        rows: Vec<profile_menu::ProfileRow>,
        config: &porecatu_config::Config,
    ) {
        let Some(active) = self.workspace.active_tab() else {
            return;
        };
        let Some(group) = self.workspace.group_of_tab(active) else {
            return;
        };
        let layout = tab_bar::fit_width(
            &self.workspace,
            style,
            self.logical_width,
            gpu.text_measurer(),
            is_macos(),
        );
        let Some(rect) = profile_menu::open_menu_anchor(&layout, group, active) else {
            return;
        };
        // A `+` scrolled out of the track still anchors at the track's edge,
        // never over the fixed buttons on the right.
        let trilha_width = tab_bar::trilha_width(
            style,
            self.logical_width,
            is_macos(),
            self.workspace.pinned().len(),
            self.devices_button(),
        );
        let track_left = tab_bar::track_shift(style, is_macos(), self.workspace.pinned().len());
        let anchor = Rect {
            x: track_left
                + (rect.x - self.scroll_offset).clamp(0.0, (trilha_width - rect.width).max(0.0)),
            ..rect
        };
        // The first row is highlighted, which `ProfileMenu::new` already does.
        self.open_profile_menu(
            ProfileMenuTarget::Group(group),
            anchor,
            rows,
            config,
            gpu.text_measurer(),
        );
    }

    /// Arrows move the highlight, `Enter` chooses, `Esc` closes. Devolve a
    /// linha escolhida, com o alvo do menu.
    fn handle_profile_menu_key(
        &mut self,
        event: &KeyEvent,
    ) -> Option<(ProfileMenuTarget, ProfileRowKind)> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let menu = self.profile_menu.as_mut()?;
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.profile_menu = None;
                None
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.move_highlight(-1);
                None
            }
            Key::Named(NamedKey::ArrowDown) => {
                menu.move_highlight(1);
                None
            }
            Key::Named(NamedKey::Enter) => {
                let chosen = menu.selected().map(|row| (menu.target, row.kind.clone()));
                self.profile_menu = None;
                chosen
            }
            _ => None,
        }
    }

    /// Runs the chosen row: a tab with that profile in the menu's group, which
    /// inherits the `cwd` like `tab.new` (the profile's own `cwd` wins), or
    /// `group.create`.
    #[allow(clippy::too_many_arguments)]
    fn run_profile_menu_row(
        &mut self,
        target: ProfileMenuTarget,
        kind: ProfileRowKind,
        gpu: &mut GpuContext,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
        catalog: &Catalog,
    ) {
        match kind {
            ProfileRowKind::Profile { id } => {
                if self.rename.editing_tab().is_some() {
                    self.commit_rename();
                }
                let new_tab_target = match target {
                    ProfileMenuTarget::Group(group) => NewTabTarget::Group(group),
                    ProfileMenuTarget::Ungrouped => NewTabTarget::Ungrouped,
                };
                let cwd = self.new_tab_cwd(new_tab_target, startup_directory);
                self.open_tab(
                    cell_metrics,
                    proxy,
                    cwd,
                    now,
                    new_tab_target,
                    style,
                    term_params,
                    config,
                    project_file,
                    startup_directory,
                    true,
                    Some(&id),
                );
            }
            ProfileRowKind::NewGroup => self.action_group_create(gpu, style, catalog),
        }
    }

    /// `profile.new_tab_N` (RF-7.11): the N-th declared profile, in the group of
    /// the active tab. No N-th profile: nothing happens.
    #[allow(clippy::too_many_arguments)]
    fn action_profile_new_tab(
        &mut self,
        n: u8,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
    ) {
        let Some(id) = profile_menu::nth_declared_id(config, n) else {
            return;
        };
        if self.rename.editing_tab().is_some() {
            self.commit_rename();
        }
        let cwd = self.resolve_new_tab_cwd(startup_directory);
        self.open_tab(
            cell_metrics,
            proxy,
            cwd,
            now,
            NewTabTarget::ActiveGroup,
            style,
            term_params,
            config,
            project_file,
            startup_directory,
            true,
            Some(id),
        );
    }

    /// Espelha `handle_group_menu_key`, sobre `terminal_context_menu`.
    /// Recebe `style`/`cell_metrics` de fora -- `WindowState` não os guarda
    /// -- para recomputar a lista de itens a cada navegação
    /// (`terminal_menu_context_items`, mesmo padrão de `group_action_items`
    /// no clique/hover do menu de grupo).
    fn handle_terminal_menu_key(
        &mut self,
        event: &KeyEvent,
        style: &TabBarStyle,
        cell_metrics: CellMetrics,
    ) -> Option<TerminalMenuAction> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let Some(menu) = &self.terminal_context_menu else {
            return None;
        };
        let items = match self.pane_and_rect_at(style, menu.anchor) {
            Some((tab, pane, pane_rect)) => terminal_menu_context_items(
                &self.panes,
                tab,
                style,
                cell_metrics,
                pane_rect,
                pane,
                menu.anchor,
            ),
            None => terminal_menu_items(false, false),
        };
        let menu = self.terminal_context_menu.as_mut()?;
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.terminal_context_menu = None;
                None
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.move_highlight(-1, &items);
                None
            }
            Key::Named(NamedKey::ArrowDown) => {
                menu.move_highlight(1, &items);
                None
            }
            Key::Named(NamedKey::Enter) => {
                let action = menu.selected(&items);
                self.terminal_context_menu = None;
                action
            }
            _ => None,
        }
    }

    /// Cadeia de teclado do editor de grupo (espec. §2.10, ADR-0023 §2):
    /// `Tab`/`Shift+Tab` trocam de região, setas movem o realce dentro da
    /// faixa/lista, `Enter` confirma o campo ou aciona o realçado, `Esc`
    /// fecha -- sem restaurar nada porque o modelo nunca mudou (nota do
    /// módulo `group_editor.rs`). `Rename`/`SetColor` nunca aparecem em
    /// `selected_action()` (`EDITOR_ACTION_ORDER` é o subconjunto de três
    /// -- ver `group_menu.rs`), então só a região `Actions` pode devolver
    /// `Action`; o campo e a faixa se resolvem aqui dentro.
    fn handle_group_editor_key(&mut self, event: &KeyEvent) -> GroupEditorOutcome {
        if event.state != ElementState::Pressed {
            return GroupEditorOutcome::None;
        }
        let modifiers = self.modifiers;
        let Some(editor) = &mut self.group_editor else {
            return GroupEditorOutcome::None;
        };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.group_editor = None;
                GroupEditorOutcome::None
            }
            Key::Named(NamedKey::Tab) => {
                editor.cycle_focus(!modifiers.shift);
                GroupEditorOutcome::None
            }
            Key::Named(NamedKey::ArrowUp) => {
                editor.move_highlight(-1);
                GroupEditorOutcome::None
            }
            Key::Named(NamedKey::ArrowDown) => {
                editor.move_highlight(1);
                GroupEditorOutcome::None
            }
            Key::Named(NamedKey::Backspace) => {
                editor.backspace();
                GroupEditorOutcome::None
            }
            Key::Named(NamedKey::Enter) => match editor.focus() {
                EditorRegion::Name => {
                    let group = editor.group;
                    let name = editor.name_buffer().to_string();
                    self.rename_group_now(group, name);
                    // RF-1.18: a longer name widens the pill (see
                    // `group.create`).
                    self.reveal_active_pending = true;
                    self.group_editor = None;
                    GroupEditorOutcome::None
                }
                EditorRegion::Swatches => {
                    let group = editor.group;
                    let color = GroupColor::ALL[editor.swatch_highlight()];
                    self.set_group_color_now(group, color);
                    GroupEditorOutcome::None
                }
                EditorRegion::Actions => {
                    GroupEditorOutcome::Action(editor.group, editor.selected_action())
                }
            },
            _ => {
                if let Some(field) = editor.name_field_mut() {
                    edit_field_key(
                        field,
                        &event.logical_key,
                        event.text.as_deref(),
                        modifiers,
                        None,
                        &mut SystemClipboard,
                    );
                }
                GroupEditorOutcome::None
            }
        }
    }

    /// Espelha `handle_context_menu_key`, sobre `move_to_group`.
    fn handle_move_to_group_key(&mut self, event: &KeyEvent) -> Option<MoveTarget> {
        if event.state != ElementState::Pressed {
            return None;
        }
        let Some(popover) = &mut self.move_to_group else {
            return None;
        };
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.move_to_group = None;
                None
            }
            Key::Named(NamedKey::ArrowUp) => {
                popover.move_highlight(-1);
                None
            }
            Key::Named(NamedKey::ArrowDown) => {
                popover.move_highlight(1);
                None
            }
            Key::Named(NamedKey::Enter) => {
                let target = popover.selected();
                self.move_to_group = None;
                Some(target)
            }
            _ => None,
        }
    }

    /// Espelha `handle_move_to_group_key`, sobre `session_picker` -- mas
    /// devolve o `PickerOutcome` puro em vez de já agir sobre ele: os
    /// efeitos de verdade (`App::restore_named_session`/
    /// `save_named_session`/`delete_named`, diálogo de confirmação)
    /// precisam de `event_loop`/`window_id`, que `WindowState` não tem --
    /// `dispatch_keyboard_input` repassa o resultado a
    /// `App::resolve_session_picker_outcome`, o mesmo ponto único que o
    /// clique usa (`dispatch_session_picker_click`).
    fn handle_session_picker_key(
        &mut self,
        event: &KeyEvent,
        max_visible_rows: usize,
    ) -> PickerOutcome {
        if event.state != ElementState::Pressed {
            return PickerOutcome::None;
        }
        let modifiers = self.modifiers;
        let Some(picker) = &mut self.session_picker else {
            return PickerOutcome::None;
        };
        picker.handle_key(
            &event.logical_key,
            event.text.as_deref(),
            modifiers,
            max_visible_rows,
            &mut SystemClipboard,
        )
    }

    /// The keyboard of the connected-devices popover: it captures every key
    /// (`Up`/`Down` move the highlight, `Enter` acts, `Esc` closes). Returns
    /// the pure outcome; the effects on the host and the settings screen are
    /// `App::resolve_devices_outcome`, the one point the click uses too.
    fn handle_devices_key(&mut self, event: &KeyEvent) -> DevicesOutcome {
        if event.state != ElementState::Pressed {
            return DevicesOutcome::None;
        }
        let Some(popover) = &mut self.devices_popover else {
            return DevicesOutcome::None;
        };
        popover.handle_key(&event.logical_key, &self.connected_devices)
    }

    /// Executa o destino escolhido no popover do RF-2.20.
    fn run_move_target(&mut self, tab: TabId, target: MoveTarget, catalog: &Catalog) {
        match target {
            MoveTarget::Group(group) => {
                self.touch_workspace(|ws| ws.move_tab_to_group(tab, group));
            }
            MoveTarget::NewGroup => {
                let color = self.workspace.next_auto_color();
                let name = msg::group_editor::default_name(catalog);
                self.touch_workspace(|ws| ws.group_tabs(&[tab], &name, color));
            }
        }
    }

    /// Passo 2 do ADR-0008 para as ações de aba/janela -- defaults fixos
    /// de Windows/Linux (não há parser de `[keybindings]` até a F4,
    /// docs/reference/acoes.md). `window.new`/`window.close` (ADR-0015)
    /// devolvem `ActionOutcome` distinto porque tocam outras janelas, algo
    /// que só `App` resolve.
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    /// Consulta `keymap` (ADR-0029) em vez do `match` fixo que existia até
    /// a F4 etapa 5 -- a cadeia de captura do `dispatch_keyboard_input`
    /// não muda, só esta etapa dela. `Chord::from_key` devolve `None` para
    /// o que não está no vocabulário da gramática (composição de IME
    /// multi-caractere, teclas de mídia); nesse caso, como para qualquer
    /// tecla sem binding, a tecla segue pro terminal (`ActionOutcome::
    /// Unhandled`).
    ///
    /// `scrollback.*` e `clipboard.*`/`selection.*` resolvem no mapa (o
    /// usuário pode remapeá-los e ver o resultado em `keymap`), mas quem
    /// os executa continua sendo `input.rs`, sem mudança nesta etapa
    /// (ver a nota do arquivo de exemplo). Devolver `Unhandled` para eles
    /// aqui é o que deixa `input::handle_keyboard_input` rodar como
    /// sempre rodou -- **não inverte** a ordem que a armadilha do
    /// ADR-0008 exige entre `ctrl+shift+pagedown` (`group.next`, tratado
    /// aqui) e `shift+pagedown` (`scrollback.page_down`, tratado lá).
    #[allow(clippy::too_many_arguments)]
    fn handle_tab_action_key(
        &mut self,
        event: &KeyEvent,
        gpu: &mut GpuContext,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
        panes_config: &porecatu_config::Panes,
        keymap: &HashMap<Chord, Action>,
        detected: &[profile_detect::DetectedProfile],
        confirm_close_with_process: bool,
        catalog: &Catalog,
    ) -> ActionOutcome {
        if event.state != ElementState::Pressed {
            return ActionOutcome::Unhandled;
        }
        let Some(chord) = Chord::from_key(&event.logical_key, self.modifiers) else {
            return ActionOutcome::Unhandled;
        };
        let Some(action) = keymap.get(&chord).copied() else {
            return ActionOutcome::Unhandled;
        };

        // As cinco ações de nível de grupo compartilham o mesmo alvo
        // (`group_menu::keyboard_target`, ADR-0020/ADR-0023) e o mesmo
        // executor (`run_group_action`, que também atende o menu de
        // contexto e o editor -- uma lista de ações só, ADR-0014).
        let group_action = match action {
            Action::GroupDissolve => Some(GroupAction::Dissolve),
            Action::GroupRename => Some(GroupAction::Rename),
            Action::GroupToggleCollapse => Some(GroupAction::ToggleCollapse),
            Action::GroupNewTab => Some(GroupAction::NewTab),
            Action::GroupCloseAll => Some(GroupAction::CloseAll),
            _ => None,
        };
        if let Some(group_action) = group_action {
            if let Some(group) = group_menu::keyboard_target(&self.workspace) {
                // None of the five maps to "Move to window...", which is
                // `group.move_to_window` and handled below.
                let _ = self.run_group_action(
                    group,
                    group_action,
                    gpu,
                    cell_metrics,
                    proxy,
                    startup_directory,
                    now,
                    style,
                    term_params,
                    config,
                    project_file,
                    catalog,
                );
            }
            return ActionOutcome::Handled;
        }

        match action {
            Action::TabNew => {
                self.action_new_tab_revealing(
                    gpu,
                    cell_metrics,
                    proxy,
                    startup_directory,
                    now,
                    style,
                    term_params,
                    config,
                    project_file,
                );
                ActionOutcome::Handled
            }
            Action::TabClose => match self.action_close_tab(confirm_close_with_process, catalog) {
                Some(TabCloseOutcome::Dialog(dialog)) => {
                    self.dialog = Some(dialog);
                    ActionOutcome::Handled
                }
                Some(TabCloseOutcome::Closed { window_empty: true }) => {
                    ActionOutcome::WindowEmptied
                }
                _ => ActionOutcome::Handled,
            },
            Action::TabNext => {
                self.action_next_tab(gpu, style);
                ActionOutcome::Handled
            }
            Action::TabPrev => {
                self.action_prev_tab(gpu, style);
                ActionOutcome::Handled
            }
            // O catálogo garante `1..=9` (`Action::from_str` rejeita o
            // resto) -- `action_goto` é 0-based.
            Action::TabGoto(n) => {
                self.action_goto((n - 1) as usize, gpu, style);
                ActionOutcome::Handled
            }
            Action::TabRename => {
                self.action_rename_start();
                ActionOutcome::Handled
            }
            Action::TabMoveLeft => {
                if self.action_move_tab(-1, gpu, style) {
                    ActionOutcome::PinnedReordered
                } else {
                    ActionOutcome::Handled
                }
            }
            Action::TabMoveRight => {
                if self.action_move_tab(1, gpu, style) {
                    ActionOutcome::PinnedReordered
                } else {
                    ActionOutcome::Handled
                }
            }
            // ADR-0086 §7: o registro de fixadas é do processo -- bubble pra
            // `App`, mesmo caminho de `ssh.reconnect`.
            Action::TabTogglePin => ActionOutcome::TogglePin,
            // PRD-022 RF-22.24: the popover lists the other windows -- bubble
            // to `App`. The group action is inert outside an explicit group.
            Action::TabMoveToWindow => ActionOutcome::OpenMoveToWindow { group: false },
            Action::GroupMoveToWindow => {
                if move_to_window::group_move_payload(&self.workspace).is_some() {
                    ActionOutcome::OpenMoveToWindow { group: true }
                } else {
                    ActionOutcome::Handled
                }
            }
            Action::GroupCreate => {
                self.action_group_create(gpu, style, catalog);
                ActionOutcome::Handled
            }
            Action::GroupNext => {
                self.action_group_step(1, gpu, style);
                ActionOutcome::Handled
            }
            Action::GroupPrev => {
                self.action_group_step(-1, gpu, style);
                ActionOutcome::Handled
            }
            Action::WindowNew => ActionOutcome::OpenWindow,
            Action::WindowClose => ActionOutcome::CloseWindowRequested,
            // ADR-0050: geometria da própria janela, como minimizar/
            // maximizar -- resolvido aqui mesmo, sem bubble pra `App`.
            Action::WindowToggleFullscreen => {
                self.toggle_fullscreen();
                ActionOutcome::Handled
            }
            // Sem default fora do macOS (`docs/reference/acoes.md`); o
            // efeito documentado é "o mesmo do RF-1.4 ao fechar a última
            // janela" -- mesmo caminho de `window.close` na janela atual,
            // que já cursa pelo diálogo de confirmação quando há mais de
            // uma aba.
            Action::AppQuit => ActionOutcome::CloseWindowRequested,
            // `config.reload` (ADR-0003) mexe em `App` (o watcher e o
            // `Arc<Config>` são do processo, não da janela) -- bubble
            // igual a `OpenWindow`/`CloseWindowRequested`.
            Action::ConfigReload => ActionOutcome::ReloadConfig,
            // `settings.open` (RF-16.1): a janela é do processo -- bubble
            // pra `App`, mesmo caminho de `ReloadConfig`.
            Action::SettingsOpen => ActionOutcome::OpenSettings,
            // RF-5.9: a métrica de célula é do processo (ADR-0015) --
            // bubble pra `App`, mesmo caminho de `ReloadConfig`.
            Action::FontIncrease => ActionOutcome::Zoom(Zoom::Increase),
            Action::FontDecrease => ActionOutcome::Zoom(Zoom::Decrease),
            Action::FontReset => ActionOutcome::Zoom(Zoom::Reset),
            // `theme.cycle`: temas nomeados são a etapa 6 também, mas
            // precisam do `Arc<Config>` de `App` -- mesmo caminho.
            Action::ThemeCycle => ActionOutcome::CycleTheme,
            // `scrollback.*`, `clipboard.*`: resolvidos no mapa,
            // executados em `input.rs` -- ver o comentário do método.
            Action::ScrollbackLineUp
            | Action::ScrollbackLineDown
            | Action::ScrollbackPageUp
            | Action::ScrollbackPageDown
            | Action::ScrollbackToTop
            | Action::ScrollbackToBottom
            | Action::ClipboardCopy
            | Action::ClipboardPaste => ActionOutcome::Unhandled,
            // RF-11.16 (menu do terminal, ADR-0041 §10): mesmo mecanismo
            // de `Terminal::start_selection`/`update_selection`, só com os
            // extremos já na tela visível mais o scrollback inteiro.
            Action::SelectionSelectAll => {
                if let Some(id) = self.workspace.active_tab()
                    && let Some(rt) = self.pane_runtime(id)
                {
                    rt.terminal.select_all();
                }
                ActionOutcome::Handled
            }
            // `search.open` (RF-11.1): abre na aba ativa com o campo já
            // focado -- idempotente se já estiver aberta para ela. Abrir
            // limpa a seleção de texto (ADR-0041 §5): sem isso, seleção e
            // ocorrência ficam indistinguíveis, mesma cor.
            Action::SearchOpen => {
                if let Some(id) = self.workspace.active_tab()
                    && let Some(pane) = self.focused_pane_of(id)
                {
                    if self.search.as_ref().map(|s| (s.tab(), s.pane())) != Some((id, pane)) {
                        self.search = Some(SearchBarState::new(id, pane));
                    }
                    if let Some(rt) = self.panes.get(&(id, pane)) {
                        rt.terminal.clear_selection();
                    }
                }
                ActionOutcome::Handled
            }
            // `search.next`/`search.prev` (RF-11.5): sem efeito se a busca
            // não estiver aberta -- `F3` continua chegando aqui mesmo
            // então (captura parcial, ADR-0041 §3), e não deve vazar pro
            // terminal.
            Action::SearchNext => {
                if let Some(id) = self.search.as_ref().map(SearchBarState::tab) {
                    self.advance_search(id, true, cell_metrics);
                }
                ActionOutcome::Handled
            }
            Action::SearchPrev => {
                if let Some(id) = self.search.as_ref().map(SearchBarState::tab) {
                    self.advance_search(id, false, cell_metrics);
                }
                ActionOutcome::Handled
            }
            // Painéis divididos (PRD-006, ADR-0053) -- wiring de verdade
            // (etapa 4).
            Action::PaneSplitHorizontal => {
                self.action_split_pane(
                    SplitAxis::Horizontal,
                    cell_metrics,
                    proxy,
                    now,
                    style,
                    term_params,
                    config,
                    panes_config,
                    startup_directory,
                );
                ActionOutcome::Handled
            }
            Action::PaneSplitVertical => {
                self.action_split_pane(
                    SplitAxis::Vertical,
                    cell_metrics,
                    proxy,
                    now,
                    style,
                    term_params,
                    config,
                    panes_config,
                    startup_directory,
                );
                ActionOutcome::Handled
            }
            Action::PaneClose => {
                match self.action_close_pane(
                    confirm_close_with_process,
                    cell_metrics,
                    style,
                    catalog,
                ) {
                    Some(TabCloseOutcome::Dialog(dialog)) => {
                        self.dialog = Some(dialog);
                        ActionOutcome::Handled
                    }
                    Some(TabCloseOutcome::Closed { window_empty: true }) => {
                        ActionOutcome::WindowEmptied
                    }
                    _ => ActionOutcome::Handled,
                }
            }
            // RF-6.8: `focus_in_direction` já existe no core desde a etapa
            // 2 -- aqui só o que é de janela (título/barra de status
            // seguem o painel focado, RF-6.17/RF-6.19).
            Action::PaneFocusLeft => {
                self.action_focus_pane(PaneDirection::Left);
                ActionOutcome::Handled
            }
            Action::PaneFocusRight => {
                self.action_focus_pane(PaneDirection::Right);
                ActionOutcome::Handled
            }
            Action::PaneFocusUp => {
                self.action_focus_pane(PaneDirection::Up);
                ActionOutcome::Handled
            }
            Action::PaneFocusDown => {
                self.action_focus_pane(PaneDirection::Down);
                ActionOutcome::Handled
            }
            // ADR-0054 §7/ADR-0055 §3: abre o popover de sessões.
            Action::SessionSaveNamed => ActionOutcome::OpenSessionPicker { edit_name: true },
            Action::SessionOpenList => ActionOutcome::OpenSessionPicker { edit_name: false },
            Action::SshReconnect => ActionOutcome::SshReconnect,
            // PRD-024 RF-24.1, ADR-0095 §8: targets the window, not the pane.
            Action::TaskManagerToggle => ActionOutcome::ToggleTaskManager,
            // PRD-025 RF-25.15, ADR-0107 §7: target the app, not the pane, so
            // they stay dispatched with the task manager open.
            Action::RemoteToggle => ActionOutcome::Remote(RemoteAction::Toggle),
            Action::RemotePair => ActionOutcome::Remote(RemoteAction::Pair),
            Action::RemoteDisconnectAll => ActionOutcome::Remote(RemoteAction::DisconnectAll),
            // ADR-0070 §8: no default key; the menu hangs from the `+` of the
            // active tab's group.
            Action::ProfileOpenMenu => {
                let rows = profile_menu::profile_menu_rows(config, catalog, keymap, detected);
                self.action_open_profile_menu(gpu, style, rows, config);
                ActionOutcome::Handled
            }
            Action::ProfileNewTab(n) => {
                self.action_profile_new_tab(
                    n,
                    cell_metrics,
                    proxy,
                    startup_directory,
                    now,
                    style,
                    term_params,
                    config,
                    project_file,
                );
                ActionOutcome::Handled
            }
            // `Arg`: `FromStr` as rejeita, então nunca entram no mapa
            // resolvido -- inalcançável na prática, mas o `match` precisa
            // ser exaustivo.
            Action::TabMoveToGroup(_) | Action::GroupSetColor(_) => ActionOutcome::Unhandled,
            // As cinco de grupo já retornaram acima.
            Action::GroupDissolve
            | Action::GroupRename
            | Action::GroupToggleCollapse
            | Action::GroupNewTab
            | Action::GroupCloseAll => unreachable!("tratadas em group_action acima"),
        }
    }

    /// Release do botão esquerdo com um botão de janela armado pelo press
    /// (ADR-0027): dispara só se o cursor ainda está sobre o mesmo botão.
    /// Minimizar/maximizar-restaurar são síncronos, sem diálogo --
    /// resolvidos aqui mesmo. Fechar precisa do diálogo de confirmação com
    /// múltiplas abas, que só `App` sabe montar (`request_close_window`),
    /// então devolve `true` para quem chama.
    fn release_window_button(&mut self, style: &TabBarStyle) -> bool {
        let logical_point = (
            self.cursor_position.0 as f32 / self.scale,
            self.cursor_position.1 as f32 / self.scale,
        );
        let released_over = tab_bar::point_in_window_button(
            style,
            is_macos(),
            self.logical_width,
            bar_height(style),
            logical_point,
        );
        match tab_bar::window_button_release(self.pressed_window_button.take(), released_over) {
            Some(tab_bar::WindowButtonHit::Minimize) => self.window.set_minimized(true),
            Some(tab_bar::WindowButtonHit::MaximizeRestore) => self.maximize_or_restore(),
            Some(tab_bar::WindowButtonHit::Close) => return true,
            None => {}
        }
        false
    }

    /// Solta o botão armado da zona fixa (sessões/configurações) e devolve
    /// qual deve disparar: só o que recebe o release sobre si mesmo.
    fn release_zone_button(&mut self, style: &TabBarStyle) -> Option<tab_bar::ZoneButtonHit> {
        let logical_point = (
            self.cursor_position.0 as f32 / self.scale,
            self.cursor_position.1 as f32 / self.scale,
        );
        let released_over = self.zone_button_at(style, logical_point);
        tab_bar::zone_button_release(self.pressed_zone_button.take(), released_over)
    }

    /// O "+" ou o botão de fechar sob o ponto, se houver: o que o release
    /// compara com o botão armado pelo press.
    fn bar_button_hit_at(
        &mut self,
        logical_point: (f32, f32),
        gpu: &mut GpuContext,
        style: &TabBarStyle,
    ) -> Option<tab_bar::TabBarHit> {
        if !self.in_bar(self.cursor_position.1, style)
            || !tab_bar::point_in_track(
                style,
                self.logical_width,
                is_macos(),
                self.workspace.pinned().len(),
                self.devices_button(),
                logical_point.0,
            )
        {
            return None;
        }
        let trilha_width = tab_bar::trilha_width(
            style,
            self.logical_width,
            is_macos(),
            self.workspace.pinned().len(),
            self.devices_button(),
        );
        let layout = tab_bar::fit_width(
            &self.workspace,
            style,
            trilha_width,
            gpu.text_measurer(),
            is_macos(),
        );
        let track_left = tab_bar::track_shift(style, is_macos(), self.workspace.pinned().len());
        let content_point = (
            logical_point.0 - track_left + self.scroll_offset,
            logical_point.1,
        );
        tab_bar::hit_test(&layout, content_point).filter(|hit| {
            matches!(
                hit,
                tab_bar::TabBarHit::GroupNewTab(_)
                    | tab_bar::TabBarHit::UngroupedNewTab
                    | tab_bar::TabBarHit::CloseButton(_)
                    | tab_bar::TabBarHit::CollapsedTab(_)
            )
        })
    }

    /// Resolve o que um clique na área da barra de abas atinge e dispara a
    /// ação correspondente. Botões das zonas fixas primeiro -- ficam em
    /// coordenadas de tela, fora do recorte que rola com a trilha; só então
    /// o clique é convertido pra coordenadas de conteúdo
    /// (somando `scroll_offset`) e testado contra `tab_bar::hit_test`, que
    /// espera as mesmas coordenadas não-roladas de `fit_width`. Clicar numa
    /// aba diferente da que está sendo renomeada confirma o rename primeiro
    /// (espec. §2.5: "blur" confirma"); clicar no corpo de uma aba também
    /// arma o possível arraste do RF-1.15 (`Drag::TabPressed`), resolvido
    /// de verdade só se o movimento passar do limiar em `CursorMoved`. Isso
    /// só vale para o clique **sem modificador**: `Ctrl`/`Cmd`+clique
    /// alterna a seleção e `Shift`+clique estende a partir da âncora
    /// (ADR-0021 §1/§2) -- nenhum dos dois ativa a aba nem arma arraste.
    /// `right_click` abre o menu de contexto (RF-1.1, RF-1.2, RF-2.20) em
    /// vez de ativar/arrastar. Devolve `NewTabRequest::None` na maioria dos
    /// casos -- só `Global` (botão de nova aba da zona fixa) ou
    /// `InGroup(id)` (botão "+" ao final de um grupo) pedem que se abra
    /// aba nova: `open_tab` precisa de `cell_metrics`/`proxy`/
    /// `startup_directory`, que são de `App`, não de `WindowState`, então
    /// quem chama (`App::dispatch_mouse_input`) é que abre a aba de
    /// verdade.
    fn handle_bar_click(
        &mut self,
        logical_point: (f32, f32),
        gpu: &mut GpuContext,
        right_click: bool,
        style: &TabBarStyle,
    ) -> NewTabRequest {
        let bar_width = self.logical_width;
        let devices = self.devices_button();
        let trilha_width = tab_bar::trilha_width(
            style,
            bar_width,
            is_macos(),
            self.workspace.pinned().len(),
            devices,
        );
        let track_left = tab_bar::track_shift(style, is_macos(), self.workspace.pinned().len());
        let h = bar_height(style);
        let layout = tab_bar::fit_width(
            &self.workspace,
            style,
            trilha_width,
            gpu.text_measurer(),
            is_macos(),
        );
        self.update_overflow(style, &layout, trilha_width);

        if !right_click {
            // Botões de janela (ADR-0027): zona fixa à direita, ainda mais
            // à direita que a de configurações. Sempre `None` no macOS
            // (semáforo nativo, o clique nunca chega até aqui).
            // O press só arma o botão: quem dispara é o release sobre o
            // mesmo botão (`release_window_button`). Disparar aqui deixava o
            // release cair na janela de trás -- de outro app, inclusive.
            if let Some(hit) =
                tab_bar::point_in_window_button(style, is_macos(), bar_width, h, logical_point)
            {
                self.pressed_window_button = Some(hit);
                return NewTabRequest::None;
            }
            // Botões de sessões nomeadas (ADR-0054/ADR-0055) e de
            // configurações (RF-11.27): zona fixa à direita, fora da trilha
            // que rola -- resolvidos em coordenadas de tela, não pelo
            // hit-test de conteúdo. Como os botões de janela, o press só
            // arma; quem dispara (`settings.open`, ADR-0059 §6, ou o popover
            // de sessões) é o release (`release_zone_button`).
            if let Some(hit) = self.zone_button_at(style, logical_point) {
                self.pressed_zone_button = Some(hit);
                return NewTabRequest::None;
            }
        }

        // ADR-0118: o botão de rolagem é dono do pixel mesmo apagado e no
        // clique direito -- por baixo dele há uma aba rolada para fora de
        // vista, que não pode responder no lugar dele.
        if self.over_scroll_button(style, logical_point) {
            return NewTabRequest::None;
        }

        // ADR-0087 §4: the pinned boxes come after the zone buttons and before
        // the track -- they live in screen coordinates, outside the clip, so
        // a track scrolled underneath them never answers in their place. The
        // margins and the gaps between the boxes are drag region (below).
        if let Some(i) = tab_bar::point_in_pinned(
            style,
            is_macos(),
            self.workspace.pinned().len(),
            logical_point,
        ) && let Some(&id) = self.workspace.pinned().get(i)
        {
            return self.handle_pinned_tab_click(id, i, logical_point, right_click, style);
        }

        // Outside the track's visible window -- left of it (the app menu
        // button's zone, already handled above for a left click, plus its
        // margins and the pinned zone) or right of it (the fixed zone of the sessions/settings/
        // window buttons, including the gaps between them): not a tab, even
        // one scrolled out of view under the clip. The rest is drag region.
        if !tab_bar::point_in_track(
            style,
            bar_width,
            is_macos(),
            self.workspace.pinned().len(),
            devices,
            logical_point.0,
        ) {
            if !right_click {
                self.resolve_titlebar_drag();
            }
            return NewTabRequest::None;
        }
        let content_point = (
            logical_point.0 - track_left + self.scroll_offset,
            logical_point.1,
        );
        let Some(hit) = tab_bar::hit_test(&layout, content_point) else {
            // Nem aba, nem pílula, nem botão de "+", nem (verificado acima)
            // botão de janela ou de configurações: o resto da barra é a
            // drag region (ADR-0027, estilo Firefox -- o mesmo "clicar no
            // vazio da barra move a janela"). Só no clique primário: botão
            // secundário aqui não abre menu nenhum (nenhum alvo sob o
            // cursor) nem arrasta.
            if !right_click {
                self.resolve_titlebar_drag();
            }
            return NewTabRequest::None;
        };

        if right_click {
            match hit {
                TabBarHit::Tab(id) | TabBarHit::CloseButton(id) => {
                    self.open_tab_context_menu(id, logical_point);
                }
                TabBarHit::Pill(id) => {
                    self.close_all_popovers();
                    self.group_context_menu = Some(GroupContextMenu::new(id, logical_point));
                    self.hover.dismiss();
                }
                // ADR-0129: the button of a hidden tab sits on the pill of its
                // group, and the tab has no menu of its own while hidden (rename
                // and close need it on the bar), so the menu is the group's.
                TabBarHit::CollapsedTab(tab) => {
                    if let Some(group) = self.workspace.group_of_tab(tab) {
                        self.close_all_popovers();
                        self.group_context_menu = Some(GroupContextMenu::new(group, logical_point));
                        self.hover.dismiss();
                    }
                }
                TabBarHit::GroupNewTab(_) | TabBarHit::UngroupedNewTab => {
                    // RF-7.8: the menu belongs to the group of the `+` hit.
                    if let Some(target) = profile_menu::target_for_hit(hit)
                        && let Some(button) = profile_menu::plus_rect(&layout, target)
                    {
                        return NewTabRequest::OpenProfileMenu {
                            target,
                            anchor: Rect {
                                x: button.x + track_left - self.scroll_offset,
                                ..button
                            },
                        };
                    }
                }
            }
            return NewTabRequest::None;
        }

        match hit {
            TabBarHit::Tab(id) => {
                // Clique dentro do próprio campo de rename (ADR-0035):
                // posiciona o cursor pelo caractere sob o ponto, sem
                // ativar a aba de novo nem armar arraste -- ela já está
                // ativa e em edição.
                if self.rename.editing_tab() == Some(id)
                    && let Some(field_screen) =
                        self.rename_field_screen_rect(&layout, id, style, track_left)
                    && tab_bar::rect_contains(field_screen, logical_point)
                {
                    if let Some(field) = self.rename.field() {
                        let buffer = field.text().to_string();
                        let byte_index = app_field_menu::rename_byte_at(
                            &buffer,
                            field_screen,
                            style,
                            logical_point.0,
                            gpu.text_measurer(),
                        );
                        self.rename.click_at(byte_index);
                    }
                    self.mouse_button_down = Some(MouseButton::Left);
                    return NewTabRequest::None;
                }
                if self
                    .rename
                    .editing_tab()
                    .is_some_and(|current| current != id)
                {
                    self.commit_rename();
                }
                // ADR-0021 §3: modificador de seleção é `Ctrl` em Windows/
                // Linux e `Cmd` (`super_`) no macOS -- lá `Ctrl`+clique é o
                // clique secundário e já foi desviado pro menu de contexto
                // antes de chegar aqui (`WindowState::is_secondary_bar_click`).
                let select_modifier = if cfg!(target_os = "macos") {
                    self.modifiers.super_
                } else {
                    self.modifiers.ctrl
                };
                // ADR-0086 §1, RF-21.3: uma fixada não entra em seleção
                // múltipla -- `Ctrl`/`Shift`+clique nela é um clique simples.
                let selectable = !self.workspace.is_pinned(id);
                if self.modifiers.shift && selectable {
                    // ADR-0021 §2: intervalo sobre a ordem navegável --
                    // atravessa fronteira de grupo e já exclui abas de
                    // grupo colapsado. As fixadas (que vêm na frente da
                    // ordem navegável) ficam de fora do intervalo.
                    let order: Vec<TabId> = self
                        .workspace
                        .navigable_order()
                        .filter(|&tab| !self.workspace.is_pinned(tab))
                        .collect();
                    self.selection.select_range(&order, id);
                } else if select_modifier && selectable {
                    self.selection.toggle(id);
                } else {
                    // RF-22.18, ADR-0091 §6: a press on a selected tab, with
                    // others selected, arms the drag of the selection and
                    // clears and activates nothing -- the release does,
                    // when it turns out the press was a click.
                    let block = self.selection.drag_block(self.workspace.track_order(), id);
                    if block.is_empty() {
                        // RF-2.3: clique sem modificador limpa a seleção e ativa.
                        self.activate_tab_by_click(id, Some(gpu), style);
                        self.task_manager_tab_click = true;
                    }
                    self.drag_block = Vec::new();
                    if let Some(rect) = tab_bar::tab_rect(&layout, id) {
                        let screen_x = rect.x + track_left - self.scroll_offset;
                        self.drag = Drag::TabPressed {
                            tab: id,
                            start: logical_point,
                            grab_offset: logical_point.0 - screen_x,
                        };
                        self.drag_block = block;
                    }
                }
                NewTabRequest::None
            }
            // O press só arma o botão de fechar; quem fecha é o release sobre
            // o mesmo botão (ramo `!pressed` de `dispatch_mouse_input`).
            TabBarHit::CloseButton(id) => {
                self.pressed_bar_button = Some(TabBarHit::CloseButton(id));
                NewTabRequest::None
            }
            // ADR-0129: same as the close button -- the press arms, the
            // release over the same button activates the tab (and so expands
            // its group). Not a drag handle, unlike the pill around it.
            TabBarHit::CollapsedTab(id) => {
                if self.rename.editing_tab().is_some() {
                    self.commit_rename();
                }
                self.pressed_bar_button = Some(TabBarHit::CollapsedTab(id));
                NewTabRequest::None
            }
            TabBarHit::Pill(id) => {
                // Espec §2.19.1/RF-2.19: arma o possível arraste do
                // rótulo -- se o gesto nunca passar do limiar de 4px,
                // `finish_drag` trata como clique de verdade (colapso ou
                // duplo clique, RF-2.13/RF-2.22).
                if let Some(rect) = tab_bar::pill_rect(&layout, id) {
                    let screen_x = rect.x + track_left - self.scroll_offset;
                    self.drag = Drag::GroupPressed {
                        group: id,
                        start: logical_point,
                        grab_offset: logical_point.0 - screen_x,
                    };
                }
                NewTabRequest::None
            }
            TabBarHit::GroupNewTab(id) => NewTabRequest::InGroup(id),
            TabBarHit::UngroupedNewTab => NewTabRequest::Ungrouped,
        }
    }

    /// What the click on a tab of the bar does to the window (RF-2.3): the
    /// selection goes, the model activates `id` -- which expands the collapsed
    /// group of the tab (RF-2.17) --, the title of the window follows and the
    /// track scrolls the least needed to show it (RF-1.18). A tab that was
    /// never started (`NotStarted`) is started by the check at the end of the
    /// window event (ADR-0037 §2), not here; a dormant SSH pane stays dormant.
    ///
    /// The clicks on a track tab (the press, and the release of a press that
    /// was a selection drag, RF-22.18), on a pinned box (no `gpu`: the zone
    /// never scrolls the track) call it, with the target spelled out. No
    /// remote action calls it (ADR-0111 section 1). The flag
    /// `task_manager_tab_click` is the click's, so it stays with the callers
    /// that are clicks. Without `gpu` the track is not scrolled.
    fn activate_tab_by_click(
        &mut self,
        id: TabId,
        gpu: Option<&mut GpuContext>,
        style: &TabBarStyle,
    ) {
        self.selection.clear();
        self.touch_workspace(|ws| ws.activate_tab(id));
        self.sync_window_title();
        if let Some(gpu) = gpu {
            self.ensure_active_tab_visible(gpu, style);
        }
    }

    /// Opens the context menu of tab `id` at `point` (RF-1.1, ADR-0087 §6):
    /// the one entry point for a click on a track tab and on a pinned box.
    fn open_tab_context_menu(&mut self, id: TabId, point: (f32, f32)) {
        self.close_all_popovers();
        // ADR-0075 §8: "Reconectar" só no menu de uma aba SSH.
        let ssh = self
            .workspace
            .tab(id)
            .map(|tab| tab.panes().focused_id())
            .is_some_and(|pane| {
                self.panes
                    .get(&(id, pane))
                    .is_some_and(|runtime| runtime.ssh_spawn.is_some())
            });
        // ADR-0087 §6: "Desafixar" e "Mover para grupo" esmaecido no menu de
        // uma fixada.
        let pinned = self.workspace.is_pinned(id);
        self.context_menu = Some(ContextMenu::for_tab(id, point, ssh, pinned));
        self.hover.dismiss();
    }

    /// Press on pinned box `index` (tab `id`), ADR-0087 §4. It takes the same
    /// path as a click on a track tab, minus what a box cannot do: there is
    /// no close button and no label to rename, and `Ctrl`/`Shift` make no
    /// selection (RF-21.3) -- the modified click is a plain click. The right
    /// button opens the tab menu; the left activates and arms
    /// `Drag::TabPressed`, which is what makes the pressed box lose the hover
    /// brightness. The pinned zone never scrolls the track (RF-1.18), so
    /// there is nothing to bring into view.
    fn handle_pinned_tab_click(
        &mut self,
        id: TabId,
        index: usize,
        logical_point: (f32, f32),
        right_click: bool,
        style: &TabBarStyle,
    ) -> NewTabRequest {
        if right_click {
            self.open_tab_context_menu(id, logical_point);
            return NewTabRequest::None;
        }
        if self
            .rename
            .editing_tab()
            .is_some_and(|current| current != id)
        {
            self.commit_rename();
        }
        self.activate_tab_by_click(id, None, style);
        self.task_manager_tab_click = true;
        let rect = tab_bar::pinned_rect(style, is_macos(), index);
        self.drag_block.clear();
        self.drag = Drag::TabPressed {
            tab: id,
            start: logical_point,
            grab_offset: logical_point.0 - rect.x,
        };
        NewTabRequest::None
    }

    /// ADR-0050: `F11` -- entra ou sai de tela cheia, desmaximizando antes
    /// de entrar (ver o comentário do campo `fullscreen_restore_maximized`,
    /// o motivo é o `SetWindowPos` do `winit` perder a briga contra
    /// `WS_MAXIMIZE` no Windows) e remaximizando ao sair, se foi esse o
    /// estado que a janela deixou pra trás.
    fn toggle_fullscreen(&mut self) {
        if self.window.fullscreen().is_some() {
            self.exit_fullscreen();
        } else {
            self.fullscreen_restore_maximized = self.window.is_maximized();
            if self.fullscreen_restore_maximized {
                self.window.set_maximized(false);
            }
            self.window
                .set_fullscreen(Some(Fullscreen::Borderless(None)));
        }
    }

    /// `true` quando a barra de status desta janela mostra o relógio -- em
    /// tela cheia (ver `status_bar_clock`).
    fn shows_clock(&self) -> bool {
        self.window.fullscreen().is_some()
    }

    /// `true` quando a janela ocupa a tela do jeito que maximizar ocuparia
    /// -- maximizada de verdade, **ou** em tela cheia (ADR-0050). As duas
    /// situações compartilham as mesmas duas consequências: o botão de
    /// janela mostra o ícone de restaurar, e a borda de resize (que não
    /// faz sentido nos dois estados) fica desligada.
    fn occupies_the_whole_screen(&self) -> bool {
        self.window.is_maximized() || self.window.fullscreen().is_some()
    }

    fn exit_fullscreen(&mut self) {
        self.window.set_fullscreen(None);
        if self.fullscreen_restore_maximized {
            self.window.set_maximized(true);
            self.fullscreen_restore_maximized = false;
        }
    }

    /// O que o botão de janela "restaurar/maximizar" e o duplo clique na
    /// drag region (`resolve_titlebar_drag`) fazem -- os dois pontos de
    /// entrada da mesma convenção. Em tela cheia, "restaurar" tem que
    /// **sair** dela (devolvendo o estado de antes, `exit_fullscreen`),
    /// não alternar o maximizado por baixo enquanto a tela cheia continua
    /// ativa -- senão o botão pareceria não fazer nada.
    fn maximize_or_restore(&mut self) {
        if self.window.fullscreen().is_some() {
            self.exit_fullscreen();
        } else {
            let maximized = self.window.is_maximized();
            self.window.set_maximized(!maximized);
        }
    }

    /// ADR-0027: clique na drag region (nada sob o cursor na barra).
    /// Duplo clique maximiza/restaura, resolvido no *press* -- mesmo
    /// padrão de `handle_pill_click`/`last_pill_click`, mas sem
    /// `GroupId`, e sem passar por `finish_drag`: diferente do arraste de
    /// aba/pílula (que arma no press e só resolve no release),
    /// `Window::drag_window()` entrega o gesto ao loop modal não-client
    /// do SO assim que chamado, então não há garantia de ver o
    /// `MouseInput::Released` de volta -- resolver "foi duplo clique?"
    /// **antes** de chamar `drag_window` é o único jeito seguro.
    fn resolve_titlebar_drag(&mut self) {
        let now = Instant::now();
        let is_double_click = self
            .last_titlebar_click
            .is_some_and(|at| now.duration_since(at) <= DOUBLE_CLICK_THRESHOLD);
        self.last_titlebar_click = if is_double_click { None } else { Some(now) };
        if is_double_click {
            self.maximize_or_restore();
        } else {
            let _ = self.window.drag_window();
        }
    }

    /// RF-2.13/RF-2.22: o que um clique **de verdade** (sem cruzar o
    /// limiar de arraste) na pílula faz -- duplo clique abre o editor, no
    /// lugar do colapso que um clique simples faria (evita o flicker de
    /// colapsar-e-reabrir no segundo clique). Chamado por `finish_drag`
    /// quando o `Drag::GroupPressed` armado nunca virou `GroupDragging`.
    fn handle_pill_click(&mut self, id: GroupId, gpu: &mut GpuContext, style: &TabBarStyle) {
        let now = Instant::now();
        let is_double_click = self.last_pill_click.is_some_and(|(last_id, at)| {
            last_id == id && now.duration_since(at) <= DOUBLE_CLICK_THRESHOLD
        });
        self.last_pill_click = Some((id, now));
        if is_double_click {
            self.last_pill_click = None;
            self.open_group_editor(id, EditorRegion::Name);
        } else {
            self.toggle_group_collapse(id, gpu, style);
        }
    }

    /// RF-1.6 aplicado ao botão de fechar de uma aba que não é
    /// necessariamente a ativa (o clique pode ser em qualquer aba da
    /// trilha) e ao item "Fechar aba" do menu -- a mesma decisão de
    /// `action_close_tab`, sobre `id` explícito (`close_tab_outcome`).
    fn close_tab_via_button(
        &mut self,
        id: TabId,
        confirm_close_with_process: bool,
        catalog: &Catalog,
    ) -> Option<TabCloseOutcome> {
        self.close_tab_outcome(id, confirm_close_with_process, catalog)
    }

    /// RF-2.13: clique na pílula alterna colapso. Ao **colapsar**, a
    /// seleção das abas que estão saindo de vista é invalidada primeiro
    /// (ADR-0021 §2, `Selection::invalidate_group`) -- ela usa a ordem
    /// visual de antes, que `collapse_group` ainda não mudou. `expandir`
    /// nunca invalida seleção: nenhuma aba fica menos selecionável por
    /// entrar em vista. `collapse_group` pode mover o foco (RF-2.14) --
    /// título da janela e posição de rolagem seguem a aba ativa, mesmo
    /// tratamento do clique que ativa uma aba.
    /// `group.create` (RF-2.4/RF-2.5): agrupa a seleção corrente, ou a aba
    /// ativa se nada estiver selecionado (ADR-0021 §1: "seleção vazia não
    /// é caso especial"). Nome default "Novo grupo" (não vazio -- o corpo
    /// do RF-2.4 só exige "nome em edição", que o editor aberto em seguida
    /// já cobre) e cor automática (`next_auto_color`). Captura o layout de
    /// antes pra animar a reordenação das abas que ficam contíguas
    /// (ADR-0022, `.18s`) -- primeiro gatilho de UI deste consumidor, que
    /// até aqui só existia testado direto no `AnimationClock`. Criar
    /// limpa a seleção (ADR-0021 §2) e abre o editor com foco no nome
    /// (RF-2.4: "nasce... em modo de edição").
    fn action_group_create(
        &mut self,
        gpu: &mut GpuContext,
        style: &TabBarStyle,
        catalog: &Catalog,
    ) {
        if self.rename.editing_tab().is_some() {
            self.commit_rename();
        }
        // ADR-0086 §1: só a trilha agrupa -- uma fixada nunca entra num grupo
        // (`group_tabs` também a recusa; filtrar aqui evita abrir o editor
        // de um grupo que não nasceu).
        let ids: Vec<TabId> = if self.selection.is_empty() {
            self.workspace
                .active_tab()
                .filter(|&id| !self.workspace.is_pinned(id))
                .into_iter()
                .collect()
        } else {
            self.workspace
                .track_order()
                .filter(|id| self.selection.is_selected(*id))
                .collect()
        };
        if ids.is_empty() {
            return;
        }

        let color = self.workspace.next_auto_color();
        // RF-15.16: o nome padrão é resolvido no idioma corrente **agora**,
        // na criação, e daí em diante é dado do usuário -- gravado na
        // sessão, nunca retraduzido.
        let name = msg::group_editor::default_name(catalog);
        let Some(group) = self.create_group(&ids, &name, color, Some(gpu), style) else {
            return;
        };
        // RF-1.18: the new pill pushes the active tab right, out of view at
        // the right edge of a full track (found on Linux). Local gesture
        // only: the remote `new-group` leaves the desktop view alone.
        self.reveal_active_pending = true;
        self.selection.clear();
        self.open_group_editor(group, EditorRegion::Name);
    }

    /// Cria o grupo explícito de `ids` (a decisão do `group.create` depois de
    /// escolhido o alvo; a ação remota `new-group` chama o mesmo, ADR-0107
    /// §1): `group_tabs` mais a animação de reordenação das abas que ficam
    /// contíguas (ADR-0022, `.18s`) e o título. Não toca a seleção nem abre o
    /// editor -- isso é do gesto local. Sem `gpu` não há como medir o layout
    /// de antes e a animação é omitida.
    fn create_group(
        &mut self,
        ids: &[TabId],
        name: &str,
        color: GroupColor,
        gpu: Option<&mut GpuContext>,
        style: &TabBarStyle,
    ) -> Option<GroupId> {
        let width = self.logical_width;
        let old_layout = gpu.map(|gpu| {
            tab_bar::fit_width(
                &self.workspace,
                style,
                width,
                gpu.text_measurer(),
                is_macos(),
            )
        });
        let group = self.touch_workspace(|ws| ws.group_tabs(ids, name, color))?;
        if let Some(old_layout) = old_layout {
            self.animations
                .start_reflow(&old_layout, GROUP_CREATE_REFLOW_DURATION, Instant::now());
        }
        self.sync_window_title();
        Some(group)
    }

    /// `group.rename` depois do editor (Enter no nome); a ação remota
    /// `rename-group` chama o mesmo. `false` sobre grupo implícito ou
    /// inexistente.
    fn rename_group_now(&mut self, group: GroupId, name: String) -> bool {
        self.touch_workspace(|ws| ws.rename_group(group, name))
    }

    /// `group.set_color` depois do editor (Enter ou clique numa cor); a ação
    /// remota `set-group-color` chama o mesmo.
    fn set_group_color_now(&mut self, group: GroupId, color: GroupColor) -> bool {
        self.touch_workspace(|ws| ws.set_group_color(group, color))
    }

    /// `group.dissolve`; a ação remota `ungroup` chama o mesmo.
    fn dissolve_group(&mut self, group: GroupId) -> bool {
        self.touch_workspace(|ws| ws.ungroup(group))
    }

    /// Tira `tab` do grupo dela e a põe sozinha num run implícito na posição
    /// `group_index` da lista de grupos (RF-1.16, soltar entre grupos); a
    /// ação remota `move-tab-to-group` com `group: null` chama o mesmo.
    fn move_tab_to_run(&mut self, tab: TabId, group_index: usize) -> bool {
        self.touch_workspace(|ws| ws.move_tab_to_new_run(tab, group_index))
    }

    fn toggle_group_collapse(&mut self, id: GroupId, gpu: &mut GpuContext, style: &TabBarStyle) {
        let Some(group) = self.workspace.group(id) else {
            return;
        };
        let collapsing = !group.is_collapsed();
        self.set_group_collapsed(id, collapsing, true, Some(gpu), style);
    }

    /// Collapses or expands `id` (RF-2.13/RF-2.14): the selection of the tabs
    /// that disappear goes, the previous layout feeds the animation and the
    /// model does the rest, including the active tab (collapsing the group of
    /// the active one moves it by the focus ladder). It is what the click on
    /// the pill and `group.toggle_collapse` run, with `visit` set: expanding
    /// activates the first tab of the group and the bar scrolls to the active
    /// tab. The remote `collapse-group` calls it with `visit` unset when
    /// expanding (ADR-0111 section 1): the group expands in place
    /// (`Workspace::expand_group_in_place`), no tab is activated, no indicator
    /// is cleared, the MRU of the group stays, and the bar does not scroll,
    /// but the reflow still animates. `visit` makes no difference when
    /// collapsing.
    /// Without `gpu` there is no animation and no scrolling to the active tab.
    fn set_group_collapsed(
        &mut self,
        id: GroupId,
        collapsing: bool,
        visit: bool,
        gpu: Option<&mut GpuContext>,
        style: &TabBarStyle,
    ) {
        let Some(group) = self.workspace.group(id) else {
            return;
        };
        if collapsing {
            let order: Vec<TabId> = self.workspace.visual_order().collect();
            let group_tabs: Vec<TabId> = group.tabs().to_vec();
            self.selection.invalidate_group(&group_tabs, &order);
        }
        // ADR-0022: captura o layout ANTES do colapso -- é o que a
        // pintura interpola até a posição nova ao longo de `.15s`. Grupos
        // depois deste (ou antes, se expandindo) deslizam em vez de
        // saltar; o sublinhado/caret não têm equivalente animado (nota do
        // módulo `animation.rs`).
        let width = self.logical_width;
        let mut gpu = gpu;
        let old_layout = gpu.as_mut().map(|gpu| {
            tab_bar::fit_width(
                &self.workspace,
                style,
                width,
                gpu.text_measurer(),
                is_macos(),
            )
        });
        let passive = !collapsing && !visit;
        if passive {
            self.touch_workspace(|ws| ws.expand_group_in_place(id));
        } else {
            self.touch_workspace(|ws| ws.collapse_group(id, collapsing));
        }
        if let Some(old_layout) = old_layout {
            self.animations
                .start_reflow(&old_layout, COLLAPSE_REFLOW_DURATION, Instant::now());
        }
        self.sync_window_title();
        if !passive && let Some(gpu) = gpu {
            self.ensure_active_tab_visible(gpu, style);
        }
    }

    /// RF-2.9/RF-2.10/RF-2.22: abre o editor de grupo (ADR-0023) com o
    /// foco dado -- `group.rename` foca o nome, `group.set_color` a
    /// faixa, duplo clique na pílula o nome (mesmo default de
    /// `group.rename`). Sem efeito sobre grupo implícito ou `id`
    /// inexistente (`docs/reference/acoes.md`: "indisponível").
    fn open_group_editor(&mut self, group: GroupId, focus: EditorRegion) {
        let Some(g) = self.workspace.group(group) else {
            return;
        };
        if !g.is_explicit() {
            return;
        }
        let name = g.name().unwrap_or_default().to_string();
        let color_index = g.color().map(GroupColor::index).unwrap_or(0);
        self.close_all_popovers();
        self.group_editor = Some(GroupEditor::new(group, &name, color_index, focus));
    }

    /// Abre o popover de sessões (ADR-0054/ADR-0055 §3): fecha qualquer
    /// outro popover primeiro (ADR-0023, estendido a este widget), lê a
    /// lista **na hora de abrir** (RF-14.18) -- nunca no arranque, e
    /// nunca guardada entre uma abertura e outra. `edit_name = true`
    /// abre já em edição (`session.save_named`, RF-14.1/RF-14.2);
    /// `false` em navegação (`session.open_list`/clique no botão,
    /// RF-14.7).
    fn open_session_picker(&mut self, edit_name: bool) {
        self.close_all_popovers();
        let entries = porecatu_session::named::list_named();
        self.session_picker = Some(if edit_name {
            SessionPicker::open_editing(entries)
        } else {
            SessionPicker::open_browsing(entries)
        });
    }

    /// The button of the connected devices exists in this window (ADR-0108
    /// section 4): there is a phone with an open session. The answer every
    /// geometry call of the bar takes -- `tab_bar::trilha_width`,
    /// `right_zone_width`, `point_in_zone_button`, `point_in_track` -- so the
    /// track, the hit tests and the painting never disagree about whether the
    /// third button is there.
    fn devices_button(&self) -> bool {
        !self.connected_devices.is_empty()
    }

    /// The list `App` keeps current from `RemoteState::clients`. Returns
    /// whether anything changed, so the caller asks for a frame only then.
    /// The popover goes with the last device (RF-25.13); a button armed by a
    /// press that the layout change took away is dropped too, so a release
    /// never fires on whatever now sits in its place.
    fn set_connected_devices(&mut self, devices: Vec<DeviceEntry>) -> bool {
        if self.connected_devices == devices {
            return false;
        }
        self.connected_devices = devices;
        if self.connected_devices.is_empty() {
            self.devices_popover = None;
            if self.pressed_zone_button == Some(tab_bar::ZoneButtonHit::Devices) {
                self.pressed_zone_button = None;
            }
        }
        true
    }

    /// The projection `App` keeps current of which phones view which tab of
    /// this window (ADR-0112 §1). Returns whether anything changed, so the
    /// caller asks for a frame only then -- the same contract as
    /// [`WindowState::set_connected_devices`]. `App::sync_remote_viewers` fills it.
    pub(crate) fn set_remote_viewers(&mut self, viewers: HashMap<TabId, Vec<String>>) -> bool {
        if self.remote_viewers == viewers {
            return false;
        }
        self.remote_viewers = viewers;
        true
    }

    /// Opens the popover of the connected devices, or closes it when it is
    /// already open (a click on the button with it open). Closes every other
    /// popover first (ADR-0023). With no device there is nothing to show.
    fn toggle_devices_popover(&mut self) {
        let was_open = self.devices_popover.is_some();
        self.close_all_popovers();
        if !was_open && self.devices_button() {
            self.devices_popover = Some(DevicesPopover::new());
        }
    }

    /// Executa uma ação da lista única de grupo (RF-10.21,
    /// `group_menu::group_action_items`) -- chamado tanto pelo menu de
    /// contexto do grupo quanto pela lista de ações do editor
    /// (`EDITOR_ACTION_ORDER` é subconjunto, mas os dois caem aqui).
    /// `Rename`/`SetColor` abrem o editor em vez de executar direto
    /// (ADR-0023 §4); os demais tocam o `Workspace` na hora. `CloseAll`
    /// devolve o diálogo de confirmação pra `App` montar -- RF-2.23 exige
    /// confirmação sempre, e o diálogo é `Option<ConfirmDialog>` por
    /// janela, resolvido por quem já tem `self.dialog` em mãos.
    #[allow(clippy::too_many_arguments)]
    fn run_group_action(
        &mut self,
        group: GroupId,
        action: GroupAction,
        gpu: &mut GpuContext,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
        catalog: &Catalog,
    ) -> GroupActionOutcome {
        match action {
            GroupAction::Rename => self.open_group_editor(group, EditorRegion::Name),
            GroupAction::SetColor => self.open_group_editor(group, EditorRegion::Swatches),
            GroupAction::ToggleCollapse => self.toggle_group_collapse(group, gpu, style),
            GroupAction::NewTab => {
                self.action_new_tab_in_group(
                    group,
                    cell_metrics,
                    proxy,
                    startup_directory,
                    now,
                    style,
                    term_params,
                    config,
                    project_file,
                );
            }
            GroupAction::CloseAll => {
                let count = self
                    .workspace
                    .group(group)
                    .map(|g| g.tabs().len())
                    .unwrap_or(0);
                self.dialog = Some(ConfirmDialog::close_group(catalog, count, group));
            }
            GroupAction::Dissolve => {
                self.dissolve_group(group);
                if self.group_editor.as_ref().is_some_and(|e| e.group == group) {
                    self.group_editor = None;
                }
            }
            // The popover lists the other windows: `App` opens it (RF-22.20).
            GroupAction::MoveToWindow => return GroupActionOutcome::OpenMoveToWindow,
        }
        GroupActionOutcome::Done
    }

    /// Conveniência de `group.new_tab` (RF-2.8/RF-2.22): sempre no fim de
    /// `group`, mesmo que a aba ativa esteja em outro grupo -- diferente
    /// de `action_new_tab`, que segue o grupo da aba ativa.
    /// "+" ao fim da trilha: aba **sem grupo**, no fim da barra.
    /// Separado de [`Self::action_new_tab`] de propósito -- o atalho
    /// `tab.new` continua seguindo o grupo da aba ativa (RF-1.1), que é o
    /// que o ADR-0020 §1 manda.
    #[allow(clippy::too_many_arguments)]
    fn action_new_tab_ungrouped(
        &mut self,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
    ) {
        if self.rename.editing_tab().is_some() {
            self.commit_rename();
        }
        let cwd = self.new_tab_cwd(NewTabTarget::Ungrouped, startup_directory);
        self.open_tab(
            cell_metrics,
            proxy,
            cwd,
            now,
            NewTabTarget::Ungrouped,
            style,
            term_params,
            config,
            project_file,
            startup_directory,
            true,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn action_new_tab_in_group(
        &mut self,
        group: GroupId,
        cell_metrics: CellMetrics,
        proxy: &EventLoopProxy<Wakeup>,
        startup_directory: &Option<PathBuf>,
        now: Instant,
        style: &TabBarStyle,
        term_params: &TermParams,
        config: &porecatu_config::Config,
        project_file: &porecatu_config::ProjectFile,
    ) {
        if self.rename.editing_tab().is_some() {
            self.commit_rename();
        }
        let cwd = self.new_tab_cwd(NewTabTarget::Group(group), startup_directory);
        self.open_tab(
            cell_metrics,
            proxy,
            cwd,
            now,
            NewTabTarget::Group(group),
            style,
            term_params,
            config,
            project_file,
            startup_directory,
            true,
            None,
        );
    }

    /// `group.close_all` (RF-2.22/RF-2.23), já confirmado: fecha cada aba
    /// do grupo pelo mesmo caminho de `close_tab_via_button`/`tab.close`
    /// (sinaliza sem bloquear, remove do `Workspace`). Devolve `true` se a
    /// janela ficou sem abas -- mesmo contrato de `close_tab_unconditionally`.
    fn close_group_unconditionally(&mut self, group: GroupId) -> bool {
        let Some(g) = self.workspace.group(group) else {
            return false;
        };
        let tabs: Vec<TabId> = g.tabs().to_vec();
        let mut window_empty = false;
        for id in tabs {
            window_empty = self.close_tab_unconditionally(id);
        }
        if self.group_editor.as_ref().is_some_and(|e| e.group == group) {
            self.group_editor = None;
        }
        window_empty
    }

    /// Solta o botão do mouse com um arraste em andamento (espec §2.19/
    /// §2.19.1): aplica o alvo calculado no último redraw se o cursor
    /// ainda está dentro da barra, ou cancela em silêncio se não está --
    /// "soltar fora da trilha cancela também". `self.workspace` nunca foi
    /// mexido durante o arraste (só o preview clonado em `RedrawRequested`
    /// era), então cancelar é só voltar `drag` pra `Idle`, sem desfazer
    /// nada. `GroupPressed` que nunca virou `GroupDragging` é um clique de
    /// verdade na pílula -- resolvido aqui (`handle_pill_click`), não no
    /// `press`, porque só agora se sabe que não foi arraste. `TabPressed`
    /// sem `TabDragging` não precisa de nada: o clique já ativou a aba na
    /// hora do `press`.
    ///
    /// O que mexe na zona de fixadas (fixar, reordenar, desafixar --
    /// ADR-0087 §5) não é daqui: precisa da lista do processo, que mora em
    /// `App`. Volta como `(aba, operação)` para quem chamou aplicar com os
    /// gestos de `App` (`App::apply_zone_drop`); a tradução (origem, alvo) →
    /// operação é uma só, `tab_bar::drop_op`.
    ///
    /// The tabs of the returned pair are the ones the operation applies to:
    /// the dragged tab alone, or -- for a dragged selection (ADR-0091 §6) --
    /// the whole block in visual order, which only a `DropOp::Pin` carries.
    ///
    /// A selection drag (`drag_block` not empty) takes the same exits with
    /// the block as the unit: the drop on the track is one
    /// `Workspace::move_tabs`; a press that never passed the threshold is the
    /// click RF-22.18 postponed to the release (clear the selection and
    /// activate the tab); and after a drop the selection is cleared and the
    /// grabbed tab is the active one (ADR-0091 §6, last item). A cancel (`Esc`
    /// is not here, a drop outside the bar is) leaves the selection alone.
    ///
    /// `in_bar` is decided by the caller from the global point of the cursor
    /// (ADR-0091 §4, `App::release_drag`): `true` only for a drop on the bar
    /// of **this** window. Anywhere else the drag cancels here -- a drop on
    /// another window never reaches this function.
    fn finish_drag(
        &mut self,
        gpu: &mut GpuContext,
        style: &TabBarStyle,
        in_bar: bool,
    ) -> Option<(Vec<TabId>, DropOp)> {
        let drag = std::mem::replace(&mut self.drag, Drag::Idle);
        let block = std::mem::take(&mut self.drag_block);
        // A slide of the pinned zone in progress dies with the drag: the zone
        // settles at once on the drop, or goes back on a cancel.
        if matches!(drag, Drag::TabDragging { .. }) {
            self.animations.clear();
        }
        self.drag_elsewhere = false;
        let mut zone_op = None;
        match drag {
            Drag::TabDragging { tab, target, .. } if !block.is_empty() && in_bar => {
                zone_op = self.drop_block(tab, block, target);
            }
            // RF-22.18: the press that armed a selection drag never got past
            // the threshold, so it was a click.
            Drag::TabPressed { tab, .. } if !block.is_empty() => {
                self.activate_tab_by_click(tab, Some(gpu), style);
                self.task_manager_tab_click = true;
            }
            Drag::TabDragging { tab, target, .. } if in_bar => {
                match tab_bar::drop_op(self.workspace.is_pinned(tab), target) {
                    DropOp::IntoGroup { group, pos } => {
                        self.touch_workspace(|ws| ws.move_tab_to_group_at(tab, group, pos));
                    }
                    DropOp::NewRun { group_index } => {
                        self.move_tab_to_run(tab, group_index);
                    }
                    op @ (DropOp::Pin { .. } | DropOp::ReorderPinned { .. } | DropOp::Unpin(_)) => {
                        zone_op = Some((vec![tab], op));
                    }
                }
            }
            Drag::GroupDragging {
                group,
                preview_index,
                ..
            } if in_bar => {
                self.touch_workspace(|ws| ws.move_group(group, preview_index));
            }
            Drag::GroupPressed { group, .. } => {
                self.handle_pill_click(group, gpu, style);
            }
            Drag::TabPressed { .. } | Drag::TabDragging { .. } | Drag::GroupDragging { .. } => {}
            // RF-6.14: soltar não confirma nada que já não estivesse
            // valendo -- o `ratio` já foi escrito ao vivo a cada quadro do
            // arraste (ADR-0053 §8). Nada a fazer aqui além de devolver o
            // cursor ao normal, já feito abaixo.
            Drag::PaneDividerPressed { .. } | Drag::PaneDividerDragging { .. } => {}
            Drag::Idle => {}
        }
        self.window.set_cursor(CursorIcon::Default);
        zone_op
    }

    /// Drops the dragged selection on `target` (ADR-0091 §6): `grabbed` plus
    /// the rest of the block, as one unit. The selection is cleared and
    /// `grabbed` becomes the active tab -- before the move, so a block that
    /// lands in a collapsed group expands it (`Workspace::move_tabs`).
    ///
    /// A drop on the track is applied here, by `Workspace::move_tabs`, which
    /// puts the block contiguously in its visual order. A drop on the zone
    /// is returned for `App` (it owns the pinned list), with the block in
    /// visual order: it pins them one by one from `pos`.
    fn drop_block(
        &mut self,
        grabbed: TabId,
        rest: Vec<TabId>,
        target: DragDrop,
    ) -> Option<(Vec<TabId>, DropOp)> {
        let all: Vec<TabId> = self
            .workspace
            .track_order()
            .filter(|&id| id == grabbed || rest.contains(&id))
            .collect();
        self.selection.clear();
        self.touch_workspace(|ws| ws.activate_tab(grabbed));
        let op = tab_bar::drop_op(false, target);
        let zone_op = match tab_bar::block_insert_at(op) {
            Some(porecatu_core::InsertAt::Pinned { .. }) => Some((all, op)),
            Some(at) => {
                self.touch_workspace(|ws| ws.move_tabs(&all, at));
                None
            }
            None => None,
        };
        self.sync_window_title();
        zone_op
    }

    /// The auto-scroll of the track during a tab or group drag (espec §2.19):
    /// with `logical_x` less than `DRAG_EDGE_ZONE_PX` from an edge of the track
    /// of **this** window, it scrolls one step. ADR-0087 §5: only inside the
    /// track -- over the pinned zone (left of `track_left`) it does not scroll,
    /// which is where a drop on the zone is aimed. One rule for the two bars
    /// that can show the ghost: the origin's and the destination's (ADR-0091
    /// §3, where `logical_x` is the cursor in this window's coordinates).
    fn drag_autoscroll(&mut self, logical_x: f32, style: &TabBarStyle) {
        let pinned_count = self.workspace.pinned().len();
        let track_left = tab_bar::track_shift(style, is_macos(), pinned_count);
        let track_right = track_left
            + tab_bar::trilha_width(
                style,
                self.logical_width,
                is_macos(),
                pinned_count,
                self.devices_button(),
            );
        if logical_x >= track_left && logical_x < track_left + DRAG_EDGE_ZONE_PX {
            self.scroll_offset -= DRAG_AUTOSCROLL_STEP_PX;
        } else if logical_x > track_right - DRAG_EDGE_ZONE_PX {
            self.scroll_offset += DRAG_AUTOSCROLL_STEP_PX;
        }
    }

    /// O cursor saiu da janela (`WindowEvent::CursorLeft`). O hover do
    /// chrome é derivado de `cursor_position` a cada quadro, e sem isto ele
    /// ficava no último botão sob o cursor: saindo de cima dele de uma vez
    /// (o de fechar encosta no canto) ou minimizando a janela (achado ao vivo
    /// no GNOME). Com botão apertado ou arraste em curso nada muda: o
    /// arraste entre janelas segue o cursor fora da origem (ADR-0091).
    fn cursor_left(&mut self) {
        if self.mouse_button_down.is_some() || !matches!(self.drag, Drag::Idle) {
            return;
        }
        self.cursor_position = CURSOR_OUTSIDE;
        self.hover.dismiss();
        if let Some(view) = self.task_manager.as_mut() {
            view.hover = None;
        }
        self.window.request_redraw();
    }

    /// The arrow over a window the settings screen blocks (ADR-0124): the gate
    /// discards its pointer moves, so nothing else would replace the icon it
    /// had (a hand over a button, a resize arrow). Set once, not on every move.
    fn show_blocked_cursor(&mut self) {
        if !self.blocked_cursor_shown {
            self.blocked_cursor_shown = true;
            self.window.set_cursor(CursorIcon::Default);
        }
    }

    /// `y` físico está dentro da faixa da barra de abas (topo da janela).
    fn in_bar(&self, physical_y: f64, style: &TabBarStyle) -> bool {
        physical_y < (bar_height(style) * self.scale) as f64
    }

    /// Irmão de [`WindowState::in_bar`] para a faixa do rodapé (ADR-0048).
    /// `false` com a barra desligada, porque `status_bar_height` é `0.0`
    /// e nenhum `y` da janela é `>=` à altura dela.
    ///
    /// Todo `!in_bar(...)` do arquivo significa "a grade"; com a barra de
    /// status, passa a significar "a grade **ou** a faixa", e é por isso
    /// que os caminhos de clique e de arraste consultam este método antes
    /// de tratar o ponto como célula.
    fn in_status_bar(&self, physical_y: f64, style: &TabBarStyle) -> bool {
        let h = status_bar_height(style);
        h > 0.0 && physical_y >= ((self.logical_height - h) * self.scale) as f64
    }

    /// O que a barra de status mostra da aba ativa (RF-9.2, RF-9.4).
    ///
    /// Barato de propósito -- é chamado por frame. Nada aqui consulta
    /// `sysinfo`: `Terminal::cwd_fallback` e `ProcessGroup::process_count`
    /// fazem `refresh_processes(All)` e estão fora deste caminho por
    /// decisão explícita (ADR-0048 §3 e §8, RF-9.8).
    fn status_bar_content(
        &self,
        home: Option<&Path>,
        git_remotes: &HashMap<PathBuf, git::RemoteEntry>,
    ) -> status_bar::StatusBarContent {
        let Some(tab_id) = self.workspace.active_tab() else {
            return status_bar::StatusBarContent::default();
        };
        let tab = self.workspace.tab(tab_id);
        // O `cwd` de OSC 7 é o dado bom; o de spawn é o degrau seguinte, e
        // é justamente o caso que o RF-9.4 marca. `received_osc7` é o
        // sinal de verdade: `Tab::cwd` sozinho não serve, porque uma aba
        // nova **herda** o `cwd` do grupo sem nunca ter recebido OSC 7.
        let runtime = self.pane_runtime(tab_id);
        // RF-20.21: numa aba SSH a barra mostra `usuário@host` e, se o OSC 7
        // veio com o host do perfil, o diretório do servidor -- e nada de
        // Git, porque o repositório que o app enxerga é local.
        if let Some(target) = runtime.and_then(|rt| rt.ssh_target.clone()) {
            return status_bar::StatusBarContent {
                group: self
                    .workspace
                    .group_of_tab(tab_id)
                    .and_then(|g| self.workspace.group(g))
                    .and_then(|g| g.name())
                    .map(str::to_owned),
                pane_count_label: status_bar::pane_count_label(
                    &self.catalog,
                    tab.map_or(0, |t| t.panes().leaves_in_order().len()),
                ),
                system: std::env::consts::OS.to_owned(),
                clock: self.status_bar_clock(),
                ..status_bar::ssh_content(target, runtime.and_then(|rt| rt.remote_cwd.as_deref()))
            };
        }
        let received_osc7 = runtime.is_some_and(|rt| rt.received_osc7);
        let cwd_path = tab
            .and_then(|t| t.cwd())
            .map(PathBuf::from)
            .or_else(|| runtime.and_then(|rt| rt.spawn_cwd.clone()));

        // ADR-0049: a branch é a do `cwd` que a barra conhece. Sem OSC 7
        // esse `cwd` é o de spawn, e a branch herda a mesma ressalva --
        // sem marca própria, porque o diretório ao lado já está no tom
        // apagado dizendo isso (§6). O trabalho no caso comum é um
        // `stat`; a subida atrás de `.git` só refaz quando o `cwd` muda.
        let mut git = self.git.borrow_mut();
        let (git_branch, head_branch_name) = match git.head(cwd_path.as_deref()) {
            Some(head) => {
                let label = head.label().to_owned();
                let branch_name = match head {
                    git::Head::Branch(name) => Some(name.clone()),
                    git::Head::Detached(_) => None,
                };
                (Some(label), branch_name)
            }
            None => (None, None),
        };
        // PRD-013/ADR-0052 §7: `HEAD` destacado nem consulta nem
        // indicador -- só uma branch de verdade tem upstream a seguir.
        // O mapa é consultado pela mesma chave de repositório que o
        // agendador usa (`GitInfo::repo_root`), nunca pelo `cwd`.
        let mut updating = None;
        let ahead_behind = head_branch_name.and_then(|name| {
            let repo = git.repo_root(cwd_path.as_deref())?.to_path_buf();
            let entry = git_remotes.get(&repo)?;
            if entry.branch.as_deref() != Some(name.as_str()) {
                return None;
            }
            // ADR-0101: com o `pull` rodando, o indicador vira "Atualizando
            // repositório" com o arco girando, e deixa de ser alvo de clique.
            if entry.state == git::QueryState::Integrating {
                updating = Some(msg::status_bar::updating_repository(&self.catalog));
            }
            let (behind, ahead) = entry.counts?;
            let label = git::ahead_behind_label(&self.catalog, behind, ahead)?;
            // RF-13.11: nem consulta nem integração em andamento aceitam
            // um segundo clique -- só `Idle` é clicável (`InFlight` e
            // `Integrating`, comentários das variantes em `git.rs`).
            // RF-13.9: `can_integrate` é a mesma decisão pura da etapa 2,
            // não reimplementada aqui.
            let clickable = entry.state == git::QueryState::Idle && git::can_integrate(ahead);
            Some(status_bar::AheadBehindContent { label, clickable })
        });
        drop(git);

        let cwd = cwd_path
            .map(|p| {
                status_bar::abbreviate_home(
                    &p.to_string_lossy(),
                    home.map(|h| h.to_string_lossy()).as_deref(),
                )
            })
            .unwrap_or_default();

        status_bar::StatusBarContent {
            shell: tab.map(|t| t.shell_name().to_owned()).unwrap_or_default(),
            git_branch,
            ahead_behind,
            updating,
            cwd_is_stale: !cwd.is_empty() && !received_osc7,
            cwd,
            group: self
                .workspace
                .group_of_tab(tab_id)
                .and_then(|g| self.workspace.group(g))
                .and_then(|g| g.name())
                .map(str::to_owned),
            // RF-6.20/ADR-0053 §14: da aba ativa, não do painel focado --
            // um painel só não mostra a contagem (`pane_count_label`).
            pane_count_label: status_bar::pane_count_label(
                &self.catalog,
                tab.map_or(0, |t| t.panes().leaves_in_order().len()),
            ),
            // Sem a versão do app: pedido do dono do produto depois de
            // ver a barra em tela.
            system: std::env::consts::OS.to_owned(),
            clock: self.status_bar_clock(),
        }
    }

    /// Relógio da barra de status: a hora local (`HH:MM`) **só em tela
    /// cheia**, onde a barra de título -- e com ela o relógio do sistema --
    /// não aparece; fora dela, `None` e o segmento não existe.
    fn status_bar_clock(&self) -> Option<String> {
        self.window
            .fullscreen()
            .is_some()
            .then(status_bar::clock_label)
    }

    /// Acerto do indicador de commits atrás/à frente sob `logical_point`
    /// (ADR-0052 §9) -- recomputa o **mesmo** layout puro que `redraw`
    /// monta para pintar e que `access.rs` projeta, para os três nunca
    /// discordarem de onde o alvo está. Chamado de `dispatch_cursor_moved`
    /// (affordance de hover/cursor) e de `dispatch_mouse_input` (o clique
    /// em si) -- mesmo par de lugares que a precedência do resize exige
    /// (ADR-0052 §9: "as duas precedências mudam juntas").
    ///
    /// O `bar_h`/`logical_height` de saída antecipada evita montar o
    /// layout inteiro a cada movimento do mouse fora da faixa -- o
    /// trabalho real (`layout_status_bar`) é barato (medição cacheada por
    /// caractere, não shaping), mas não há razão para pagá-lo em todo
    /// `CursorMoved` da janela inteira.
    fn status_bar_hit(
        &self,
        style: &TabBarStyle,
        git_remotes: &HashMap<PathBuf, git::RemoteEntry>,
        home: Option<&Path>,
        measurer: &mut TextMeasurer,
        logical_point: (f32, f32),
    ) -> Option<status_bar::StatusBarHit> {
        let bar_h = status_bar::height(style);
        if bar_h <= 0.0 || logical_point.1 < self.logical_height - bar_h {
            return None;
        }
        let content = self.status_bar_content(home, git_remotes);
        let layout = status_bar::layout_status_bar(
            &content,
            style,
            self.logical_width,
            self.logical_height,
            measurer,
        );
        status_bar::hit_test(&layout, logical_point)
    }

    /// O que abre o menu de contexto da barra (ADR-0021 §3): botão direito
    /// em qualquer plataforma, e `Ctrl`+clique esquerdo **só** no macOS --
    /// lá é o clique secundário da plataforma, e não toca a seleção.
    fn is_secondary_bar_click(&self, button: MouseButton) -> bool {
        button == MouseButton::Right
            || (cfg!(target_os = "macos") && button == MouseButton::Left && self.modifiers.ctrl)
    }

    /// Recalcula linhas/colunas a partir do tamanho lógico e propaga pra
    /// `WindowSurface` e pro terminal de **todas** as abas da janela
    /// (motor + PTY) -- não só a ativa: uma aba em segundo plano cujo PTY
    /// nunca foi redimensionado mostra a métrica errada assim que
    /// ativada. `WindowSurface` é quem converte de volta para físico
    /// (ADR-0018). `Terminal::resize` é barato de chamar em rajada -- o
    /// lado do PTY é assíncrono, perder um em trânsito não é grave (ver o
    /// comentário do método).
    fn resize_to(
        &mut self,
        width: u32,
        height: u32,
        gpu: &GpuContext,
        cell_metrics: CellMetrics,
        style: &TabBarStyle,
    ) {
        if !window_size_is_usable(width, height, self.window.is_minimized()) {
            return;
        }
        self.window_surface.resize(gpu, width, height, self.scale);
        self.settle_frames = 1;
        self.logical_width = width as f32 / self.scale;
        self.logical_height = height as f32 / self.scale;
        // RF-1.18: a narrower track can leave the active tab out of view. A
        // restored window is born at its saved size and a tiling window
        // manager shrinks it right away (found on Linux, i3).
        self.reveal_active_pending = true;
        // ADR-0053 §5/RF-6.15: cada painel de cada aba recebe o par
        // (rows, cols) do retângulo dele, não um único par pra janela
        // inteira -- preserva as proporções e redimensiona o PTY de
        // todos, não só o da aba ativa (uma aba em segundo plano cujo PTY
        // nunca foi redimensionado mostraria a métrica errada ao ativar).
        let box_rect = paint::terminal_box_rect(
            style,
            bar_height(style),
            status_bar_height(style),
            self.logical_width,
            self.logical_height,
        );
        for tab_id in self.workspace.visual_order().collect::<Vec<_>>() {
            let Some(tab) = self.workspace.tab(tab_id) else {
                continue;
            };
            for (pane_id, pane_rect) in panes::layout(tab.panes(), box_rect, style) {
                let content = paint::pane_content_rect(pane_rect, style);
                let (rows, cols) = grid_size_for_rect(content, cell_metrics);
                if let Some(runtime) = self.panes.get(&(tab_id, pane_id)) {
                    runtime.terminal.resize(rows, cols);
                    self.remote_resized.push((tab_id, pane_id));
                }
            }
        }
        self.window.request_redraw();
    }

    /// ADR-0053 §8: reencaixa o PTY de todos os painéis de `tab_id` a
    /// partir da árvore corrente -- chamado a cada quadro do arraste do
    /// divisor, não só ao soltar (`Terminal::resize` é barato em rajada, e
    /// perder um em trânsito não é grave, mesmo comentário de
    /// [`Self::resize_to`]). Sem redimensionar a janela: só a subdivisão
    /// interna mudou.
    fn resize_tab_panes(&mut self, tab_id: TabId, cell_metrics: CellMetrics, style: &TabBarStyle) {
        let box_rect = self.active_tab_box_rect(style);
        let Some(tab) = self.workspace.tab(tab_id) else {
            return;
        };
        for (pane_id, pane_rect) in panes::layout(tab.panes(), box_rect, style) {
            let content = paint::pane_content_rect(pane_rect, style);
            let (rows, cols) = grid_size_for_rect(content, cell_metrics);
            if let Some(runtime) = self.panes.get(&(tab_id, pane_id)) {
                runtime.terminal.resize(rows, cols);
                self.remote_resized.push((tab_id, pane_id));
            }
        }
    }

    /// Retângulo do quadro inteiro da aba **ativa** (todos os painéis, antes
    /// da subdivisão) -- fonte única para quem precisa montar o layout de
    /// painéis dela (`pane_layout`, hit-test de divisor, retângulo da busca).
    fn active_tab_box_rect(&self, style: &TabBarStyle) -> Rect {
        paint::terminal_box_rect(
            style,
            bar_height(style),
            status_bar_height(style),
            self.logical_width,
            self.logical_height,
        )
    }

    /// `panes::layout` da aba **ativa**, `None` sem aba ativa -- evita
    /// repetir "pega a aba ativa, monta o retângulo, subdivide" nos quatro
    /// lugares que precisam do layout vivo (hit-test de painel/divisor,
    /// menu de contexto do terminal, retângulo da busca).
    fn active_pane_layout(&self, style: &TabBarStyle) -> Option<Vec<(PaneId, Rect)>> {
        let id = self.workspace.active_tab()?;
        let tab = self.workspace.tab(id)?;
        let box_rect = self.active_tab_box_rect(style);
        Some(panes::layout(tab.panes(), box_rect, style))
    }

    /// ADR-0053 §5/RF-6.21: painel sob um ponto lógico da janela, na aba
    /// ativa, com o retângulo dele já resolvido -- `None` fora do quadro do
    /// terminal ou exatamente no vão entre dois painéis. Gesto de
    /// **mouse** (roda, clique, hyperlink, menu de contexto) mira o painel
    /// sob o cursor; teclado sempre mira o painel focado (ADR-0008 nunca
    /// olha posição do cursor) -- os dois caminhos não se confundem.
    fn pane_and_rect_at(
        &self,
        style: &TabBarStyle,
        logical_point: (f32, f32),
    ) -> Option<(TabId, PaneId, Rect)> {
        let tab = self.workspace.active_tab()?;
        let layout = self.active_pane_layout(style)?;
        let pane = panes::pane_at(&layout, logical_point)?;
        let rect = layout.into_iter().find(|(id, _)| *id == pane)?.1;
        Some((tab, pane, rect))
    }

    /// Divisor sob um ponto lógico da janela, na aba ativa (ADR-0053 §7,
    /// RF-6.13/RF-6.16) -- `None` fora de todo vão. `PaneDivider` é
    /// `Copy`, então devolver por valor não amarra o retorno ao
    /// `Workspace` (a árvore muda entre o hit-test e o uso, ex. arraste
    /// que continua depois de um painel fechar em outro lugar).
    fn divider_at_logical_point(
        &self,
        style: &TabBarStyle,
        point: (f32, f32),
    ) -> Option<panes::PaneDivider> {
        // ADR-0095 §4: with the task manager open the dividers are not on
        // screen, so neither the cursor nor a press may find one.
        if self.task_manager.is_some() {
            return None;
        }
        let id = self.workspace.active_tab()?;
        let tab = self.workspace.tab(id)?;
        let box_rect = self.active_tab_box_rect(style);
        let dividers = panes::dividers(tab.panes(), box_rect, style);
        panes::divider_at(&dividers, point).copied()
    }

    /// O retângulo (do quadro, não do conteúdo) de `pane` na aba ativa --
    /// cai no quadro inteiro da aba se o painel já não existir mais nela
    /// (ex.: fechado sob a busca que ainda vai fechar no próximo redraw).
    fn pane_box_rect(&self, style: &TabBarStyle, pane: PaneId) -> Rect {
        self.active_pane_layout(style)
            .and_then(|layout| {
                layout
                    .into_iter()
                    .find(|(id, _)| *id == pane)
                    .map(|(_, r)| r)
            })
            .unwrap_or_else(|| self.active_tab_box_rect(style))
    }

    /// Célula dentro de `pane` sob `logical_point` -- para gestos que já
    /// sabem **qual** painel querem (o focado, continuando uma seleção que
    /// começou nele; o de um menu de contexto já aberto), ao contrário de
    /// [`Self::cell_at_cursor`], que descobre o painel a partir do ponto.
    /// Sem o painel certo, arrastar uma seleção para fora do quadro dele
    /// (ex.: até o vão, ou até um painel vizinho) reportaria a célula do
    /// painel errado no meio do gesto.
    fn cell_in_pane(
        &self,
        pane: PaneId,
        style: &TabBarStyle,
        cell_metrics: CellMetrics,
        logical_point: (f32, f32),
    ) -> input::CellPosition {
        let pane_rect = self
            .active_pane_layout(style)
            .and_then(|layout| {
                layout
                    .into_iter()
                    .find(|(id, _)| *id == pane)
                    .map(|(_, r)| r)
            })
            .unwrap_or_else(|| self.active_tab_box_rect(style));
        let content = paint::pane_content_rect(pane_rect, style);
        let (content_x, content_y) =
            input::logical_point_in_content(logical_point, (content.x, content.y));
        let (rows, cols) = self
            .workspace
            .active_tab()
            .and_then(|tab| self.panes.get(&(tab, pane)))
            .map_or((MIN_GRID, MIN_GRID), |rt| {
                (
                    rt.snapshot.rows.max(MIN_GRID),
                    rt.snapshot.cols.max(MIN_GRID),
                )
            });
        input::cell_at(content_x, content_y, cell_metrics, rows, cols)
    }

    /// Painel sob o cursor e a célula dentro dele (ADR-0053 §5): cada
    /// painel tem sua própria grade, então a conversão ponto->célula
    /// precisa saber **qual** grade primeiro. Cai no painel focado quando o
    /// ponto não bate em nenhum (cursor fora da janela, ou exatamente no
    /// vão) -- mesmo fallback de "sem aba ativa" de antes desta etapa.
    fn cell_at_cursor(
        &self,
        cell_metrics: CellMetrics,
        style: &TabBarStyle,
    ) -> Option<(PaneId, input::CellPosition)> {
        let logical_cursor = (
            self.cursor_position.0 as f32 / self.scale,
            self.cursor_position.1 as f32 / self.scale,
        );
        let tab = self.workspace.active_tab()?;
        let layout = self.active_pane_layout(style)?;
        let focused = self.focused_pane_of(tab);
        let pane_id = panes::pane_at(&layout, logical_cursor).or(focused)?;
        let pane_rect = layout
            .iter()
            .find(|(id, _)| *id == pane_id)
            .map_or(self.active_tab_box_rect(style), |(_, r)| *r);
        let content = paint::pane_content_rect(pane_rect, style);
        let (content_x, content_y) =
            input::logical_point_in_content(logical_cursor, (content.x, content.y));
        let (rows, cols) = self
            .panes
            .get(&(tab, pane_id))
            .map_or((MIN_GRID, MIN_GRID), |rt| {
                (
                    rt.snapshot.rows.max(MIN_GRID),
                    rt.snapshot.cols.max(MIN_GRID),
                )
            });
        Some((
            pane_id,
            input::cell_at(content_x, content_y, cell_metrics, rows, cols),
        ))
    }

    /// Atualiza o hover da barra (ADR-0019) a partir da posição corrente do
    /// cursor -- só considera abas com rótulo truncado (`label_truncated`);
    /// as demais não têm nada a revelar. Também atualiza `warnings.hovered`
    /// (pausa do temporizador da informação, espec §2.14): os dois vivem
    /// no mesmo evento de `CursorMoved` porque os dois dependem de "onde
    /// está o cursor agora".
    fn update_hover(
        &mut self,
        gpu: &mut GpuContext,
        now: Instant,
        config: &porecatu_config::Config,
        style: &TabBarStyle,
    ) {
        let bar_point = (
            self.cursor_position.0 as f32 / self.scale,
            self.cursor_position.1 as f32 / self.scale,
        );
        // Popover de sessões (ADR-0055 §2): tooltip da linha truncada sob
        // o cursor -- independe de `in_bar` (o popover flutua abaixo da
        // barra), então entra antes e como ramo exclusivo do resto.
        let target = if let Some(picker) = &self.session_picker {
            let layout = overlay::layout_session_picker(
                picker,
                config,
                style,
                self.logical_width,
                bar_height(style),
                is_macos(),
                self.logical_width,
                self.logical_height,
            );
            match overlay::session_picker_hit(&layout, bar_point) {
                Some(overlay::SessionPickerHit::Row(i)) => {
                    let visible_i = i - layout.first_visible_index;
                    picker.entries().get(i).and_then(|entry| {
                        let row_rect = layout.visible_row_rects[visible_i];
                        let delete_rect = layout.delete_button_rects[visible_i];
                        let (_, truncated) = overlay::session_picker_row_label(
                            &entry.name,
                            row_rect,
                            config.appearance.session_picker.row_padding_x as f32,
                            delete_rect,
                            config.appearance.context_menu.font_size as f32,
                            gpu.text_measurer(),
                        );
                        truncated.then(|| (HoverKey::SessionRow(i), row_rect, entry.name.clone()))
                    })
                }
                _ => None,
            }
        } else if self.in_bar(self.cursor_position.1, style)
            && self.dialog.is_none()
            && self.context_menu.is_none()
            && self.group_context_menu.is_none()
            && self.group_editor.is_none()
            && self.move_to_group.is_none()
            && self.move_to_window.is_none()
            && self.devices_popover.is_none()
            && matches!(self.drag, Drag::Idle)
        {
            let layout = tab_bar::fit_width_viewed(
                &self.workspace,
                style,
                gpu.text_measurer(),
                &tab_bar::viewed_tabs(&self.remote_viewers),
            );
            let pinned_count = self.workspace.pinned().len();
            let track_left = tab_bar::track_shift(style, is_macos(), pinned_count);
            let content_point = (bar_point.0 - track_left + self.scroll_offset, bar_point.1);
            // ADR-0087 §3: a pinned box has no label -- it is truncated to
            // zero -- so it **always** has the tooltip, with the tab title
            // (the same `Tab::title` the bar's labels come from). The track's
            // tabs only when their label was cut (ADR-0019).
            tooltip::pinned_target(
                &self.workspace,
                style,
                is_macos(),
                bar_point,
                &self.catalog,
                &self.remote_viewers,
            )
            // ADR-0108 section 4: the connected-devices button is an icon
            // with no text: it always has the tooltip.
            .or_else(|| {
                tooltip::devices_target(
                    &self.connected_devices,
                    &self.catalog,
                    style,
                    self.logical_width,
                    bar_height(style),
                    is_macos(),
                    bar_point,
                )
            })
            .or_else(|| {
                if !tab_bar::point_in_track(
                    style,
                    self.logical_width,
                    is_macos(),
                    pinned_count,
                    self.devices_button(),
                    bar_point.0,
                ) || self.over_scroll_button(style, bar_point)
                {
                    return None;
                }
                // ADR-0112 section 4: over the box of the viewed-on-a-phone
                // indicator the target is the box and the text is "Viewed
                // on: name, name", even when the label fits; anywhere else
                // on the tab it is the tab's own tooltip.
                if let Some(target) = tooltip::viewers_target(
                    &layout,
                    style,
                    &self.catalog,
                    &self.remote_viewers,
                    content_point,
                    track_left - self.scroll_offset,
                ) {
                    return Some(target);
                }
                // ADR-0128: over the icon of a tab hidden in a collapsed group
                // the tooltip is always the tab's title.
                if let Some(target) = tooltip::collapsed_icon_target(
                    &layout,
                    style,
                    &self.workspace,
                    content_point,
                    track_left - self.scroll_offset,
                ) {
                    return Some(target);
                }
                layout
                    .groups
                    .into_iter()
                    .flat_map(|g| g.tabs)
                    .find(|t| t.label_truncated && tab_bar_rect_contains(t.rect, content_point))
                    .and_then(|t| {
                        let title = self.workspace.tab(t.id)?.title().to_string();
                        let screen_rect = Rect {
                            x: t.rect.x + track_left - self.scroll_offset,
                            ..t.rect
                        };
                        Some((HoverKey::Tab(t.id), screen_rect, title))
                    })
            })
        } else if self.task_manager.is_some()
            && !self.in_bar(self.cursor_position.1, style)
            && self.dialog.is_none()
            && self.context_menu.is_none()
            && self.group_context_menu.is_none()
            && self.group_editor.is_none()
            && self.move_to_group.is_none()
            && self.move_to_window.is_none()
            && matches!(self.drag, Drag::Idle)
        {
            // PRD-024 RF-24.16: a row whose name was cut has the whole name
            // in a tooltip, by the same `Hover` as a cut tab label.
            self.task_manager_tooltip_at(bar_point, style, config)
        } else {
            None
        };
        self.hover.update(target, now);

        let warning_layout = overlay::layout_warnings(
            &self.warnings,
            config,
            bar_height(style),
            self.logical_width,
            gpu.text_measurer(),
        );
        let over_warnings = tab_bar::rect_contains(warning_layout.stack_rect, bar_point);
        self.warnings.set_hovered(over_warnings, now);
    }

    fn tick(&mut self, now: Instant) {
        self.warnings.tick(now);
        self.hover.tick(now);
        self.animations.tick(now);
    }

    fn next_wake(&self, now: Instant) -> Option<Instant> {
        [
            self.warnings.next_deadline(),
            self.hover.next_deadline(),
            self.animations.next_deadline(now),
            self.modal_mask.next_deadline(now),
            self.cursor_blink.next_deadline(),
            // The rows of the connected-devices popover say "connected X ago".
            self.devices_popover.and(devices_popover::next_age_change(
                &self.connected_devices,
                now,
            )),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

fn tab_bar_rect_contains(rect: Rect, point: (f32, f32)) -> bool {
    tab_bar::rect_contains(rect, point)
}

/// Aviso de arranque ainda **sem frase**: o dado tipado que o originou, para
/// ser composto na entrega, depois de o catálogo existir (ADR-0056 §7) --
/// é isso que deixa o aviso sair no idioma do catálogo que acabou de ser
/// montado. Título e corpo de todos vêm do catálogo (`notice.*`).
enum StartupNotice {
    /// RF-4.21.
    ConfigInvalid(porecatu_config::ConfigError),
    /// RF-4.22: caminho com pontos (`appearance.tabs.foo`).
    UnknownConfigKey(String),
    /// RF-5.18/ADR-0031 §5: nome de `[terminal] theme` sem arquivo de tema.
    UnknownTheme(String),
    /// ADR-0067: quantas cores o `porecatu.toml` ainda declara (ignoradas).
    ColorsIgnored(usize),
    /// ADR-0067: um `thm_*.toml` que não entrou, ou entrou com chave
    /// desconhecida.
    ThemeFile(porecatu_config::ThemeFileProblem),
    /// ADR-0029 §4: tecla malformada, ação desconhecida ou binding duplicado
    /// no arranque -- só aquela linha é descartada.
    KeybindingInvalid(keymap::KeymapIssue),
    /// ADR-0056 §8: o que `build_catalog` tem a dizer sobre os arquivos.
    Language(porecatu_locale::Diagnostic),
    /// RF-17.14, RF-18.17: a imagem de fundo (a do slot indicado) falhou
    /// **antes** de haver janela (falha do `metadata` no arranque, ou uma
    /// carga rápida que terminou antes de `resumed`).
    BackgroundImage(
        background_image::BackgroundImageSlot,
        background_image::BackgroundImageFailure,
    ),
    /// RF-19.8, RF-19.12: o acrílico ligado sem uma das condições, ou com
    /// `blur` fora da faixa, já na config do arranque.
    Acrylic(acrylic::AcrylicNotice),
    /// RF-7.5: um `[[profiles.list]]` recusado (ou `default` inexistente).
    ProfileProblem(porecatu_config::ProfileProblem),
    /// ADR-0072 §6: chave de perfil com cara de segredo, ignorada.
    SecretProfileKey(String),
    /// ADR-0086 §3 (RF-21.29): o `pinned.json` ilegível (preservado) ou de
    /// um schema mais novo (intacto, lista somente leitura).
    Pinned(pinned::PinnedLoadNotice),
}

impl StartupNotice {
    fn compose(&self, catalog: &Catalog) -> (Severity, String, String) {
        match self {
            StartupNotice::ConfigInvalid(error) => (
                Severity::Error,
                msg::notice::config_invalid::title(catalog),
                messages::config_error(catalog, error),
            ),
            StartupNotice::UnknownConfigKey(key) => (
                Severity::Warning,
                msg::notice::unknown_config_key::title(catalog),
                key.clone(),
            ),
            StartupNotice::UnknownTheme(name) => (
                Severity::Warning,
                msg::notice::unknown_theme::title(catalog),
                msg::notice::unknown_theme::body(catalog, name),
            ),
            StartupNotice::ColorsIgnored(count) => messages::colors_ignored(catalog, *count),
            StartupNotice::ThemeFile(problem) => messages::theme_file_problem(catalog, problem),
            StartupNotice::KeybindingInvalid(issue) => (
                Severity::Warning,
                msg::notice::keybinding_invalid::title(catalog),
                messages::keymap_issue(catalog, issue),
            ),
            StartupNotice::Language(diagnostic) => language::diagnostic_notice(diagnostic, catalog),
            StartupNotice::BackgroundImage(slot, failure) => {
                let (title, body) = failure.notice_text(*slot, catalog);
                (Severity::Warning, title, body)
            }
            StartupNotice::Acrylic(notice) => notice.compose(catalog),
            StartupNotice::ProfileProblem(problem) => messages::profile_problem(catalog, problem),
            StartupNotice::SecretProfileKey(key) => messages::secret_profile_key(catalog, key),
            StartupNotice::Pinned(notice) => {
                let (title, body) = pinned_notice_text(catalog, notice);
                (Severity::Error, title, body)
            }
        }
    }
}

/// ADR-0086 §3 (RF-21.29): texto do aviso do `pinned.json` (canal 1,
/// ADR-0014), o par de [`session_notice_text`] -- só a tradução de dado
/// para texto.
fn pinned_notice_text(catalog: &Catalog, notice: &pinned::PinnedLoadNotice) -> (String, String) {
    match notice {
        pinned::PinnedLoadNotice::Corrupt(path) => (
            msg::notice::pinned_corrupt::title(catalog),
            msg::notice::pinned_corrupt::body(catalog, path.display()),
        ),
        pinned::PinnedLoadNotice::NewerSchema { found, supported } => (
            msg::notice::pinned_newer::title(catalog),
            msg::notice::pinned_newer::body(catalog, found, supported),
        ),
    }
}

struct App {
    gpu: Option<GpuContext>,
    proxy: EventLoopProxy<Wakeup>,
    /// Caminho resolvido no start (ADR-0003), o mesmo que o watcher do
    /// hot reload assiste -- `config.reload` (catálogo de ações) relê
    /// este caminho na hora, sem esperar o `notify`. `None` só se
    /// `dirs::config_dir` também falhar (mesma condição rara de
    /// `resolve_config_path`).
    config_path: Option<PathBuf>,
    /// Home do usuário -- fallback de `tab.new`/`window.new` quando a aba
    /// ativa ainda não tem `cwd` capturado por OSC 7 (ADR-0017 item 1).
    /// `None` só se `dirs::home_dir` falhar em resolvê-la.
    startup_directory: Option<PathBuf>,
    /// Métricas de célula em pixels lógicos -- DPI-independentes por
    /// definição (só `WindowSurface` converte pra físico), então uma só
    /// medição serve todas as janelas (ADR-0015).
    cell_metrics: CellMetrics,
    /// `font.increase`/`decrease`/`reset` (RF-5.9, F4 etapa 6): tamanho de
    /// fonte da **sessão**, nunca escrito no arquivo. `None` = usa
    /// `config.terminal.font.size`. Simplificação registrada: `zoom_scope`
    /// (RF-5.10, "só a aba ativa ou todas") não tem efeito ainda -- o
    /// zoom é sempre do processo inteiro, como se `zoom_scope = "all"`
    /// sempre valesse. Zoom por aba exigiria métricas de célula por
    /// `PaneRuntime`, não só por processo -- fora do escopo desta etapa;
    /// reportado ao usuário.
    font_zoom_px: Option<f32>,
    /// `theme.cycle` (RF-5.21, ADR-0031 §4): tema da **sessão**, nunca
    /// escrito no arquivo. `None` = usa `config.terminal.theme`. `Some("")`
    /// é o estado "sem tema" quando ele não é o primeiro do ciclo (por
    /// exemplo, `config.terminal.theme` não vazio e o usuário ciclou de
    /// volta ao início). Sobrevive a uma recarga enquanto o tema ainda
    /// existir (ADR-0031 §4); se sumir, `apply_config_reload` o zera e
    /// avisa.
    session_theme: Option<String>,
    /// Config carregada uma vez por processo (docs/arquitetura.md, "Na
    /// implementação (F2, etapa 6)": `GpuContext`/`cell_metrics`/
    /// `startup_directory` são as coisas que não variam por janela --
    /// `config` entra na mesma lista nesta etapa). `Arc` porque o hot
    /// reload (F4 etapa 4) troca o valor inteiro por um novo `Arc`, sem
    /// lock (docs/arquitetura.md linha 118).
    config: Arc<porecatu_config::Config>,
    /// `TabBarStyle::from_config(&config)`, calculado uma vez -- evita
    /// reconstruir a cada frame só para ler campos de `Config`.
    style: TabBarStyle,
    /// `palette::ResolvedPalette::from_config(&config)`, mesma razão.
    pal: palette::ResolvedPalette,
    /// `palette::ResolvedTermPalette::from_config(&config)` --
    /// `[terminal.colors]` e subseções (F4 etapa 3).
    term_pal: palette::ResolvedTermPalette,
    /// `TermParams` montado a partir de `Config` (docs/arquitetura.md
    /// seção 4.2: `porecatu-term` nunca importa `porecatu-config`, quem
    /// preenche o struct de parâmetros dele é `ui`). Clonado a cada
    /// `Terminal::spawn` -- é uma `String` e alguns escalares, sem custo no
    /// caminho quente (spawn de aba não é por frame).
    term_params: TermParams,
    /// Resolvido de `config.keybindings` (F4 etapa 5, ADR-0029): defaults
    /// embutidos da plataforma atual -> tabela comum -> tabela da
    /// plataforma atual. Recalculado inteiro a cada hot reload, junto do
    /// resto (classe A) -- é barato e evita amarrar `diff` a mais uma
    /// árvore de comparação.
    keymap: HashMap<Chord, Action>,
    windows: HashMap<WindowId, WindowState>,
    /// Terminal windows, most recently focused first (ADR-0091 §2). Only the
    /// windows of `windows`: the settings window and the profile editor never
    /// enter it.
    focus_order: cross_window::FocusOrder<WindowId>,
    /// The drag of tabs or a group that can cross windows (ADR-0091 §3):
    /// `Some` from the moment the press is promoted to a drag until the drop
    /// or the cancel.
    cross_drag: Option<CrossDrag>,
    /// Os ciclos de reconexão, **por conexão** (a que caiu): estado do
    /// processo chaveado pelo que descreve, nunca pela janela (ADR-0076 §3).
    reconnects: app_reconnect::Cycles,
    /// A janela de configurações (ADR-0059 §1): no máximo uma, **fora** de
    /// `windows` -- sessão, wakeup de PTY e contagem de abas nunca a veem. O
    /// estado dela morre com a janela.
    settings: Option<SettingsWindow>,
    /// O último grupo escolhido na janela de configurações (RF-16.9): vive
    /// até o fim da execução e é onde a janela reabre. O resto do estado dela
    /// morre com ela.
    settings_last_group: settings::Group,
    /// O encerramento que espera a resposta da janela de configurações
    /// (RF-16.5, ADR-0059 §2): a janela de terminal que ia ser a última a
    /// fechar. `Some` só enquanto o diálogo de pendências está aberto por
    /// causa dele; Cancelar o apaga e a janela continua.
    deferred_quit: Option<WindowId>,
    /// Debounce da gravação de sessão (RF-3.3, ADR-0036) -- por
    /// **processo**, não por janela: o arquivo é um só para todas
    /// (RF-3.17). Drenado em `schedule_next_wake`, disparado em
    /// `tick_all`. `enabled = false` (RF-3.6) nunca marca isto sujo --
    /// ver `Self::session_persistence_enabled`.
    session: SessionScheduler,
    /// Resultado de `porecatu_session::load()` (RF-3.7, F5 etapa 4),
    /// carregado uma vez em `App::new` e consumido em `App::resumed` --
    /// não pode ser lido antes, porque `resumed` é o primeiro ponto em que
    /// há `ActiveEventLoop`/janela pra restaurar ou pra mostrar um aviso
    /// de recuperação (ADR-0036 §5). `None` só depois de consumido, ou se
    /// `[session] enabled = false` (aí nem chega a carregar).
    pending_session: Option<porecatu_session::LoadOutcome>,
    /// Caminho posicional da linha de comando (RF-3.12, ADR-0040 §2):
    /// `Some` desliga a leitura e a gravação da sessão para o processo
    /// inteiro (mesmo caminho de `[session] enabled = false`, ver
    /// `Self::session_persistence_enabled`) e vence `startup_directory` na
    /// única aba que a janela do arranque abre. `None` é o caso comum.
    positional_directory: Option<PathBuf>,
    /// Dispensa definitiva do convite de integração de shell (RF-3.1,
    /// ADR-0039 §4) -- gravada em `session.json`, carregada em `resumed`.
    /// `true` já basta para nunca detectar nem mostrar a nota, em
    /// qualquer execução futura.
    shell_integration_dismissed: bool,
    /// `true` a partir do instante em que o convite é escolhido para
    /// aparecer nesta execução (RF-3.1: "uma vez por execução, não por
    /// aba") -- mesmo sem ter sido escrito ainda de fato (`pending_shell_
    /// integration_note` cobre a tela alternativa). Reseta a cada
    /// execução do processo, diferente do campo acima.
    shell_integration_invite_claimed: bool,
    /// Convite escolhido, mas adiado porque a aba estava em tela
    /// alternativa no momento (ADR-0039 §1: "não escrever com a tela
    /// alternativa ativa") -- resolvido no próximo `Wakeup::TabDirty`
    /// desta mesma aba (`App::user_event`), quando ela pode ter voltado à
    /// tela primária.
    pending_shell_integration_note: Option<(WindowId, TabId)>,
    /// ADR-0051 §5: a nota do `.porecatu` não autorizado sai uma vez por
    /// execução do app, não uma por aba -- dez projetos não autorizados são
    /// uma nota, não dez.
    project_file_notice_claimed: bool,
    /// Nome do tema de sessão restaurado que não existe mais no arquivo
    /// (ADR-0031 §4) -- guardado por `apply_restored_session_state` e
    /// consumido por `resumed` assim que a primeira janela existe (é
    /// quando há onde empilhar o aviso).
    vanished_restored_theme: Option<String>,
    /// RF-11.24: avisos de config do **arranque** (RF-4.21 config
    /// inválida, RF-4.22 chave desconhecida, RF-5.18 tema desconhecido),
    /// montados em `App::new` -- que não tem janela nenhuma ainda para
    /// empilhar um `Warning` -- e entregues à primeira janela criada em
    /// `resumed`, mesmo padrão de `pending_session`/`Notice`.
    pending_startup_warnings: Vec<StartupNotice>,
    /// Catálogo de textos da interface (ADR-0056 §1), do **processo**, como
    /// `config`: duas janelas, um catálogo. `Arc` porque a troca ao vivo
    /// (etapa 5) põe um valor novo inteiro, sem lock. Montado em `App::new`
    /// depois da config e antes de qualquer frase de arranque ser composta.
    catalog: Arc<Catalog>,
    /// Etiqueta BCP 47 do idioma **efetivamente carregado** em `catalog`
    /// (`pt-BR`; `en-US` quando caiu na reserva), para a raiz da árvore de
    /// acessibilidade (ADR-0056 §11). Muda junto com o catálogo.
    language_tag: String,
    /// PRD-000/etapa 6 da F6: `Instant` do início de `main` (`src/main.rs`),
    /// atrás de `PORECATU_TRACE` -- ponto de partida de "tempo até o
    /// primeiro prompt utilizável". Sempre presente (o custo de guardar um
    /// `Instant` é zero); só é lido quando `trace::enabled()`.
    process_start: Instant,
    /// `true` depois do primeiro `Wakeup::TabDirty` do processo já ter sido
    /// reportado como "primeiro byte do PTY" -- garante que a métrica saia
    /// uma vez só, não a cada wakeup de toda aba que sobe depois.
    first_pty_output_reported: bool,
    /// `Instant` do primeiro `Wakeup::TabDirty` do processo, aguardando o
    /// próximo `redraw` pra fechar o segundo trecho ("primeiro byte do PTY
    /// -> primeiro frame"). Consumido (`take`) no primeiro `redraw` que
    /// rodar depois, de qualquer janela -- só há uma aba na janela de
    /// arranque, então não há ambiguidade de qual janela é "a" medida.
    pending_first_frame_since: Option<Instant>,
    /// Janela e `Instant` do início de `resumed` quando ele restaura sessão
    /// gravada -- ("restauração de sessão" até a janela ficar interativa).
    /// `redraw` reporta e limpa no primeiro frame **daquela** janela
    /// especificamente (uma sessão pode abrir mais de uma).
    pending_resumed_metric: Option<(WindowId, Instant)>,
    /// O aviso de janela que abriu opaca (`opaque_fallback`) já saiu neste
    /// processo.
    opaque_window_warned: bool,
    /// PRD-013/ADR-0052 §3: estado da sincronização com o remoto, por
    /// repositório -- mapa do **processo**, nunca por janela (duas
    /// janelas no mesmo repo fariam dois `fetch` concorrentes no mesmo
    /// `.git`). Cresce com os repositórios visitados na sessão, sem
    /// teto de propósito (§3: "código para um problema que não aparece
    /// em sessão nenhuma real"). Escrito só em `check_git_remote_queries`
    /// (dispatch) e `apply_git_query_result` (resultado); lido em
    /// `status_bar_content` a cada quadro.
    git_remotes: HashMap<PathBuf, git::RemoteEntry>,
    /// ADR-0101: origem da fase do arco "Atualizando repositório" -- a fase
    /// é o tempo desde cá (`status_bar::spinner_phase`). Reescrita quando o
    /// primeiro `pull` começa, para o arco partir sempre da mesma posição.
    git_spinner_epoch: Instant,
    /// PRD-021/ADR-0086 §2: a lista de abas fixadas do **processo** (as
    /// entradas, na ordem de `pinned.json`, e onde cada uma está viva).
    /// Carregada em `App::new` sempre, independente de `[session] enabled`
    /// e do modo posicional (RF-21.13, RF-21.27); só um gesto a reescreve
    /// no disco (RF-21.24), e nenhuma recarga ou fechamento de janela muda
    /// as entradas (RF-21.25).
    pinned: pinned::PinnedRegistry<WindowId>,
    /// ADR-0086 §5: `true` depois de `open_pinned_tabs_into` ter rodado na
    /// primeira janela do arranque -- uma vez por execução. Fechar a
    /// primeira janela não o desliga: as fixadas não reabrem em lugar nenhum.
    pinned_opened: bool,
    /// RF-13.19: `true` depois do primeiro `git` não encontrado --
    /// desliga a consulta pelo resto da execução (a branch da barra,
    /// que não usa processo nenhum, continua funcionando). Nunca volta
    /// a `false`: "informa uma vez, não tenta de novo nesta execução".
    git_disabled: bool,
    /// RF-13.3: `true` depois do primeiro aviso de intervalo elevado ao
    /// piso -- uma vez por execução, mesmo padrão do campo acima.
    git_poll_interval_warned: bool,
    /// PRD-024/ADR-0093 §4: the sampler thread, `Some` only while at least one
    /// window has the task manager open. Dropping it closes the channel and
    /// the thread ends by itself (never joined on the main thread).
    task_manager_sampler: Option<porecatu_term::Sampler<app_reconnect::PaneKey>>,
    /// Next sampling deadline, in `schedule_next_wake`'s `min()`; `None` while
    /// no window has the task manager open.
    task_manager_next_sample: Option<Instant>,
    /// The `seq` of the last request and whether its answer is still pending.
    task_manager_ticket: app_task_manager::SampleTicket,
    /// RF-24.26: the loaded `history_seconds` the "adjusted" notice was
    /// already given for (`None` = none yet), so it appears once per loaded
    /// value. Unlike `git_poll_interval_warned` it is a value, not a flag: a
    /// hot reload to another out-of-range value is a new fact to tell.
    task_manager_history_warned: Option<u32>,
    /// ADR-0070 §5: shells found by the detection thread, kept for the whole
    /// process. Empty until the result arrives (and forever when it fails or
    /// `[profiles] detect = false`).
    detected_profiles: Vec<profile_detect::DetectedProfile>,
    /// `true` once the thread was started: detection runs once per process.
    profile_detection_started: bool,
    /// PRD-017/ADR-0061 §7: a imagem de fundo do terminal, do **processo**,
    /// nunca da janela -- uma decodificação por processo (RF-17.18). Escrito
    /// só em `sync_background_image` (a cada aplicação de config) e
    /// `apply_background_image_result` (resultado da thread de carga).
    /// Dois slots, `Terminal` e `Window` (ADR-0062 §6); só o do terminal é
    /// lido para desenhar por enquanto.
    background_image: background_image::BackgroundImageStore,
    /// Textura do ícone do app no botão de menu da barra, do **processo**
    /// (uma por `GpuContext`, lida por toda janela). `None` até o
    /// `GpuContext` existir, ou se a decodificação do PNG embutido falhou.
    app_icon_image: Option<porecatu_render::ImageId>,
    /// `true` depois do primeiro byte de PTY do processo (o prompt chegou).
    /// Independe de `PORECATU_TRACE`, ao contrário de
    /// `first_pty_output_reported`.
    pty_output_seen: bool,
    /// As cargas das imagens do arranque (as chaves dos dois slots, sem
    /// repetir), esperando o prompt (`release_deferred_background_load`).
    deferred_background_loads: Vec<background_image::BackgroundImageKey>,
    /// ADR-0088 §5: the textures of the pinned-tab icons, one per resolved
    /// path, of the **process**. A pinned tab without an entry draws the app
    /// icon (`app_icon_image`).
    pinned_icons: pinned_icon::PinnedIconCache,
    /// ADR-0088 §4: the startup batch of icon requests (key and saved
    /// directory), held until the first PTY byte like the background image
    /// load -- never before the first frame -- and sent as **one** thread
    /// (`dispatch_pinned_icon_requests`).
    deferred_pinned_icons: Vec<(pinned::PinnedKey, PathBuf)>,
    /// PRD-025/ADR-0104 section 4: the remote access of the **process** (the
    /// host handle, the connected phones, the protocol ids), never of a
    /// window. Written by `app_remote.rs` and by `App::transfer` (ids).
    remote: remote::RemoteState,
}

/// Separa das chaves desconhecidas do `porecatu.toml` as de cor (ADR-0067):
/// devolve as demais, que seguem avisadas uma a uma, e quantas eram de
/// cor, que viram um aviso só.
/// Separa as chaves de perfil com cara de segredo (ADR-0072 §6) das demais
/// chaves desconhecidas: elas têm frase própria.
fn split_secret_keys(keys: Vec<String>) -> (Vec<String>, Vec<String>) {
    keys.into_iter()
        .partition(|key| !porecatu_config::is_secret_profile_key(key))
}

#[cfg(test)]
mod split_secret_keys_tests {
    use super::split_secret_keys;

    #[test]
    fn secret_looking_profile_keys_get_their_own_list_and_the_rest_stay_unknown_keys() {
        let keys = vec![
            "general.foo".to_owned(),
            "profiles.list.0.password".to_owned(),
            "profiles.list.1.bar".to_owned(),
            "profiles.list.1.ssh_passphrase".to_owned(),
            // Outside a profile, `password` is just an unknown key.
            "shell.password".to_owned(),
        ];

        let (unknown, secret) = split_secret_keys(keys);

        assert_eq!(
            unknown,
            ["general.foo", "profiles.list.1.bar", "shell.password"]
        );
        assert_eq!(
            secret,
            ["profiles.list.0.password", "profiles.list.1.ssh_passphrase"]
        );
    }
}

fn split_color_keys(keys: &[String]) -> (Vec<String>, usize) {
    let other: Vec<String> = keys
        .iter()
        .filter(|key| !porecatu_config::is_color_key(key))
        .cloned()
        .collect();
    let colors = keys.len() - other.len();
    (other, colors)
}

/// Ordem de `theme.cycle` (RF-5.21, ADR-0067): a de `config.themes` --
/// `default`, `default_light`, depois os do usuário em ordem alfabética
/// do nome do arquivo. Não há passo "sem tema": sem tema é o `default`.
/// Função pura, testável sem `App`/GPU. `current` fora da lista (vazio ou
/// um tema que sumiu) vale como o primeiro item, não trava.
fn next_theme_name<'a>(declared: &[&'a str], current: &str) -> &'a str {
    let pos = declared.iter().position(|&n| n == current).unwrap_or(0);
    declared[(pos + 1) % declared.len()]
}

#[cfg(test)]
mod theme_cycle_tests {
    use super::next_theme_name;

    #[test]
    fn cycle_advances_in_list_order() {
        let declared = ["default", "default_light", "meu"];
        assert_eq!(next_theme_name(&declared, "default"), "default_light");
        assert_eq!(next_theme_name(&declared, "default_light"), "meu");
    }

    #[test]
    fn cycle_wraps_back_to_the_first() {
        let declared = ["default", "default_light"];
        assert_eq!(next_theme_name(&declared, "default_light"), "default");
    }

    #[test]
    fn unknown_or_empty_current_counts_as_the_first() {
        let declared = ["default", "default_light"];
        assert_eq!(next_theme_name(&declared, "sumiu"), "default_light");
        assert_eq!(next_theme_name(&declared, ""), "default_light");
    }
}

/// Passo de `font.increase`/`decrease` (RF-5.9) -- sem valor no design nem
/// no PRD, escolhido para ficar perto do que outros terminais usam.
const FONT_ZOOM_STEP_PX: f32 = 1.0;
const FONT_ZOOM_MIN_PX: f32 = 6.0;
const FONT_ZOOM_MAX_PX: f32 = 96.0;

/// RF-3.1 (ADR-0039 §2), gatilho temporal do convite no Windows: uma
/// integração de shell configurada emite OSC 7 a cada prompt exibido, não
/// só em `cd` (os snippets de `docs/reference/integracao-de-shell.md`
/// disparam no `precmd`/`PROMPT_COMMAND`) -- então o primeiro prompt já
/// emite, tipicamente em bem menos de um segundo. Três segundos cobrem
/// shell lento pra subir (perfil grande, `oh-my-posh`) sem atrasar
/// perceptivelmente o convite pra quem não tem OSC 7 nenhum.
#[cfg(windows)]
const WINDOWS_SHELL_INTEGRATION_INVITE_INTERVAL: Duration = Duration::from_secs(3);

impl App {
    /// Tamanho de fonte efetivo (RF-5.9): o da sessão, se `font.increase`/
    /// `decrease` já mexeu nele, senão o do arquivo.
    fn effective_font_size_px(&self) -> f32 {
        self.font_zoom_px
            .unwrap_or(self.config.terminal.font.size as f32)
    }

    /// Nome do tema efetivo (ADR-0031 §4): o da sessão, se `theme.cycle`
    /// já mexeu nele, senão o declarado no arquivo. Nome vazio ou sem
    /// arquivo de tema desenha com o `default` (ADR-0067).
    fn active_theme_name(&self) -> &str {
        self.session_theme
            .as_deref()
            .unwrap_or(&self.config.terminal.theme)
    }

    /// Recalcula as duas paletas resolvidas a partir do tema efetivo
    /// (`active_theme_name`) -- chamado por `cycle_theme` e por
    /// `apply_config_reload`, que também precisam repetir isto.
    fn recompute_palettes(&mut self) {
        let name = self.active_theme_name().to_owned();
        let themed = porecatu_config::apply_theme(&self.config, &name);
        self.pal = palette::ResolvedPalette::from_config(&themed);
        self.term_pal = palette::ResolvedTermPalette::from_config(&themed);
        // PRD-025 RF-25.16: the phone paints with this theme; it is resent if
        // it differs from the last one sent.
        self.remote.mark_appearance_dirty();
    }

    /// `theme.cycle` (RF-5.21): anda na ordem de `config.themes`
    /// (ADR-0067). Não escreve no arquivo (ADR-0031 §4) e é classe A --
    /// troca só as paletas resolvidas, sem tocar grade nem PTY.
    fn cycle_theme(&mut self) {
        if self.config.themes.is_empty() {
            return;
        }
        let declared: Vec<&str> = self.config.themes.iter().map(|t| t.name.as_str()).collect();
        let next = next_theme_name(&declared, self.active_theme_name());
        self.session_theme = Some(next.to_owned());
        self.recompute_palettes();
        self.for_each_surface(|surface| surface.request_redraw());
    }

    /// `cli_config`/`cli_directory` vêm do parse de `argv` em `src/main.rs`
    /// (ADR-0040 §4) -- `argv` é do processo, então só o binário pode lê-lo
    /// sem furar a regra de dependência; `run` só repassa.
    fn new(
        proxy: EventLoopProxy<Wakeup>,
        cli_config: Option<PathBuf>,
        cli_directory: Option<PathBuf>,
        process_start: Instant,
    ) -> Self {
        // RF-11.24: erro de parse/chave desconhecida/tema desconhecido no
        // arranque viajam para `pending_startup_warnings` em vez de
        // `stderr` -- a `App` (dona da pilha de avisos, uma por janela)
        // ainda não existe neste ponto, então são entregues à primeira
        // janela criada em `resumed` (mesmo caminho de `pending_session`,
        // que a etapa 4 da F5 abriu). Os defaults seguem valendo
        // (`LoadResult::config()` nunca falta).
        let mut pending_startup_warnings = Vec::new();
        let load_result = porecatu_config::load(cli_config.as_deref());
        match &load_result {
            porecatu_config::LoadResult::Invalid { error, .. } => {
                pending_startup_warnings.push(StartupNotice::ConfigInvalid(error.clone()));
            }
            porecatu_config::LoadResult::Loaded {
                unknown_keys,
                profile_problems,
                ..
            } => {
                // RF-4.22: chave desconhecida é aviso, não erro -- mesma
                // severidade/título do hot reload (`apply_config_reload`).
                // As de cor viram um aviso só (ADR-0067).
                let (keys, colors) = split_color_keys(unknown_keys);
                // A chave de perfil com cara de segredo tem frase própria.
                let (keys, secrets) = split_secret_keys(keys);
                for key in keys {
                    pending_startup_warnings.push(StartupNotice::UnknownConfigKey(key));
                }
                for key in secrets {
                    pending_startup_warnings.push(StartupNotice::SecretProfileKey(key));
                }
                for problem in profile_problems {
                    pending_startup_warnings.push(StartupNotice::ProfileProblem(problem.clone()));
                }
                if colors > 0 {
                    pending_startup_warnings.push(StartupNotice::ColorsIgnored(colors));
                }
            }
            porecatu_config::LoadResult::Missing { .. } => {}
        }
        // ADR-0056 §7: config -> catálogo -> só então frase nenhuma. O
        // caminho da config é o **resolvido**, o mesmo que `load` leu e que
        // o watcher assiste (o `locales/` do usuário mora ao lado dele).
        let config_path = porecatu_config::resolve_config_path(cli_config.as_deref());
        // ADR-0067: os `thm_*.toml` ao lado da config, por cima dos
        // embutidos -- mesma função da recarga.
        let mut config = load_result.config().clone();
        for problem in reload::load_disk_themes(&mut config, config_path.as_deref()) {
            pending_startup_warnings.push(StartupNotice::ThemeFile(problem));
        }
        let config = Arc::new(config);
        let language_outcome =
            language::load_catalog(&config.general.language, config_path.as_deref());
        let language_tag = language::language_tag(language_outcome.locale.as_ref());
        let catalog = Arc::new(language_outcome.catalog);
        for diagnostic in language_outcome.diagnostics {
            if let porecatu_locale::Diagnostic::NoCatalogAtAll { searched } = &diagnostic {
                // A única frase de interface do código, também na saída de
                // erro (ADR-0056 §8).
                eprintln!("{}", language::no_catalog_text(searched));
            }
            pending_startup_warnings.push(StartupNotice::Language(diagnostic));
        }
        // RF-5.18/ADR-0031 §5: nome sem arquivo de tema em `[terminal]
        // theme` é aviso (e desenha com o `default`).
        if !config.terminal.theme.is_empty()
            && !config
                .themes
                .iter()
                .any(|t| t.name == config.terminal.theme)
        {
            pending_startup_warnings
                .push(StartupNotice::UnknownTheme(config.terminal.theme.clone()));
        }
        // RF-19.12: o acrílico ligado sem uma das condições avisa já no
        // arranque. O estado anterior é o de `Config::default()` (desligado),
        // então o arranque conta como "recarga que cria o bloqueio".
        for notice in acrylic::notices(&porecatu_config::Config::default(), &config) {
            pending_startup_warnings.push(StartupNotice::Acrylic(notice));
        }
        let style = TabBarStyle::from_config(&config);
        let themed = porecatu_config::apply_theme(&config, &config.terminal.theme);
        let pal = palette::ResolvedPalette::from_config(&themed);
        let term_pal = palette::ResolvedTermPalette::from_config(&themed);
        let term_params = term_params_from_config(&config);
        // ADR-0029: erro de `[keybindings]` no start tem a mesma limitação
        // que erro de config acima -- sem `App` ainda, sem janela pra
        // avisar. Log em stderr; o mapa resolvido nunca falta (uma chave
        // malformada só descarta aquela linha).
        let keymap_resolved = keymap::resolve(&config.keybindings, keymap::Platform::current());
        for issue in keymap_resolved.issues {
            pending_startup_warnings.push(StartupNotice::KeybindingInvalid(issue));
        }
        let keymap = keymap_resolved.bindings;

        // Hot reload (F4 etapa 4, ADR-0030): mesma precedência do start,
        // pra assistir o arquivo que `load` de fato leu. `None` (sem
        // diretório resolvido, ou ele ainda não existe) degrada para "sem
        // hot reload" -- não falha o start (ADR-0003 regra 1).
        if let Some(path) = config_path.clone() {
            let watcher_proxy = proxy.clone();
            reload::watch(path, config.general.language.clone(), move |reload| {
                let _ = watcher_proxy.send_event(Wakeup::ConfigReloaded(Box::new(reload)));
            });
        }

        // RF-3.7 (ADR-0036 §5): carregado aqui porque `enabled` já está à
        // mão, mas só **consumido** em `resumed` -- não há `ActiveEventLoop`
        // nem janela ainda para restaurar nela ou mostrar o aviso de
        // arquivo corrompido/schema mais novo (RF-3.14/RF-3.16). RF-3.12
        // (ADR-0040 §2): modo posicional nunca lê a sessão gravada, então
        // nem chega a carregar -- `cli_directory` vence `enabled` aqui.
        let pending_session =
            (config.session.enabled && cli_directory.is_none()).then(porecatu_session::load);

        // ADR-0086 §3 / RF-21.13, RF-21.27: a lista de fixadas é lida **sempre**
        // -- com a sessão desligada, no modo posicional, com a sessão inválida
        // ou de schema mais novo --, porque a fixada é lembrança pedida, não
        // estado automático. Na main thread, antes da primeira janela (alguns
        // kilobytes, como o `session.json` logo acima). O aviso vai para a
        // mesma fila de avisos de arranque.
        let pinned_path = porecatu_session::pinned_path();
        let pinned_outcome = pinned_path
            .as_deref()
            .map_or(porecatu_session::PinnedLoadOutcome::Missing, |path| {
                porecatu_session::load_pinned_from(path)
            });
        let (pinned, pinned_notice) =
            pinned::PinnedRegistry::from_load(pinned_outcome, pinned_path);
        if let Some(notice) = pinned_notice {
            pending_startup_warnings.push(StartupNotice::Pinned(notice));
        }

        let mut app = Self {
            gpu: None,
            proxy,
            config_path,
            startup_directory: resolve_startup_directory(&config.general.startup_directory),
            cell_metrics: CellMetrics {
                width: 1.0,
                height: 1.0,
            },
            font_zoom_px: None,
            session_theme: None,
            config,
            style,
            pal,
            term_pal,
            term_params,
            keymap,
            windows: HashMap::new(),
            focus_order: cross_window::FocusOrder::new(),
            cross_drag: None,
            reconnects: HashMap::new(),
            settings: None,
            settings_last_group: settings::Group::General,
            deferred_quit: None,
            session: SessionScheduler::default(),
            pending_session,
            positional_directory: cli_directory,
            shell_integration_dismissed: false,
            shell_integration_invite_claimed: false,
            pending_shell_integration_note: None,
            project_file_notice_claimed: false,
            vanished_restored_theme: None,
            pending_startup_warnings,
            catalog,
            language_tag,
            process_start,
            first_pty_output_reported: false,
            pending_first_frame_since: None,
            pending_resumed_metric: None,
            opaque_window_warned: false,
            git_remotes: HashMap::new(),
            git_spinner_epoch: Instant::now(),
            pinned,
            pinned_opened: false,
            git_disabled: false,
            git_poll_interval_warned: false,
            task_manager_sampler: None,
            task_manager_next_sample: None,
            task_manager_ticket: app_task_manager::SampleTicket::default(),
            task_manager_history_warned: None,
            detected_profiles: Vec::new(),
            profile_detection_started: false,
            background_image: background_image::BackgroundImageStore::default(),
            app_icon_image: None,
            pty_output_seen: false,
            deferred_background_loads: Vec::new(),
            pinned_icons: pinned_icon::PinnedIconCache::default(),
            deferred_pinned_icons: Vec::new(),
            remote: remote::RemoteState::new(),
        };
        // RF-17.17: o arranque não espera pela imagem -- só um `metadata` aqui,
        // e a decodificação numa thread.
        app.sync_background_image();
        app
    }

    /// Reconcilia a imagem de fundo com a config em uso (ADR-0061 §7):
    /// chamado no arranque e a cada recarga aplicada. Resolve o caminho
    /// (RF-17.3), faz o `metadata`, e só então decide -- chave igual, nada;
    /// chave nova, uma thread de carga; `path` vazio, sem imagem. Mudar só
    /// `mode` ou `opacity` não muda a chave, então não relê nada.
    fn sync_background_image(&mut self) {
        use background_image::BackgroundImageSlot;
        // ADR-0062 §6: dois slots, cada um com a sua tabela de config. A
        // mesma função resolve os dois caminhos, contra o mesmo arquivo.
        let slots = [
            (
                BackgroundImageSlot::Terminal,
                self.config.terminal.background_image.path.clone(),
            ),
            (
                BackgroundImageSlot::Window,
                self.config.appearance.window.background_image.path.clone(),
            ),
        ];
        for (slot, raw_path) in slots {
            let wanted = porecatu_config::resolve_background_image_path(
                self.config_path.as_deref(),
                &raw_path,
            )
            .map(|path| background_image::BackgroundImageKey::probe(&path));
            self.sync_background_image_slot(slot, wanted);
        }
    }

    fn sync_background_image_slot(
        &mut self,
        slot: background_image::BackgroundImageSlot,
        wanted: Option<(
            background_image::BackgroundImageKey,
            Option<background_image::BackgroundImageError>,
        )>,
    ) {
        match self.background_image.sync(slot, wanted) {
            background_image::SyncOutcome::Unchanged => {}
            background_image::SyncOutcome::Cleared => {
                self.release_background_textures();
                self.for_each_surface(|surface| surface.request_redraw());
            }
            background_image::SyncOutcome::Load(key) => {
                // Arranque: a decodificação de uma imagem de dezenas de
                // megapixels disputa CPU e memória com a subida do shell e
                // atrasava o primeiro prompt em ~25% (medido: 632 -> 809 ms com
                // um JPEG de 8000x6000). Antes do primeiro byte do PTY ela só
                // espera, e começa quando o prompt chega; depois disso (uma
                // recarga a quente) começa na hora. Vale para os dois slots.
                if self.pty_output_seen {
                    self.start_background_load(key);
                } else if !self.deferred_background_loads.contains(&key) {
                    self.deferred_background_loads.push(key);
                }
            }
            background_image::SyncOutcome::Failed(failure) => {
                self.release_background_textures();
                self.warn_background_image(slot, failure);
                self.for_each_surface(|surface| surface.request_redraw());
            }
        }
    }

    /// Abre a thread de carga. Com `GpuContext`, o teto de redução é o da placa
    /// (RF-17.15); sem ele (o arranque, antes da primeira janela), o do
    /// `DeviceDescriptor` padrão que o projeto pede.
    fn start_background_load(&mut self, key: background_image::BackgroundImageKey) {
        let max_dim = self.gpu.as_ref().map_or(
            background_image::DEFAULT_MAX_TEXTURE_DIMENSION,
            GpuContext::max_texture_dimension_2d,
        );
        let proxy = self.proxy.clone();
        background_image::spawn_load(key, max_dim, move |result| {
            let _ = proxy.send_event(Wakeup::BackgroundImageLoaded(Box::new(result)));
        });
    }

    /// Chamado no primeiro byte de PTY do processo (o prompt chegou): solta a
    /// cargas das imagens que o arranque segurou, as dos dois slots. Só vale
    /// para a chave que algum slot ainda deseja -- uma recarga entre o arranque
    /// e o prompt pode ter trocado ou apagado o caminho. Uma chave, uma
    /// thread, mesmo pedida pelos dois slots (`sync` só devolve `Load` uma vez
    /// por chave, e o adiamento não repete).
    fn release_deferred_background_load(&mut self) {
        if self.pty_output_seen {
            return;
        }
        self.pty_output_seen = true;
        // ADR-0088 §4: the startup batch of pinned icons, one thread, after
        // the prompt like the background image.
        let icons = std::mem::take(&mut self.deferred_pinned_icons);
        self.dispatch_pinned_icon_requests(icons);
        for key in std::mem::take(&mut self.deferred_background_loads) {
            let wanted = background_image::BackgroundImageSlot::ALL
                .into_iter()
                .any(|slot| self.background_image.key(slot) == Some(&key));
            if wanted {
                self.start_background_load(key);
            }
        }
    }

    /// Aplica o resultado da thread de carga (ADR-0061 §7): chave que já não
    /// é a atual é descartada sem efeito; a atual vira textura (`upload`) ou
    /// avisa a falha.
    fn apply_background_image_result(&mut self, result: background_image::BackgroundImageResult) {
        match self.background_image.apply(result) {
            background_image::ApplyOutcome::Discarded => {}
            background_image::ApplyOutcome::Decoded => self.upload_background_image(),
            background_image::ApplyOutcome::Failed(failures) => {
                self.release_background_textures();
                for failure in failures {
                    self.warn_background_image(failure.slot, failure.failure);
                }
                self.for_each_surface(|surface| surface.request_redraw());
            }
        }
    }

    /// Sobe o PNG embutido do app (com mips: 512 px desenhado a poucas
    /// dezenas de px faria alias sem eles) para o `GpuContext` do processo,
    /// para o botão de menu da barra. Falha de decodificação deixa
    /// `app_icon_image` em `None` -- o botão aparece sem ícone, é asset
    /// embutido e não vale derrubar o app por ele.
    fn upload_app_icon(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let Ok(decoded) = background_image::decode(
            std::io::Cursor::new(app_icon::png_bytes()),
            gpu.max_texture_dimension_2d(),
        ) else {
            return;
        };
        let (width, height) = decoded.size;
        let levels: Vec<&[u8]> = decoded
            .levels
            .iter()
            .map(|level| level.rgba.as_slice())
            .collect();
        self.app_icon_image = Some(gpu.create_image(width, height, &levels));
    }

    /// Cria a textura da imagem decodificada no `GpuContext` do processo
    /// (`create_image`), solta a anterior (`remove_image`) e deixa só o
    /// `ImageId` no estado -- os bytes saem. Chamado quando o resultado chega
    /// e, se ele chegou antes de haver GPU, quando o `GpuContext` é criado.
    /// Uma textura serve a toda janela: quem desenhar (etapa 4) lê o mesmo id.
    fn upload_background_image(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let outcome = self.background_image.upload(|decoded| {
            let (width, height) = decoded.size;
            // A thread já reduziu ao teto que conhecia (o da placa, ou 8192 no
            // arranque); se a placa aceita menos que isso, a imagem é grande
            // demais para ela.
            if width.max(height) > gpu.max_texture_dimension_2d() {
                return Err(background_image::BackgroundImageError::TooLarge);
            }
            let levels: Vec<&[u8]> = decoded
                .levels
                .iter()
                .map(|level| level.rgba.as_slice())
                .collect();
            Ok(gpu.create_image(width, height, &levels))
        });
        self.release_background_textures();
        match outcome {
            background_image::UploadOutcome::Nothing => {}
            background_image::UploadOutcome::Ready => {
                self.for_each_surface(|surface| surface.request_redraw());
            }
            background_image::UploadOutcome::Failed(failures) => {
                for failure in failures {
                    self.warn_background_image(failure.slot, failure.failure);
                }
                self.for_each_surface(|surface| surface.request_redraw());
            }
        }
    }

    /// Solta na GPU as texturas que o estado largou (`remove_image`).
    fn release_background_textures(&mut self) {
        for id in self.background_image.drain_released() {
            if let Some(gpu) = self.gpu.as_mut() {
                gpu.remove_image(id);
            }
        }
    }

    /// ADR-0088 §4: opens the one thread that resolves the icons of
    /// `requests` (key and saved directory). Called at the startup batch
    /// (`release_deferred_background_load`, after the first PTY byte) and at
    /// the pin gesture -- never at any other moment (RF-21.21: no `cd`, no
    /// hot reload). `[project_file]` is read here, once: `enabled = false`
    /// skips the `.porecatu` and keeps `icon.png`.
    fn dispatch_pinned_icon_requests(&self, requests: Vec<(pinned::PinnedKey, PathBuf)>) {
        let requests: Vec<pinned_icon::PinnedIconRequest> = requests
            .into_iter()
            .map(|(key, dir)| pinned_icon::PinnedIconRequest {
                key,
                dir: Some(dir),
                project_file: self.config.project_file.clone(),
            })
            .collect();
        let proxy = self.proxy.clone();
        pinned_icon::spawn_resolve(requests, move |result| {
            let _ = proxy.send_event(Wakeup::PinnedIconResolved(Box::new(result)));
        });
    }

    /// The directory a pinned entry's icon is looked up in, from its
    /// snapshot (ADR-0088 §4): `None` for SSH or a snapshot without one, which
    /// are the app icon with no thread at all.
    fn pinned_icon_dir(&self, saved: &porecatu_session::TabV1) -> Option<PathBuf> {
        pinned_icon::saved_dir(saved, |id| profile_spawn::restores_as_ssh(&self.config, id))
    }

    /// Applies a resolved icon (ADR-0088 §4/§5): a result for an entry that
    /// is not open anymore -- unpinned, closed, its window gone -- is dropped
    /// and lifts no texture; otherwise the cache keeps it (sharing a path's
    /// texture, or lifting a new one) and the window it lives in redraws.
    fn apply_pinned_icon_result(&mut self, result: pinned_icon::PinnedIconResult) {
        let Some((window, _)) = self.pinned.live_of(result.key) else {
            return;
        };
        self.pinned_icons.apply(result);
        self.upload_pinned_icons();
        self.release_pinned_icon_textures();
        if let Some(state) = self.windows.get(&window) {
            state.window.request_redraw();
        }
    }

    /// Lifts the texture of each decoded pinned icon that waits for one. A
    /// result that arrived before the `GpuContext` waits here and is lifted
    /// when it is created (same as the background image, RF-17.17).
    fn upload_pinned_icons(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        self.pinned_icons.upload(|decoded| {
            let (width, height) = decoded.size;
            let levels: Vec<&[u8]> = decoded
                .levels
                .iter()
                .map(|level| level.rgba.as_slice())
                .collect();
            gpu.create_image(width, height, &levels)
        });
    }

    /// Frees on the GPU the pinned-icon textures the cache let go of.
    fn release_pinned_icon_textures(&mut self) {
        for id in self.pinned_icons.drain_released() {
            if let Some(gpu) = self.gpu.as_mut() {
                gpu.remove_image(id);
            }
        }
    }

    /// An entry left the list or its tab ended: its use of a texture goes,
    /// and the texture with it when it was the last (ADR-0088 §5).
    fn forget_pinned_icon(&mut self, key: pinned::PinnedKey) {
        self.pinned_icons.forget(key);
        self.release_pinned_icon_textures();
    }

    /// RF-17.14, RF-18.17: a falha da imagem de fundo é **um** aviso por slot,
    /// não um por janela -- vai para a primeira janela, como os avisos de
    /// sessão do arranque; sem janela ainda, espera `resumed` em
    /// `pending_startup_warnings`. Quem chama garante que é uma transição para
    /// `Failed` de uma chave nova para aquele slot (`BackgroundImageStore`),
    /// então o aviso sai uma vez por arquivo e por problema, não a cada
    /// recarga. O slot escolhe as frases: "da janela" ou "do terminal"
    /// (ADR-0062 §7).
    fn warn_background_image(
        &mut self,
        slot: background_image::BackgroundImageSlot,
        failure: background_image::BackgroundImageFailure,
    ) {
        let Some(state) = self.windows.values_mut().next() else {
            self.pending_startup_warnings
                .push(StartupNotice::BackgroundImage(slot, failure));
            return;
        };
        let (title, body) = failure.notice_text(slot, &self.catalog);
        state
            .warnings
            .push(Severity::Warning, title, body, Instant::now());
    }

    /// Entrega os avisos do acrílico (RF-19.8, RF-19.12): **um** por processo,
    /// na primeira janela, não um por janela -- o mesmo caminho da imagem de
    /// fundo (`warn_background_image`). Sem janela ainda, espera `resumed` em
    /// `pending_startup_warnings`.
    fn warn_acrylic(&mut self, notices: Vec<acrylic::AcrylicNotice>) {
        for notice in notices {
            let Some(state) = self.windows.values_mut().next() else {
                self.pending_startup_warnings
                    .push(StartupNotice::Acrylic(notice));
                continue;
            };
            let (severity, title, body) = notice.compose(&self.catalog);
            state.warnings.push(severity, title, body, Instant::now());
        }
    }

    /// ADR-0015: cria uma janela nova com uma aba, herdando o `cwd` da aba
    /// ativa da janela de origem. Geometria de cascata: tamanho da janela
    /// que a criou, deslocada 30px físicos em X e Y, presa aos limites do
    /// monitor dessa janela -- decisão do roadmap (seção F2), já que
    /// nenhum ADR fixa isso. Sem janela de origem (nunca acontece aqui,
    /// sempre há ao menos uma pra disparar `window.new`), cairia no
    /// default da plataforma.
    ///
    /// Simplificação: `winit::monitor::MonitorHandle` só expõe os limites
    /// físicos do monitor inteiro, não a área útil descontada da barra de
    /// tarefas/dock (nenhuma API de plataforma para isso é exposta pelo
    /// `winit`) -- a cascata prende à tela inteira, não à área útil que o
    /// roadmap descreve.
    fn open_window(&mut self, event_loop: &ActiveEventLoop, origin: Option<WindowId>) {
        let attributes = self.cascade_attributes(origin);
        // ADR-0015: "a janela nova abre com uma aba no cwd da aba ativa no
        // momento da criação" -- da janela de ORIGEM, já que a nova ainda
        // não tem nenhuma aba. Resolvido **antes** de criar a janela: o
        // empréstimo de `origin_state` (que aponta para dentro de
        // `self.windows`) precisa terminar antes do empréstimo mutável de
        // `self` que `create_window_with_attributes` toma abaixo.
        let origin_state = origin.and_then(|id| self.windows.get(&id));
        let cwd = origin_state
            .and_then(|s| s.resolve_new_tab_cwd(&self.startup_directory))
            .or_else(|| self.startup_directory.clone());
        // RF-21.13: `window.new` nunca abre fixadas.
        self.open_window_with(event_loop, attributes, cwd, false);
    }

    /// The attributes of a window that cascades from `origin` (ADR-0015, see
    /// [`Self::open_window`]): the size of the origin, shifted by
    /// [`NEW_WINDOW_CASCADE_PX`] and clamped to its monitor. Without an origin
    /// (or one whose position is unknown) it is the platform default. One
    /// formula for `window.new` and for the new window a transfer creates
    /// (ADR-0090 §3 step 2, `NewWindowPlacement::Cascade`).
    fn cascade_attributes(&self, origin: Option<WindowId>) -> WindowAttributes {
        let mut attributes = base_window_attributes(wants_transparent(&self.config));
        if let Some(origin_window) = origin
            .and_then(|id| self.windows.get(&id))
            .map(|state| &state.window)
            && let Ok(origin_position) = origin_window.outer_position()
        {
            let size = origin_window.inner_size();
            let monitor = origin_window.current_monitor().map(|m| {
                let mon_pos = m.position();
                let mon_size = m.size();
                ((mon_pos.x, mon_pos.y), (mon_size.width, mon_size.height))
            });
            let (x, y) = cascade_position(
                (origin_position.x, origin_position.y),
                (size.width, size.height),
                monitor,
            );
            attributes = attributes
                .with_inner_size(size)
                .with_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        attributes
    }

    /// Núcleo comum a [`Self::open_window`] e ao arranque em modo
    /// posicional (RF-3.12, ADR-0040 §2, em `resumed`): cria a janela e a
    /// primeira aba com o `cwd` já resolvido por quem chama -- só ele sabe
    /// se veio da janela de origem (cascata), de `startup_directory`, ou
    /// do caminho posicional da linha de comando, que vence os dois.
    ///
    /// `open_pinned` (ADR-0086 §5): `true` só para a janela do arranque que
    /// não vem de sessão (modo posicional, sessão ausente/desligada/vazia/
    /// inválida) -- ela recebe as fixadas depois da aba dela, sem ativá-las.
    fn open_window_with(
        &mut self,
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        cwd: Option<PathBuf>,
        open_pinned: bool,
    ) {
        let Some(mut state) = self.create_window_with_attributes(event_loop, attributes) else {
            return;
        };

        let window_id = state.window.id();
        state.open_tab(
            self.cell_metrics,
            &self.proxy,
            cwd,
            Instant::now(),
            NewTabTarget::ActiveGroup,
            &self.style,
            &self.term_params,
            &self.config,
            &self.config.project_file,
            &self.startup_directory,
            true,
            None,
        );
        if open_pinned {
            self.open_pinned_tabs_into(&mut state, None);
        }
        self.windows.insert(window_id, state);
        self.focus_order.touch(window_id);
    }

    /// ADR-0086 §5 (RF-21.13, RF-21.14, RF-21.15): abre as abas fixadas do
    /// registro em `state`, a primeira janela do arranque -- **uma vez por
    /// execução** (`pinned_opened`), pelo caminho que a criou (sessão
    /// restaurada, posicional, sessão ausente/desligada/inválida). Roda antes
    /// do primeiro redesenho dela, para a zona e o `track_shift` já nascerem
    /// com a contagem certa. `window.new` e a restauração nomeada nunca a
    /// chamam.
    ///
    /// Cada entrada, na ordem da lista, entra em `pinned[n]` com a árvore do
    /// retrato e sobe sempre (nunca espera `lazy_restore`), com
    /// `SpawnOrigin::Pinned`; um painel SSH volta dormente. **Não ativa**
    /// nada -- a ativa é a que a sessão disse --, com duas exceções:
    /// `active_pinned` (ADR-0086 §4), a posição da fixada que era a ativa no
    /// encerramento, e a janela que ficou sem aba ativa nenhuma (só
    /// fixadas, ou `lazy_restore` com a fixada ativa), que ativa a primeira
    /// aba navegável. Erro de spawn desfaz a aba e avisa, como sempre
    /// (`spawn_tab_runtime`); a entrada **fica** na lista (RF-21.30) e só não
    /// ganha vínculo vivo.
    fn open_pinned_tabs_into(&mut self, state: &mut WindowState, active_pinned: Option<u32>) {
        if self.pinned_opened {
            return;
        }
        self.pinned_opened = true;
        let window_id = state.window.id();
        let now = Instant::now();
        let snapshots: Vec<(pinned::PinnedKey, porecatu_session::TabV1)> = self
            .pinned
            .entries()
            .iter()
            .map(|entry| (entry.key, entry.saved.clone()))
            .collect();
        // Por posição na lista, para o `active_pinned` da sessão.
        let mut opened: Vec<Option<TabId>> = Vec::with_capacity(snapshots.len());
        let mut icon_requests: Vec<(pinned::PinnedKey, PathBuf)> = Vec::new();
        for (key, saved) in &snapshots {
            let pos = state.workspace.pinned().len();
            let tab_id = porecatu_session::convert::insert_pinned_from_v1(
                &mut state.workspace,
                saved,
                pos,
                // RF-20.33: an SSH pane is born `NotStarted` whatever else is set.
                &|id| profile_spawn::restores_as_ssh(&self.config, id),
            );
            let cwd = state.workspace.tab(tab_id).and_then(|t| t.cwd().cloned());
            let saved_profile = state
                .workspace
                .tab(tab_id)
                .and_then(|t| t.panes().focused().profile().map(str::to_owned));
            let spawn_profile =
                profile_spawn::restored_profile(&self.config, saved_profile.as_deref());
            state.spawn_tab_runtime(
                tab_id,
                cwd,
                self.cell_metrics,
                &self.proxy,
                now,
                &self.style,
                &self.term_params,
                &spawn_profile,
                SpawnOrigin::Pinned,
                &self.config.project_file,
                &self.startup_directory,
            );
            // RF-6.23: todos os painéis da árvore; os irmãos nunca consideram
            // `.porecatu` (só o focado, acima) e os SSH ficam dormentes. As
            // folhas já nasceram `Running` (`insert_pinned_from_v1`), então
            // não há `start_live_panes` a fazer.
            state.spawn_restored_sibling_panes(
                tab_id,
                self.cell_metrics,
                &self.proxy,
                &self.style,
                &self.term_params,
                &self.config,
                now,
                &self.startup_directory,
            );
            // `spawn_tab_runtime` desfaz a aba se o spawn falhou.
            if state.workspace.tab(tab_id).is_some() {
                self.pinned.bind_live(*key, window_id, tab_id);
                opened.push(Some(tab_id));
                // ADR-0088 §4: SSH and a snapshot without a directory are the
                // app icon already, with nothing to resolve.
                if let Some(dir) = self.pinned_icon_dir(saved) {
                    icon_requests.push((*key, dir));
                }
            } else {
                opened.push(None);
            }
        }
        // One batch for the whole list, after the first frame: it waits for
        // the first PTY byte like the background image, or goes now if that
        // already happened.
        self.deferred_pinned_icons.extend(icon_requests);
        if self.pty_output_seen {
            let icons = std::mem::take(&mut self.deferred_pinned_icons);
            self.dispatch_pinned_icon_requests(icons);
        }

        let wanted =
            active_pinned.and_then(|position| opened.get(position as usize).copied().flatten());
        if let Some(id) = wanted {
            state.workspace.activate_tab(id);
            state.sync_window_title();
        } else if opened.iter().any(Option::is_some) && state.workspace.active_tab().is_none() {
            let first = state.workspace.navigable_order().next();
            if let Some(first) = first {
                state.workspace.activate_tab(first);
                state.sync_window_title();
            }
        }
    }

    /// ADR-0086 §4: a posição em `pinned.json` da fixada ativa de `state`,
    /// quando a aba ativa dela é uma fixada -- o que `WindowV1::active_pinned`
    /// grava (e `active_tab` sai `None`). `None` com a ativa na trilha, ou
    /// uma fixada sem entrada viva.
    fn active_pinned_position(&self, state: &WindowState) -> Option<u32> {
        let active = state
            .workspace
            .active_tab()
            .filter(|&id| state.workspace.is_pinned(id))?;
        let key = self.pinned.key_of(state.window.id(), active)?;
        u32::try_from(self.pinned.index_of(key)?).ok()
    }

    /// ADR-0086 §3: grava a lista de fixadas **na hora**, síncrono, a cada
    /// gesto que a muda. Falha vira aviso do app com a razão, na janela do
    /// gesto (RF-21.28): o gesto continua valendo nesta execução, e o aviso
    /// diz que não foi gravado. Nunca chamado por derivação de estado.
    fn save_pinned_list(&mut self, window_id: WindowId) {
        let Err(error) = self.pinned.save() else {
            return;
        };
        let body = messages::pinned_save_failure(&self.catalog, &error);
        if let Some(state) = self.windows.get_mut(&window_id) {
            state.warnings.push(
                Severity::Error,
                msg::notice::pinned_save_failed::title(&self.catalog),
                body,
                Instant::now(),
            );
            state.window.request_redraw();
        }
    }

    /// Rola a trilha até a aba ativa da janela (RF-1.18), a mesma convenção
    /// de `tab.next`/`tab.goto_N`.
    fn reveal_active_tab(&mut self, window_id: WindowId) {
        if let (Some(gpu), Some(state)) = (self.gpu.as_mut(), self.windows.get_mut(&window_id)) {
            state.ensure_active_tab_visible(gpu, &self.style);
        }
    }

    /// Gesto de fixar (ADR-0086 §1/§2/§3, RF-21.7 a RF-21.9): o item "Fixar
    /// aba", `tab.toggle_pin` e, na etapa do arraste, a queda na zona.
    /// `pos` é a posição na zona (`None` = o fim, RF-21.8); o arraste passa a
    /// posição de queda. Devolve `true` se a aba foi fixada.
    ///
    /// - **Recusa** com aviso quando o `pinned.json` é de um schema mais novo
    ///   (§3): fixar só em memória mostraria uma fixada que não volta.
    /// - O retrato (`pinned_tab_v1`, com o mesmo fallback de `cwd` que a
    ///   sessão usa) é montado **antes** de mover a aba (RF-21.9).
    /// - Não reinicia nada e não roda `.porecatu`: não há spawn (RF-21.8). A
    ///   sessão fica suja -- a aba sai do que ela grava.
    /// - A lista é gravada na hora; falha de gravação é aviso, e a aba fica
    ///   fixada nesta execução.
    pub(crate) fn pin_tab_gesture(
        &mut self,
        window_id: WindowId,
        tab: TabId,
        pos: Option<usize>,
    ) -> bool {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return false;
        };
        if state.workspace.tab(tab).is_none() || state.workspace.is_pinned(tab) {
            return false;
        }
        if !self.pinned.is_writable() {
            state.warnings.push(
                Severity::Warning,
                msg::notice::pinned_refused::title(&self.catalog),
                msg::notice::pinned_refused::body(&self.catalog),
                Instant::now(),
            );
            state.window.request_redraw();
            return false;
        }
        // A fixada não tem rótulo onde editar: o que se digitava vale agora,
        // e o retrato já o leva.
        if state.rename.editing_tab() == Some(tab) {
            state.commit_rename();
        }
        let saved = state.pinned_snapshot(tab);
        let Some(saved) = saved else {
            return false;
        };
        let zone_len = state.workspace.pinned().len();
        let pos = pos.unwrap_or(zone_len).min(zone_len);
        let left_neighbor = pinned::left_neighbor_in_zone(state.workspace.pinned(), pos)
            .and_then(|neighbor| self.pinned.key_of(window_id, neighbor));
        // RF-21.3: uma fixada não é selecionável; a ordem de antes da
        // mudança é a que "âncora mais próxima" usa (ADR-0021 §2).
        let order: Vec<TabId> = state.workspace.visual_order().collect();
        state.selection.remove_tab(tab, &order);
        if !state.touch_workspace(|ws| ws.pin_tab(tab, pos)) {
            return false;
        }
        // ADR-0088 §4: ao fixar, um pedido de ícone para esta aba, com a
        // chave que acabou de nascer e o diretório do retrato (o gravado).
        let icon_dir = self.pinned_icon_dir(&saved);
        let key = self
            .pinned
            .insert_for_pin(window_id, tab, saved, left_neighbor);
        if let Some(dir) = icon_dir {
            self.dispatch_pinned_icon_requests(vec![(key, dir)]);
        }
        self.save_pinned_list(window_id);
        if let Some(state) = self.windows.get(&window_id) {
            state.window.request_redraw();
        }
        true
    }

    /// Gesto de desafixar (ADR-0086 §1/§3, RF-21.10): o item "Desafixar
    /// aba", `tab.toggle_pin` e, na etapa do arraste, a queda fora da zona.
    /// O processo **segue vivo**; a aba vira aba solta em `target`, sai da
    /// lista e a lista é gravada na hora. Devolve `true` se a aba foi
    /// desafixada.
    pub(crate) fn unpin_tab_gesture(
        &mut self,
        window_id: WindowId,
        tab: TabId,
        target: UnpinTarget,
    ) -> bool {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return false;
        };
        if !state.workspace.is_pinned(tab) {
            return false;
        }
        let key = self.pinned.key_of(window_id, tab);
        if !state.touch_workspace(|ws| ws.unpin_tab(tab, target)) {
            return false;
        }
        if let Some(key) = key {
            self.pinned.remove(key);
            self.forget_pinned_icon(key);
            self.save_pinned_list(window_id);
        }
        if let Some(state) = self.windows.get(&window_id) {
            state.window.request_redraw();
        }
        true
    }

    /// `tab.toggle_pin` (ADR-0086 §7): a ativa fixada é desafixada (início da
    /// trilha, e a trilha rola até ela); senão é fixada, no fim da zona.
    fn toggle_pin_of_active_tab(&mut self, window_id: WindowId) {
        let Some(state) = self.windows.get(&window_id) else {
            return;
        };
        let Some(tab) = state.workspace.active_tab() else {
            return;
        };
        if state.workspace.is_pinned(tab) {
            if self.unpin_tab_gesture(window_id, tab, UnpinTarget::TrackStart) {
                self.reveal_active_tab(window_id);
            }
        } else {
            self.pin_tab_gesture(window_id, tab, None);
        }
    }

    /// Applies a drop that touches the pinned zone (ADR-0087 §5, the table of
    /// the decision), once the drag has ended: the same gestures the menu and
    /// the keyboard use, so the list is written on the spot and a failure is
    /// the warning of RF-21.28. `op` comes from `tab_bar::drop_op`; the two
    /// track operations are applied by `WindowState::finish_drag` itself.
    ///
    /// `tabs` is the dragged tab alone, or the dragged selection in visual
    /// order (ADR-0091 §6, RF-22.17): only a `Pin` carries more than one, and
    /// it pins them one by one from `pos`, so they stay in order.
    fn apply_zone_drop(&mut self, window_id: WindowId, tabs: &[TabId], op: DropOp) {
        let Some(&tab) = tabs.first() else {
            return;
        };
        match op {
            DropOp::Pin { pos } => {
                // `pos` moves on only for the tabs that got pinned, so a
                // refusal does not leave a gap.
                let mut next = pos;
                for &id in tabs {
                    if self.pin_tab_gesture(window_id, id, Some(next)) {
                        next += 1;
                    }
                }
            }
            DropOp::ReorderPinned { pos } => {
                let Some(state) = self.windows.get_mut(&window_id) else {
                    return;
                };
                let before = state.workspace.pinned().to_vec();
                if state.touch_workspace(|ws| ws.move_pinned(tab, pos))
                    && state.workspace.pinned() != before
                {
                    self.sync_pinned_order(window_id);
                }
            }
            DropOp::Unpin(target) => {
                self.unpin_tab_gesture(window_id, tab, target);
            }
            // The track operations never get here.
            DropOp::IntoGroup { .. } | DropOp::NewRun { .. } => {}
        }
    }

    /// RF-21.11, ADR-0086 §2/§3: a zona de `window_id` foi reordenada (por
    /// teclado ou por arraste, ADR-0087 §5) -- a lista do processo segue,
    /// permutando só as posições que as fixadas desta janela já ocupam, e é
    /// gravada na hora.
    fn sync_pinned_order(&mut self, window_id: WindowId) {
        let Some(state) = self.windows.get(&window_id) else {
            return;
        };
        self.pinned
            .reorder_window(window_id, state.workspace.pinned());
        self.save_pinned_list(window_id);
        if let Some(state) = self.windows.get(&window_id) {
            state.window.request_redraw();
        }
    }

    /// Confirmação do diálogo de fixada (`DialogAction::ClosePinnedTab`,
    /// RF-21.22): o encerramento é o de sempre, a entrada sai da lista e a
    /// lista é gravada na hora. Fechar a janela e o `exit` do processo **não**
    /// passam por aqui (RF-21.24, RF-21.25).
    fn close_pinned_tab_confirmed(
        &mut self,
        window_id: WindowId,
        tab: TabId,
        event_loop: &ActiveEventLoop,
    ) {
        let key = self.pinned.key_of(window_id, tab);
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        let window_empty = state.close_tab_unconditionally(tab);
        if let Some(key) = key {
            self.pinned.remove(key);
            self.forget_pinned_icon(key);
            self.save_pinned_list(window_id);
        }
        if window_empty {
            self.close_window_unconditionally(window_id, event_loop);
        } else if let Some(state) = self.windows.get(&window_id) {
            state.window.request_redraw();
        }
    }

    /// The `Workspace` a saved window turns into (RF-3.8, ADR-0092 §4): the
    /// one conversion both restore destinations use -- a window of its own
    /// ([`Self::open_window_from_session`]) and the current window
    /// ([`Self::append_named_window`]).
    fn workspace_from_window_v1(&self, window_v1: &porecatu_session::WindowV1) -> Workspace {
        porecatu_session::convert::workspace_from_window(
            &window_v1.groups,
            &window_v1.tabs,
            window_v1.active_tab,
            self.config.session.lazy_restore,
            // RF-20.33: an SSH pane is born `NotStarted` whatever else is set.
            &|id| profile_spawn::restores_as_ssh(&self.config, id),
        )
    }

    /// RF-3.7/RF-3.17 (metade de restauração, F5 etapa 4): recria uma
    /// janela a partir de um `WindowV1` gravado -- geometria e monitor
    /// (RF-3.11) quando `restore_window_geometry` estiver ligado, grupos e
    /// abas via [`porecatu_session::convert::workspace_from_window`]
    /// (RF-3.8, restauração preguiçosa), e o shell só da(s) aba(s) que
    /// precisam subir no start (a ativa de cada janela, ou todas se
    /// `lazy_restore = false`) -- as demais ficam `NotStarted`, subindo ao
    /// primeiro foco pelo mesmo `Self::ensure_active_tab_started` de
    /// sempre.
    ///
    /// `placement` (ADR-0054 §6) é a **única** diferença entre restaurar no
    /// arranque e restaurar uma sessão nomeada: decide só o cálculo de
    /// `attributes` (posição/tamanho/maximizado) abaixo. Tudo o resto desta
    /// função -- `SpawnOrigin::Restored`, `lazy_restore`, painéis irmãos,
    /// `.porecatu` -- é o mesmo código para os dois caminhos. Tema e zoom
    /// (RF-14.13) não são aplicados aqui em nenhum dos dois casos: quem os
    /// aplica é `App::apply_restored_session_state`, chamada por `resumed`
    /// **antes** de qualquer janela existir -- a restauração nomeada
    /// simplesmente não a chama.
    ///
    /// Devolve o `WindowId` criado (`None` só na falha rara de
    /// `create_window_with_attributes`) -- PRD-000/etapa 6 da F6 usa o da
    /// primeira janela restaurada pra fechar a métrica de "restauração de
    /// sessão até janela interativa" em `resumed`/`redraw`.
    ///
    /// `open_pinned` (ADR-0086 §5) é `true` só para a **primeira** janela do
    /// arranque: ela recebe as abas fixadas (uma vez por execução) e honra
    /// `WindowV1::active_pinned`. A restauração nomeada passa sempre `false`.
    fn open_window_from_session(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_v1: &porecatu_session::WindowV1,
        placement: WindowPlacement,
        open_pinned: bool,
        activation: WindowActivation,
    ) -> Option<WindowId> {
        let mut attributes = base_window_attributes(wants_transparent(&self.config));
        if activation == WindowActivation::Background {
            // ADR-0113 §3: no activation at any moment. winit keeps this as
            // the absence of `MARKER_ACTIVATE`, and the first
            // `set_visible(true)` of `create_window_with_attributes` becomes
            // `SW_SHOWNOACTIVATE`.
            attributes = attributes.with_active(false);
        }
        match placement {
            WindowPlacement::Saved => {
                if self.config.session.restore_window_geometry {
                    let monitors: Vec<session_writer::MonitorInfo> = event_loop
                        .available_monitors()
                        .map(|m| session_writer::monitor_info(&m))
                        .collect();
                    let primary = event_loop
                        .primary_monitor()
                        .map(|m| session_writer::monitor_info(&m));
                    let resolved = session_writer::resolve_restored_geometry(
                        &window_v1.geometry,
                        window_v1.monitor.as_ref(),
                        &monitors,
                        primary.as_ref(),
                    );
                    // `winit` recusa tamanho zero -- geometria degenerada
                    // (arquivo editado à mão) cai no mínimo de 1px em vez
                    // de falhar a criação da janela inteira.
                    attributes = attributes
                        .with_inner_size(winit::dpi::PhysicalSize::new(
                            resolved.size.0.max(1),
                            resolved.size.1.max(1),
                        ))
                        .with_position(winit::dpi::PhysicalPosition::new(
                            resolved.position.0,
                            resolved.position.1,
                        ))
                        .with_maximized(resolved.maximized);
                }
            }
            WindowPlacement::CascadeFrom(origin) => {
                // RF-14.12/ADR-0054 §6 item 1: tamanho **gravado**, posição
                // em **cascata** a partir da janela de origem, grampeada no
                // monitor dela -- ignora monitor, posição e maximizado
                // gravados. Sem origem viva (não deveria acontecer: quem
                // chama sempre tem a janela de onde o gesto partiu), cai no
                // canto do `winit` como se não houvesse posição nenhuma.
                let size = (
                    window_v1.geometry.width.max(1),
                    window_v1.geometry.height.max(1),
                );
                attributes =
                    attributes.with_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1));
                if let Some(origin_window) = origin
                    .and_then(|origin| self.windows.get(&origin))
                    .map(|s| &s.window)
                    && let Ok(origin_position) = origin_window.outer_position()
                {
                    let monitor = origin_window.current_monitor().map(|m| {
                        let mon_pos = m.position();
                        let mon_size = m.size();
                        ((mon_pos.x, mon_pos.y), (mon_size.width, mon_size.height))
                    });
                    let (x, y) =
                        cascade_position((origin_position.x, origin_position.y), size, monitor);
                    attributes = attributes.with_position(winit::dpi::PhysicalPosition::new(x, y));
                }
            }
        }

        let mut state = self.create_window_with_attributes(event_loop, attributes)?;
        let window_id = state.window.id();

        let lazy_restore = self.config.session.lazy_restore;
        state.workspace = self.workspace_from_window_v1(window_v1);

        // RF-3.8: só a aba ativa sobe agora; com `lazy_restore = false`,
        // `workspace_from_window` já não produziu nenhuma `NotStarted`, e
        // todas precisam de `PaneRuntime` desde já.
        let to_start: Vec<TabId> = if lazy_restore {
            state.workspace.active_tab().into_iter().collect()
        } else {
            // ADR-0086 §4: a sessão restaura a trilha; as fixadas sobem por
            // `open_pinned_tabs_into`, com a origem delas.
            state.workspace.track_order().collect()
        };
        let now = Instant::now();
        state.start_restored_tabs(
            &to_start,
            self.cell_metrics,
            &self.proxy,
            &self.style,
            &self.term_params,
            &self.config,
            &self.startup_directory,
            now,
        );
        // ADR-0086 §5: as fixadas entram **antes** da garantia abaixo, na
        // janela que as recebe (a primeira do arranque) -- senão toda janela
        // que só tinha fixadas ganharia uma aba extra a cada arranque.
        if open_pinned {
            self.open_pinned_tabs_into(&mut state, window_v1.active_pinned);
        }
        // Garantia de terminal mínimo: se o workspace ficou vazio após a
        // restauração -- p.ex. todas as abas estavam `Exited` na gravação
        // (shells que saíram com código 0 antes de o app ser fechado) --
        // abre uma aba nova em vez de restaurar uma janela sem terminal.
        // A geometria/monitor gravados ainda são respeitados. A pergunta
        // conta as fixadas como abas (`window_needs_a_minimum_tab`).
        if window_needs_a_minimum_tab(&state.workspace) {
            let cwd = self.startup_directory.clone();
            state.open_tab(
                self.cell_metrics,
                &self.proxy,
                cwd,
                now,
                NewTabTarget::ActiveGroup,
                &self.style,
                &self.term_params,
                &self.config,
                &self.config.project_file,
                &self.startup_directory,
                true,
                None,
            );
        }
        state.sync_window_title();
        self.windows.insert(window_id, state);
        match activation {
            WindowActivation::Focus => self.focus_order.touch(window_id),
            // Still in `windows_by_recent_focus` (so it stays in the remote
            // workspace), but last: nobody focused it. The first real focus
            // does the usual `touch`.
            WindowActivation::Background => self.focus_order.push_back(window_id),
        }
        Some(window_id)
    }

    /// RF-14.10/RF-14.11 (ADR-0054 §6): restaura uma sessão nomeada. Com
    /// `[session] restore_named_in_current_window = false` (default,
    /// RF-14.10/RF-23.4) abre uma janela nova em cascata a partir de
    /// `origin` -- a janela de onde o gesto partiu não muda; sessão com uma
    /// janela só chama [`Self::open_window_from_session`], o mesmo caminho
    /// do arranque. Com a chave ligada (RF-23.5, ADR-0092 §4) **acrescenta**
    /// os grupos e as abas da sessão ao fim da trilha de `origin`, por
    /// [`Self::append_named_window`]; a chave é lida aqui, no clique, nunca
    /// guardada. Qualquer outra saída (arquivo ilegível, corrompido, schema
    /// mais nova, ou -- não deveria acontecer, `save_named_in` só grava uma
    /// janela -- mais de uma) empurra um aviso na janela de origem (canal
    /// 1, ADR-0014) e não abre nem acrescenta nada (RF-23.13). Chamada por
    /// [`Self::resolve_session_picker_outcome`].
    pub(crate) fn restore_named_session(
        &mut self,
        event_loop: &ActiveEventLoop,
        origin: WindowId,
        file: &Path,
    ) {
        let window_v1 = match load_named_window(file) {
            Ok(window_v1) => window_v1,
            Err(failure) => {
                let Some(state) = self.windows.get_mut(&origin) else {
                    return;
                };
                let now = Instant::now();
                let catalog = &self.catalog;
                let (title, body) = match &failure {
                    RestoreFailure::Corrupt(path) => (
                        msg::notice::named_session_corrupt::title(catalog),
                        msg::notice::named_session_corrupt::body(catalog, path.display()),
                    ),
                    RestoreFailure::NewerSchema { found, supported } => (
                        msg::notice::named_session_newer::title(catalog),
                        msg::notice::named_session_newer::body(catalog, found, supported),
                    ),
                    RestoreFailure::Unreadable => (
                        msg::notice::named_session_unreadable::title(catalog),
                        msg::notice::named_session_unreadable::body(catalog),
                    ),
                };
                state.warnings.push(Severity::Error, title, body, now);
                state.window.request_redraw();
                return;
            }
        };
        if self.config.session.restore_named_in_current_window {
            self.append_named_window(origin, &window_v1, app_named_append::AppendRules::POPOVER);
        } else {
            self.open_window_from_session(
                event_loop,
                &window_v1,
                WindowPlacement::CascadeFrom(Some(origin)),
                // RF-21.13: a restauração nomeada nunca abre fixadas.
                false,
                WindowActivation::Focus,
            );
        }
    }

    /// ADR-0113 §3: the same restore as [`Self::restore_named_session`] for
    /// the phone, with the origin window replaced by explicit parameters and
    /// **no notice on the desktop** (the failure goes back to the caller,
    /// who answers the phone). `append_to` is the window the phone chose
    /// (`Some`: `[session] restore_named_in_current_window` is on) and the
    /// session is appended without activating, scrolling or closing
    /// anything ([`AppendRules::REMOTE`]); `None` opens a new window that is
    /// born without focus and goes to the back of the focus order
    /// ([`WindowActivation::Background`]), cascaded from the most recently
    /// focused window. Who decides between the two, from the key read at
    /// the time of the action, is the caller.
    pub(crate) fn restore_named_session_remote(
        &mut self,
        event_loop: &ActiveEventLoop,
        file: &Path,
        append_to: Option<WindowId>,
    ) -> Result<(), RestoreFailure> {
        let window_v1 = load_named_window(file)?;
        match append_to {
            Some(window) => {
                self.append_named_window(window, &window_v1, app_named_append::AppendRules::REMOTE)
            }
            None => {
                let placement =
                    WindowPlacement::CascadeFrom(self.windows_by_recent_focus().first().copied());
                self.open_window_from_session(
                    event_loop,
                    &window_v1,
                    placement,
                    // RF-21.13: a restauração nomeada nunca abre fixadas.
                    false,
                    WindowActivation::Background,
                );
            }
        }
        Ok(())
    }

    /// RF-14.1/RF-14.4/RF-14.6 (ADR-0054 §5/§9): monta o `WindowV1` de
    /// **uma** janela só (`window_id`) com o mesmo `session_writer::
    /// window_v1` que a gravação automática usa (`Self::build_session_file`)
    /// e grava por `save_named_in`. Funciona independente de `[session]
    /// enabled` e do modo posicional (ADR-0054 §8) -- não passa por
    /// `Self::session_persistence_enabled`, de propósito. Chamada por
    /// [`Self::commit_named_session_save`]; a checagem de colisão de
    /// nome é da UI, **antes** desta função (ADR-0054 §5).
    pub(crate) fn save_named_session(
        &mut self,
        window_id: WindowId,
        name: &str,
    ) -> Result<(), SaveNamedFailure> {
        let Some(state) = self.windows.get(&window_id) else {
            return Err(SaveNamedFailure::WindowNotFound);
        };
        let theme = self.session_theme.clone();
        let zoom_steps = self.session_zoom_steps();
        let (geometry, monitor) = state.session_placement();
        let window = session_writer::window_v1(
            &state.workspace,
            geometry,
            monitor,
            theme,
            zoom_steps,
            // ADR-0086 §4: a sessão nomeada nunca abre fixadas, então nunca
            // grava qual era a ativa.
            None,
            |tab_id, pane_id| {
                state
                    .panes
                    .get(&(tab_id, pane_id))
                    .and_then(PaneRuntime::session_cwd_fallback)
            },
        );
        porecatu_session::named::save_named(name, window)
            .map(|_| ())
            .map_err(SaveNamedFailure::Save)
    }

    /// Resolves what the connected-devices popover asked for (PRD-025
    /// RF-25.13, ADR-0108 section 4) -- one point for the keyboard and the
    /// click. "Disconnect" and "Disconnect all" are commands to the host and
    /// do not revoke; the popover stays open and follows the list, which
    /// changes when the host reports the sessions gone (and closes with the
    /// last one). "Open settings" closes it and opens the screen on "Acesso
    /// remoto".
    fn resolve_devices_outcome(
        &mut self,
        window_id: WindowId,
        event_loop: &ActiveEventLoop,
        outcome: DevicesOutcome,
    ) {
        match outcome {
            DevicesOutcome::None => {}
            DevicesOutcome::Close => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.devices_popover = None;
                }
            }
            DevicesOutcome::Disconnect(client) => self.remote_disconnect(client),
            DevicesOutcome::DisconnectAll => self.remote_disconnect_all(),
            DevicesOutcome::OpenSettings => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.devices_popover = None;
                }
                self.open_settings_at(event_loop, window_id, settings::Group::RemoteAccess);
            }
        }
    }

    /// Resolve o `PickerOutcome` do popover de sessões nomeadas
    /// (ADR-0055 §3) -- ponto único, chamado tanto do teclado
    /// (`dispatch_keyboard_input`) quanto do clique
    /// (`dispatch_session_picker_click`), o mesmo padrão de
    /// `run_dialog_action`/`run_menu_action` para os outros widgets.
    fn resolve_session_picker_outcome(
        &mut self,
        window_id: WindowId,
        event_loop: &ActiveEventLoop,
        outcome: PickerOutcome,
    ) {
        match outcome {
            PickerOutcome::None => {}
            PickerOutcome::Close => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.session_picker = None;
                }
            }
            // RF-14.10: fecha o popover **antes** de restaurar -- a
            // janela nova ganha o foco (ADR-0055 §3, "fecha... depois de
            // restaurar"), e `restore_named_session` pode empurrar um
            // aviso na janela de origem se a leitura falhar.
            PickerOutcome::Restore(file) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.session_picker = None;
                }
                self.restore_named_session(event_loop, window_id, &file);
            }
            PickerOutcome::RequestDelete(entry) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.dialog = Some(ConfirmDialog::delete_session(
                        &self.catalog,
                        &entry.name,
                        entry.file,
                    ));
                    state.window.request_redraw();
                }
            }
            PickerOutcome::SubmitName(name) => self.submit_named_session(window_id, name),
        }
    }

    /// RF-14.5 (ADR-0054 §5, "a pergunta 'já existe?' não é da API"): a
    /// decisão em si é [`decide_named_session_submit`], pura e testada à
    /// parte -- aqui só se interpreta o resultado. Colisão com
    /// `NewerSchema` nunca oferece sobrescrever (RF-14.17) -- vira aviso,
    /// campo continua aberto. Qualquer outra colisão (`Ok` ou
    /// `Unreadable`) abre o diálogo de sobrescrever por cima do popover,
    /// que fica atrás intacto -- o campo já tem o nome digitado, porque
    /// `SubmitName` nunca saiu do modo de edição
    /// (`SessionPicker::handle_key`).
    fn submit_named_session(&mut self, window_id: WindowId, name: String) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        let Some(picker) = &state.session_picker else {
            return;
        };
        match decide_named_session_submit(picker.entries(), &name) {
            NameSubmitDecision::Blocked(entry) => {
                state.warnings.push(
                    Severity::Warning,
                    msg::notice::overwrite_blocked::title(&self.catalog),
                    msg::notice::overwrite_blocked::body(&self.catalog, &entry.name),
                    Instant::now(),
                );
                state.window.request_redraw();
            }
            NameSubmitDecision::Overwrite(entry) => {
                state.dialog = Some(ConfirmDialog::overwrite_session(
                    &self.catalog,
                    &entry.name,
                    name,
                ));
                state.window.request_redraw();
            }
            NameSubmitDecision::Save => self.commit_named_session_save(window_id, &name),
        }
    }

    /// Grava de verdade (sem colisão, ou colisão já confirmada por
    /// `OverwriteNamedSession`): sucesso fecha o popover (RF-14.6);
    /// erro vira aviso e o popover -- com o campo -- continua aberto.
    fn commit_named_session_save(&mut self, window_id: WindowId, name: &str) {
        let result = self.save_named_session(window_id, name);
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        match result {
            Ok(()) => state.session_picker = None,
            Err(failure) => {
                state.warnings.push(
                    Severity::Error,
                    msg::notice::save_failed::title(&self.catalog),
                    messages::save_named_failure(&self.catalog, &failure),
                    Instant::now(),
                );
            }
        }
        state.window.request_redraw();
    }

    /// RF-14.16: exclui de verdade, recarrega a lista e mantém o popover
    /// aberto com o realce numa linha vizinha válida
    /// ([`SessionPicker::reload_after_delete`]). Erro vira aviso -- a
    /// lista não é recarregada nesse caso, porque o arquivo pode não ter
    /// sido removido de fato.
    fn commit_named_session_delete(&mut self, window_id: WindowId, file: &Path) {
        let result = porecatu_session::named::delete_named(file);
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        match result {
            Ok(()) => {
                if let Some(picker) = &mut state.session_picker {
                    let max_visible_rows =
                        self.config.appearance.session_picker.max_visible_rows as usize;
                    let entries = porecatu_session::named::list_named();
                    picker.reload_after_delete(entries, file, max_visible_rows);
                }
            }
            Err(err) => {
                state.warnings.push(
                    Severity::Error,
                    msg::notice::delete_failed::title(&self.catalog),
                    messages::os_cause(&err),
                    Instant::now(),
                );
            }
        }
        state.window.request_redraw();
    }

    /// Núcleo comum de [`Self::open_window`]/[`Self::open_window_from_session`]:
    /// cria a janela do `winit`, a surface `wgpu` (a primeira também cria
    /// o `GpuContext` do processo) e mede a célula -- tudo que não depende
    /// de qual aba/workspace a janela vai receber. `None` só na falha rara
    /// de criar a surface (GPU incompatível numa segunda tela, ADR-0018);
    /// a primeira janela do processo continua um `.expect` (sem ela não há
    /// app, igual a antes desta etapa).
    fn create_window_with_attributes(
        &mut self,
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
    ) -> Option<WindowState> {
        let transparent = attributes.transparent;
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .expect("falha ao criar janela"),
        );
        window.set_ime_allowed(true);

        // ADR-0043 §1: `Adapter::with_event_loop_proxy` exige a janela
        // ainda invisível (`base_window_attributes` já garante isso,
        // `panic` se não) -- criado antes de qualquer coisa que a torne
        // visível, mostrada só depois.
        let access_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        window.set_visible(true);

        let size = window.inner_size();
        let scale = window.scale_factor() as f32;

        // RF-11.25/RF-11.26: avisos que só existem no primeiro
        // `GpuContext::new` do processo (o `else` abaixo) -- não há
        // `WindowState` ainda pra empilhar, então esperam até `state` ser
        // criado no fim desta função (a primeira janela do processo,
        // sempre).
        let mut first_gpu_warnings: Vec<(Severity, String, String)> = Vec::new();
        let window_surface = if let Some(gpu) = &mut self.gpu {
            match gpu.create_window_surface(
                Arc::clone(&window),
                size.width,
                size.height,
                transparent,
            ) {
                Ok(surface) => surface,
                Err(err) => {
                    // Sem `WindowState` ainda pra guardar um aviso -- é a
                    // própria criação da superfície que falhou. `stderr` é
                    // o canal disponível neste caso extremo (GPU
                    // incompatível numa segunda tela, ADR-0018).
                    eprintln!("porecatu: falha ao criar surface da janela nova: {err}");
                    return None;
                }
            }
        } else {
            let (mut gpu, window_surface) = GpuContext::new(
                Arc::clone(&window),
                size.width,
                size.height,
                font_families_from_config(&self.config),
                transparent,
            );
            // RF-11.26/ADR-0001: ausência de aceleração detectada no
            // primeiro adapter -- avisa uma vez, nunca `panic`.
            if gpu.software_rendering() {
                first_gpu_warnings.push((
                    Severity::Warning,
                    msg::notice::software_rendering::title(&self.catalog),
                    msg::notice::software_rendering::body(&self.catalog),
                ));
            }
            // RF-5.8/RF-11.25: família de `[terminal.font] family` ausente
            // no sistema -- o fallback já rodou sozinho, isto só nomeia o
            // que faltou.
            if let Some(family) = gpu.text_measurer().missing_mono_family() {
                first_gpu_warnings.push((
                    Severity::Warning,
                    msg::notice::font_not_found::title(&self.catalog),
                    msg::notice::font_not_found::body(&self.catalog, family),
                ));
            }
            self.gpu = Some(gpu);
            self.upload_app_icon();
            // RF-17.17: a carga do arranque pode ter terminado antes de haver
            // `GpuContext`; a textura sai agora.
            self.upload_background_image();
            // ADR-0088 §4: o mesmo para um ícone de fixada que chegou antes.
            self.upload_pinned_icons();
            window_surface
        };

        let mut window_surface = window_surface;
        window_surface.resize(
            self.gpu.as_ref().expect("acabou de criar"),
            size.width,
            size.height,
            scale,
        );
        // Pediu translucidez e a surface só compõe opaco (GL, ADR-0120):
        // avisa uma vez por processo, na primeira janela que cair nisso.
        if !self.opaque_window_warned
            && opaque_fallback(
                wants_transparent(&self.config),
                window_surface.is_transparent(),
            )
        {
            self.opaque_window_warned = true;
            first_gpu_warnings.push((
                Severity::Warning,
                msg::notice::opaque_window::title(&self.catalog),
                msg::notice::opaque_window::body(&self.catalog),
            ));
        }

        let font_size_px = self.effective_font_size_px();
        let line_height_px = font_size_px * self.config.terminal.font.line_height as f32;
        if let Some(gpu) = &mut self.gpu {
            let (cell_width, cell_height) = gpu
                .text_measurer()
                .measure_mono_cell(font_size_px, line_height_px);
            self.cell_metrics = snap_cell_metrics_to_pixel_grid(cell_width, cell_height, scale);
            gpu.text_measurer()
                .align_mono_advance_to(self.cell_metrics.width, font_size_px);
        }

        let mut state = WindowState::new(
            window,
            window_surface,
            scale,
            access_adapter,
            Arc::clone(&self.catalog),
        );
        state
            .animations
            .set_enabled(self.config.appearance.window.animations);
        // RF-11.25/RF-11.26: entregues aqui porque `state` (a primeira
        // janela do processo, sempre que `first_gpu_warnings` não está
        // vazio) acabou de nascer -- não existia antes, nos dois `if`
        // acima.
        let now = Instant::now();
        for (severity, title, body) in first_gpu_warnings {
            state.warnings.push(severity, title, body, now);
        }
        Some(state)
    }

    /// The terminal windows that still exist, most recently focused first
    /// (ADR-0091 §2). Filtered against `windows` as a safety net.
    fn windows_by_recent_focus(&self) -> Vec<WindowId> {
        self.focus_order
            .as_slice()
            .iter()
            .copied()
            .filter(|id| self.windows.contains_key(id))
            .collect()
    }

    /// Fecha uma janela sem perguntar: sinaliza todas as abas primeiro,
    /// espera depois -- custo de uma volta de sinalização, não N × timeout
    /// (ADR-0017 item 4). Remove a janela do mapa; se não sobrou nenhuma,
    /// encerra o event loop (RF-1.4: fechar a última janela encerra o
    /// app).
    fn close_window_unconditionally(&mut self, window_id: WindowId, event_loop: &ActiveEventLoop) {
        // RF-16.5, ADR-0059 §2: a janela de configurações não segura o
        // processo, mas com alterações pendentes o encerramento espera. É a
        // última janela de terminal que fecharia: a de configurações vem para
        // a frente com o diálogo, e só a resposta dele conclui (Salvar e
        // fechar, Descartar e fechar) ou cancela (Cancelar) o encerramento.
        if self.windows.contains_key(&window_id)
            && self.settings.as_ref().is_some_and(|settings| {
                settings::closing::defers_quit(self.windows.len(), settings.has_pending_changes())
            })
            && self
                .settings
                .as_mut()
                .is_some_and(SettingsWindow::ask_before_quit)
        {
            self.deferred_quit = Some(window_id);
            return;
        }
        let Some(state) = self.windows.remove(&window_id) else {
            return;
        };
        self.focus_order.remove(window_id);
        // ADR-0093 §4: the window's task manager state went with the
        // `WindowState` just removed; the sampler goes too if it was the last
        // window that had one open.
        self.stop_task_manager_sampler_if_unused();
        // ADR-0105 section 1: the protocol ids of the window go with it.
        self.remote.ids.forget_window(window_id);
        self.remote.mark_tree_dirty();
        if self.windows.is_empty() {
            // `app.quit`/RF-3.4: gravação síncrona da sessão, antes de
            // sair -- fecha o no-op documentado desde a F2 (ADR-0017 §7).
            // Captura `state` **antes** de `state.panes` ser consumido
            // abaixo: `write_session_now` precisa de uma referência à
            // janela inteira (workspace + geometria), que um campo já
            // movido não permite mais emprestar. Falha de gravação nunca
            // trava a saída -- no máximo `eprintln!` (ver o método).
            self.write_session_now(std::iter::once(&state));
        }
        // RF-21.25: fechar a janela encerra as fixadas dela com as outras
        // abas, apaga os vínculos e **não** mexe na lista -- nada é escrito.
        // Depois da gravação da sessão acima, que ainda precisa do vínculo
        // para dizer qual fixada estava ativa.
        // ADR-0088 §5: their tabs die with the window and are not reopened
        // before the next startup, so the icon textures go too.
        for key in self.pinned.live_keys_in(window_id) {
            self.pinned_icons.forget(key);
        }
        self.release_pinned_icon_textures();
        self.pinned.forget_window(window_id);
        // ADR-0121: the panes closed earlier are waited for too.
        let waits: Vec<_> = state
            .panes
            .into_values()
            .map(|runtime| runtime.terminal.close())
            .chain(state.closing)
            .collect();
        for wait in waits {
            wait.wait();
        }
        if self.windows.is_empty() {
            // ADR-0059 §2: a janela de configurações não segura o processo. A
            // pergunta sobre pendências já foi feita no topo desta função;
            // chegar aqui é ela ter respondido que não há (ou ter sido
            // respondida).
            self.settings = None;
            self.session.clear();
            // PRD-025 RF-25.3: the one exit of the process. The phones are
            // told (`host-quitting`) before the loop ends.
            self.stop_remote(porecatu_remote::StopReason::Quitting);
            event_loop.exit();
        }
    }

    /// RF-10.23 (ADR-0015): fechar janela com mais de uma aba pede
    /// confirmação -- incondicional, não olha `confirm_close_with_process`.
    /// **Desde o ADR-0034**, também confirma com **uma aba só** se ela tiver
    /// processo ativo (mesmo critério de `should_confirm_tab_close`: modo
    /// do terminal ou contagem de processo na árvore) -- fechar a janela
    /// mata a árvore igual a fechar a aba (`close_window_unconditionally`
    /// chama `Terminal::close` para cada uma), e o usuário não tinha aviso
    /// nenhum nesse caminho. Essa segunda checagem respeita
    /// `confirm_close_with_process`, como o fechamento de aba.
    ///
    /// ADR-0037 §3: a contagem que decide **se** confirma conta
    /// `state.panes` (o mapa de `PaneRuntime`), não `workspace` -- aba
    /// `NotStarted` nunca tem entrada ali (nada rodou, nada a perder), e
    /// contar `workspace` faria uma janela só com abas `NotStarted`
    /// confirmar por "mais de uma aba", o que o ADR proíbe. ADR-0053 §10:
    /// desde que o mapa passou a ser por painel, o nome
    /// `significant_tab_count` conta painéis, não abas -- continua sendo
    /// a pergunta certa ("há mais de um terminal vivo?") só por acidente,
    /// porque toda aba tinha exatamente um painel até a etapa 4 ligar o
    /// gesto de split. **O texto** do diálogo é outra pergunta ("quantas
    /// abas?") e usa a contagem de verdade -- achado como bug real na
    /// verificação ao vivo da etapa 5 (uma aba só, três painéis, mostrava
    /// "mais de uma aba aberta"), corrigido com
    /// [`close_confirmation_body`]. Sem harness de `WindowState` neste
    /// crate (exige `GpuContext`/janela reais), então a decisão de
    /// confirmar não tem teste de unidade próprio -- fica registrado
    /// aqui, no molde da mesma dívida que a F5 já pagou uma vez com
    /// `tabs.len()`.
    fn request_close_window(&mut self, window_id: WindowId, event_loop: &ActiveEventLoop) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        // RF-20.33: a dormant SSH pane is a grid with a note, nothing to lose.
        let significant_tab_count = state.panes.values().filter(|rt| !rt.dormant).count();
        let confirm_close_with_process = self.config.general.confirm_close_with_process;
        let any_tab_busy = state.panes.values().any(|runtime| {
            should_confirm_tab_close(
                confirm_close_with_process,
                runtime.terminal.modes(),
                liveness_needs_confirmation(runtime.liveness()),
            )
        });
        if window_close_needs_confirmation(significant_tab_count, any_tab_busy) {
            state.dialog = Some(ConfirmDialog::close_window(
                &self.catalog,
                state.workspace.visual_order().count(),
            ));
            state.window.request_redraw();
            return;
        }
        self.close_window_unconditionally(window_id, event_loop);
    }

    /// Closes the tab `id` of a window with no question (the dialog was
    /// answered, or none was needed) and closes the window when that left it
    /// with no tab. The dialog `CloseTab` and the remote `close-tab` end here.
    fn close_tab_now(&mut self, window_id: WindowId, id: TabId, event_loop: &ActiveEventLoop) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        if state.close_tab_unconditionally(id) {
            self.close_window_unconditionally(window_id, event_loop);
        } else {
            state.window.request_redraw();
        }
    }

    /// O aviso do código de saída do painel `pane_id` foi dispensado: o painel
    /// morto sai. A decisão é a do código zero (`pinned::exit_disposition`):
    /// um painel que não é o último fecha só ele, o último fecha a aba, e o
    /// último de uma fixada continua `Exited`. Nada a fazer se o painel já
    /// sumiu ou não está mais `Exited`.
    fn close_exited_pane(
        &mut self,
        window_id: WindowId,
        tab_id: TabId,
        pane_id: PaneId,
        event_loop: &ActiveEventLoop,
    ) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        let Some(tab) = state.workspace.tab(tab_id) else {
            return;
        };
        if !tab
            .panes()
            .pane(pane_id)
            .is_some_and(|pane| pane.is_exited())
        {
            return;
        }
        let is_last_pane = tab.panes().leaves_in_order().len() <= 1;
        match pinned::exit_disposition(true, is_last_pane, state.workspace.is_pinned(tab_id)) {
            pinned::ExitDisposition::CloseTab => self.close_tab_now(window_id, tab_id, event_loop),
            pinned::ExitDisposition::ClosePane => {
                state.close_pane_unconditionally(tab_id, pane_id, self.cell_metrics, &self.style);
                state.window.request_redraw();
            }
            pinned::ExitDisposition::KeepExited => {}
        }
    }

    /// Executa a ação de um diálogo confirmado (`Enter` no botão de
    /// confirmar, ou clique nele) -- resolvido aqui, não em `WindowState`,
    /// porque `CloseWindow` precisa remover a janela do mapa de `App`.
    fn run_dialog_action(
        &mut self,
        window_id: WindowId,
        action: DialogAction,
        event_loop: &ActiveEventLoop,
    ) {
        match action {
            DialogAction::CloseTab(id) => self.close_tab_now(window_id, id, event_loop),
            // RF-21.22: fechar uma fixada a desafixa -- o encerramento de
            // sempre, mais a entrada fora da lista e a gravação.
            DialogAction::ClosePinnedTab(id) => {
                self.close_pinned_tab_confirmed(window_id, id, event_loop);
            }
            DialogAction::ClosePane(tab_id, pane_id) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.close_pane_unconditionally(
                        tab_id,
                        pane_id,
                        self.cell_metrics,
                        &self.style,
                    );
                    state.window.request_redraw();
                }
            }
            DialogAction::CloseWindow => {
                self.close_window_unconditionally(window_id, event_loop);
            }
            DialogAction::CloseGroup(id) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    let empty = state.close_group_unconditionally(id);
                    if empty {
                        self.close_window_unconditionally(window_id, event_loop);
                    } else {
                        state.window.request_redraw();
                    }
                }
            }
            DialogAction::OverwriteNamedSession(name) => {
                self.commit_named_session_save(window_id, &name);
            }
            DialogAction::DeleteNamedSession(file) => {
                self.commit_named_session_delete(window_id, &file);
            }
            // Vive na janela de configurações, que a resolve sozinha: um
            // diálogo de `WindowState` nunca o carrega.
            DialogAction::SettingsPending
            | DialogAction::DeleteProfile(_)
            | DialogAction::RevokeDevice(_)
            | DialogAction::RecreateIdentity
            | DialogAction::PairDevice(_) => {}
            // Aviso que só informa: fechar é tudo.
            DialogAction::Notice => {}
            // Dispensar o aviso do código de saída: o painel morto sai.
            DialogAction::CloseExited(tab_id, pane_id) => {
                self.close_exited_pane(window_id, tab_id, pane_id, event_loop);
            }
            // "Reconectar agora" do aviso de reconexão (ADR-0076 §5).
            DialogAction::ReconnectNow(tab_id, pane_id) => {
                self.ssh_reconnect_pane((window_id, tab_id, pane_id), Instant::now());
            }
            // "Conectar" do aviso de um painel SSH restaurado (RF-20.33).
            DialogAction::ConnectDormant(tab_id, pane_id) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.connect_dormant_pane(
                        tab_id,
                        pane_id,
                        &self.config,
                        &self.startup_directory,
                        Instant::now(),
                    );
                    state.window.request_redraw();
                }
            }
            // RF-24.21 (ADR-0095 §7): "Encerrar" do gerenciador de tarefas.
            // O pedido vai à thread de medição, que confere a identidade do
            // processo; nada a mostrar se ele já tinha morrido (RF-24.23).
            DialogAction::EndProcess {
                tab,
                pane,
                pid,
                start_time,
            } => self.end_process_confirmed(window_id, tab, pane, pid, start_time),
            // "Copiar trecho" do convite de integração de shell.
            DialogAction::ShellInviteCopy(snippet) => clipboard::copy(&snippet),
            // "Não mostrar mais" (RF-3.1, ADR-0039 §4): a dispensa definitiva.
            DialogAction::ShellInviteDismiss => {
                self.shell_integration_dismissed = true;
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.mark_session_dirty();
                }
            }
            // RF-20.16: "Confiar e conectar". O backend grava a linha no
            // `known_hosts` e segue; é a única saída que confia (as outras,
            // `dismiss_dialog`, respondem `Cancel`).
            DialogAction::HostKey(tab_id, pane_id, prompt_id) => {
                if let Some(state) = self.windows.get(&window_id) {
                    if let Some(runtime) = state.panes.get(&(tab_id, pane_id)) {
                        runtime.terminal.answer(prompt_id, Answer::Confirm);
                    }
                    state.window.request_redraw();
                }
            }
            // RF-20.12: "Conectar". O texto do campo sai por movimento para o
            // `Secret`, que atravessa `porecatu-term` até a tarefa SSH sem ser
            // guardado; o campo fica vazio e cai com o diálogo.
            DialogAction::Secret(tab_id, pane_id, prompt_id) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    let field = state.secret_field.take();
                    let remember = state
                        .dialog
                        .take()
                        .and_then(|dialog| dialog.secret)
                        .is_some_and(|facts| facts.remember && facts.vault_available);
                    if let Some(runtime) = state.panes.get(&(tab_id, pane_id)) {
                        let answer = match field {
                            Some(mut field) => Answer::Secret {
                                value: field.take(),
                                remember,
                            },
                            None => Answer::Cancel,
                        };
                        runtime.terminal.answer(prompt_id, answer);
                    }
                    state.window.request_redraw();
                }
            }
        }
    }

    /// Executa um item do menu de contexto de aba (RF-1.1, RF-1.2, RF-2.20).
    /// `menu` (não só `tab`) porque `MoveToGroup` precisa do `anchor` do
    /// menu que o abriu -- o popover de destino nasce no mesmo ponto, sem
    /// virar submenu (ADR-0023 §4).
    fn run_menu_action(
        &mut self,
        window_id: WindowId,
        menu: ContextMenu,
        action: MenuAction,
        event_loop: &ActiveEventLoop,
    ) {
        let tab = menu.tab;
        match action {
            MenuAction::NewTab => {
                if let (Some(state), Some(gpu)) =
                    (self.windows.get_mut(&window_id), self.gpu.as_mut())
                {
                    state.action_new_tab_revealing(
                        gpu,
                        self.cell_metrics,
                        &self.proxy,
                        &self.startup_directory,
                        Instant::now(),
                        &self.style,
                        &self.term_params,
                        &self.config,
                        &self.config.project_file,
                    );
                    state.window.request_redraw();
                }
            }
            // ADR-0087 §6: o gesto é o mesmo de `tab.toggle_pin`, sobre a
            // aba **clicada** (não a ativa).
            MenuAction::Pin => {
                self.pin_tab_gesture(window_id, tab, None);
            }
            MenuAction::Unpin => {
                if self.unpin_tab_gesture(window_id, tab, UnpinTarget::TrackStart) {
                    self.reveal_active_tab(window_id);
                }
            }
            MenuAction::RenameTab => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.start_rename(tab);
                    state.window.request_redraw();
                }
            }
            MenuAction::CloseTab => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    match state.close_tab_via_button(
                        tab,
                        self.config.general.confirm_close_with_process,
                        &self.catalog,
                    ) {
                        Some(TabCloseOutcome::Dialog(dialog)) => {
                            state.dialog = Some(dialog);
                            state.window.request_redraw();
                        }
                        // Pedido do usuário: fechar a última aba (sem
                        // grupo, sem solta) pelo menu de contexto fecha a
                        // janela sozinha, mesmo caminho do atalho e do
                        // botão de fechar.
                        Some(TabCloseOutcome::Closed { window_empty: true }) => {
                            self.close_window_unconditionally(window_id, event_loop);
                        }
                        _ => {
                            state.window.request_redraw();
                        }
                    }
                }
            }
            MenuAction::MoveToGroup => {
                // RF-21.12: o item vem esmaecido numa fixada, e o popover
                // não abre (ela não pertence a grupo).
                if let Some(state) = self
                    .windows
                    .get_mut(&window_id)
                    .filter(|state| !state.workspace.is_pinned(tab))
                {
                    let current_group = state.workspace.group_of_tab(tab);
                    let targets: Vec<GroupId> = state
                        .workspace
                        .groups()
                        .iter()
                        .filter(|g| g.is_explicit() && Some(g.id()) != current_group)
                        .map(|g| g.id())
                        .collect();
                    state.close_all_popovers();
                    state.move_to_group = Some(MoveToGroupPopover::new(tab, menu.anchor, targets));
                    state.window.request_redraw();
                }
            }
            // PRD-022 RF-22.20, decision 2: the whole selection when the clicked
            // tab is part of it, else only the clicked tab (as pinned when it
            // is). Hangs from the point of the menu that opened it.
            MenuAction::MoveToWindow => {
                let payload = self.windows.get(&window_id).and_then(|state| {
                    move_to_window::tab_move_payload(&state.workspace, &state.selection, Some(tab))
                });
                if let Some(payload) = payload {
                    self.open_move_to_window(window_id, payload, menu.anchor);
                }
            }
            // ADR-0075 §8: o painel focado da aba do menu.
            MenuAction::Reconnect => {
                let pane = self
                    .windows
                    .get(&window_id)
                    .and_then(|state| state.workspace.tab(tab))
                    .map(|t| t.panes().focused_id());
                if let Some(pane) = pane {
                    self.ssh_reconnect_pane((window_id, tab, pane), Instant::now());
                }
            }
        }
    }

    /// Espelha `run_menu_action`, para o menu de contexto do terminal
    /// (RF-11.14 a RF-11.16). Copiar/colar/selecionar tudo/buscar chamam
    /// exatamente as mesmas funções que a tecla usa (`input::
    /// clipboard_copy`/`clipboard_paste`, `Terminal::select_all`,
    /// `Action::SearchOpen`'s dispatch) -- tecla e menu não podem divergir
    /// (lição da F3, ADR-0042 §10). Abrir/copiar link reusam a mesma
    /// célula do clique que abriu o menu (`menu.anchor`), não a posição
    /// corrente do cursor -- o menu pode ter sido navegado por teclado.
    fn run_terminal_menu_action(
        &mut self,
        window_id: WindowId,
        menu: TerminalContextMenu,
        action: TerminalMenuAction,
    ) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        // RF-6.21: as ações do menu miram o painel que estava sob o
        // cursor quando o menu abriu (`menu.anchor`), não o focado -- o
        // menu de contexto é gesto de mouse.
        let Some((tab, pane, pane_rect)) = state.pane_and_rect_at(&self.style, menu.anchor) else {
            return;
        };
        let Some(runtime) = state.panes.get(&(tab, pane)) else {
            return;
        };
        match action {
            TerminalMenuAction::Copy => input::clipboard_copy(&runtime.terminal),
            TerminalMenuAction::Paste => {
                let modes = runtime.terminal.modes();
                input::clipboard_paste(&runtime.terminal, &modes);
            }
            TerminalMenuAction::SelectAll => runtime.terminal.select_all(),
            TerminalMenuAction::OpenSearch => {
                runtime.terminal.clear_selection();
                if state.search.as_ref().map(|s| (s.tab(), s.pane())) != Some((menu.tab, pane)) {
                    state.search = Some(SearchBarState::new(menu.tab, pane));
                }
            }
            TerminalMenuAction::OpenLink | TerminalMenuAction::CopyLink => {
                let content = paint::pane_content_rect(pane_rect, &self.style);
                let (content_x, content_y) =
                    input::logical_point_in_content(menu.anchor, (content.x, content.y));
                let cell = input::cell_at(
                    content_x,
                    content_y,
                    self.cell_metrics,
                    runtime.snapshot.rows.max(MIN_GRID),
                    runtime.snapshot.cols.max(MIN_GRID),
                );
                let uri =
                    hyperlink::uri_at(&runtime.snapshot, cell.row, cell.col).map(str::to_string);
                if let Some(uri) = uri {
                    if action == TerminalMenuAction::CopyLink {
                        clipboard::copy(&uri);
                    } else {
                        let outcome = hyperlink::open_hyperlink(&uri);
                        state.report_link_outcome(outcome, &uri, Instant::now());
                    }
                }
            }
        }
        state.window.request_redraw();
    }

    /// RF-3.6: único ponto que decide se a sessão persiste -- o debounce
    /// e a gravação síncrona do exit consultam isto, nunca a config
    /// direto. RF-3.12/ADR-0040 §2: o modo de caminho posicional nunca
    /// grava, mesmo com `[session] enabled = true` -- os dois chamadores
    /// não mudaram.
    fn session_persistence_enabled(&self) -> bool {
        self.config.session.enabled && self.positional_directory.is_none()
    }

    /// RF-5.9: passos de zoom de sessão a gravar (ADR-0036 §1,
    /// `WindowV1::zoom_steps`) -- `font_zoom_px` guarda um tamanho
    /// absoluto, não uma contagem; `FONT_ZOOM_STEP_PX` é `1.0`, então a
    /// conversão é exata. Zoom é do processo inteiro hoje (dívida
    /// registrada em `font_zoom_px`), então o mesmo valor entra em toda
    /// janela do envelope.
    fn session_zoom_steps(&self) -> i32 {
        let base = self.config.terminal.font.size as f32;
        session_writer::zoom_px_to_steps(self.font_zoom_px, base, FONT_ZOOM_STEP_PX)
    }

    /// RF-3.1/RF-5.9/RF-5.21 (ADR-0036 §3, metade de restauração): tema e
    /// zoom de sessão são do processo (dívida registrada em
    /// `font_zoom_px`), mas o DTO é por janela -- toma a **primeira**
    /// janela do envelope como o estado do processo inteiro. Se duas
    /// janelas gravaram valores diferentes (usuário ciclou/zoomou uma sem
    /// tocar a outra antes de sair), a divergência não sobrevive à
    /// próxima gravação, que já grava as duas iguais -- aceito, é a
    /// mesma simplificação de `session_zoom_steps`. Chamado por
    /// `resumed`, **antes** de qualquer janela ser criada: `font_zoom_px`
    /// decide a métrica de célula que `create_window_with_attributes` usa
    /// para todas.
    fn apply_restored_session_state(&mut self, session: &porecatu_session::SessionFileV1) {
        self.shell_integration_dismissed = session.shell_integration_dismissed;
        let Some(first) = session.windows.first() else {
            return;
        };
        let base = self.config.terminal.font.size as f32;
        self.font_zoom_px = session_writer::steps_to_zoom_px(
            first.zoom_steps,
            base,
            FONT_ZOOM_STEP_PX,
            FONT_ZOOM_MIN_PX,
            FONT_ZOOM_MAX_PX,
        );
        // ADR-0031 §4: mesmo tratamento que o hot reload já dá a um tema
        // de sessão que sumiu -- zera e avisa, não aplica calado. O aviso
        // em si só tem onde aparecer depois que a primeira janela existir
        // (`resumed` o empilha ali, junto dos avisos de recuperação).
        let declared: Vec<&str> = self.config.themes.iter().map(|t| t.name.as_str()).collect();
        match session_writer::restore_theme(first.theme.as_deref(), &declared) {
            session_writer::RestoredTheme::Applied(theme) => self.session_theme = theme,
            session_writer::RestoredTheme::Vanished(name) => {
                self.vanished_restored_theme = Some(name);
            }
        }
        self.recompute_palettes();
    }

    /// Monta o envelope multi-janela (RF-3.17, metade de gravação) a
    /// partir das janelas dadas -- `self.windows.values()` no caminho
    /// comum (debounce), uma única janela no caminho de saída
    /// (`close_window_unconditionally`, que já a removeu do mapa).
    fn build_session_file<'a>(
        &self,
        windows: impl Iterator<Item = &'a WindowState>,
    ) -> porecatu_session::SessionFileV1 {
        let theme = self.session_theme.clone();
        let zoom_steps = self.session_zoom_steps();
        porecatu_session::SessionFileV1 {
            schema_version: porecatu_session::CURRENT_SCHEMA_VERSION,
            windows: windows
                .map(|state| {
                    let (geometry, monitor) = state.session_placement();
                    session_writer::window_v1(
                        &state.workspace,
                        geometry,
                        monitor,
                        theme.clone(),
                        zoom_steps,
                        self.active_pinned_position(state),
                        // RF-3.10/ADR-0038 §2, por painel (ADR-0053 §11):
                        // cada folha da árvore tem o PTY dela.
                        |tab_id, pane_id| {
                            state
                                .panes
                                .get(&(tab_id, pane_id))
                                .and_then(PaneRuntime::session_cwd_fallback)
                        },
                    )
                })
                .collect(),
            shell_integration_dismissed: self.shell_integration_dismissed,
            // ADR-0054 §1/§4: `session.json` automático não é sessão
            // nomeada -- os dois campos ficam `None` aqui, o mesmo que
            // "ausente" que a leitura de uma versão anterior já entendia.
            name: None,
            saved_at: None,
        }
    }

    /// Grava a sessão de verdade (debounce ou exit). RF-3.6: no-op se
    /// desligado. Falha de I/O nunca propaga -- no máximo `eprintln!`,
    /// nunca trava a saída nem abre diálogo (não há janela garantida
    /// nesse ponto no caminho de exit).
    fn write_session_now<'a>(&self, windows: impl Iterator<Item = &'a WindowState>) {
        if !self.session_persistence_enabled() {
            return;
        }
        let file = self.build_session_file(windows);
        if let Err(err) = porecatu_session::save(&file) {
            eprintln!("porecatu: falha ao gravar sessão: {err}");
        }
    }

    /// Agenda o próximo despertar via `ControlFlow::WaitUntil` -- o
    /// temporizador da informação (ADR-0014), o atraso do tooltip
    /// (ADR-0019), o relógio de animação (ADR-0022) e o debounce de
    /// gravação de sessão (RF-3.3) marcam sujeira, não rodam loop nenhum:
    /// quando não há nada pendente em nenhuma janela, o event loop dorme
    /// de verdade (`ControlFlow::Wait`).
    fn schedule_next_wake(&mut self, event_loop: &ActiveEventLoop) {
        // PRD-025 RF-25.12: the connected-devices button of every window
        // follows `RemoteState::clients`. Before the access trees, which carry
        // its node. A no-op when nothing changed.
        self.sync_connected_devices();
        // ADR-0043 §3: "a atualização acontece na volta do event loop que
        // mudou o estado -- no mesmo ponto único onde `schedule_next_wake`
        // já drena o que sujou". Nunca dentro do caminho de render, nunca
        // pede frame -- `refresh_all_access_trees` só monta e entrega
        // dados, ver o comentário de `WindowState::refresh_access_tree`.
        self.refresh_all_access_trees();
        // ADR-0051 §5: a nota de `.porecatu` não autorizado não tem
        // critério de tempo -- ao contrário do comando pendente do
        // `check_project_commands` (que precisa do `Instant` de
        // `tick_all`), ela só precisa do primeiro passo do event loop
        // depois do spawn. Drenar aqui, e não em `tick_all`, evita que a
        // nota só apareça por coincidência com outro temporizador (sessão,
        // convite de shell) já agendado -- ela é chamada aqui sempre,
        // reagendado ou não.
        self.check_project_file_notice();
        let now = Instant::now();
        // RF-3.2: qualquer janela suja (re)agenda o debounce único do
        // processo -- RF-3.17, um arquivo para todas. Drenado aqui, não
        // no ponto de origem, porque é aqui que `Instant::now()` e
        // `config.session.save_debounce_ms` já estão à mão (a regra do
        // projeto: quem chama `Instant::now()` é `lib.rs`, nunca o
        // estado).
        if self.session_persistence_enabled() && self.windows.values().any(|w| w.session_dirty) {
            for state in self.windows.values_mut() {
                state.session_dirty = false;
            }
            let debounce = Duration::from_millis(self.config.session.save_debounce_ms);
            self.session.mark_dirty(now, debounce);
        }
        // PRD-013/ADR-0052 §5/§10: descoberta e disparo rodam aqui, não em
        // `tick_all` -- mesma lição da nota de `.porecatu` não autorizado
        // (CLAUDE.md, descobertas pós-F6): um pendente sem prazo próprio só
        // acontece por coincidência com outro temporizador. Com o mapa
        // ainda vazio no início da execução, nenhum outro prazo garante
        // que `tick_all` rode a tempo de descobrir o primeiro repositório.
        self.check_git_remote_queries(now);
        // RF-24.26: the adjusted-period notice, like the Git interval one,
        // does not wait for the manager to be opened.
        self.check_task_manager_history_notice(now);
        // ADR-0098 §2: `background_monitoring` keeps the sampling clock
        // running with every manager closed, from the startup and from the
        // reload that turns it on.
        self.sync_task_manager_sampler(now);
        self.check_profile_detection();
        self.open_ready_prompts();
        // ADR-0076 §2: as tentativas de reconexão cujo prazo venceu começam
        // aqui, e o próximo prazo entra no `WaitUntil` logo abaixo.
        self.poll_reconnects(now);
        if !self.reconnects.is_empty() {
            // A reconnection cycle changes the state of its panes
            // (`Reconnecting`, `Disconnected`) with no window or user event.
            self.remote.mark_tree_dirty();
        }
        // PRD-025 (ADR-0104 section 4, ADR-0105 sections 2 and 6): turns the
        // host on and off by `[remote]`, and sends the theme, the profiles and
        // the tree when due. Nothing of `porecatu-remote` runs with the
        // feature off (RNF-25.1).
        self.sync_remote(now);
        // The gestures of the settings screen (show or cancel the QR, revoke,
        // answer a pairing request, a request that timed out) go to the host.
        self.service_remote_requests();
        let next = self
            .windows
            .values()
            .filter_map(|w| w.next_wake(now))
            .chain(self.settings.as_ref().and_then(SettingsWindow::next_wake))
            .chain(self.session.next_deadline())
            .chain(self.shell_integration_invite_deadline())
            .chain(self.project_command_deadline())
            .chain(self.git_next_deadline(now))
            .chain(self.reconnect_deadline())
            .chain(self.clock_deadline(now))
            .chain(self.git_spinner_deadline(now))
            // ADR-0093 §4: the sampling clock is the UI's, a `WaitUntil`.
            .chain(self.task_manager_next_sample)
            // ADR-0105 section 2: the 4-per-second ceiling of the tree.
            .chain(self.remote.tree_deadline(now))
            // ADR-0105 section 3: the 30-per-second ceiling of the grid
            // mirror, only while a subscribed pane is dirty or a scrollback
            // request waits.
            .chain(self.remote.mirror_deadline(now))
            // ADR-0107 section 3: the 60 s of a `confirm-request`.
            .chain(self.remote.confirmations.deadline())
            .min();
        match next {
            Some(deadline) => event_loop.set_control_flow(ControlFlow::WaitUntil(deadline)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }

    /// Próxima virada de minuto, enquanto alguma janela mostra o relógio da
    /// barra de status (tela cheia com a barra ligada). `WaitUntil`, nunca
    /// thread nem loop de render; sem janela nessa condição, `None` e o event
    /// loop dorme. `tick_all` repinta a janela quando o prazo vence.
    fn clock_deadline(&self, now: Instant) -> Option<Instant> {
        (status_bar::height(&self.style) > 0.0
            && self.windows.values().any(WindowState::shows_clock))
        .then(|| now + status_bar::until_next_minute())
    }

    /// Algum `pull` está rodando (ADR-0101).
    fn git_integrating(&self) -> bool {
        self.git_remotes
            .values()
            .any(|entry| entry.state == git::QueryState::Integrating)
    }

    /// Próximo quadro do arco "Atualizando repositório" (ADR-0101): só
    /// enquanto um `pull` roda, a barra de status existe e as animações
    /// estão ligadas -- limitado pelo timeout de 20 s do `pull`. `WaitUntil`,
    /// nunca thread nem loop de render. Com `animations = false` o arco
    /// aparece parado.
    fn git_spinner_deadline(&self, now: Instant) -> Option<Instant> {
        (self.config.appearance.window.animations
            && status_bar::height(&self.style) > 0.0
            && self.git_integrating())
        .then(|| now + status_bar::SPINNER_FRAME_INTERVAL)
    }

    /// PRD-013/ADR-0052 §1/§5: descobre o repositório da aba ativa de cada
    /// janela (deduplicado -- RF-13.6), e dispara uma consulta por
    /// repositório cuja hora chegou. Chamada de `schedule_next_wake`, a
    /// cada volta do event loop -- não de `tick_all`, que só roda quando
    /// um prazo vence: com o mapa vazio no início da execução, nenhum
    /// outro prazo garante que `tick_all` rode a tempo de descobrir o
    /// primeiro repositório (mesma lição da nota de `.porecatu` não
    /// autorizado, CLAUDE.md).
    fn check_git_remote_queries(&mut self, now: Instant) {
        if self.git_disabled {
            return;
        }
        let effective = git::effective_poll_interval(self.config.git.remote_poll_interval_secs);
        if effective.raised_to_floor && !self.git_poll_interval_warned {
            self.git_poll_interval_warned = true;
            for state in self.windows.values_mut() {
                state.warnings.push(
                    Severity::Info,
                    msg::notice::git_interval_adjusted::title(&self.catalog),
                    msg::notice::git_interval_adjusted::body(
                        &self.catalog,
                        "[git] remote_poll_interval_secs",
                        git::MIN_POLL_INTERVAL_SECS,
                    ),
                    now,
                );
                state.window.request_redraw();
            }
        }
        // RF-13.2: `0` desliga o recurso inteiro -- nenhum processo,
        // nenhum prazo, nem esta descoberta.
        let Some(interval) = effective.interval else {
            return;
        };

        // RF-13.1/RF-13.6: repositório da aba ativa de cada janela,
        // deduplicado -- duas janelas no mesmo projeto produzem uma
        // consulta só.
        let mut targets: Vec<(PathBuf, String)> = Vec::new();
        for state in self.windows.values() {
            let Some(tab_id) = state.workspace.active_tab() else {
                continue;
            };
            let tab = state.workspace.tab(tab_id);
            let runtime = state.pane_runtime(tab_id);
            let cwd = tab
                .and_then(|t| t.cwd())
                .map(PathBuf::from)
                .or_else(|| runtime.and_then(|rt| rt.spawn_cwd.clone()));
            let Some(cwd) = cwd else {
                continue;
            };
            let mut git = state.git.borrow_mut();
            // ADR-0052 §7: `HEAD` destacado nem consulta nem indicador --
            // só uma branch de verdade segue um upstream.
            let branch = match git.head(Some(&cwd)) {
                Some(git::Head::Branch(name)) => name.clone(),
                _ => continue,
            };
            let Some(repo) = git.repo_root(Some(&cwd)).map(Path::to_path_buf) else {
                continue;
            };
            drop(git);
            if !targets.iter().any(|(r, _)| r == &repo) {
                targets.push((repo, branch));
            }
        }

        for (repo, branch) in targets {
            let entry = self
                .git_remotes
                .entry(repo.clone())
                .or_insert_with(|| git::RemoteEntry {
                    last_queried_at: Some(now),
                    ..Default::default()
                });
            // RF-13.10: branch mudou desde a última consulta -- a
            // contagem velha não pertence a ela. Reinicia como se o
            // repositório fosse visto agora, com o mesmo adiamento da
            // primeira consulta (RF-13.5).
            if let Some(tracked) = &entry.branch
                && tracked != &branch
            {
                *entry = git::RemoteEntry {
                    last_queried_at: Some(now),
                    ..Default::default()
                };
            }
            if !git::is_time_to_query(entry.state, entry.last_queried_at, now, interval) {
                continue;
            }
            entry.state = git::QueryState::InFlight;
            entry.last_queried_at = Some(now);
            entry.branch = Some(branch.clone());
            let proxy = self.proxy.clone();
            git::spawn_query(repo, branch, move |result| {
                let _ = proxy.send_event(Wakeup::GitQueryResult(result));
            });
        }
    }

    /// ADR-0070 §5: the first time a profile menu is open in the process, with
    /// `detect = true`, starts the detection thread. Checked from
    /// `about_to_wait`, so every way of opening the menu (click, key) is
    /// covered by one place; never again afterwards, whatever the outcome.
    /// ADR-0075 §4: abre, em cada janela, o diálogo da pergunta pendente cujo
    /// painel acabou de ficar à vista. Barato quando nada está pendente.
    fn open_ready_prompts(&mut self) {
        for state in self.windows.values_mut() {
            state.open_ready_prompt(&self.catalog);
            state.open_ready_notice();
        }
    }

    fn check_profile_detection(&mut self) {
        let menu_open = self.windows.values().any(|w| w.profile_menu.is_some());
        if !profile_detect::detection_due(
            self.profile_detection_started,
            self.config.profiles.detect,
            menu_open,
        ) {
            return;
        }
        self.profile_detection_started = true;
        let proxy = self.proxy.clone();
        profile_detect::spawn(move |found| {
            let _ = proxy.send_event(Wakeup::ProfilesDetected(found));
        });
    }

    /// Keeps the detection result for the process and rebuilds the rows of any
    /// open menu, which keeps its highlight on the same profile.
    fn apply_detected_profiles(&mut self, found: Vec<profile_detect::DetectedProfile>) {
        self.detected_profiles = found;
        // PRD-025: the profile list of the phone follows the menu's.
        self.remote.mark_appearance_dirty();
        for state in self.windows.values_mut() {
            let Some(menu) = state.profile_menu.as_mut() else {
                continue;
            };
            let rows = profile_menu::profile_menu_rows(
                &self.config,
                &self.catalog,
                &self.keymap,
                &self.detected_profiles,
            );
            let width = match &mut self.gpu {
                Some(gpu) => overlay::profile_menu_width(&rows, &self.config, gpu.text_measurer()),
                None => menu.width,
            };
            menu.replace_rows(rows, width);
            state.window.request_redraw();
        }
    }

    /// Próximo instante em que alguma entrada do mapa precisa ser
    /// reavaliada -- `None` com o recurso desligado (RF-13.2: nenhum
    /// prazo entra na conta) ou sem nada pendente. Fina camada sobre
    /// `git::next_query_deadline`, pura e testável sem `App`/GPU/janela
    /// -- é ela que prova o item 2 do critério do ADR-0052 §1. `&self`:
    /// o disparo em si já aconteceu em `check_git_remote_queries`, no
    /// mesmo `schedule_next_wake`.
    fn git_next_deadline(&self, now: Instant) -> Option<Instant> {
        if self.git_disabled {
            return None;
        }
        let interval =
            git::effective_poll_interval(self.config.git.remote_poll_interval_secs).interval;
        git::next_query_deadline(interval, self.git_remotes.values(), now)
    }

    /// Aplica o resultado de uma consulta (ADR-0052 §3): guarda no mapa
    /// se ainda pertence à branch atual do repositório, descarta senão.
    /// Nunca é um comando pra mostrar algo -- quem decide o que a barra
    /// exibe é `status_bar_content`, a cada quadro.
    fn apply_git_query_result(&mut self, result: git::RemoteQueryResult) {
        let current = git::current_branch(&result.repo);
        if git::incoming_result_decision(&result.branch, current.as_deref())
            == git::IncomingResultDecision::Discard
        {
            return;
        }
        let now = Instant::now();
        let Some(entry) = self.git_remotes.get_mut(&result.repo) else {
            return;
        };
        entry.branch = Some(result.branch);
        match result.outcome {
            git::RemoteQueryOutcome::Counted { behind, ahead } => {
                let changed = entry.counts != Some((behind, ahead));
                entry.state = git::QueryState::Idle;
                entry.counts = Some((behind, ahead));
                // ADR-0052 §1/§3: a consulta marca sujeira só quando a
                // contagem muda -- o caso comum ("nada novo") não desenha
                // quadro nenhum.
                if changed {
                    for state in self.windows.values_mut() {
                        state.window.request_redraw();
                    }
                }
            }
            git::RemoteQueryOutcome::NoUpstream => {
                entry.state = git::QueryState::NoUpstream;
                entry.counts = None;
            }
            git::RemoteQueryOutcome::Shallow => {
                entry.state = git::QueryState::Shallow;
                entry.counts = None;
            }
            git::RemoteQueryOutcome::Failed(failure) => {
                let attempt = match entry.state {
                    git::QueryState::Failed { attempt } => attempt + 1,
                    _ => 1,
                };
                entry.state = git::QueryState::Failed { attempt };
                // ADR-0052, tabela de riscos: "falha não repinta a barra
                // nem gera aviso repetido" -- a contagem antiga (se
                // houver) continua na tela, porque uma falha transitória
                // não é motivo para escondê-la.
                if failure == git::QueryFailure::GitMissing && !self.git_disabled {
                    self.git_disabled = true;
                    for state in self.windows.values_mut() {
                        state.warnings.push(
                            Severity::Info,
                            msg::notice::git_missing::title(&self.catalog),
                            msg::notice::git_missing::body(&self.catalog),
                            now,
                        );
                        state.window.request_redraw();
                    }
                }
            }
        }
    }

    /// RF-13.12: clique no indicador integra por fast-forward, em segundo
    /// plano -- nunca no clique em si (RF-13.13). Reconfirma no instante do
    /// clique que o repositório ainda é clicável (o `hit_test` já filtrou
    /// contra o layout do último quadro, mas branch e estado podem ter
    /// mudado entre um frame e o clique): a mesma decisão pura do RF-13.9,
    /// [`git::can_integrate`], mais o estado de voo, sem reimplementar
    /// nenhuma das duas no meio do tratamento de clique.
    fn attempt_git_integration(&mut self, window_id: WindowId) {
        let Some(state) = self.windows.get(&window_id) else {
            return;
        };
        let Some(tab_id) = state.workspace.active_tab() else {
            return;
        };
        let tab = state.workspace.tab(tab_id);
        let runtime = state.pane_runtime(tab_id);
        let cwd = tab
            .and_then(|t| t.cwd())
            .map(PathBuf::from)
            .or_else(|| runtime.and_then(|rt| rt.spawn_cwd.clone()));
        let Some(cwd) = cwd else {
            return;
        };
        let mut git = state.git.borrow_mut();
        let branch = match git.head(Some(&cwd)) {
            Some(git::Head::Branch(name)) => name.clone(),
            _ => return,
        };
        let Some(repo) = git.repo_root(Some(&cwd)).map(Path::to_path_buf) else {
            return;
        };
        drop(git);

        let Some(entry) = self.git_remotes.get_mut(&repo) else {
            return;
        };
        let clickable = entry.branch.as_deref() == Some(branch.as_str())
            && entry.state == git::QueryState::Idle
            && entry
                .counts
                .is_some_and(|(behind, ahead)| behind > 0 && git::can_integrate(ahead));
        if !clickable {
            return;
        }
        // `Integrating` (ADR-0101) barra o segundo clique (RF-13.11) e uma
        // consulta periódica concorrente no mesmo repositório enquanto o
        // `pull` roda, e é o que a barra de status lê para mostrar
        // "Atualizando repositório".
        entry.state = git::QueryState::Integrating;
        // O arco começa na fase 0 quando é o primeiro pull em andamento.
        if self
            .git_remotes
            .values()
            .filter(|e| e.state == git::QueryState::Integrating)
            .nth(1)
            .is_none()
        {
            self.git_spinner_epoch = Instant::now();
        }
        let proxy = self.proxy.clone();
        git::spawn_integration(repo, move |result| {
            let _ = proxy.send_event(Wakeup::GitIntegrationResult(result));
        });
    }

    /// Aplica o resultado de uma integração (RF-13.14/RF-13.15, ADR-0052
    /// §7.1): sempre um aviso do app, nunca escrito no grid. Sucesso limpa
    /// a contagem -- depois de um `pull --ff-only` bem sucedido a branch
    /// está em dia com o que se sabia do remoto, e é isso que faz o
    /// indicador sumir sem precisar de uma consulta nova para confirmar.
    /// Falha não toca `counts`: a integração foi recusada **sem alterar
    /// nada** (RF-13.9/RF-13.12 via `--ff-only`), então o número antigo
    /// continua verdadeiro.
    fn apply_git_integration_result(&mut self, result: git::RemoteIntegrationResult) {
        let now = Instant::now();
        if let Some(entry) = self.git_remotes.get_mut(&result.repo) {
            entry.state = git::QueryState::Idle;
            if matches!(result.outcome, git::IntegrationOutcome::Success) {
                entry.counts = None;
            }
        }
        let catalog = &self.catalog;
        let (severity, title, body) = match result.outcome {
            git::IntegrationOutcome::Success => (
                Severity::Info,
                msg::notice::git_integration_ok::title(catalog),
                msg::notice::git_integration_ok::body(catalog),
            ),
            git::IntegrationOutcome::Failed(failure) => {
                // A mensagem do `git` que recusou entra como chegou; os
                // outros três motivos são frases do catálogo.
                let body = match failure {
                    git::IntegrationFailure::GitMissing => {
                        msg::notice::git_integration_failed::missing(catalog)
                    }
                    git::IntegrationFailure::TimedOut => {
                        msg::notice::git_integration_failed::timed_out(catalog)
                    }
                    git::IntegrationFailure::Refused { detail } => detail,
                    git::IntegrationFailure::NoDetail => {
                        msg::notice::git_integration_failed::no_detail(catalog)
                    }
                };
                (
                    Severity::Error,
                    msg::notice::git_integration_failed::title(catalog),
                    body,
                )
            }
        };
        for state in self.windows.values_mut() {
            state
                .warnings
                .push(severity, title.clone(), body.clone(), now);
            state.window.request_redraw();
        }
    }

    /// Chamado uma vez por volta do event loop (ver `schedule_next_wake`),
    /// para toda janela -- não só a que mudou, porque esta função não sabe
    /// (nem precisa saber) qual mudou: `update_if_active` já filtra pra
    /// zero custo sem cliente de acessibilidade conectado naquela janela
    /// específica. Sem `self.gpu` (nunca deveria acontecer depois da
    /// primeira janela), não há `TextMeasurer` pra montar nada -- sai
    /// cedo.
    fn refresh_all_access_trees(&mut self) {
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let measurer = gpu.text_measurer();
        let style = &self.style;
        let home = self.startup_directory.as_deref();
        let git_remotes = &self.git_remotes;
        let catalog = &self.catalog;
        let language = &self.language_tag;
        let background = self.config.task_manager.background_monitoring;
        for state in self.windows.values_mut() {
            state.refresh_access_tree(
                style,
                home,
                measurer,
                git_remotes,
                catalog,
                language,
                background,
            );
        }
        self.refresh_settings_access_tree();
    }

    /// A árvore da janela de configurações, no mesmo ponto único das de
    /// terminal (ADR-0043 §3). Usa o idioma do catálogo em uso e as métricas
    /// de item de menu que a guia herda (ADR-0060 §2).
    fn refresh_settings_access_tree(&mut self) {
        let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) else {
            return;
        };
        let env = settings::Env {
            style: &self.style,
            config: &self.config,
        };
        settings.set_session_theme(self.session_theme.as_deref());
        settings.refresh_access_tree(env, gpu.text_measurer(), &self.language_tag);
        self.refresh_profile_editor_access_tree();
    }

    /// A árvore da janela do editor de perfil (ADR-0080 §8), no mesmo ponto
    /// único das outras (ADR-0043 §3).
    fn refresh_profile_editor_access_tree(&mut self) {
        let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) else {
            return;
        };
        let env = settings::Env {
            style: &self.style,
            config: &self.config,
        };
        let language = &self.language_tag;
        settings.with_profile_editor(|editor, draft| {
            editor.refresh_access_tree(env, gpu.text_measurer(), language, draft);
        });
    }

    /// RF-3.1 (ADR-0039 §2), gatilho temporal do Windows: mais próxima
    /// entre as abas ainda sem OSC 7 **e já com primeira saída** de
    /// `first_output_at + WINDOWS_SHELL_INTEGRATION_INVITE_INTERVAL` --
    /// aba sem `first_output_at` ainda (shell não desenhou nada) não
    /// entra na conta, então não agenda despertar nenhum por ela até que
    /// produza saída. `None` fora do Windows (lá o gatilho é o fallback
    /// do ADR-0038, consultado só na gravação -- ver
    /// `check_shell_integration_fallback_trigger`), quando não há
    /// nenhuma aba com saída ainda, ou quando o convite já foi
    /// escolhido/dispensado/desligado -- não há por que a janela
    /// continuar despertando por isto depois disso.
    #[cfg(windows)]
    fn shell_integration_invite_deadline(&self) -> Option<Instant> {
        if self.shell_integration_dismissed
            || self.shell_integration_invite_claimed
            || !self.config.session.suggest_shell_integration
        {
            return None;
        }
        self.windows
            .values()
            .flat_map(|w| w.panes.values())
            .filter(|rt| !rt.received_osc7)
            .filter_map(|rt| rt.first_output_at)
            .map(|first_output_at| first_output_at + WINDOWS_SHELL_INTEGRATION_INVITE_INTERVAL)
            .min()
    }

    #[cfg(not(windows))]
    fn shell_integration_invite_deadline(&self) -> Option<Instant> {
        None
    }

    /// Roda o `tick` (expira avisos, promove tooltip pendente, avança/
    /// remove animação) em todas as janelas e redesenha as que mudaram --
    /// ou que têm animação em curso, já que ela precisa de um frame por
    /// intervalo enquanto ativa (ADR-0022). Também dispara a gravação de
    /// sessão debounçada (RF-3.3), se o período de silêncio terminou.
    fn tick_all(&mut self) {
        let now = Instant::now();
        // ADR-0101: o prazo de `git_spinner_deadline` acorda o loop e este é
        // o repinte do arco.
        let spinning = self.git_spinner_deadline(now).is_some();
        for state in self.windows.values_mut() {
            let had_warnings = !state.warnings.is_empty();
            let had_tooltip = state.hover.visible().is_some();
            let was_animating = !state.animations.is_empty();
            state.tick(now);
            let blinked = state.cursor_blink.tick(now);
            if was_animating
                || blinked
                // O relógio da barra muda a cada minuto: o prazo de
                // `clock_deadline` acorda o loop e este é o repinte.
                || (status_bar::height(&self.style) > 0.0 && state.shows_clock())
                || spinning
                // The age in the rows of the connected-devices popover.
                || state.devices_popover.is_some()
                || had_warnings != !state.warnings.is_empty()
                || had_tooltip != state.hover.visible().is_some()
            {
                state.window.request_redraw();
            }
        }
        if let Some(settings) = &mut self.settings {
            settings.tick(now);
        }
        self.check_shell_integration_invite_timeout(now);
        self.check_project_commands(now);
        // ADR-0093 §4: the sampling deadline, like the other deadlines.
        self.task_manager_tick(now);
        if self.session.ready(now) {
            // RF-3.1 (ADR-0038 §5, ADR-0039 §2): fora do Windows, o
            // gatilho do convite é o mesmo sinal que decide consultar o
            // fallback -- roda só aqui, no momento da gravação, nunca por
            // frame. Antes de montar o arquivo: se o convite disparar, a
            // nota já entra no grid antes de `write_session_now` ler as
            // abas, mas a gravação em si não depende da nota (o campo é
            // `self.shell_integration_dismissed`, não o texto do grid).
            self.check_shell_integration_fallback_trigger();
            self.write_session_now(self.windows.values());
        }
    }

    /// ADR-0051 §6: mais próximo `Instant` em que uma aba com comando
    /// pendente precisa ser reavaliada -- o silêncio ainda por cumprir
    /// (`last_output_at + PROJECT_COMMAND_QUIET`) ou o teto de segurança,
    /// o que vier primeiro. Sem isto o event loop dorme e nem o silêncio
    /// nem o teto são notados (`schedule_next_wake` encadeia isto igual
    /// aos outros prazos do processo).
    fn project_command_deadline(&self) -> Option<Instant> {
        self.windows
            .values()
            .flat_map(|w| w.panes.values())
            .filter_map(|rt| rt.pending_project_command.as_ref())
            .map(|pending| match pending.last_output_at {
                Some(last) => (last + PROJECT_COMMAND_QUIET).min(pending.give_up_at),
                None => pending.give_up_at,
            })
            .min()
    }

    /// ADR-0051 §6: percorre as abas com comando pendente e aplica
    /// `project_command_timing` -- `WriteNow` escreve e limpa o pendente
    /// (RF-12.9, "uma vez por aba"); `GiveUp` só descarta, sem avisar nada
    /// (o script não rodou por uma heurística de prontidão, e um aviso
    /// aqui seria ruído sobre ela).
    fn check_project_commands(&mut self, now: Instant) {
        for state in self.windows.values_mut() {
            for runtime in state.panes.values_mut() {
                let Some(pending) = runtime.pending_project_command.as_ref() else {
                    continue;
                };
                let alt_screen_active = runtime.terminal.modes().alt_screen;
                let timing = project_command_timing(pending, now, alt_screen_active);
                if timing == ProjectCommandTiming::Wait {
                    continue;
                }
                if timing == ProjectCommandTiming::WriteNow {
                    let bytes = project_command_bytes(&pending.command);
                    runtime.terminal.write(bytes);
                }
                runtime.pending_project_command = None;
            }
        }
    }

    /// ADR-0051 §5 (RF-12.6): acha a primeira aba com `pending_project_notice`
    /// e escreve a nota, se a execução ainda não escreveu nenhuma -- e limpa
    /// o pendente de **todas** as abas de qualquer jeito, tenha escrito ou
    /// não, para não deixar pendência acumulada depois que a chance de
    /// mostrar a nota já passou. `let Self { .. } = self` desestrutura em vez
    /// de emprestar `self` duas vezes (`windows` mutável, `project_file_
    /// notice_claimed` mutável, ao mesmo tempo). A decisão em si
    /// (`project_file_notice_write_decision`) é pura -- testável sem
    /// `Terminal`.
    fn check_project_file_notice(&mut self) {
        let Self {
            windows,
            project_file_notice_claimed,
            catalog,
            ..
        } = self;
        for state in windows.values_mut() {
            for (&(tab_id, pane_id), runtime) in &mut state.panes {
                let Some(path) = runtime.pending_project_notice.take() else {
                    continue;
                };
                let (write, next_claimed) =
                    project_file_notice_write_decision(*project_file_notice_claimed, true);
                *project_file_notice_claimed = next_claimed;
                if write {
                    let text = project_file_notice_text(catalog, &path);
                    state
                        .notices
                        .push(tab_id, pane_id, info_dialog(catalog, &text));
                }
            }
        }
    }

    /// RF-3.1 (ADR-0038 §5, ADR-0039 §2): gatilho não-Windows. Roda só na
    /// gravação da sessão -- para cada aba sem OSC 7 ainda, consulta o
    /// fallback do ADR-0038; se ele devolver um `cwd` diferente do de
    /// spawn, o diretório mudou e o app só soube pelo caminho caro, prova
    /// de que a aba não tem OSC 7. `cwd_fallback` devolve sempre `None`
    /// fora de Linux/macOS, então isto nunca dispara no Windows -- lá o
    /// gatilho é [`Self::shell_integration_invite_deadline`].
    fn check_shell_integration_fallback_trigger(&mut self) {
        if !shell_integration_invite_eligible(
            self.shell_integration_dismissed,
            self.shell_integration_invite_claimed,
            self.config.session.suggest_shell_integration,
        ) {
            return;
        }
        let candidate = self.windows.iter().find_map(|(window_id, state)| {
            state.workspace.visual_order().find_map(|tab_id| {
                let rt = state.pane_runtime(tab_id)?;
                let fallback = rt.terminal.cwd_fallback();
                fallback_reveals_missing_osc7(
                    rt.received_osc7,
                    fallback.as_deref(),
                    rt.spawn_cwd.as_deref(),
                )
                .then_some((*window_id, tab_id))
            })
        });
        if let Some((window_id, tab_id)) = candidate {
            self.claim_shell_integration_invite(window_id, tab_id);
        }
    }

    /// RF-3.1 (ADR-0039 §2), gatilho temporal do Windows: tick-driven
    /// (`schedule_next_wake` já agenda o `ControlFlow::WaitUntil` exato
    /// via `shell_integration_invite_deadline`) -- aqui só confirma que o
    /// critério ainda vale no instante em que o despertar chegou (a aba
    /// pode ter recebido OSC 7 entre o agendamento e agora).
    #[cfg(windows)]
    fn check_shell_integration_invite_timeout(&mut self, now: Instant) {
        if !shell_integration_invite_eligible(
            self.shell_integration_dismissed,
            self.shell_integration_invite_claimed,
            self.config.session.suggest_shell_integration,
        ) {
            return;
        }
        let candidate = self.windows.iter().find_map(|(window_id, state)| {
            state.workspace.visual_order().find_map(|tab_id| {
                let rt = state.pane_runtime(tab_id)?;
                windows_invite_timeout_due(
                    rt.received_osc7,
                    rt.first_output_at,
                    now,
                    WINDOWS_SHELL_INTEGRATION_INVITE_INTERVAL,
                )
                .then_some((*window_id, tab_id))
            })
        });
        if let Some((window_id, tab_id)) = candidate {
            self.claim_shell_integration_invite(window_id, tab_id);
        }
    }

    #[cfg(not(windows))]
    fn check_shell_integration_invite_timeout(&mut self, _now: Instant) {}

    /// RF-3.1 (ADR-0039 §4, "uma vez por execução"): marca o convite como
    /// escolhido -- a partir daqui nenhum outro gatilho tenta de novo,
    /// mesmo que a escrita em si seja adiada pela tela alternativa
    /// (ADR-0039 §1).
    fn claim_shell_integration_invite(&mut self, window_id: WindowId, tab_id: TabId) {
        self.shell_integration_invite_claimed = true;
        let alt_screen_active = self
            .windows
            .get(&window_id)
            .and_then(|s| s.pane_runtime(tab_id))
            .is_some_and(|rt| rt.terminal.modes().alt_screen);
        match shell_integration_note_timing(alt_screen_active) {
            ShellIntegrationNoteTiming::Defer => {
                self.pending_shell_integration_note = Some((window_id, tab_id));
            }
            ShellIntegrationNoteTiming::WriteNow => {
                self.write_shell_integration_note(window_id, tab_id)
            }
        }
    }

    /// Escreve a nota de verdade (`Terminal::inject_note`, canal 2 do
    /// ADR-0014) -- chamado só depois de confirmado que a aba não está em
    /// tela alternativa, seja na hora (`claim_shell_integration_invite`)
    /// seja depois, ao voltar dela (`try_write_pending_shell_integration_note`).
    fn write_shell_integration_note(&mut self, window_id: WindowId, tab_id: TabId) {
        self.pending_shell_integration_note = None;
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        let Some(pane_id) = state.focused_pane_of(tab_id) else {
            return;
        };
        if state.pane_runtime(tab_id).is_none() {
            return;
        }
        let shell_name = state
            .workspace
            .tab(tab_id)
            .map(porecatu_core::Tab::shell_name)
            .unwrap_or_default()
            .to_owned();
        let invite = shell_integration::invite(&self.catalog, &shell_name);
        state.notices.push(
            tab_id,
            pane_id,
            ConfirmDialog::shell_invite(&self.catalog, &invite.text, invite.snippet.as_deref()),
        );
        state.window.request_redraw();
    }

    /// Resolve um convite adiado por tela alternativa (ADR-0039 §1) --
    /// chamado a cada `Wakeup::TabDirty` da aba pendente, que é exatamente
    /// quando ela pode ter mudado de estado (`App::user_event`).
    fn try_write_pending_shell_integration_note(&mut self, window_id: WindowId, tab_id: TabId) {
        if self.pending_shell_integration_note != Some((window_id, tab_id)) {
            return;
        }
        let alt_screen_active = self
            .windows
            .get(&window_id)
            .and_then(|s| s.pane_runtime(tab_id))
            .is_some_and(|rt| rt.terminal.modes().alt_screen);
        if !alt_screen_active {
            self.write_shell_integration_note(window_id, tab_id);
        }
    }

    /// Aplica uma recarga inteira, que chegou como **um** evento: primeiro o
    /// idioma, depois a config -- assim os avisos da config já saem no
    /// catálogo novo. Toda janela é redesenhada, então o próximo frame é
    /// um só (ADR-0056 §9).
    fn apply_reload(&mut self, reload: Reload, now: Instant) {
        if let Some(language) = reload.language {
            self.apply_language_reload(language, now);
        }
        if let Some(config) = reload.config {
            self.apply_config_reload(config, now);
        }
    }

    /// Troca ao vivo do idioma (ADR-0056 §9, RF-15.22/RF-15.23). `Replace`
    /// põe o `Arc<Catalog>` novo no processo **e em toda janela** -- duas
    /// janelas, um catálogo --, e a etiqueta da árvore de acessibilidade
    /// acompanha. `Keep` deixa o catálogo em uso e só avisa o que falhou. Os
    /// diagnósticos saem no idioma que **vale** depois da troca (o novo, ou o
    /// anterior quando a troca falhou).
    ///
    /// O que muda é o que é lido a cada frame (barra, menus -- inclusive um
    /// aberto --, status, busca, popovers, árvore de acessibilidade); o que
    /// já foi composto por um evento fica: aviso empilhado, nota no grid e
    /// diálogo aberto (título, corpo e botões copiados na abertura).
    fn apply_language_reload(&mut self, reload: LanguageReload, now: Instant) {
        let diagnostics = match reload {
            LanguageReload::Replace {
                catalog,
                locale,
                diagnostics,
            } => {
                self.catalog = catalog;
                self.language_tag = language::language_tag(locale.as_ref());
                let catalog = Arc::clone(&self.catalog);
                self.for_each_surface(|mut surface| surface.set_catalog(&catalog));
                diagnostics
            }
            LanguageReload::Keep { diagnostics } => diagnostics,
        };
        for diagnostic in &diagnostics {
            let (severity, title, body) = language::diagnostic_notice(diagnostic, &self.catalog);
            for state in self.windows.values_mut() {
                state
                    .warnings
                    .push(severity, title.clone(), body.clone(), now);
            }
        }
        self.for_each_surface(|surface| surface.request_redraw());
    }

    /// Aplica o resultado de uma recarga de config (F4 etapa 4,
    /// ADR-0030). Erro mantém a config anterior e só avisa (ADR-0003
    /// regra 2) -- sucesso troca o `Arc` inteiro (dono é o processo, não
    /// a janela) e aplica as classes A/B/C em todas as janelas.
    fn apply_config_reload(&mut self, outcome: ConfigReload, now: Instant) {
        let (new_config, unknown_keys, profile_problems, theme_problems) = match outcome {
            ConfigReload::Invalid { error } => {
                // A tela de configurações também vê o arquivo (ADR-0059 §4):
                // inválido, ela passa a somente leitura.
                self.observe_config_file();
                for state in self.windows.values_mut() {
                    state.warnings.push(
                        Severity::Error,
                        msg::notice::config_invalid::title(&self.catalog),
                        messages::config_error(&self.catalog, &error),
                        now,
                    );
                    state.window.request_redraw();
                }
                return;
            }
            ConfigReload::Loaded {
                config,
                unknown_keys,
                profile_problems,
                theme_problems,
            } => (config, unknown_keys, profile_problems, theme_problems),
        };
        let (unknown_keys, ignored_colors) = split_color_keys(&unknown_keys);
        let (unknown_keys, secret_keys) = split_secret_keys(unknown_keys);

        let effects = reload::diff(&self.config, &new_config);
        // RF-19.12: o aviso sai na recarga que **cria** o bloqueio (ou troca o
        // motivo), então a decisão compara a config que vale com a que chega.
        let acrylic_notices = acrylic::notices(&self.config, &new_config);
        self.config = Arc::new(*new_config);
        // PRD-025 RF-25.16: `[profiles]` may have changed (the theme is
        // marked by `recompute_palettes` below).
        self.remote.mark_appearance_dirty();
        self.warn_acrylic(acrylic_notices);
        self.style = TabBarStyle::from_config(&self.config);
        // ADR-0070 §7: a new default or a new `[[profiles.list]]` changes
        // which tabs show a badge.
        for state in self.windows.values_mut() {
            state.profile_badges_dirty = true;
        }
        // PRD-017, classe A (ADR-0061 §9): a chave é reavaliada a cada recarga
        // aplicada; só `path` novo, ou arquivo trocado no disco, abre carga.
        self.sync_background_image();

        // ADR-0031 §4: tema de sessão sobrevive à recarga enquanto
        // existir; se o arquivo dele sumiu, volta ao `theme` declarado e
        // avisa qual sumiu -- mesmo raciocínio de "o arquivo é do usuário"
        // que o zoom de sessão já segue.
        let mut vanished_theme = None;
        if let Some(name) = &self.session_theme
            && !name.is_empty()
            && !self.config.themes.iter().any(|t| t.name == *name)
        {
            vanished_theme = self.session_theme.take();
        }
        // RF-4.22-like (ADR-0031 §5): `[terminal] theme` desconhecido é
        // aviso, não erro -- mesma severidade de chave desconhecida.
        let unknown_static_theme = (!self.config.terminal.theme.is_empty()
            && !self
                .config
                .themes
                .iter()
                .any(|t| t.name == self.config.terminal.theme))
        .then(|| self.config.terminal.theme.clone());
        self.recompute_palettes();

        self.term_params = term_params_from_config(&self.config);
        // `[terminal.cursor]` é classe A: o default novo chega também aos
        // painéis já vivos (DECSCUSR do programa continua valendo, RF-5.25).
        for runtime in self.windows.values().flat_map(|w| w.panes.values()) {
            runtime.terminal.set_default_cursor_style(
                self.term_params.default_cursor_shape,
                self.term_params.cursor_blinking,
            );
        }
        // `[keybindings]` é classe A (ADR-0029 §3): o mapa novo vale
        // imediatamente. Um modo de captura em curso (rename, diálogo,
        // menu) não é afetado -- ele nem chega a consultar `keymap`,
        // porque a cadeia de captura do ADR-0008 intercepta antes.
        let keymap_resolved =
            keymap::resolve(&self.config.keybindings, keymap::Platform::current());
        self.keymap = keymap_resolved.bindings;

        // Classe B: recalcula a métrica de célula uma vez (ADR-0030: "a
        // métrica é a mesma [para toda janela]") -- a escala vem de uma
        // janela qualquer, mesma simplificação de `create_window`.
        // RF-5.9: o zoom da sessão sobrevive à recarga, como o tema
        // ciclado (ADR-0031 §4) -- mesmo raciocínio, "o arquivo é do
        // usuário, o app não desfaz uma escolha da sessão sozinho".
        let font_size_px = self.effective_font_size_px();
        let line_height_px = font_size_px * self.config.terminal.font.line_height as f32;
        let mut missing_mono_family = None;
        if effects.grid_changed
            && let Some(gpu) = &mut self.gpu
        {
            // `terminal.font` está dentro do que faz `grid_changed`, e
            // isso inclui `family`/`fallback` -- sem reconstruir as
            // famílias do `TextMeasurer` aqui, ele seguiria medindo (e
            // `WindowSurface::render` desenhando) com a família antiga: a
            // recarga recalcularia a métrica de célula a partir do mesmo
            // `FontSystem` de antes (RF-5.1/RF-5.2, ADR-0030 classe B).
            gpu.text_measurer()
                .set_families(font_families_from_config(&self.config));
            missing_mono_family = gpu.text_measurer().missing_mono_family().map(str::to_owned);
            let (cell_width, cell_height) = gpu
                .text_measurer()
                .measure_mono_cell(font_size_px, line_height_px);
            let scale = self.windows.values().next().map_or(1.0, |w| w.scale);
            self.cell_metrics = snap_cell_metrics_to_pixel_grid(cell_width, cell_height, scale);
            gpu.text_measurer()
                .align_mono_advance_to(self.cell_metrics.width, font_size_px);
        }

        let cell_metrics = self.cell_metrics;
        let style = self.style;
        let gpu = self.gpu.as_ref();
        let animations_enabled = self.config.appearance.window.animations;
        for state in self.windows.values_mut() {
            // Classe A (ADR-0022): `animations = false` desligada/ligada
            // na hora, sem esperar a próxima animação.
            state.animations.set_enabled(animations_enabled);
            // PRD-024: a font change makes every width the task manager
            // measured stale (ADR-0096 §5).
            if effects.grid_changed
                && let Some(view) = state.task_manager.as_mut()
            {
                view.measure.clear();
            }
            // Classe B: colunas/linhas dependem da métrica nova e do
            // tamanho (por janela) -- resize de todos os PTYs da janela,
            // um por recarga (o debounce já coalesceu a rajada).
            if effects.grid_changed
                && let Some(gpu) = gpu
            {
                let size = state.window.inner_size();
                state.resize_to(size.width, size.height, gpu, cell_metrics, &style);
            }
            // RF-5.8/RF-11.25, mesmo aviso do primeiro `GpuContext::new`,
            // só que agora reagindo a uma família trocada na recarga em
            // vez de só na primeira janela do processo.
            if let Some(family) = &missing_mono_family {
                state.warnings.push(
                    Severity::Warning,
                    msg::notice::font_not_found::title(&self.catalog),
                    msg::notice::font_not_found::body(&self.catalog, family),
                    now,
                );
            }
            // Classe C: "mudei e não aconteceu nada" seria indistinguível
            // de bug (ADR-0030) -- por isso o aviso, severidade
            // informação, some sozinho.
            for deferred in &effects.deferred {
                // O perfil só é lido ao abrir uma aba: criar ou editar um
                // perfil pela tela de configurações não pede aviso.
                if deferred.key == "[profiles]" {
                    continue;
                }
                let body = match deferred.scope {
                    reload::DeferredScope::NextWindow => {
                        msg::notice::deferred::next_window(&self.catalog, deferred.key)
                    }
                    reload::DeferredScope::NewTab => {
                        msg::notice::deferred::new_tab(&self.catalog, deferred.key)
                    }
                    reload::DeferredScope::Restart => {
                        msg::notice::deferred::restart(&self.catalog, deferred.key)
                    }
                };
                state.warnings.push(
                    Severity::Info,
                    msg::notice::deferred::title(&self.catalog),
                    body,
                    now,
                );
            }
            // RF-4.22: chave desconhecida é aviso, não erro. As de cor
            // viram um aviso só, e os temas com problema um cada (ADR-0067).
            for key in &unknown_keys {
                state.warnings.push(
                    Severity::Warning,
                    msg::notice::unknown_config_key::title(&self.catalog),
                    key.clone(),
                    now,
                );
            }
            for key in &secret_keys {
                let (severity, title, body) = messages::secret_profile_key(&self.catalog, key);
                state.warnings.push(severity, title, body, now);
            }
            for problem in &profile_problems {
                let (severity, title, body) = messages::profile_problem(&self.catalog, problem);
                state.warnings.push(severity, title, body, now);
            }
            if ignored_colors > 0 {
                let (severity, title, body) =
                    messages::colors_ignored(&self.catalog, ignored_colors);
                state.warnings.push(severity, title, body, now);
            }
            for problem in &theme_problems {
                let (severity, title, body) = messages::theme_file_problem(&self.catalog, problem);
                state.warnings.push(severity, title, body, now);
            }
            // ADR-0029 §4: tecla malformada, ação desconhecida ou
            // binding duplicado descartam só aquela linha de
            // `[keybindings]` -- o default embutido continua valendo,
            // e o resto do mapa aplica normalmente.
            for issue in &keymap_resolved.issues {
                state.warnings.push(
                    Severity::Warning,
                    msg::notice::keybinding_invalid::title(&self.catalog),
                    messages::keymap_issue(&self.catalog, issue),
                    now,
                );
            }
            // ADR-0031 §4/§5: tema de sessão que sumiu e tema declarado
            // desconhecido.
            if let Some(name) = &vanished_theme {
                state.warnings.push(
                    Severity::Info,
                    msg::notice::theme_vanished::title(&self.catalog),
                    msg::notice::theme_vanished::body_reload(&self.catalog, name),
                    now,
                );
            }
            if let Some(name) = &unknown_static_theme {
                state.warnings.push(
                    Severity::Warning,
                    msg::notice::unknown_theme::title(&self.catalog),
                    msg::notice::unknown_theme::body(&self.catalog, name),
                    now,
                );
            }
        }
        // Classe A: o layout da barra é função pura de
        // `(Workspace, Config, largura)` -- só redesenhar já aplica. Inclui a
        // janela de configurações, que lê a mesma paleta e o mesmo estilo; o
        // conteúdo medido dela, esse, depende do `Config` e é refeito.
        self.observe_config_file();
        self.for_each_surface(|surface| surface.request_redraw());
    }

    /// Entrega à janela de configurações o arquivo como está no disco agora
    /// (ADR-0059 §4): ela decide por conteúdo se foi a própria gravação, uma
    /// troca silenciosa ou um conflito. Sem arquivo resolvido não há o que
    /// entregar.
    fn observe_config_file(&mut self) {
        let (Some(settings), Some(path)) = (&mut self.settings, &self.config_path) else {
            return;
        };
        settings.observe_disk(&settings::Disk::observe(path));
    }

    /// `settings.open` do catálogo (RF-16.1, ADR-0059 §6), disparada pelo
    /// atalho e pela engrenagem. Singleton (RF-16.2): com a janela aberta,
    /// traz a mesma para a frente; fechada, cria uma centrada sobre
    /// `origin`, no monitor dela.
    fn open_settings(&mut self, event_loop: &ActiveEventLoop, origin: WindowId) {
        if let Some(settings) = &self.settings {
            settings.bring_to_front();
            return;
        }
        self.create_settings(event_loop, origin);
    }

    /// Opens the settings screen **on a group** (PRD-025: `remote.pair` and the
    /// connected-devices popover land on "Acesso remoto"). Already open: the
    /// group is selected and the window comes to the front; closed: it opens
    /// already there, as the last group chosen would be.
    pub(crate) fn open_settings_at(
        &mut self,
        event_loop: &ActiveEventLoop,
        origin: WindowId,
        group: settings::Group,
    ) {
        if let Some(settings) = &mut self.settings {
            settings.select_group(group);
            settings.bring_to_front();
        } else {
            self.settings_last_group = group;
            self.create_settings(event_loop, origin);
        }
        self.service_settings_requests(event_loop);
    }

    /// The creation of the screen (what `open_settings` does when there is none).
    fn create_settings(&mut self, event_loop: &ActiveEventLoop, origin: WindowId) {
        let origin_window = self.windows.get(&origin).map(|state| &state.window);
        let scale = origin_window.map_or(1.0, |w| w.scale_factor() as f32);
        let size = (
            (self.config.appearance.settings.window_width as f32 * scale).round() as u32,
            (self.config.appearance.settings.window_height as f32 * scale).round() as u32,
        );
        let position =
            origin_window.and_then(|window| settings::centered_over_window(window, size));
        let attributes = settings::window_attributes(
            &msg::settings::window_title(&self.catalog),
            position,
            &self.config,
            origin_window.map(|window| window.as_ref()),
        );
        self.settings = self.create_settings_window(event_loop, attributes, origin);
        if self.settings.is_some() {
            self.set_terminal_windows_enabled(false);
            // ADR-0124: what a terminal window had in hand (a press, a drag, a
            // menu, a hover) is let go now -- the release it waits for will
            // not get past the modal gate.
            let ids: Vec<WindowId> = self.windows.keys().copied().collect();
            for id in ids {
                self.release_window_input(id);
                // The pointer may rest on a window with the icon of what it
                // clicked (the settings button's hand): no move comes to
                // replace it. On Windows the OS shows the arrow itself.
                if !cfg!(windows)
                    && let Some(state) = self.windows.get_mut(&id)
                {
                    state.show_blocked_cursor();
                }
            }
            self.request_redraw_terminal_windows();
            // The paired devices are the host's list, kept by the process.
            self.push_remote_to_settings();
            // The screen may open on "Acesso remoto": the vault is asked now.
            self.service_settings_requests(event_loop);
        }
    }

    /// What a terminal window drops when it stops getting input: the focus
    /// loss, and the settings screen opening over it (ADR-0124). ADR-0019:
    /// tooltip some ao perder foco a janela. Menus, editor de grupo e popover
    /// de destino: mesma regra do ADR-0014/ADR-0023 ("perda de foco fecha").
    fn release_window_input(&mut self, window_id: WindowId) {
        let mut drag_cancelled = false;
        if let Some(state) = self.windows.get_mut(&window_id) {
            state.hover.dismiss();
            state.close_all_popovers();
            // Alt-tab com botão físico pressionado nunca gera o
            // Released correspondente -- sem isto, o estado ficava
            // preso até o próximo evento de mouse.
            state.mouse_button_down = None;
            state.pressed_window_button = None;
            state.pressed_zone_button = None;
            state.pressed_bar_button = None;
            state.armed_overlay = None;
            state.overlay_press_consumed = false;
            // ADR-0091 §7, RF-22.16: the origin losing the focus cancels
            // the drag of a tab or group -- the release may never come,
            // and a drag alive with no button down is stuck state.
            if matches!(
                state.drag,
                Drag::TabPressed { .. }
                    | Drag::TabDragging { .. }
                    | Drag::GroupPressed { .. }
                    | Drag::GroupDragging { .. }
            ) {
                state.drag = Drag::Idle;
                state.drag_block.clear();
                state.window.set_cursor(CursorIcon::Default);
                drag_cancelled = true;
            }
            state.window.request_redraw();
        }
        if drag_cancelled {
            self.cancel_cross_drag();
        }
    }

    /// ADR-0064: enquanto a janela de configurações está aberta, as de
    /// terminal não recebem entrada -- ela é modal. No Windows é o
    /// `EnableWindow` do SO: clicar numa janela desabilitada pisca a de
    /// configurações em vez de agir. Nas outras plataformas não há
    /// equivalente no `winit`, e elas continuam como antes.
    fn set_terminal_windows_enabled(&mut self, enabled: bool) {
        // The arrow over a blocked window is set once per block (ADR-0124).
        for state in self.windows.values_mut() {
            state.blocked_cursor_shown = false;
        }
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            for state in self.windows.values() {
                state.window.set_enable(enabled);
            }
        }
        #[cfg(not(windows))]
        let _ = enabled;
    }

    /// Cria a janela do SO e a surface `wgpu` da tela de configurações. O
    /// `GpuContext` já existe (há ao menos uma janela de terminal, que é de
    /// onde `settings.open` vem), então diferente de
    /// `create_window_with_attributes` não há primeira janela a tratar nem
    /// métrica de célula a medir. `None` na falha rara de criar a surface,
    /// com o mesmo tratamento: sem janela, e uma linha em `stderr`.
    fn create_settings_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        origin: WindowId,
    ) -> Option<SettingsWindow> {
        let gpu = self.gpu.as_mut()?;
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                eprintln!("porecatu: falha ao criar a janela de configurações: {err}");
                return None;
            }
        };
        // ADR-0125: before it is first shown, the screen is declared a modal
        // dialog of the window it came from (X11 and Wayland).
        if let Some(state) = self.windows.get(&origin) {
            settings::set_modal_parent(&window, &state.window);
        }
        // ADR-0043 §1: o adaptador exige a janela ainda invisível -- criado
        // antes de `set_visible`, como em `create_window_with_attributes`.
        let access_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        window.set_visible(true);
        let size = window.inner_size();
        let scale = window.scale_factor() as f32;
        let mut surface =
            match gpu.create_window_surface(Arc::clone(&window), size.width, size.height, false) {
                Ok(surface) => surface,
                Err(err) => {
                    eprintln!("porecatu: falha ao criar surface da janela de configurações: {err}");
                    return None;
                }
            };
        surface.resize(gpu, size.width, size.height, scale);
        let settings = SettingsWindow::new(
            window,
            surface,
            scale,
            Arc::clone(&self.catalog),
            access_adapter,
            self.settings_last_group,
            &self.config,
            language::locale_dirs(self.config_path.as_deref()),
            self.config_path.clone(),
            &self
                .config_path
                .as_deref()
                .map_or(settings::Disk::Missing, settings::Disk::observe),
            self.remote.status,
        );
        // O render é damage-driven: nada garante um `RedrawRequested` do SO
        // para uma janela recém-criada, e sem este pedido ela fica preta até
        // a primeira interação que sujar o estado.
        settings.request_redraw();
        Some(settings)
    }

    /// Abre a janela do editor de perfil que a tela de configurações pediu
    /// (ADR-0080 §1): centrada sobre a tela, no monitor dela, e entregue a ela --
    /// o dono do estado é a tela, `App` só tem o `event_loop` e o `GpuContext`.
    /// Com um editor já aberto a tela o traz para a frente antes, e nada chega
    /// aqui.
    fn open_profile_editor(
        &mut self,
        event_loop: &ActiveEventLoop,
        editor: settings::ProfileEditor,
    ) {
        let Some(owner) = self.settings.as_ref().map(SettingsWindow::window) else {
            return;
        };
        let scale = owner.scale_factor() as f32;
        let size = (
            (self.config.appearance.settings.profile_window_width as f32 * scale).round() as u32,
            (self.config.appearance.settings.profile_window_height as f32 * scale).round() as u32,
        );
        let attributes = settings::profile_editor_window_attributes(
            &settings::ProfileEditorWindow::title_for(&editor, &self.catalog),
            settings::centered_over_window(owner, size),
            &self.config,
            owner,
        );
        let Some(window) = self.create_profile_editor_window(event_loop, attributes, editor) else {
            return;
        };
        if let Some(settings) = &mut self.settings {
            settings.attach_profile_editor(window);
        }
    }

    /// Cria a janela do SO e a surface `wgpu` do editor de perfil, como
    /// `create_settings_window` faz para a tela. O título vem do próprio editor
    /// (idioma em uso) e já vem nos atributos.
    fn create_profile_editor_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        editor: settings::ProfileEditor,
    ) -> Option<settings::ProfileEditorWindow> {
        let gpu = self.gpu.as_mut()?;
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                eprintln!("porecatu: falha ao criar a janela do editor de perfil: {err}");
                return None;
            }
        };
        // ADR-0125: the editor is a modal dialog of the settings screen, as
        // the screen is of the terminal window (X11 and Wayland).
        if let Some(settings) = &self.settings {
            settings::set_modal_parent(&window, settings.window());
        }
        // ADR-0043 §1: o adaptador exige a janela ainda invisível.
        let access_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        let size = window.inner_size();
        let scale = window.scale_factor() as f32;
        let mut surface =
            match gpu.create_window_surface(Arc::clone(&window), size.width, size.height, false) {
                Ok(surface) => surface,
                Err(err) => {
                    eprintln!(
                        "porecatu: falha ao criar surface da janela do editor de perfil: {err}"
                    );
                    return None;
                }
            };
        surface.resize(gpu, size.width, size.height, scale);
        let editor_window = settings::ProfileEditorWindow::new(
            Arc::clone(&window),
            surface,
            scale,
            Arc::clone(&self.catalog),
            access_adapter,
            editor,
        );
        window.set_visible(true);
        editor_window.request_redraw();
        Some(editor_window)
    }

    /// Evento da janela do editor de perfil -- o primeiro teste do roteamento no
    /// topo de `window_event` (ADR-0080 §1). Como a tela, não consulta o
    /// `keymap` do processo: o editor lê o próprio teclado.
    fn profile_editor_window_event(&mut self, event: WindowEvent) {
        let env = settings::Env {
            style: &self.style,
            config: &self.config,
        };
        let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) else {
            return;
        };
        // O editor e o rascunho de perfis da tela, num empréstimo só: a janela
        // edita a cópia e do rascunho só lê (ADR-0080 §6).
        let (pal, term_pal) = (&self.pal, &self.term_pal);
        let press = settings.with_profile_editor(|editor, draft| {
            editor.process_access_event(&event);
            let mut press = settings::EditorPress::Nothing;
            match event {
                WindowEvent::CloseRequested => press = settings::EditorPress::Cancel,
                WindowEvent::Resized(size) => editor.resize(gpu, size.width, size.height),
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    editor.rescale(gpu, scale_factor as f32);
                }
                WindowEvent::ModifiersChanged(modifiers) => {
                    editor.modifiers_changed(modifiers.state());
                }
                WindowEvent::CursorMoved { position, .. } => {
                    editor.cursor_moved(position, env, gpu.text_measurer(), draft);
                }
                WindowEvent::CursorLeft { .. } => editor.cursor_left(),
                WindowEvent::MouseWheel { delta, .. } => {
                    editor.wheel(delta, env, gpu.text_measurer(), draft);
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => press = editor.left_pressed(env, gpu.text_measurer(), draft),
                // O botão direito abre o menu de um campo de texto (ADR-0115 §7).
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } => press = editor.right_pressed(env, gpu.text_measurer(), draft),
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => press = editor.left_released(env, gpu.text_measurer(), draft),
                WindowEvent::Focused(false) => editor.focus_lost(),
                WindowEvent::KeyboardInput { event: key, .. } => {
                    press = editor.key(&key, env, gpu.text_measurer(), draft);
                }
                // Minimizada não há o que mostrar; a restauração pede o
                // próximo quadro.
                WindowEvent::RedrawRequested if !editor.is_minimized() => {
                    let frame = editor.paint(env, pal, term_pal, gpu.text_measurer(), draft);
                    editor.render(gpu, pal, &frame);
                }
                _ => {}
            }
            press
        });
        match press {
            None | Some(settings::EditorPress::Nothing) => {}
            Some(settings::EditorPress::Cancel) => settings.close_profile_editor(),
            Some(settings::EditorPress::Ok) => settings.confirm_profile_editor(),
        }
    }

    /// Fecha a janela de configurações sem encerrar o app (ADR-0059 §2) e
    /// guarda o grupo em que ela estava (RF-16.9). Soltar o `SettingsWindow`
    /// fecha a janela do SO.
    fn close_settings(&mut self) {
        // O editor aberto cai como Cancelar, e a tela é reabilitada antes de a
        // janela dele ser destruída (ADR-0080 §2, §6).
        if let Some(settings) = &mut self.settings {
            settings.close_profile_editor();
            // RF-25.6: closing the screen invalidates the QR; a pairing request
            // still waiting is declined.
            settings.close_remote();
        }
        self.service_remote_requests();
        // Reabilitar **antes** de destruir a janela: o Windows ativa a dona
        // quando a janela possuída some, e uma dona ainda desabilitada
        // passaria o foco para outro programa.
        self.set_terminal_windows_enabled(true);
        if let Some(settings) = self.settings.take() {
            self.settings_last_group = settings.selected_group();
        }
        self.request_redraw_terminal_windows();
    }

    /// ADR-0110: the modal mask of the terminal windows follows the settings
    /// screen, and is synced at the redraw -- opening or closing the screen
    /// asks every terminal window for one.
    fn request_redraw_terminal_windows(&self) {
        for state in self.windows.values() {
            state.window.request_redraw();
        }
    }

    /// "Abrir arquivo no editor" (RF-16.14): o comportamento antigo da
    /// engrenagem, criar o arquivo a partir do exemplo e abri-lo. A falha vira
    /// aviso na primeira janela de terminal -- a de configurações não tem pilha
    /// de avisos.
    fn open_config_file_from_settings(&mut self) {
        let Some(state) = self.windows.values_mut().next() else {
            return;
        };
        open_config_file(
            self.config_path.as_deref(),
            &mut state.warnings,
            &self.catalog,
            Instant::now(),
        );
        state.window.request_redraw();
    }

    /// Salvar da tela de configurações (RF-16.14, RF-16.19): grava as edições
    /// do rascunho no arquivo resolvido no arranque -- o mesmo caminho que
    /// `open_config_file` usa. Sucesso limpa as pendências; falha de
    /// revalidação ou de disco vira **aviso** na primeira janela de terminal
    /// (a de configurações não tem pilha de avisos) e as pendências ficam.
    /// Nada é aplicado ao `Config` daqui: o watcher vê o arquivo mudar e a
    /// recarga a quente aplica, como a qualquer editor (ADR-0058 §6).
    fn save_settings(&mut self) {
        let Some(settings) = &mut self.settings else {
            return;
        };
        // Com a faixa de conflito à vista, Salvar equivale a Manter minhas
        // alterações (RF-16.23): `prepare_save` já trocou a base.
        let Some(plan) = settings.prepare_save() else {
            return;
        };
        // Only the relay token is pending (ADR-0108 section 1): there is no
        // file to write, and the vault is the whole Save.
        if plan.edits.is_empty() {
            if let Some(write) = settings.take_token_write() {
                self.start_token_write(write);
            }
            return;
        }
        let now = Instant::now();
        let Some(path) = self.config_path.clone() else {
            if let Some(state) = self.windows.values_mut().next() {
                state.warnings.push(
                    Severity::Warning,
                    msg::notice::config_path_unresolved::title(&self.catalog),
                    msg::notice::config_path_unresolved::body(&self.catalog),
                    now,
                );
                state.window.request_redraw();
            }
            return;
        };
        match settings::save::save(
            &path,
            plan.base.as_deref(),
            EXAMPLE_CONFIG_TOML,
            &plan.edits,
        ) {
            Ok(saved) => {
                // ADR-0067: os temas embutidos ao lado do arquivo que
                // acabou de nascer (ou de um antigo que não os tinha). Falhar
                // aqui não desfaz o Salvar: os temas continuam embutidos.
                if let Some(dir) = path.parent() {
                    let _ = write_missing_theme_files(dir);
                }
                // The token goes to the vault only after the file was saved
                // (ADR-0108 section 1): a refused file keeps both pending.
                let write = settings.take_token_write();
                settings.save_succeeded(&saved);
                if let Some(write) = write {
                    self.start_token_write(write);
                }
            }
            // O arquivo mudou por fora desde o que a tela viu: nada foi
            // gravado, e a faixa de conflito sobe (RF-16.23).
            Err(error) if error.is_conflict() => {
                settings.observe_disk(&settings::Disk::observe(&path));
            }
            Err(error) => {
                if let Some(state) = self.windows.values_mut().next() {
                    state.warnings.push(
                        Severity::Error,
                        msg::notice::settings_save_failed::title(&self.catalog),
                        messages::settings_save_error(&self.catalog, &error),
                        now,
                    );
                    state.window.request_redraw();
                }
            }
        }
    }

    /// Evento de uma janela que é a de configurações -- o roteamento do
    /// topo de `window_event` (ADR-0059 §1). Modo de captura: o `keymap` do
    /// processo não é consultado (ADR-0059 §3).
    fn settings_window_event(&mut self, event: WindowEvent, event_loop: &ActiveEventLoop) {
        if let Some(settings) = &mut self.settings {
            settings.process_access_event(&event);
        }
        let mut press = settings::Press::Nothing;
        match event {
            // Fechar pelo sistema: com pendências abre o diálogo, e com o
            // diálogo já aberto conta como Cancelar (RF-16.4).
            WindowEvent::CloseRequested => {
                if let Some(settings) = &mut self.settings {
                    press = settings.request_close();
                }
            }
            WindowEvent::Resized(size) => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &self.gpu) {
                    settings.resize(gpu, size.width, size.height);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &self.gpu) {
                    settings.rescale(gpu, scale_factor as f32);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                if let Some(settings) = &mut self.settings {
                    settings.modifiers_changed(modifiers.state());
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) {
                    let env = settings::Env {
                        style: &self.style,
                        config: &self.config,
                    };
                    settings.cursor_moved(position, env, gpu.text_measurer(), Instant::now());
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(settings) = &mut self.settings {
                    settings.cursor_left();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) {
                    let env = settings::Env {
                        style: &self.style,
                        config: &self.config,
                    };
                    settings.wheel(delta, env, gpu.text_measurer());
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) {
                    let env = settings::Env {
                        style: &self.style,
                        config: &self.config,
                    };
                    press = settings.left_pressed(env, gpu.text_measurer());
                }
            }
            // O botão direito abre o menu de um campo de texto (ADR-0115 §7).
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) {
                    let env = settings::Env {
                        style: &self.style,
                        config: &self.config,
                    };
                    press = settings.right_pressed(env, gpu.text_measurer());
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) {
                    let env = settings::Env {
                        style: &self.style,
                        config: &self.config,
                    };
                    press = settings.left_released(env, gpu.text_measurer());
                }
            }
            WindowEvent::Focused(false) => {
                if let Some(settings) = &mut self.settings {
                    settings.focus_lost();
                }
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                if let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) {
                    let env = settings::Env {
                        style: &self.style,
                        config: &self.config,
                    };
                    press = settings.key(&key, env, gpu.text_measurer());
                }
            }
            WindowEvent::RedrawRequested => self.redraw_settings(),
            _ => {}
        }
        match press {
            settings::Press::Nothing => {}
            settings::Press::Close => self.close_settings(),
            settings::Press::Answer(answer) => self.settings_dialog_answer(answer, event_loop),
            settings::Press::OpenFile => self.open_config_file_from_settings(),
            settings::Press::Save => self.save_settings(),
            settings::Press::Minimize => self.minimize_settings(),
        }
        self.service_settings_requests(event_loop);
    }

    /// What the screen asked for during an event and only `App` can do: open
    /// the profile editor (ADR-0080 section 1) and ask the OS vault what it
    /// keeps for the relay token (ADR-0108 section 1; a thread, never the
    /// main thread).
    pub(crate) fn service_settings_requests(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(editor) = self
            .settings
            .as_mut()
            .and_then(SettingsWindow::take_editor_request)
        {
            self.open_profile_editor(event_loop, editor);
        }
        if self
            .settings
            .as_mut()
            .is_some_and(SettingsWindow::take_vault_probe_request)
        {
            self.start_vault_probe();
        }
    }

    /// ADR-0064: no Windows, minimizar a janela de configurações sozinha a
    /// deixaria sem botão na barra de tarefas para voltar (ela é possuída e
    /// modal). Minimiza as de terminal; a possuída some e volta com a dona.
    fn minimize_settings(&self) {
        if cfg!(windows) {
            for state in self.windows.values() {
                state.window.set_minimized(true);
            }
        } else if let Some(settings) = &self.settings {
            settings.minimize();
        }
    }

    /// A resposta ao diálogo de pendências da janela de configurações
    /// (RF-16.4, RF-16.5). Cancelar apaga o encerramento que esperava, e
    /// nada mais acontece. Descartar e fechar conclui. Salvar e fechar grava e
    /// só conclui se gravou -- falha vira o aviso de sempre e as pendências
    /// ficam, com o encerramento cancelado. Concluir é fechar a janela de
    /// configurações ou, se o diálogo veio de um encerramento, a janela de
    /// terminal que o esperava (com a gravação de sessão de sempre).
    fn settings_dialog_answer(
        &mut self,
        answer: settings::DialogAnswer,
        event_loop: &ActiveEventLoop,
    ) {
        let quitting = self.deferred_quit.take();
        let conclusion = settings::closing::conclude(answer, quitting.is_some(), || {
            self.save_settings();
            self.settings
                .as_ref()
                .is_none_or(|settings| !settings.has_pending_changes())
        });
        match (conclusion, quitting) {
            (settings::closing::Conclusion::Stay, _) => {}
            (settings::closing::Conclusion::CloseSettings, _) => self.close_settings(),
            (settings::closing::Conclusion::Quit, Some(window_id)) => {
                self.close_window_unconditionally(window_id, event_loop);
            }
            // `Quit` só sai de um diálogo que veio de um encerramento.
            (settings::closing::Conclusion::Quit, None) => self.close_settings(),
        }
    }

    fn redraw_settings(&mut self) {
        let (Some(settings), Some(gpu)) = (&mut self.settings, &mut self.gpu) else {
            return;
        };
        // Minimizada não há o que mostrar (mesma regra da janela de
        // terminal); a restauração pede o próximo quadro.
        if settings.is_minimized() {
            return;
        }
        let env = settings::Env {
            style: &self.style,
            config: &self.config,
        };
        // O tema da sessão entra na linha abaixo da lista de temas (RF-16.25).
        settings.set_session_theme(self.session_theme.as_deref());
        // ADR-0110: the profile editor blocks the screen; the mask is synced
        // here and painted by `paint`, and its fade chains the frames.
        settings.advance_modal_mask(Instant::now(), modal_mask::fade_duration(&self.config));
        let frame = settings.paint(env, &self.pal, &self.term_pal, gpu.text_measurer());
        settings.render(gpu, &self.pal, &frame);
        if settings.modal_mask_fading() {
            settings.request_redraw();
        }
    }

    /// O ponto único de "para cada janela" que inclui a de configurações
    /// (ADR-0059, riscos): recarga de config, troca de tema e troca de idioma
    /// passam por aqui, então nenhuma delas esquece a tela. O que só faz
    /// sentido numa janela de terminal (aviso empilhado, sessão, PTY) continua
    /// iterando `windows` direto.
    fn for_each_surface(&mut self, mut f: impl FnMut(Surface<'_>)) {
        for state in self.windows.values_mut() {
            f(Surface::Terminal(state));
        }
        if let Some(settings) = &mut self.settings {
            f(Surface::Settings(settings));
        }
    }

    /// `config.reload` do catálogo (`docs/reference/acoes.md`, ADR-0003):
    /// relê o arquivo na hora, sem esperar o `notify` -- útil quando o
    /// watcher não disparou (editor que grava por outro caminho, arquivo
    /// em rede). Ligado a `ctrl+shift+comma`/`cmd+shift+comma` (era
    /// `cmd+comma` até o ADR-0059), via `ActionOutcome::ReloadConfig`.
    fn reload_config_now(&mut self, now: Instant) {
        let Some(path) = self.config_path.clone() else {
            return;
        };
        let config = reload::read_and_parse(&path);
        // O `config.reload` manual também refaz o catálogo: é o recurso de
        // quando o watcher não disparou, e isso vale para `locales/` tanto
        // quanto para a config. Roda na main thread porque foi o usuário que
        // pediu -- são dois arquivos pequenos.
        let requested =
            reload::language_to_rebuild(&self.config.general.language, config.as_ref(), true);
        let language = requested.map(|requested| {
            let outcome = language::load_catalog(&requested, self.config_path.as_deref());
            reload::settle_language(outcome, &requested, messages::schema().len())
        });
        if config.is_some() || language.is_some() {
            self.apply_reload(Reload { config, language }, now);
        }
    }

    /// `font.increase`/`decrease`/`reset` (RF-5.9): recalcula a métrica de
    /// célula com o tamanho de sessão novo e redimensiona todos os PTYs
    /// de todas as janelas -- a mesma máquina da classe B do ADR-0030
    /// (etapas 3/4), acionada por atalho em vez de recarga. Nunca escreve
    /// no arquivo: `self.config` não muda, só `self.font_zoom_px`.
    fn apply_zoom(&mut self, delta: Zoom) {
        let base = self.config.terminal.font.size as f32;
        let current = self.effective_font_size_px();
        let new_size = match delta {
            Zoom::Increase => (current + FONT_ZOOM_STEP_PX).min(FONT_ZOOM_MAX_PX),
            Zoom::Decrease => (current - FONT_ZOOM_STEP_PX).max(FONT_ZOOM_MIN_PX),
            Zoom::Reset => base,
        };
        self.font_zoom_px = if new_size == base {
            None
        } else {
            Some(new_size)
        };

        if let Some(gpu) = &mut self.gpu {
            let font_size_px = self.font_zoom_px.unwrap_or(base);
            let line_height_px = font_size_px * self.config.terminal.font.line_height as f32;
            let (cell_width, cell_height) = gpu
                .text_measurer()
                .measure_mono_cell(font_size_px, line_height_px);
            let scale = self.windows.values().next().map_or(1.0, |w| w.scale);
            self.cell_metrics = snap_cell_metrics_to_pixel_grid(cell_width, cell_height, scale);
            gpu.text_measurer()
                .align_mono_advance_to(self.cell_metrics.width, font_size_px);
        }

        let cell_metrics = self.cell_metrics;
        let style = self.style;
        let gpu = self.gpu.as_ref();
        for state in self.windows.values_mut() {
            if let Some(gpu) = gpu {
                let size = state.window.inner_size();
                state.resize_to(size.width, size.height, gpu, cell_metrics, &style);
            }
            state.window.request_redraw();
        }
    }
}

impl ApplicationHandler<Wakeup> for App {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.tick_all();
        }
    }

    /// RF-3.7/RF-3.17 (F5 etapa 4): sessão gravada com ao menos uma janela
    /// restaura o conjunto inteiro; sem ela (arquivo ausente, `enabled =
    /// false`, ou `windows` vazio) cai no comportamento de sempre -- uma
    /// janela nova com uma aba no home. Os avisos de recuperação do
    /// ADR-0036 §5 (RF-3.14/RF-3.16) só têm onde aparecer depois que
    /// alguma janela existe -- por isso entram **depois** do bloco acima,
    /// na primeira janela que sobrou (as duas coisas nunca coincidem de
    /// verdade: `notices` não vem vazio junto com uma restauração bem
    /// sucedida, ver `porecatu_session::load_from`).
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.windows.is_empty() {
            return;
        }
        // PRD-000/etapa 6 da F6: início de "restauração de sessão até
        // janela interativa" -- só vira métrica de fato se o `match`
        // abaixo cair no ramo de restauração (arma `pending_resumed_metric`
        // com o `WindowId` da primeira janela restaurada).
        let resumed_start = Instant::now();
        // RF-3.12/ADR-0040 §2: uma janela, uma aba, `cwd` no diretório
        // pedido -- vence `startup_directory` e nem consulta
        // `pending_session` (que já não foi carregado, ver `App::new`).
        // RF-11.24 é independente da sessão (a config é lida sempre, em
        // `App::new`) -- os avisos de arranque continuam sendo entregues
        // aqui, mesmo que a restauração de sessão nem rode neste modo.
        if let Some(dir) = self.positional_directory.clone() {
            // RF-21.13: o modo posicional ignora a sessão, **não** as fixadas.
            self.open_window_with(
                event_loop,
                base_window_attributes(wants_transparent(&self.config)),
                Some(dir),
                true,
            );
            self.deliver_pending_startup_warnings();
            return;
        }
        let outcome = self.pending_session.take().unwrap_or_default();
        match &outcome.session {
            Some(session) if !session.windows.is_empty() => {
                // RF-5.9/RF-5.21/RF-3.1 (ADR-0036 §3): tema, zoom e a
                // dispensa do convite entram **antes** de abrir qualquer
                // janela -- `font_zoom_px` decide a métrica de célula que
                // todas elas vão usar (ver o comentário do método).
                self.apply_restored_session_state(session);
                let mut restored_window_id = None;
                for window_v1 in &session.windows {
                    // ADR-0086 §5: só a primeira janela criada recebe as fixadas.
                    let window_id = self.open_window_from_session(
                        event_loop,
                        window_v1,
                        WindowPlacement::Saved,
                        restored_window_id.is_none(),
                        WindowActivation::Focus,
                    );
                    if restored_window_id.is_none() {
                        restored_window_id = window_id;
                    }
                }
                if trace::enabled()
                    && let Some(window_id) = restored_window_id
                {
                    self.pending_resumed_metric = Some((window_id, resumed_start));
                }
            }
            // Sessão ausente, desligada, vazia ou inválida: a janela de sempre
            // (o que `open_window(event_loop, None)` faria), com as fixadas.
            _ => self.open_window_with(
                event_loop,
                base_window_attributes(wants_transparent(&self.config)),
                self.startup_directory.clone(),
                true,
            ),
        }
        if (!outcome.notices.is_empty() || self.vanished_restored_theme.is_some())
            && let Some(state) = self.windows.values_mut().next()
        {
            let now = Instant::now();
            for notice in &outcome.notices {
                let (title, body) = session_notice_text(&self.catalog, notice);
                state.warnings.push(Severity::Error, title, body, now);
            }
            if let Some(name) = self.vanished_restored_theme.take() {
                state.warnings.push(
                    Severity::Info,
                    msg::notice::theme_vanished::title(&self.catalog),
                    msg::notice::theme_vanished::body_start(&self.catalog, &name),
                    now,
                );
            }
            state.window.request_redraw();
        }
        self.deliver_pending_startup_warnings();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wakeup) {
        // ADR-0105 section 2: the tree is rebuilt after anything that may have
        // changed the workspace -- a flag, the work waits for a client and the
        // ceiling. The remote events and the answers of other threads (they
        // change no workspace) do not mark it.
        if !matches!(
            event,
            Wakeup::Remote(_)
                | Wakeup::RemoteVault(_)
                | Wakeup::ProcessSample(_)
                | Wakeup::GitQueryResult(_)
                | Wakeup::GitIntegrationResult(_)
                | Wakeup::BackgroundImageLoaded(_)
                | Wakeup::PinnedIconResolved(_)
                | Wakeup::AccessKit(_)
        ) {
            self.remote.mark_tree_dirty();
        }
        let (window, tab_id, pane_id) = match event {
            Wakeup::TabDirty { window, tab, pane } => {
                self.mark_first_pty_output();
                self.release_deferred_background_load();
                // ADR-0105 section 3: a subscribed pane that produced output
                // is read by the mirror pass, not by a redraw -- this marks a
                // set and asks for nothing (an idle or unsubscribed pane costs
                // one lookup).
                self.remote.mark_pane_dirty_at(window, tab, pane);
                (window, tab, pane)
            }
            Wakeup::ConfigReloaded(reload) => {
                self.apply_reload(*reload, Instant::now());
                return;
            }
            Wakeup::AccessKit(evt) => {
                self.handle_accesskit_event(evt);
                return;
            }
            Wakeup::GitQueryResult(result) => {
                self.apply_git_query_result(result);
                return;
            }
            Wakeup::GitIntegrationResult(result) => {
                self.apply_git_integration_result(result);
                return;
            }
            Wakeup::ProfilesDetected(found) => {
                self.apply_detected_profiles(found);
                return;
            }
            Wakeup::BackgroundImageLoaded(result) => {
                self.apply_background_image_result(*result);
                return;
            }
            Wakeup::PinnedIconResolved(result) => {
                self.apply_pinned_icon_result(*result);
                return;
            }
            Wakeup::ProcessSample(result) => {
                self.apply_process_sample(*result);
                return;
            }
            Wakeup::Remote(event) => {
                self.apply_remote_event(*event, event_loop, Instant::now());
                return;
            }
            Wakeup::RemoteVault(report) => {
                self.apply_remote_vault(*report, Instant::now());
                return;
            }
        };
        let Some(state) = self.windows.get_mut(&window) else {
            return;
        };

        // ADR-0051 §6: `Wakeup::TabDirty` é o sinal de "o PTY produziu
        // saída" -- a base do critério de prontidão do comando pendente.
        // `check_project_commands` decide o que fazer com os `Instant`
        // marcados aqui; nunca escreve na hora, mesmo que o silêncio já
        // esteja cumprido (mantém "quem chama `Instant::now()` é `lib.rs`"
        // num só lugar por gatilho).
        if let Some(runtime) = state.panes.get_mut(&(tab_id, pane_id))
            && let Some(pending) = &mut runtime.pending_project_command
        {
            let now = Instant::now();
            if pending.first_output_at.is_none() {
                pending.first_output_at = Some(now);
            }
            pending.last_output_at = Some(now);
        }

        // ADR-0039 §2: primeira saída desta aba -- base do gatilho
        // temporal do convite de integração de shell no Windows
        // (`shell_integration_invite_deadline`/`windows_invite_timeout_
        // due`), em vez do instante do spawn. Marcado uma vez só, no
        // primeiro `Wakeup::TabDirty` da aba.
        #[cfg(windows)]
        if let Some(runtime) = state.panes.get_mut(&(tab_id, pane_id))
            && runtime.first_output_at.is_none()
        {
            runtime.first_output_at = Some(Instant::now());
        }

        // Aba suja que não é a visível: só marca o indicador de atividade
        // (RF-1.20) -- sem redraw, ela não está na tela (ADR-0007 ponto 2).
        // No painel `pane_id`, que é quem de fato produziu a saída -- não
        // necessariamente o focado da aba (ADR-0053 §2).
        if state.workspace.active_tab() != Some(tab_id)
            && let Some(tab) = state.workspace.tab_mut(tab_id)
            && !tab.is_exited()
        {
            tab.mark_pane_activity(pane_id);
        }

        let mut pending = Vec::new();
        if let Some(runtime) = state.panes.get(&(tab_id, pane_id)) {
            while let Some(term_event) = runtime.terminal.try_recv_event() {
                pending.push(term_event);
            }
        }

        let mut window_should_close = false;
        // O que um painel SSH diz sobre a conexão vai para `App`, depois do
        // laço: o ciclo de reconexão mexe em mais de um painel (ADR-0076 §3).
        let key: app_reconnect::PaneKey = (window, tab_id, pane_id);
        let mut ssh_events: Vec<app_reconnect::SshEvent> = Vec::new();
        for term_event in pending {
            match term_event {
                TermEvent::Connected => {
                    // PRD-025: the remote access tells `Connecting` from
                    // `Running` by this.
                    if let Some(runtime) = state.panes.get_mut(&(tab_id, pane_id)) {
                        runtime.connected = true;
                        runtime.link_dropped = false;
                    }
                    ssh_events.push(app_reconnect::SshEvent::Connected);
                }
                // Uma conexão que caiu sozinha, ou o resultado de uma
                // tentativa, é do ciclo (ADR-0076 §1); o resto segue o
                // caminho de sempre.
                TermEvent::Exit(reason)
                    if app_reconnect::end_belongs_to_a_cycle(
                        state.panes.get(&(tab_id, pane_id)),
                        &self.reconnects,
                        key,
                        &reason,
                    ) =>
                {
                    ssh_events.push(app_reconnect::SshEvent::Ended(reason));
                }
                // Do painel `pane_id`, não necessariamente o focado da aba
                // (ADR-0053 §2) -- `Tab::title` já lê o focado sob demanda
                // (RF-6.17), então só a escrita precisa saber de onde veio.
                TermEvent::Title(title) => {
                    if let Some(tab) = state.workspace.tab_mut(tab_id) {
                        tab.set_pane_process_title(pane_id, title);
                    }
                }
                // RF-1.21 (indicador de campainha): só sinaliza em segundo
                // plano -- em primeiro plano o usuário já está vendo. No
                // painel `pane_id`, mesma razão do `Title` acima.
                TermEvent::Bell => {
                    // PRD-025 RF-25.20: the phones hear it too; the local
                    // behavior below does not change.
                    self.remote.send_bell(window, tab_id, pane_id);
                    if state.workspace.active_tab() != Some(tab_id)
                        && let Some(tab) = state.workspace.tab_mut(tab_id)
                    {
                        tab.mark_pane_bell(pane_id);
                    }
                }
                TermEvent::ClipboardWrite(text) => clipboard::copy(&text),
                TermEvent::ClipboardRead(responder) => {
                    if let Some(runtime) = state.panes.get(&(tab_id, pane_id)) {
                        let content = clipboard::paste().unwrap_or_default();
                        runtime
                            .terminal
                            .write(responder.respond(&content).into_bytes());
                    }
                }
                // Depende de tema resolvido -- F4.
                TermEvent::ColorQuery(_) => {}
                TermEvent::Cwd { path: cwd, host } => {
                    // RF-20.22: num painel SSH o caminho é do servidor. Fica
                    // no runtime, só com o host do perfil, e **nunca** chega
                    // a `Pane::cwd` -- de lá saem o `cwd` herdado, o fallback
                    // e a sessão.
                    let is_remote = match state.panes.get_mut(&(tab_id, pane_id)) {
                        Some(rt) => match rt.ssh_host.clone() {
                            Some(profile_host) => {
                                rt.remote_cwd =
                                    profile_spawn::remote_cwd(&profile_host, host.as_deref(), &cwd);
                                true
                            }
                            // RF-3.1 (ADR-0039 §2): sinal de verdade de que
                            // esta instância tem OSC 7 -- diferente de
                            // `Tab::cwd()`, que uma aba nova já pode ter por
                            // herança (ver o comentário do campo em
                            // `PaneRuntime`).
                            None => {
                                rt.received_osc7 = true;
                                false
                            }
                        },
                        None => false,
                    };
                    // No painel `pane_id`, não no focado da aba (ADR-0053
                    // §2) -- `tab.set_cwd` gravaria no painel focado *no
                    // instante em que este evento é processado*, que pode
                    // já não ser mais `pane_id` se o foco mudou entre o
                    // evento ser gerado e ser lido aqui.
                    if !is_remote && let Some(tab) = state.workspace.tab_mut(tab_id) {
                        tab.set_pane_cwd(pane_id, cwd);
                        state.mark_session_dirty();
                    }
                }
                // RF-3.1 (ADR-0039 §4): marcador digitado pelo usuário.
                // Só tem efeito depois do convite ter sido escolhido para
                // aparecer nesta execução -- ver o campo em `PaneRuntime`/
                // `App`; um shell que por acaso emita a mesma string
                // (extremamente improvável) não dispensa nada sem o
                // convite ter chegado a existir.
                // ADR-0071 §5, ADR-0075 §4: a pergunta é do painel `pane_id`
                // e **espera o foco nele** -- nunca a do painel focado. O
                // diálogo não rouba o foco: fica pendente, acende a campainha
                // do painel e abre quando o usuário chega a ele
                // (`WindowState::open_ready_prompt`).
                // A chave de host e o segredo esperam o foco do mesmo jeito.
                TermEvent::Prompt(prompt) => {
                    state.pending_prompts.push(tab_id, pane_id, prompt);
                    if let Some(tab) = state.workspace.tab_mut(tab_id) {
                        tab.mark_pane_bell(pane_id);
                    }
                }
                // ADR-0073 §3, ADR-0075 §5: o único consumidor novo do canal 1.
                TermEvent::Notice(TermNotice::SecretNotSaved) => {
                    let (severity, title, body) = messages::secret_not_saved(&self.catalog);
                    state.warnings.push(severity, title, body, Instant::now());
                }
                TermEvent::ShellIntegrationDismiss => {
                    if self.shell_integration_invite_claimed {
                        self.shell_integration_dismissed = true;
                        state.mark_session_dirty();
                    }
                }
                TermEvent::Exit(reason) => {
                    let (success, code) = exit_outcome(&reason);
                    let is_last_pane = state
                        .workspace
                        .tab(tab_id)
                        .is_some_and(|t| t.panes().leaves_in_order().len() <= 1);
                    // RF-1.3/RF-6.10: código zero não deixa rastro -- o
                    // painel que gerou o evento fecha; se era o último da
                    // aba, a aba inteira fecha (mesmo caminho de `tab.close`).
                    // Nunca o painel focado por default -- `pane_id` é o dono
                    // de verdade do evento. RF-21.24, ADR-0086 §7: **exceto**
                    // o último painel de uma fixada, que fica `Exited` --
                    // um `exit` digitado não pode custar a lista. A decisão é
                    // uma função só (`pinned::exit_disposition`).
                    match pinned::exit_disposition(
                        success,
                        is_last_pane,
                        state.workspace.is_pinned(tab_id),
                    ) {
                        pinned::ExitDisposition::CloseTab => {
                            if state.close_tab_unconditionally(tab_id) {
                                window_should_close = true;
                            }
                        }
                        pinned::ExitDisposition::ClosePane => {
                            state.close_pane_unconditionally(
                                tab_id,
                                pane_id,
                                self.cell_metrics,
                                &self.style,
                            );
                        }
                        pinned::ExitDisposition::KeepExited => {
                            // A conexão que não abriu deixa de estar "conectando".
                            state.forget_notice(dialog::NoticeSlot::Connecting(tab_id, pane_id));
                            // PRD-025: `Disconnected`, not `Exited`, when the
                            // link (and not the remote shell) ended.
                            if let Some(runtime) = state.panes.get_mut(&(tab_id, pane_id)) {
                                runtime.link_dropped = remote::tree::link_dropped(&reason);
                            }
                            if let Some(runtime) = state.panes.get(&(tab_id, pane_id)) {
                                // Um painel SSH diz por que acabou (ADR-0075 §5); o
                                // local e o `exit` de sempre seguem com a frase do
                                // código de saída.
                                let ssh_note = runtime.ssh_host.as_deref().and_then(|host| {
                                    messages::ssh_end_note(&self.catalog, host, &reason)
                                });
                                let dialog = match ssh_note {
                                    Some(note) => ConfirmDialog::error_notice(
                                        &self.catalog,
                                        msg::dialog::notice::title_ssh(&self.catalog),
                                        &note,
                                    ),
                                    // Dispensar o aviso do código de saída fecha o
                                    // painel morto (`DialogAction::CloseExited`).
                                    None => ConfirmDialog::exited_notice(
                                        &self.catalog,
                                        msg::dialog::notice::title(&self.catalog),
                                        &msg::note::process_exited(&self.catalog, code),
                                        tab_id,
                                        pane_id,
                                    ),
                                };
                                state.notices.push(tab_id, pane_id, dialog);
                            }
                            // O painel que saiu é `pane_id`, não necessariamente
                            // o focado da aba -- endereça pelo id de verdade.
                            if let Some(pane) = state
                                .workspace
                                .tab_mut(tab_id)
                                .and_then(|t| t.panes_mut().pane_mut(pane_id))
                            {
                                pane.mark_exited(code as i32);
                                // Aba `Exited` não é gravada (ADR-0036 §3): a
                                // sessão precisa de uma escrita nova pra ela
                                // parar de aparecer no arquivo.
                                state.mark_session_dirty();
                            }
                        }
                    }
                }
            }
        }

        if !ssh_events.is_empty() {
            self.handle_ssh_events(key, ssh_events, Instant::now());
        }

        if window_should_close {
            self.close_window_unconditionally(window, event_loop);
            return;
        }

        // ADR-0039 §1: qualquer atividade nesta aba é o momento certo de
        // reconsiderar um convite adiado por tela alternativa -- é
        // exatamente quando ela pode ter mudado de estado.
        self.try_write_pending_shell_integration_note(window, tab_id);

        let Some(state) = self.windows.get(&window) else {
            return;
        };
        state.sync_window_title();
        // `request_redraw` coalesce chamadas repetidas antes do próximo
        // `RedrawRequested` num só evento -- é o que faz N wakeups de
        // saída rápida (ex.: `cargo build`) não virarem N frames
        // (ADR-0007 ponto 3).
        state.window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        // ADR-0059 §1, ADR-0080 §1: as janelas que não são de terminal são
        // roteadas aqui, no topo -- o editor de perfil primeiro, depois a tela
        // de configurações --, e nenhum handler de janela de terminal as vê.
        match settings::route(
            window_id,
            self.settings
                .as_ref()
                .and_then(SettingsWindow::profile_editor_id),
            self.settings.as_ref().map(SettingsWindow::window_id),
        ) {
            settings::Route::ProfileEditor => {
                self.profile_editor_window_event(event);
                return;
            }
            settings::Route::Settings => {
                self.settings_window_event(event, event_loop);
                return;
            }
            settings::Route::Terminal => {}
        }
        // ADR-0043 §1: "deve ser chamado sempre que um evento de janela
        // novo é recebido e antes dele ser tratado pela aplicação" -- o
        // adaptador precisa ver todo `WindowEvent`, mesmo os que `App`
        // ignora.
        if let Some(state) = self.windows.get_mut(&window_id) {
            state.access_adapter.process_event(&state.window, &event);
        }
        // ADR-0124: the open settings screen blocks the terminal windows. On
        // Windows the OS does it (ADR-0064 §2) and this is a no-op; elsewhere
        // no keyboard, pointer or close event gets past here.
        let logically_blocked = !cfg!(windows) && self.settings.is_some();
        if let terminal_modal::Gate::Discard {
            bring_modal_to_front,
            cursor_left,
        } = terminal_modal::gate(logically_blocked, &event)
        {
            if cursor_left && let Some(state) = self.windows.get_mut(&window_id) {
                state.cursor_left();
                state.show_blocked_cursor();
            }
            if bring_modal_to_front && let Some(settings) = &self.settings {
                settings.bring_modal_to_front();
            }
            return;
        }
        // ADR-0105 section 2: any window event may have changed the workspace
        // (a tab, a group, a split, a title); the tree is rebuilt later, only
        // with a phone connected, and only if it really changed.
        self.remote.mark_tree_dirty();
        // ADR-0095 §2: the one place that notices a tab being activated or
        // created, whatever gesture did it (see `task_manager_guard_end`).
        let task_manager_guard = self.task_manager_guard_begin();
        match event {
            WindowEvent::CloseRequested => {
                self.request_close_window(window_id, event_loop);
            }
            WindowEvent::Resized(size) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.mark_session_dirty(); // RF-3.2: redimensionar a janela
                    state.remember_shown_placement();
                    state.remember_normal_size(size);
                }
                if let (Some(state), Some(gpu)) = (self.windows.get_mut(&window_id), &self.gpu) {
                    state.resize_to(size.width, size.height, gpu, self.cell_metrics, &self.style);
                    // A janela de configurações é possuída (ADR-0064): some e
                    // volta com a dona, sem `Resized` próprio garantido. A
                    // restauração da dona é o sinal de que ela reapareceu.
                    if window_size_is_usable(size.width, size.height, state.window.is_minimized())
                        && let Some(settings) = &mut self.settings
                    {
                        settings.refresh_after_show();
                    }
                }
            }
            WindowEvent::Moved(_) => {
                // RF-3.2: mover a janela. A gravação lê a geometria de novo,
                // fresca (`WindowState::session_placement`); aqui só se
                // guarda a última vista com a janela exibida, para o caso
                // de a gravação cair com ela minimizada.
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.mark_session_dirty();
                    state.remember_shown_placement();
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.scale = scale_factor as f32;
                    // PRD-024: the widths the task manager measured belong to
                    // the old scale (ADR-0096 §5).
                    if let Some(view) = state.task_manager.as_mut() {
                        view.measure.clear();
                    }
                }
                // `cell_metrics` é global (ADR-0015/ADR-0030 -- uma
                // medição serve todas as janelas), então uma mudança de
                // DPI precisa recalculá-la e reaplicar a todas as janelas,
                // não só à que mudou -- mesmo padrão de `apply_zoom`. Sem
                // isto, a grade fica presa na métrica da escala antiga
                // (costura de pixel/glyph borrado) até outro gatilho
                // (zoom, reload de config, nova janela) recalcular.
                let font_size_px = self.effective_font_size_px();
                let line_height_px = font_size_px * self.config.terminal.font.line_height as f32;
                if let Some(gpu) = &mut self.gpu {
                    let (cell_width, cell_height) = gpu
                        .text_measurer()
                        .measure_mono_cell(font_size_px, line_height_px);
                    self.cell_metrics = snap_cell_metrics_to_pixel_grid(
                        cell_width,
                        cell_height,
                        scale_factor as f32,
                    );
                    gpu.text_measurer()
                        .align_mono_advance_to(self.cell_metrics.width, font_size_px);
                }
                let cell_metrics = self.cell_metrics;
                let style = self.style;
                let gpu = self.gpu.as_ref();
                for state in self.windows.values_mut() {
                    if let Some(gpu) = gpu {
                        let size = state.window.inner_size();
                        state.resize_to(size.width, size.height, gpu, cell_metrics, &style);
                    }
                    state.window.request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.focused = false;
                }
                self.release_window_input(window_id);
            }
            WindowEvent::Focused(true) => {
                if self.windows.contains_key(&window_id) {
                    self.focus_order.touch(window_id);
                }
                // RF-5.24: cursor volta de vazado para cheio ao ganhar foco.
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.focused = true;
                    state.cursor_blink.reset(Instant::now());
                    state.window.request_redraw();
                }
                // ADR-0124: a blocked window that gains the focus (alt-tab, a
                // click on its frame) hands it to the modal on top, the way a
                // disabled window does on Windows. Where the `winit` cannot
                // focus a window (Wayland) this does nothing, and the mask
                // and the gate still hold.
                if !cfg!(windows)
                    && let Some(settings) = &self.settings
                {
                    settings.bring_modal_to_front();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.modifiers = input::modifiers_from(modifiers.state());
                }
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                self.dispatch_keyboard_input(window_id, key, event_loop);
            }
            // Composição de IME (CJK) e tecla morta já resolvida pelo SO
            // (ABNT2) -- passam direto pro terminal, sem consultar
            // keybind nenhum (ADR-0008).
            WindowEvent::Ime(Ime::Commit(text)) => {
                let max_visible_rows =
                    self.config.appearance.session_picker.max_visible_rows as usize;
                // A text field, dialog or overlay that would have taken the
                // keys takes the composed text too; only the rest reaches
                // the pane.
                if let Some(state) = self.windows.get_mut(&window_id)
                    && state.commit_text_to_capture(&text, max_visible_rows)
                {
                    state.window.request_redraw();
                } else if let Some(state) = self.windows.get(&window_id)
                    // PRD-024 RF-24.5, ADR-0095 §3: with the task manager open
                    // no text reaches the pane (it would be typed blind).
                    && state.task_manager.is_none()
                    && let Some(runtime) = state.active_runtime()
                {
                    runtime.terminal.write(text.into_bytes());
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.dispatch_mouse_wheel(window_id, delta);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.dispatch_cursor_moved(window_id, position);
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(state) = self.windows.get_mut(&window_id) {
                    state.cursor_left();
                }
            }
            WindowEvent::MouseInput {
                state: pressed,
                button,
                ..
            } => {
                self.dispatch_mouse_input(window_id, pressed, button, event_loop);
            }
            WindowEvent::RedrawRequested => {
                self.redraw(window_id);
            }
            _ => {}
        }
        // ADR-0037 §2: roda uma vez por evento de janela, depois de
        // qualquer clique/atalho que possa ter ativado uma aba `NotStarted`
        // (clique na aba, `Ctrl+Tab`, `Ctrl+PageDown`, índice, passo de
        // grupo, expansão de grupo colapsado) e antes do próximo evento --
        // sem-op quando a aba ativa já está `Running`, o caso comum.
        //
        // ADR-0095 §2: antes disso, a checagem única de "ativou ou criou aba".
        self.task_manager_guard_end(window_id, task_manager_guard);
        if let Some(state) = self.windows.get_mut(&window_id) {
            state.ensure_active_tab_started(
                self.cell_metrics,
                &self.proxy,
                Instant::now(),
                &self.style,
                &self.term_params,
                &self.config,
                &self.config.project_file,
                &self.startup_directory,
            );
        }
        self.schedule_next_wake(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.schedule_next_wake(event_loop);
    }

    /// Safety net: the normal path already stopped the remote access in
    /// `close_window_unconditionally`; this is a no-op then.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.stop_remote(porecatu_remote::StopReason::Quitting);
    }
}

impl App {
    /// RF-11.24: entrega `pending_startup_warnings` (montados em
    /// `App::new`, antes de qualquer janela existir) à primeira janela do
    /// processo -- chamado nos dois caminhos de `resumed` (modo posicional
    /// e modo normal), porque a config é lida sempre, independente de
    /// sessão. Sem efeito se a lista já foi drenada (`resumed` só roda uma
    /// vez de verdade: a guarda `!self.windows.is_empty()` no topo garante
    /// isso).
    fn deliver_pending_startup_warnings(&mut self) {
        if self.pending_startup_warnings.is_empty() {
            return;
        }
        let Some(state) = self.windows.values_mut().next() else {
            return;
        };
        let now = Instant::now();
        for notice in self.pending_startup_warnings.drain(..) {
            let (severity, title, body) = notice.compose(&self.catalog);
            state.warnings.push(severity, title, body, now);
        }
        state.window.request_redraw();
    }

    /// ADR-0043 §1/§3: roteia o evento do adaptador de acessibilidade
    /// daquela janela. `InitialTreeRequested` (o cliente acabou de
    /// conectar) monta e entrega a árvore inteira -- `Adapter::update_if_
    /// active` só chama a função se ele seguir ativo no instante da
    /// chamada, então não há corrida com uma desativação que chegou entre
    /// os dois eventos. `ActionRequested` é despachado só para o gerenciador
    /// de tarefas (ADR-0095 §10: o botão do app e as linhas da lista; o resto
    /// da árvore expõe, não interage -- RF-11.17/18, dívida no roadmap), e
    /// `AccessibilityDeactivated` não
    /// precisa de nada do lado de `App`: o adaptador já sabe que ficou
    /// inativo, e a próxima `update_if_active` vira no-op sozinha.
    fn handle_accesskit_event(&mut self, event: accesskit_winit::Event) {
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.refresh_access_tree(event.window_id);
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                self.run_task_manager_access_action(
                    event.window_id,
                    request.target_node,
                    request.action,
                );
            }
            _ => {}
        }
    }

    /// Ponto único de atualização da árvore (ADR-0043 §3): chamado daqui
    /// (árvore inicial) e de `schedule_next_wake` (na volta do event loop,
    /// nunca dentro do caminho de render). `update_if_active` decide
    /// sozinho se há cliente conectado -- sem leitor de tela, a função de
    /// montagem nem roda, custo zero. Nunca chama `request_redraw`: a
    /// árvore e o frame são consumidores independentes do mesmo estado.
    fn refresh_access_tree(&mut self, window_id: WindowId) {
        // Cada janela tem a sua árvore: a do editor de perfil e a da tela.
        if self
            .settings
            .as_ref()
            .is_some_and(|settings| settings.profile_editor_id() == Some(window_id))
        {
            self.refresh_profile_editor_access_tree();
            return;
        }
        if self
            .settings
            .as_ref()
            .is_some_and(|settings| settings.window_id() == window_id)
        {
            self.refresh_settings_access_tree();
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        let measurer = gpu.text_measurer();
        let style = &self.style;
        let home = self.startup_directory.as_deref();
        let git_remotes = &self.git_remotes;
        let catalog = &self.catalog;
        let language = &self.language_tag;
        let background = self.config.task_manager.background_monitoring;
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        state.refresh_access_tree(
            style,
            home,
            measurer,
            git_remotes,
            catalog,
            language,
            background,
        );
    }

    /// PRD-000/etapa 6 da F6: primeiro `Wakeup::TabDirty` do processo é a
    /// aproximação de "primeiro byte do PTY" (o motor só acorda o wakeup
    /// quando tem dado novo para desenhar) -- reporta o trecho desde `main`
    /// e arma [`Self::pending_first_frame_since`] pro próximo `redraw`
    /// fechar o segundo trecho. No-op (sem tocar `Instant::now()`) sem
    /// `PORECATU_TRACE` ou depois da primeira vez.
    fn mark_first_pty_output(&mut self) {
        if !trace::enabled() || self.first_pty_output_reported {
            return;
        }
        self.first_pty_output_reported = true;
        trace::report("main -> primeiro byte do PTY", self.process_start);
        self.pending_first_frame_since = Some(Instant::now());
    }

    fn dispatch_keyboard_input(
        &mut self,
        window_id: WindowId,
        key: KeyEvent,
        event_loop: &ActiveEventLoop,
    ) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        // PRD-000/etapa 6 da F6: início do trecho "tecla -> pixel" -- só no
        // press (`Released` não desenha nada de novo), e só com
        // `PORECATU_TRACE` setada. `redraw` consome e reporta.
        if trace::enabled() && key.state == ElementState::Pressed {
            state.key_trace_pending = Some(Instant::now());
        }
        // ADR-0022: qualquer tecla descarta animação em curso e aplica o
        // estado final na hora -- a animação nunca bloqueia input.
        state.animations.clear();
        // Tecla: o cursor reaparece aceso e o ciclo do piscar recomeça.
        if state.cursor_blink.reset(Instant::now()) {
            state.window.request_redraw();
        }

        // Cadeia de captura (ADR-0008 passo 1): diálogo modal > menu de
        // contexto > cancelamento de arraste > rename > aviso > seleção
        // (ADR-0021 §2, `Esc` limpa) > ações de aba/janela > terminal. Cada
        // nível consome a tecla por inteiro -- "um binding que casa nunca
        // cai para o terminal" vale igual pros modos de captura.
        //
        // O menu de clique direito de um campo (ADR-0115 §7) é o primeiro da
        // cadeia, acima do diálogo: o campo mascarado vive num, e o menu está
        // sempre por cima do que o abriu. `Esc` fecha só ele.
        state.drop_stale_field_menu();
        if state.field_context_menu.is_some() {
            if let Some((target, action)) = state.handle_field_menu_key(&key) {
                state.run_field_menu_action(target, action, &mut SystemClipboard);
            }
            state.window.request_redraw();
            return;
        }
        if state.dialog.is_some() {
            if let Some(action) = state.handle_dialog_key(&key) {
                self.run_dialog_action(window_id, action, event_loop);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.context_menu.is_some() {
            let menu = state.context_menu;
            if let Some(action) = state.handle_context_menu_key(&key)
                && let Some(menu) = menu
            {
                self.run_menu_action(window_id, menu, action, event_loop);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.group_context_menu.is_some() {
            let menu = state.group_context_menu;
            let mut open_move = None;
            if let Some(action) = state.handle_group_menu_key(&key)
                && let Some(menu) = menu
                && let Some(gpu) = &mut self.gpu
            {
                let outcome = state.run_group_action(
                    menu.group,
                    action,
                    gpu,
                    self.cell_metrics,
                    &self.proxy,
                    &self.startup_directory,
                    Instant::now(),
                    &self.style,
                    &self.term_params,
                    &self.config,
                    &self.config.project_file,
                    &self.catalog,
                );
                if outcome == GroupActionOutcome::OpenMoveToWindow {
                    open_move = Some((TransferPayload::Group(menu.group), menu.anchor));
                }
            }
            if let Some((payload, anchor)) = open_move {
                self.open_move_to_window(window_id, payload, anchor);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.profile_menu.is_some() {
            if let Some((target, kind)) = state.handle_profile_menu_key(&key)
                && let Some(gpu) = &mut self.gpu
            {
                state.run_profile_menu_row(
                    target,
                    kind,
                    gpu,
                    self.cell_metrics,
                    &self.proxy,
                    &self.startup_directory,
                    Instant::now(),
                    &self.style,
                    &self.term_params,
                    &self.config,
                    &self.config.project_file,
                    &self.catalog,
                );
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.terminal_context_menu.is_some() {
            let menu = state.terminal_context_menu;
            if let Some(action) =
                state.handle_terminal_menu_key(&key, &self.style, self.cell_metrics)
                && let Some(menu) = menu
            {
                self.run_terminal_menu_action(window_id, menu, action);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.group_editor.is_some() {
            let outcome = state.handle_group_editor_key(&key);
            let mut open_move = None;
            if let GroupEditorOutcome::Action(group, action) = outcome
                && let Some(gpu) = &mut self.gpu
            {
                let anchor = app_move_to_window::group_editor_anchor(
                    state.group_pill_screen_x(group, gpu, &self.style),
                    &self.style,
                    &self.config,
                );
                let outcome = state.run_group_action(
                    group,
                    action,
                    gpu,
                    self.cell_metrics,
                    &self.proxy,
                    &self.startup_directory,
                    Instant::now(),
                    &self.style,
                    &self.term_params,
                    &self.config,
                    &self.config.project_file,
                    &self.catalog,
                );
                if outcome == GroupActionOutcome::OpenMoveToWindow {
                    open_move = Some((TransferPayload::Group(group), anchor));
                }
            }
            if let Some((payload, anchor)) = open_move {
                self.open_move_to_window(window_id, payload, anchor);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.move_to_group.is_some() {
            let tab = state.move_to_group.as_ref().map(|p| p.tab);
            if let Some(target) = state.handle_move_to_group_key(&key)
                && let Some(tab) = tab
            {
                state.run_move_target(tab, target, &self.catalog);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.move_to_window.is_some() {
            let chosen = state.handle_move_to_window_key(&key);
            if let Some((payload, target)) = chosen {
                self.run_move_to_window_choice(event_loop, window_id, payload, target);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        if state.session_picker.is_some() {
            let max_visible_rows = self.config.appearance.session_picker.max_visible_rows as usize;
            let outcome = state.handle_session_picker_key(&key, max_visible_rows);
            self.resolve_session_picker_outcome(window_id, event_loop, outcome);
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        // PRD-025 RF-25.13: the connected-devices popover captures the whole
        // keyboard, like the sessions one.
        if state.devices_popover.is_some() {
            let outcome = state.handle_devices_key(&key);
            self.resolve_devices_outcome(window_id, event_loop, outcome);
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }
        // ADR-0095 §3 item 1: the task manager's row menu consumes the key
        // like the other context menus -- so, with a warning on screen, `Esc`
        // closes the menu first, not the warning.
        if state
            .task_manager
            .as_ref()
            .is_some_and(|view| view.menu.is_some())
        {
            self.task_manager_menu_key(window_id, &key);
            return;
        }
        if matches!(
            state.drag,
            Drag::TabDragging { .. } | Drag::GroupDragging { .. }
        ) && key.state == ElementState::Pressed
            && matches!(key.logical_key, Key::Named(NamedKey::Escape))
        {
            state.drag = Drag::Idle;
            state.drag_block.clear();
            state.window.set_cursor(CursorIcon::Default);
            state.window.request_redraw();
            // RF-22.16: the ghost may be on another window; take it from there.
            self.cancel_cross_drag();
            return;
        }
        if state.rename.editing_tab().is_some() {
            state.hover.dismiss();
            state.handle_rename_key(&key);
            state.window.request_redraw();
            return;
        }
        // RF-10.16: `Esc` dispensa o aviso do topo, antes de qualquer
        // outra coisa -- só quando há um aviso pra dispensar; sem isso
        // `Esc` segue pro terminal como sempre.
        if !state.warnings.is_empty()
            && key.state == ElementState::Pressed
            && matches!(key.logical_key, Key::Named(NamedKey::Escape))
        {
            state.warnings.dismiss_top();
            state.window.request_redraw();
            return;
        }
        // ADR-0021 §2: `Esc` limpa a seleção -- depois do rename e do
        // diálogo (já resolvidos acima), antes da tabela de keybindings.
        if !state.selection.is_empty()
            && key.state == ElementState::Pressed
            && matches!(key.logical_key, Key::Named(NamedKey::Escape))
        {
            state.selection.clear();
            state.window.request_redraw();
            return;
        }

        // Gerenciador de tarefas (PRD-024, ADR-0095 §3): depois do diálogo,
        // dos menus, dos popovers, do rename e do `Esc` de aviso, e antes da
        // busca. Fechado, nada muda. Aberto, o teclado nunca chega ao
        // painel: navegação, "Ir para a aba" e `Esc` são do gerenciador, as
        // ações que não miram o painel seguem para `handle_tab_action_key`
        // logo abaixo, e **todo o resto é engolido**.
        //
        // The row menu that is open is not here: it consumes the key with the
        // other menus, above (ADR-0095 §3 item 1). Opening it from the
        // keyboard is `TaskKeyRoute::OpenMenu`.
        if state.task_manager.is_some() {
            let action = Chord::from_key(&key.logical_key, state.modifiers)
                .and_then(|chord| self.keymap.get(&chord).copied());
            let route = app_task_manager::task_manager_key_route(
                key.state == ElementState::Pressed,
                &key.logical_key,
                state.modifiers,
                action,
            );
            if !matches!(route, app_task_manager::TaskKeyRoute::Dispatch(_)) {
                self.run_task_manager_route(window_id, route);
                return;
            }
        }

        // Barra de busca (ADR-0041 §3): captura **parcial**, a única não
        // modal do app. Reivindica só texto imprimível, `Enter`/`Shift+
        // Enter`/`Esc` e as teclas de edição do ADR-0035
        // (`handle_search_key`/`apply_text_field_key`) -- tudo o mais
        // (inclusive `F3`, que chega ao passo 2 abaixo) cai para a tabela
        // de keybindings normalmente, diferente dos modos acima.
        if state.search.is_some() && state.handle_search_key(&key, self.cell_metrics) {
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        state.hover.dismiss();
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let outcome = state.handle_tab_action_key(
            &key,
            gpu,
            self.cell_metrics,
            &self.proxy,
            &self.startup_directory,
            Instant::now(),
            &self.style,
            &self.term_params,
            &self.config,
            &self.config.project_file,
            &self.config.panes,
            &self.keymap,
            &self.detected_profiles,
            self.config.general.confirm_close_with_process,
            &self.catalog,
        );
        match outcome {
            ActionOutcome::Handled => {
                if let Some(state) = self.windows.get(&window_id) {
                    state.window.request_redraw();
                }
            }
            ActionOutcome::OpenWindow => self.open_window(event_loop, Some(window_id)),
            ActionOutcome::CloseWindowRequested => self.request_close_window(window_id, event_loop),
            ActionOutcome::WindowEmptied => {
                self.close_window_unconditionally(window_id, event_loop);
            }
            ActionOutcome::ReloadConfig => {
                self.reload_config_now(Instant::now());
                if let Some(state) = self.windows.get(&window_id) {
                    state.window.request_redraw();
                }
            }
            ActionOutcome::OpenSettings => self.open_settings(event_loop, window_id),
            // ADR-0086 §7: a aba ativa; a lista de fixadas é do processo.
            ActionOutcome::TogglePin => {
                self.toggle_pin_of_active_tab(window_id);
                if let Some(state) = self.windows.get(&window_id) {
                    state.window.request_redraw();
                }
            }
            ActionOutcome::PinnedReordered => self.sync_pinned_order(window_id),
            // PRD-022 RF-22.24: the popover hangs just under the active tab.
            ActionOutcome::OpenMoveToWindow { group } => {
                if let Some((payload, anchor)) =
                    state.move_to_window_by_key(group, gpu, &self.style)
                {
                    self.open_move_to_window(window_id, payload, anchor);
                }
            }
            ActionOutcome::Zoom(delta) => self.apply_zoom(delta),
            ActionOutcome::CycleTheme => self.cycle_theme(),
            // ADR-0055 §3: `session.save_named` abre em edição (campo em
            // foco), `session.open_list` em navegação.
            ActionOutcome::OpenSessionPicker { edit_name } => {
                state.open_session_picker(edit_name);
                state.window.request_redraw();
            }
            // ADR-0076 §5: o painel focado da aba ativa.
            ActionOutcome::SshReconnect => {
                let target = state.workspace.active_tab().and_then(|tab| {
                    state
                        .workspace
                        .tab(tab)
                        .map(|t| (tab, t.panes().focused_id()))
                });
                if let Some((tab, pane)) = target {
                    self.ssh_reconnect_pane((window_id, tab, pane), Instant::now());
                }
            }
            // PRD-024 RF-24.1, ADR-0095 §8: the window's mode, not the pane's.
            ActionOutcome::ToggleTaskManager => self.toggle_task_manager(window_id),
            // PRD-025 RF-25.15. `toggle` writes `[remote] enabled` by key (ADR-0107
            // section 7) and lets the hot reload apply it. `pair` opens the
            // settings screen on "Acesso remoto" and asks for the QR when the
            // relay is connected (ADR-0107 section 7). `disconnect_all` ends
            // every session with `goodbye{normal}` and keeps the devices
            // paired (RF-25.13); with no host there is nothing to do.
            ActionOutcome::Remote(request) => match request {
                RemoteAction::Toggle => self.toggle_remote_enabled(window_id),
                RemoteAction::Pair => self.remote_pair_gesture(event_loop, window_id),
                RemoteAction::DisconnectAll => self.remote_disconnect_all(),
            },
            // ADR-0095 §3 item 4: with the task manager open nothing that was
            // not claimed above goes on -- not to the pane, and not to the
            // dormant SSH pane that `Enter` would connect.
            ActionOutcome::Unhandled if state.task_manager.is_some() => {
                state.window.request_redraw();
            }
            ActionOutcome::Unhandled if state.dormant_focused_pane().is_some() => {
                // RF-20.33: o painel SSH restaurado só entende `Enter`. Nenhuma
                // outra tecla chega a ele -- não há processo para recebê-la.
                if let Some((tab, pane)) = state.dormant_focused_pane() {
                    let enter = key.state == ElementState::Pressed
                        && key.logical_key == Key::Named(NamedKey::Enter)
                        && !state.modifiers.ctrl
                        && !state.modifiers.alt;
                    let gesture = if enter {
                        profile_spawn::PaneGesture::Enter
                    } else {
                        profile_spawn::PaneGesture::Key
                    };
                    if profile_spawn::gesture_connects(gesture) {
                        state.connect_dormant_pane(
                            tab,
                            pane,
                            &self.config,
                            &self.startup_directory,
                            Instant::now(),
                        );
                    }
                    state.window.request_redraw();
                }
            }
            ActionOutcome::Unhandled => {
                if let Some(runtime) = state.active_runtime() {
                    // Modos lidos agora, não do snapshot do último frame
                    // (que pode estar obsoleto -- ex.: o programa acabou
                    // de ligar DECCKM e ainda não houve redraw).
                    let scrolled = input::handle_keyboard_input(
                        &runtime.terminal,
                        &runtime.terminal.modes(),
                        &key,
                        state.modifiers,
                        self.config.terminal.scrollback.scroll_on_input,
                    );
                    if scrolled {
                        state.window.request_redraw();
                    }
                }
            }
        }
    }

    /// Clique com o popover de sessões aberto (ADR-0055 §3): item de
    /// salvar entra em edição (ou, já em edição, posiciona o cursor no
    /// campo -- mesmo padrão de `dispatch_group_editor_click` logo
    /// abaixo); linha restaura, `X` pede exclusão sem restaurar nem mexer
    /// no realce; fora de tudo isso, ou botão que não é o esquerdo,
    /// fecha. O que sai do clique é o mesmo `PickerOutcome` que o
    /// teclado produz, resolvido pelo mesmo ponto único
    /// (`App::resolve_session_picker_outcome`) -- clicar numa linha boa e
    /// dar `Enter` sobre ela têm de convergir para o mesmo efeito.
    fn dispatch_session_picker_click(
        &mut self,
        window_id: WindowId,
        logical_point: (f32, f32),
        button: MouseButton,
        event_loop: &ActiveEventLoop,
    ) {
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        let Some(picker) = &state.session_picker else {
            return;
        };
        let layout = overlay::layout_session_picker(
            picker,
            &self.config,
            &self.style,
            state.logical_width,
            bar_height(&self.style),
            is_macos(),
            state.logical_width,
            state.logical_height,
        );
        let hit = overlay::session_picker_hit(&layout, logical_point);

        if button != MouseButton::Left {
            self.resolve_session_picker_outcome(window_id, event_loop, PickerOutcome::Close);
            return;
        }

        let max_visible_rows = self.config.appearance.session_picker.max_visible_rows as usize;
        let outcome = match hit {
            Some(overlay::SessionPickerHit::SaveArea) => {
                let Some(picker) = &mut state.session_picker else {
                    return;
                };
                // Sai da borda de `picker.mode()` como um `Option<String>`
                // **antes** de chamar qualquer método `&mut self` sobre
                // `picker` -- nada de casar `picker.mode()` e mutar
                // `picker` dentro do mesmo braço.
                let editing_buffer = match picker.mode() {
                    SessionMode::EditingName(field) => Some(field.text().to_string()),
                    SessionMode::Browsing => None,
                };
                match editing_buffer {
                    None => picker.enter_editing(),
                    Some(buffer) => {
                        let byte_index = app_field_menu::overlay_input_byte_at(
                            &buffer,
                            layout.save_rect,
                            &self.config,
                            logical_point.0,
                            gpu.text_measurer(),
                        );
                        picker.click_name_at(byte_index);
                        state.mouse_button_down = Some(button);
                    }
                }
                PickerOutcome::None
            }
            Some(overlay::SessionPickerHit::DeleteRow(index)) => {
                let Some(picker) = &mut state.session_picker else {
                    return;
                };
                picker.click_delete(index)
            }
            Some(overlay::SessionPickerHit::Row(index)) => {
                let Some(picker) = &mut state.session_picker else {
                    return;
                };
                picker.click_row(index, max_visible_rows)
            }
            None => PickerOutcome::Close,
        };
        self.resolve_session_picker_outcome(window_id, event_loop, outcome);
    }

    /// A click with the popover of the connected devices open (PRD-025
    /// RF-25.13): the "Disconnect" of a row and the two items act -- by the
    /// same `DevicesOutcome` the keyboard produces, resolved by the same point
    /// (`App::resolve_devices_outcome`); the body of a row and the padding
    /// are the popover, and consume the click; outside it, or any button that
    /// is not the left one, closes.
    fn dispatch_devices_click(
        &mut self,
        window_id: WindowId,
        logical_point: (f32, f32),
        button: MouseButton,
        event_loop: &ActiveEventLoop,
    ) {
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let Some(state) = self.windows.get(&window_id) else {
            return;
        };
        let layout = overlay::layout_devices_popover(
            state.connected_devices.len(),
            &self.catalog,
            &self.config,
            &self.style,
            state.logical_width,
            bar_height(&self.style),
            is_macos(),
            state.logical_width,
            state.logical_height,
            gpu.text_measurer(),
        );
        let outcome = if button != MouseButton::Left {
            DevicesOutcome::Close
        } else {
            match overlay::devices_popover_hit(&layout, &state.connected_devices, logical_point) {
                Some(target) => DevicesOutcome::from(target),
                None if tab_bar::rect_contains(layout.popover_rect, logical_point) => {
                    DevicesOutcome::None
                }
                None => DevicesOutcome::Close,
            }
        };
        self.resolve_devices_outcome(window_id, event_loop, outcome);
    }

    /// Clique com o editor de grupo aberto: campo foca, swatch foca e
    /// **aplica** a cor (clique não segue a semântica "realça, `Enter`
    /// aciona" do teclado -- um clique num color picker já é a escolha,
    /// mesmo padrão de clicar um item do menu de contexto), ação foca e
    /// **executa**. Fora de tudo isso, ou botão que não é o esquerdo,
    /// fecha.
    fn dispatch_group_editor_click(
        &mut self,
        window_id: WindowId,
        logical_point: (f32, f32),
        button: MouseButton,
    ) {
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        let Some(group) = state.group_editor.as_ref().map(|e| e.group) else {
            return;
        };
        let anchor_x = state.group_pill_screen_x(group, gpu, &self.style);
        let layout = overlay::layout_group_editor(
            anchor_x,
            bar_height(&self.style),
            &self.config,
            state.logical_width,
            state.logical_height,
        );
        let hit = overlay::group_editor_hit(&layout, logical_point);

        if button != MouseButton::Left {
            state.group_editor = None;
            return;
        }
        match hit {
            Some(overlay::GroupEditorHit::NameField) => {
                if let Some(editor) = &mut state.group_editor {
                    let buffer = editor.name_buffer().to_string();
                    let byte_index = app_field_menu::overlay_input_byte_at(
                        &buffer,
                        layout.name_input_rect,
                        &self.config,
                        logical_point.0,
                        gpu.text_measurer(),
                    );
                    editor.click_name_at(byte_index);
                    state.mouse_button_down = Some(button);
                }
            }
            Some(overlay::GroupEditorHit::Swatch(index)) => {
                if let Some(editor) = &mut state.group_editor {
                    editor.set_focus(EditorRegion::Swatches);
                    editor.set_swatch_highlight(index);
                }
                state.set_group_color_now(group, GroupColor::ALL[index]);
            }
            Some(overlay::GroupEditorHit::Action(index)) => {
                if let Some(editor) = &mut state.group_editor {
                    editor.set_focus(EditorRegion::Actions);
                    editor.set_action_highlight(index);
                }
                let action = group_menu::EDITOR_ACTION_ORDER[index];
                let outcome = state.run_group_action(
                    group,
                    action,
                    gpu,
                    self.cell_metrics,
                    &self.proxy,
                    &self.startup_directory,
                    Instant::now(),
                    &self.style,
                    &self.term_params,
                    &self.config,
                    &self.config.project_file,
                    &self.catalog,
                );
                if outcome == GroupActionOutcome::OpenMoveToWindow {
                    let anchor = app_move_to_window::group_editor_anchor(
                        anchor_x,
                        &self.style,
                        &self.config,
                    );
                    self.open_move_to_window(window_id, TransferPayload::Group(group), anchor);
                }
            }
            None => {
                state.group_editor = None;
            }
        }
    }

    fn dispatch_mouse_wheel(&mut self, window_id: WindowId, delta: MouseScrollDelta) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        if state.dialog.is_some()
            || state.context_menu.is_some()
            || state.group_context_menu.is_some()
            || state.profile_menu.is_some()
            || state.terminal_context_menu.is_some()
            || state.field_context_menu.is_some()
            || state.group_editor.is_some()
        {
            return;
        }
        // ADR-0023: única lista rolável do chrome -- o tamanho é o número
        // de grupos do usuário, não conhecido em tempo de escrita, ao
        // contrário das listas de ação (que não rolam, §2.16). `overlay.rs`
        // deriva o deslocamento a partir de `highlighted`, então rolar é
        // só mover o realce -- mesmo efeito de `ArrowUp`/`ArrowDown`
        // (`handle_move_to_group_key`).
        if let Some(popover) = &mut state.move_to_group {
            let notches = match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(pos) => (pos.y / 20.0) as f32,
            };
            if notches != 0.0 {
                popover.move_highlight(-notches.signum() as isize);
                state.window.request_redraw();
            }
            return;
        }
        // "Move to window..." has the anatomy of the popover above, and so
        // the wheel moves its highlight the same way.
        if let Some((_, popover)) = &mut state.move_to_window {
            let notches = match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(pos) => (pos.y / 20.0) as f32,
            };
            if notches != 0.0 {
                popover.move_highlight(-notches.signum() as isize);
                state.window.request_redraw();
            }
            return;
        }
        // Popover de sessões (`session_picker.rs`, nota do módulo): roda
        // rola a lista sem mexer no realce -- gesto independente do
        // teclado, ao contrário do popover de destino acima.
        if let Some(picker) = &mut state.session_picker {
            let notches = match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(pos) => (pos.y / 20.0) as f32,
            };
            if notches != 0.0 {
                let max_visible_rows =
                    self.config.appearance.session_picker.max_visible_rows as usize;
                picker.scroll_by(-notches.signum() as isize, max_visible_rows);
                state.window.request_redraw();
            }
            return;
        }
        // Popover de aparelhos conectados: a lista não rola (uma linha por
        // aparelho), e a roda não passa por baixo dele, nem para a trilha nem
        // para o painel.
        if state.devices_popover.is_some() {
            return;
        }
        if state.in_bar(state.cursor_position.1, &self.style) {
            // Espec §2.18: "roda do mouse sobre a barra rola a trilha na
            // horizontal, com ou sem Shift... passo de 90px por notch".
            let notches = match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(pos) => (pos.y / 20.0) as f32,
            };
            if notches != 0.0 {
                // Saturado no próximo redraw por `overflow_state` (o piso é
                // negativo com a trilha estourada, ADR-0118).
                state.scroll_offset -= notches.signum() * self.style.overflow_scroll_step;
                state.window.request_redraw();
            }
        } else if state.task_manager.is_some() {
            // PRD-024 RF-24.5, ADR-0095 §4: the content area belongs to the
            // task manager; the wheel never reaches a pane (no scrollback, no
            // mouse report). It scrolls the list when over it.
            let notches = match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                MouseScrollDelta::PixelDelta(pos) => (pos.y / 20.0) as f32,
            };
            let point = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            if state.task_manager_wheel(point, notches, &self.style, &self.config) {
                // The rows moved under the cursor: a tooltip of the old row
                // would be of another one now.
                state.hover.dismiss();
                state.window.request_redraw();
            }
        } else if let Some((pane, cell)) = state.cell_at_cursor(self.cell_metrics, &self.style)
            && let Some(tab) = state.workspace.active_tab()
            && let Some(runtime) = state.panes.get(&(tab, pane))
        {
            // RF-6.21: roda do mouse mira o painel **sob o cursor**, não o
            // focado -- é gesto de mouse, não de teclado (ADR-0008).
            let scrolled = input::handle_mouse_wheel(
                &runtime.terminal,
                &runtime.terminal.modes(),
                delta,
                state.modifiers,
                cell,
                self.config.terminal.scrollback.scroll_multiplier,
                self.config.terminal.scrollback.alternate_scroll,
            );
            if scrolled {
                state.window.request_redraw();
            }
        }
    }

    fn dispatch_cursor_moved(
        &mut self,
        window_id: WindowId,
        position: winit::dpi::PhysicalPosition<f64>,
    ) {
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        state.cursor_position = (position.x, position.y);

        // Espec §2.16: "hover e foco por teclado são o mesmo estado
        // visual, mutuamente exclusivos" -- mover o mouse sobre o menu
        // move o realce. Menu aberto não faz mais nada com o movimento do
        // mouse (sem hover de barra, sem seleção de terminal).
        //
        // O menu do campo (ADR-0115 §7) é o primeiro: itens recomputados do
        // campo vivo; o mouse fora das linhas tira o realce, sobre um item
        // desabilitado o realce não muda.
        state.drop_stale_field_menu();
        if let Some(menu) = state.field_context_menu {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            if let Some(items) = state.field_menu_items(menu.target) {
                let layout = overlay::layout_field_menu(
                    menu.anchor,
                    &self.config,
                    state.logical_width,
                    state.logical_height,
                );
                if let Some(open) = state.field_context_menu.as_mut() {
                    match overlay::field_menu_hit(&layout, logical_point) {
                        Some(index) => open.set_highlight_item(index, &items),
                        None => open.set_highlight(None),
                    }
                }
            }
            state.window.request_redraw();
            return;
        }
        if let Some(menu) = &mut state.context_menu {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let layout = overlay::layout_context_menu(
                menu,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if let Some(index) = overlay::context_menu_hit(&layout, logical_point) {
                menu.set_highlight(index);
            }
            state.window.request_redraw();
            return;
        }
        // Menu de contexto de grupo: mesmo tratamento do menu de aba acima.
        if let Some(menu) = &mut state.group_context_menu {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let is_collapsed = state
                .workspace
                .group(menu.group)
                .is_some_and(|g| g.is_collapsed());
            let tab_count = state
                .workspace
                .group(menu.group)
                .map(|g| g.tabs().len())
                .unwrap_or(0);
            let item_count =
                group_menu::group_action_items(&self.catalog, is_collapsed, tab_count).len();
            let layout = overlay::layout_group_menu(
                menu,
                item_count,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if let Some(index) = overlay::group_menu_hit(&layout, logical_point) {
                menu.set_highlight(index);
            }
            state.window.request_redraw();
            return;
        }
        // Menu de perfis: mesmo tratamento.
        if let Some(menu) = &mut state.profile_menu {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let layout = overlay::layout_profile_menu(
                menu,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if let Some(index) = overlay::profile_menu_hit(&layout, logical_point) {
                menu.set_highlight(index);
            }
            state.window.request_redraw();
            return;
        }
        // Menu de contexto do terminal: mesmo tratamento dos dois acima.
        if let Some(anchor) = state.terminal_context_menu.as_ref().map(|m| m.anchor) {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            // RF-6.21: o menu mira o painel que estava sob o cursor no
            // clique que o abriu (`menu.anchor`) -- recomputado a cada
            // navegação, nunca guardado (nota do módulo `terminal_menu.rs`).
            let items = match state.pane_and_rect_at(&self.style, anchor) {
                Some((tab, pane, pane_rect)) => terminal_menu_context_items(
                    &state.panes,
                    tab,
                    &self.style,
                    self.cell_metrics,
                    pane_rect,
                    pane,
                    anchor,
                ),
                None => terminal_menu_items(false, false),
            };
            let menu = state.terminal_context_menu.as_ref().expect("checado acima");
            let layout = overlay::layout_terminal_menu(
                menu,
                items.len(),
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if let Some(index) = overlay::terminal_menu_hit(&layout, logical_point)
                && let Some(menu) = state.terminal_context_menu.as_mut()
            {
                menu.set_highlight(index, &items);
            }
            state.window.request_redraw();
            return;
        }
        // Menu da linha do gerenciador de tarefas (PRD-024): mesmo
        // tratamento, com os itens recomputados da linha viva.
        if let Some(menu) = state.task_manager.as_ref().and_then(|view| view.menu) {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            if let Some(items) = state.open_task_menu_items() {
                let layout = overlay::layout_anchored_menu(
                    menu.anchor,
                    items.len(),
                    &self.config,
                    state.logical_width,
                    state.logical_height,
                );
                if let Some(index) = overlay::terminal_menu_hit(&layout, logical_point)
                    && let Some(open) = state
                        .task_manager
                        .as_mut()
                        .and_then(|view| view.menu.as_mut())
                {
                    open.set_highlight(index, &items);
                }
            }
            state.window.request_redraw();
            return;
        }
        // Editor de grupo: hover move o realce dentro da faixa de
        // swatches/lista de ações -- o campo de nome não tem realce
        // próprio (espec. §2.10: só faixa e lista navegam por realce).
        if let Some(group) = state.group_editor.as_ref().map(|e| e.group) {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            if let Some(gpu) = &mut self.gpu {
                let anchor_x = state.group_pill_screen_x(group, gpu, &self.style);
                if let Some(editor) = &mut state.group_editor {
                    let layout = overlay::layout_group_editor(
                        anchor_x,
                        bar_height(&self.style),
                        &self.config,
                        state.logical_width,
                        state.logical_height,
                    );
                    // Arraste dentro do campo de nome (ADR-0035): só entra
                    // aqui com o botão esquerdo já pressionado a partir de
                    // um clique no próprio campo (é o único lugar que arma
                    // `mouse_button_down` no editor de grupo, ver
                    // `dispatch_group_editor_click`) -- não conflita com o
                    // hover de swatch/ação abaixo, que não olha o botão.
                    if state.mouse_button_down == Some(MouseButton::Left)
                        && editor.focus() == EditorRegion::Name
                    {
                        let buffer = editor.name_buffer().to_string();
                        let byte_index = app_field_menu::overlay_input_byte_at(
                            &buffer,
                            layout.name_input_rect,
                            &self.config,
                            logical_point.0,
                            gpu.text_measurer(),
                        );
                        editor.drag_name_to(byte_index);
                    } else {
                        match overlay::group_editor_hit(&layout, logical_point) {
                            Some(overlay::GroupEditorHit::Swatch(i)) => {
                                editor.set_focus(EditorRegion::Swatches);
                                editor.set_swatch_highlight(i);
                            }
                            Some(overlay::GroupEditorHit::Action(i)) => {
                                editor.set_focus(EditorRegion::Actions);
                                editor.set_action_highlight(i);
                            }
                            Some(overlay::GroupEditorHit::NameField) | None => {}
                        }
                    }
                }
            }
            state.window.request_redraw();
            return;
        }
        // Popover de destino: hover move o realce entre as linhas
        // visíveis -- sem rolar por hover, só o realce por teclado arrasta
        // a janela visível (nota de `overlay.rs`).
        if let Some(popover) = &mut state.move_to_group {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let layout = overlay::layout_move_to_group(
                popover,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if let Some(index) = overlay::move_to_group_hit(&layout, logical_point) {
                popover.set_highlight(index);
            }
            state.window.request_redraw();
            return;
        }

        // "Move to window...": hover moves the highlight between the visible
        // rows, as in the popover above.
        if let Some((_, popover)) = &mut state.move_to_window {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let layout = overlay::layout_move_to_window(
                popover,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if let Some(index) = overlay::move_to_group_hit(&layout, logical_point) {
                popover.set_highlight(index);
            }
            state.window.request_redraw();
            return;
        }

        // Popover de sessões: hover move o realce entre item de salvar e
        // linhas -- mesmo estado do teclado (ADR-0055 §3) -- e arrasta
        // dentro do campo em modo de edição, mesmo padrão do editor de
        // grupo/busca (só entra com o botão esquerdo já pressionado a
        // partir de um clique no próprio campo).
        if state.session_picker.is_some() {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let max_visible_rows = self.config.appearance.session_picker.max_visible_rows as usize;
            let layout = {
                let picker = state.session_picker.as_ref().expect("checado acima");
                overlay::layout_session_picker(
                    picker,
                    &self.config,
                    &self.style,
                    state.logical_width,
                    bar_height(&self.style),
                    is_macos(),
                    state.logical_width,
                    state.logical_height,
                )
            };
            if state.mouse_button_down == Some(MouseButton::Left)
                && let Some(gpu) = &mut self.gpu
                && let Some(picker) = &mut state.session_picker
            {
                let editing_buffer = match picker.mode() {
                    SessionMode::EditingName(field) => Some(field.text().to_string()),
                    SessionMode::Browsing => None,
                };
                if let Some(buffer) = editing_buffer {
                    let byte_index = app_field_menu::overlay_input_byte_at(
                        &buffer,
                        layout.save_rect,
                        &self.config,
                        logical_point.0,
                        gpu.text_measurer(),
                    );
                    picker.drag_name_to(byte_index);
                }
            } else if let Some(picker) = &mut state.session_picker {
                match overlay::session_picker_hit(&layout, logical_point) {
                    Some(overlay::SessionPickerHit::Row(index)) => {
                        picker.set_highlight(SessionHighlight::Row(index), max_visible_rows);
                    }
                    Some(overlay::SessionPickerHit::SaveArea) => {
                        picker.set_highlight(SessionHighlight::Save, max_visible_rows);
                    }
                    _ => {}
                }
            }
            state.window.request_redraw();
            return;
        }

        // Popover de aparelhos conectados: o hover move o realce, o mesmo
        // estado do teclado.
        if state.devices_popover.is_some() {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            if let Some(gpu) = &mut self.gpu {
                let layout = overlay::layout_devices_popover(
                    state.connected_devices.len(),
                    &self.catalog,
                    &self.config,
                    &self.style,
                    state.logical_width,
                    bar_height(&self.style),
                    is_macos(),
                    state.logical_width,
                    state.logical_height,
                    gpu.text_measurer(),
                );
                if let Some(target) =
                    overlay::devices_popover_hit(&layout, &state.connected_devices, logical_point)
                    && let Some(popover) = &mut state.devices_popover
                {
                    popover.set_highlight(target, &state.connected_devices);
                }
            }
            state.window.request_redraw();
            return;
        }

        // Arraste dentro do campo da busca (ADR-0035/ADR-0041 §3): mesmo
        // padrão do editor de grupo -- só entra aqui com o botão esquerdo
        // já pressionado a partir de um clique no próprio campo (o único
        // lugar que arma `mouse_button_down` na busca).
        if state.mouse_button_down == Some(MouseButton::Left)
            && let Some(pane) = state.search.as_ref().map(SearchBarState::pane)
            && let Some(gpu) = &mut self.gpu
        {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            // ADR-0053 §14: a busca se posiciona sobre o quadro do painel
            // em que foi aberta, não sobre a aba inteira.
            let box_rect = state.pane_box_rect(&self.style, pane);
            let layout = search_bar::layout_search_bar(box_rect, &self.style);
            let measurer = gpu.text_measurer();
            if let Some(search) = state.search.as_mut() {
                let byte_index = app_field_menu::search_byte_at(
                    search.field().text(),
                    layout.field_rect,
                    logical_point.0,
                    measurer,
                );
                search.field_mut().drag_to(byte_index);
            }
            state.window.request_redraw();
            return;
        }

        // Arraste dentro do campo de rename (ADR-0035): estende a seleção
        // pelo caractere sob o cursor -- só quando o botão esquerdo já
        // está pressionado a partir de um clique dentro do próprio campo
        // (o único lugar que arma `mouse_button_down` durante o rename,
        // `handle_bar_click`).
        if state.mouse_button_down == Some(MouseButton::Left)
            && let Some(id) = state.rename.editing_tab()
            && let Some(gpu) = &mut self.gpu
        {
            let logical_point = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let style = &self.style;
            if let Some(field_screen) =
                state.rename_field_screen_rect_now(id, style, gpu.text_measurer())
            {
                let buffer = state
                    .rename
                    .field()
                    .map(|f| f.text().to_string())
                    .unwrap_or_default();
                let byte_index = app_field_menu::rename_byte_at(
                    &buffer,
                    field_screen,
                    style,
                    logical_point.0,
                    gpu.text_measurer(),
                );
                state.rename.drag_to(byte_index);
            }
            state.window.request_redraw();
            return;
        }

        // The logical point of the press, set on the move that promotes a press
        // to a tab or group drag: that is when the content the other windows
        // draw is built (ADR-0091 §3).
        let mut promoted_press: Option<(f32, f32)> = None;
        let handled_by_drag = match &mut state.drag {
            Drag::TabPressed {
                tab,
                start,
                grab_offset,
            } => {
                let logical = (
                    position.x as f32 / state.scale,
                    position.y as f32 / state.scale,
                );
                // A pinned box drags like a track tab (ADR-0087 §5): past the
                // threshold it becomes `TabDragging`, and `redraw` gives it
                // the square ghost (it has no `TabRect` in the track layout).
                let past_threshold = (logical.0 - start.0).abs() > DRAG_THRESHOLD_PX
                    || (logical.1 - start.1).abs() > DRAG_THRESHOLD_PX;
                if past_threshold {
                    // Alvo provisório -- `redraw()` recalcula pelo cursor
                    // corrente antes de qualquer pintura ou solta usá-lo.
                    let dragging = Drag::TabDragging {
                        tab: *tab,
                        grab_offset: *grab_offset,
                        target: DragDrop::NewRun { group_index: 0 },
                    };
                    promoted_press = Some(*start);
                    state.drag = dragging;
                    state.window.set_cursor(CursorIcon::Grabbing);
                    state.hover.dismiss();
                }
                true
            }
            // The auto-scroll of the track is in `App::cross_drag_moved`: which
            // bar scrolls depends on which window the ghost is over.
            Drag::TabDragging { .. } | Drag::GroupDragging { .. } => true,
            Drag::GroupPressed {
                group,
                start,
                grab_offset,
            } => {
                let logical = (
                    position.x as f32 / state.scale,
                    position.y as f32 / state.scale,
                );
                let past_threshold = (logical.0 - start.0).abs() > DRAG_THRESHOLD_PX
                    || (logical.1 - start.1).abs() > DRAG_THRESHOLD_PX;
                if past_threshold {
                    promoted_press = Some(*start);
                    state.drag = Drag::GroupDragging {
                        group: *group,
                        grab_offset: *grab_offset,
                        preview_index: 0,
                    };
                    state.window.set_cursor(CursorIcon::Grabbing);
                    state.hover.dismiss();
                }
                true
            }
            // ADR-0053 §7: mesmo ciclo de press-arma/limiar-promove do
            // arraste de aba. Sem clone do `Workspace` (o que muda é um
            // `ratio`, não há "soltar fora" que precise descartar nada).
            Drag::PaneDividerPressed {
                tab,
                path,
                depth,
                axis,
                start,
            } => {
                let (tab, path, depth, axis, start) = (*tab, *path, *depth, *axis, *start);
                let logical = (
                    position.x as f32 / state.scale,
                    position.y as f32 / state.scale,
                );
                let past_threshold = (logical.0 - start.0).abs() > DRAG_THRESHOLD_PX
                    || (logical.1 - start.1).abs() > DRAG_THRESHOLD_PX;
                if past_threshold
                    && let Some(divider) = state.divider_at_logical_point(&self.style, start)
                {
                    state.drag = Drag::PaneDividerDragging {
                        tab,
                        path,
                        depth,
                        axis,
                        container: divider.container,
                    };
                    state.window.set_cursor(match axis {
                        SplitAxis::Vertical => CursorIcon::EwResize,
                        SplitAxis::Horizontal => CursorIcon::NsResize,
                    });
                    state.hover.dismiss();
                }
                true
            }
            // ADR-0053 §8: reencaixa o PTY a cada quadro, não só ao
            // soltar -- `resize_tab_panes` faz a mesma chamada barata de
            // `Terminal::resize` que `resize_to` já faz em rajada.
            Drag::PaneDividerDragging {
                tab,
                path,
                depth,
                axis,
                container,
            } => {
                let (tab, path, depth, axis, container) = (*tab, *path, *depth, *axis, *container);
                let logical = (
                    position.x as f32 / state.scale,
                    position.y as f32 / state.scale,
                );
                let gap = self.style.terminal_frame_margin;
                let (min_ratio, max_ratio) = divider_ratio_bounds(
                    container,
                    axis,
                    gap,
                    &self.style,
                    self.cell_metrics,
                    &self.config.panes,
                );
                let available = match axis {
                    SplitAxis::Vertical => (container.width - gap).max(1.0),
                    SplitAxis::Horizontal => (container.height - gap).max(1.0),
                };
                let origin = match axis {
                    SplitAxis::Vertical => container.x,
                    SplitAxis::Horizontal => container.y,
                };
                let cursor_on_axis = match axis {
                    SplitAxis::Vertical => logical.0,
                    SplitAxis::Horizontal => logical.1,
                };
                let ratio = ((cursor_on_axis - origin) / available).clamp(min_ratio, max_ratio);
                if let Some(t) = state.workspace.tab_mut(tab) {
                    t.panes_mut().set_ratio_at_path(&path[..depth], ratio);
                }
                state.resize_tab_panes(tab, self.cell_metrics, &self.style);
                true
            }
            Drag::Idle => false,
        };

        if handled_by_drag {
            state.window.request_redraw();
            // ADR-0091 §1/§2: with a tab or group drag alive, this move may
            // hand the ghost to the bar of another window, or take it back.
            if matches!(
                state.drag,
                Drag::TabDragging { .. } | Drag::GroupDragging { .. }
            ) {
                self.cross_drag_moved(window_id, promoted_press);
            }
            return;
        }

        // Overlay aberto bloqueia toda esta disputa -- calculado antes
        // porque tanto o indicador quanto o hyperlink (abaixo) o exigem.
        let overlay_open = state.dialog.is_some()
            || state.context_menu.is_some()
            || state.group_context_menu.is_some()
            || state.profile_menu.is_some()
            || state.terminal_context_menu.is_some()
            || state.field_context_menu.is_some()
            || state.group_editor.is_some()
            || state.move_to_group.is_some()
            || state.move_to_window.is_some()
            || state.session_picker.is_some()
            || state.devices_popover.is_some()
            || state.rename.editing_tab().is_some();
        let logical_point = (
            position.x as f32 / state.scale,
            position.y as f32 / state.scale,
        );
        // PRD-013/ADR-0052 §9: o retângulo do indicador vence a faixa
        // inteira dentro dos próprios limites -- mesma precedência que os
        // botões de janela já têm contra o canto superior direito
        // (`over_window_button`, em `dispatch_mouse_input` mais abaixo),
        // com mais um termo. **As duas precedências mudam juntas**: esta
        // decide a forma do cursor, a de lá decide o clique -- é a
        // armadilha desta seção, e por isso as duas usam o mesmo
        // `status_bar_hit`.
        let over_ahead_behind = !overlay_open
            && if let Some(gpu) = &mut self.gpu {
                state
                    .status_bar_hit(
                        &self.style,
                        &self.git_remotes,
                        self.startup_directory.as_deref(),
                        gpu.text_measurer(),
                        logical_point,
                    )
                    .is_some()
            } else {
                false
            };
        // Divisor entre painéis (ADR-0053 §7, RF-6.13/RF-6.16): mesma
        // precedência de `over_ahead_behind` contra a borda de resize --
        // dentro do vão, o divisor vence; fora, a borda continua sendo a
        // borda. Mesmo `divider_at_logical_point` do clique (`dispatch_
        // mouse_input`), para os dois nunca discordarem de onde o divisor
        // está (espec. §2.7.1: "a faixa sensível é o próprio vão de 6px").
        let over_divider = if !overlay_open && !over_ahead_behind {
            state.divider_at_logical_point(&self.style, logical_point)
        } else {
            None
        };
        // Cursor de resize por borda (ADR-0027): a janela inteira, não só
        // a barra -- `titlebar::resize_direction_at` já desliga sozinho
        // com a janela maximizada. Resolvido a cada `CursorMoved`, sempre
        // pro estado certo (ícone de resize, mão sobre o indicador, ou
        // `Default`): nada aqui guarda "estava em resize antes", porque
        // não há outro cursor continuamente gerenciado no app pra colidir
        // com isto (o resto só muda cursor em transição de estado --
        // `Grabbing`/`Default` no arraste). `over_ahead_behind`/
        // `over_divider` vencem: só quando os dois são falsos a borda
        // entra na conta do resize.
        let resize_direction = if over_ahead_behind || over_divider.is_some() {
            None
        } else {
            titlebar::resize_direction_at(
                logical_point,
                state.logical_width,
                state.logical_height,
                state.occupies_the_whole_screen(),
                self.config.appearance.window_controls.resize_border as f32,
            )
        };
        // Affordance de hyperlink (ADR-0042 §3, RF-11.11): "o cursor do
        // mouse muda de forma" -- resize de borda vence (não há como as
        // duas zonas colidirem na prática, mas a ordem segue a mesma
        // prioridade do `match` abaixo). Qualquer popover que capturaria o
        // clique também suprime isto -- mesma lista de `redraw`.
        let link_modifier = if is_macos() {
            state.modifiers.super_
        } else {
            state.modifiers.ctrl
        };
        // RF-6.21: affordance de hyperlink mira o painel sob o cursor, não
        // o focado -- mesmo princípio da roda do mouse e do clique.
        let over_link = self.config.terminal.hyperlinks.enabled
            && link_modifier
            && resize_direction.is_none()
            && !overlay_open
            // ADR-0095 §4: the panes under the task manager are not there.
            && state.task_manager.is_none()
            && !state.in_bar(position.y, &self.style)
            && !state.in_status_bar(position.y, &self.style)
            && {
                let logical_position = (
                    position.x as f32 / state.scale,
                    position.y as f32 / state.scale,
                );
                state
                    .pane_and_rect_at(&self.style, logical_position)
                    .and_then(|(tab, pane, pane_rect)| {
                        Some((state.panes.get(&(tab, pane))?, pane_rect))
                    })
                    .is_some_and(|(rt, pane_rect)| {
                        let content = paint::pane_content_rect(pane_rect, &self.style);
                        let (content_x, content_y) = input::logical_point_in_content(
                            logical_position,
                            (content.x, content.y),
                        );
                        let cell = input::cell_at(
                            content_x,
                            content_y,
                            self.cell_metrics,
                            rt.snapshot.rows.max(MIN_GRID),
                            rt.snapshot.cols.max(MIN_GRID),
                        );
                        hyperlink::uri_at(&rt.snapshot, cell.row, cell.col).is_some()
                    })
            };
        let cursor_icon = if let Some(direction) = resize_direction {
            CursorIcon::from(direction)
        } else if over_ahead_behind {
            // Mesmo cursor de mão do hyperlink OSC 8 (ADR-0052 §8/§9): o
            // que é clicável precisa dizer que é, com o mesmo vocabulário.
            CursorIcon::Pointer
        } else if let Some(divider) = over_divider {
            // Espec. §2.7.1: cursor de redimensionamento do eixo do
            // divisor -- em pé (lado a lado) redimensiona horizontalmente,
            // e vice-versa.
            match divider.axis {
                SplitAxis::Vertical => CursorIcon::EwResize,
                SplitAxis::Horizontal => CursorIcon::NsResize,
            }
        } else if over_link {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        state.window.set_cursor(cursor_icon);

        if let Some(gpu) = &mut self.gpu {
            state.update_hover(gpu, Instant::now(), &self.config, &self.style);
        }

        // Dialog buttons (ADR-0081): the hover follows the cursor and the
        // pointer says they are clickable, as in the settings window. The
        // frame recomputes the hover; here only the change asks for it.
        if let Some(dialog) = state.dialog.as_ref()
            && let Some(gpu) = &mut self.gpu
        {
            let layout = overlay::layout_dialog(
                state.logical_width,
                state.logical_height,
                dialog,
                &self.config,
                gpu.text_measurer(),
            );
            let hit = overlay::dialog_hit(&layout, logical_point);
            if dialog.hovered() != hit {
                state.window.request_redraw();
            }
            state.window.set_cursor(if hit.is_some() {
                CursorIcon::Pointer
            } else {
                CursorIcon::Default
            });
        }

        if state.dialog.is_some() || state.context_menu.is_some() {
            return;
        }

        // PRD-024, ADR-0095 §4: the movement over the content area is the
        // task manager's (hover of a row), never the pane's (no mouse report,
        // no selection drag). Redraw only when the hover changed -- or, over
        // the bar, as always, for the bar's own hover.
        if state.task_manager.is_some() {
            let hover_changed =
                state.task_manager_hover_at(logical_point, &self.style, &self.config);
            if hover_changed
                || state.in_bar(position.y, &self.style)
                || state.in_status_bar(position.y, &self.style)
            {
                state.window.request_redraw();
            }
            return;
        }

        if !state.in_bar(position.y, &self.style)
            && !state.in_status_bar(position.y, &self.style)
            && let Some(id) = state.workspace.active_tab()
            && let Some(pane) = state.focused_pane_of(id)
            && let Some(runtime) = state.panes.get(&(id, pane))
        {
            // Continuação de um gesto que começou no painel **focado**
            // (o clique de press já focou/entregou ao painel certo) --
            // ao contrário da roda do mouse, que mira o painel sob o
            // cursor a cada evento.
            let logical_cursor = (
                position.x as f32 / state.scale,
                position.y as f32 / state.scale,
            );
            let cell = state.cell_in_pane(pane, &self.style, self.cell_metrics, logical_cursor);
            input::handle_mouse_motion(
                &runtime.terminal,
                &runtime.terminal.modes(),
                cell,
                state.modifiers,
                state.mouse_button_down,
            );
            // Seleção mudou de forma sem passar pela thread de leitura --
            // ninguém mais vai pedir redraw sozinho.
            if state.mouse_button_down.is_some() {
                state.window.request_redraw();
            }
        }
        state.window.request_redraw();
    }

    fn dispatch_mouse_input(
        &mut self,
        window_id: WindowId,
        element_state: ElementState,
        button: MouseButton,
        event_loop: &ActiveEventLoop,
    ) {
        self.dispatch_mouse_input_impl(window_id, element_state, button, event_loop, false);
    }

    /// O alvo de ação (botão, item) de um overlay sob o cursor, na mesma
    /// ordem de precedência da cascata de `dispatch_mouse_input_impl`
    /// (ADR-0081). Um overlay modal aberto decide sozinho: sem alvo de ação
    /// sob o cursor (campo de texto, clique fora), devolve `None` e o press
    /// segue a cascata de sempre.
    fn overlay_target(&mut self, window_id: WindowId) -> Option<OverlayTarget> {
        let state = self.windows.get_mut(&window_id)?;
        let point = (
            state.cursor_position.0 as f32 / state.scale,
            state.cursor_position.1 as f32 / state.scale,
        );
        let (width, height) = (state.logical_width, state.logical_height);
        // O menu do campo (ADR-0115 §7) vem antes do diálogo: o campo
        // mascarado vive nele, e o menu está por cima. Item desabilitado não
        // arma, como no menu do terminal.
        state.drop_stale_field_menu();
        if let Some(menu) = state.field_context_menu {
            let items = state.field_menu_items(menu.target)?;
            let layout = overlay::layout_field_menu(menu.anchor, &self.config, width, height);
            return overlay::field_menu_hit(&layout, point)
                .filter(|&index| items[index].enabled)
                .map(OverlayTarget::FieldMenu);
        }
        if let Some(dialog) = state.dialog.as_ref() {
            let gpu = self.gpu.as_mut()?;
            let layout =
                overlay::layout_dialog(width, height, dialog, &self.config, gpu.text_measurer());
            let secret = state
                .secret_field
                .as_ref()
                .and_then(|_| overlay::secret_hit(&layout, point));
            return match secret {
                Some(overlay::SecretHit::Remember) => Some(OverlayTarget::DialogRemember),
                Some(overlay::SecretHit::Field) => None,
                None => overlay::dialog_hit(&layout, point).map(OverlayTarget::Dialog),
            };
        }
        if let Some(menu) = state.context_menu {
            let layout = overlay::layout_context_menu(&menu, &self.config, width, height);
            return overlay::context_menu_hit(&layout, point)
                .filter(|&index| menu.items()[index].enabled)
                .map(OverlayTarget::ContextMenu);
        }
        if let Some(menu) = state.group_context_menu {
            let group = state.workspace.group(menu.group);
            let is_collapsed = group.is_some_and(|g| g.is_collapsed());
            let tab_count = group.map_or(0, |g| g.tabs().len());
            let count =
                group_menu::group_action_items(&self.catalog, is_collapsed, tab_count).len();
            let layout = overlay::layout_group_menu(&menu, count, &self.config, width, height);
            return overlay::group_menu_hit(&layout, point).map(OverlayTarget::GroupMenu);
        }
        if let Some(menu) = state.profile_menu.as_ref() {
            let layout = overlay::layout_profile_menu(menu, &self.config, width, height);
            return overlay::profile_menu_hit(&layout, point).map(OverlayTarget::ProfileMenu);
        }
        if let Some(menu) = state.terminal_context_menu {
            let items = match state.pane_and_rect_at(&self.style, menu.anchor) {
                Some((tab, pane, pane_rect)) => terminal_menu_context_items(
                    &state.panes,
                    tab,
                    &self.style,
                    self.cell_metrics,
                    pane_rect,
                    pane,
                    menu.anchor,
                ),
                None => terminal_menu_items(false, false),
            };
            let layout =
                overlay::layout_terminal_menu(&menu, items.len(), &self.config, width, height);
            return overlay::terminal_menu_hit(&layout, point)
                .filter(|&index| items[index].enabled)
                .map(OverlayTarget::TerminalMenu);
        }
        if let Some(menu) = state.task_manager.as_ref().and_then(|view| view.menu) {
            let items = state.open_task_menu_items().unwrap_or_default();
            let layout = overlay::layout_anchored_menu(
                menu.anchor,
                items.len(),
                &self.config,
                width,
                height,
            );
            return overlay::terminal_menu_hit(&layout, point)
                .filter(|&index| items[index].enabled)
                .map(OverlayTarget::TaskMenu);
        }
        if let Some(group) = state.group_editor.as_ref().map(|editor| editor.group) {
            let gpu = self.gpu.as_mut()?;
            let anchor_x = state.group_pill_screen_x(group, gpu, &self.style);
            let layout = overlay::layout_group_editor(
                anchor_x,
                bar_height(&self.style),
                &self.config,
                width,
                height,
            );
            return match overlay::group_editor_hit(&layout, point) {
                Some(overlay::GroupEditorHit::NameField) | None => None,
                Some(hit) => Some(OverlayTarget::GroupEditor(hit)),
            };
        }
        if let Some(popover) = state.move_to_group.as_ref() {
            let layout = overlay::layout_move_to_group(popover, &self.config, width, height);
            return overlay::move_to_group_hit(&layout, point).map(OverlayTarget::MoveToGroup);
        }
        if let Some((_, popover)) = state.move_to_window.as_ref() {
            let layout = overlay::layout_move_to_window(popover, &self.config, width, height);
            return overlay::move_to_group_hit(&layout, point).map(OverlayTarget::MoveToWindow);
        }
        if let Some(picker) = state.session_picker.as_ref() {
            let layout = overlay::layout_session_picker(
                picker,
                &self.config,
                &self.style,
                width,
                bar_height(&self.style),
                is_macos(),
                width,
                height,
            );
            return match overlay::session_picker_hit(&layout, point) {
                // O campo de nome, em edição, é de texto: foca no press.
                Some(overlay::SessionPickerHit::SaveArea)
                    if !matches!(picker.mode(), SessionMode::Browsing) =>
                {
                    None
                }
                Some(hit) => Some(OverlayTarget::Session(hit)),
                None => None,
            };
        }
        if state.devices_popover.is_some() {
            let gpu = self.gpu.as_mut()?;
            let layout = overlay::layout_devices_popover(
                state.connected_devices.len(),
                &self.catalog,
                &self.config,
                &self.style,
                width,
                bar_height(&self.style),
                is_macos(),
                width,
                height,
                gpu.text_measurer(),
            );
            return overlay::devices_popover_hit(&layout, &state.connected_devices, point)
                .map(OverlayTarget::Devices);
        }
        let gpu = self.gpu.as_mut()?;
        let warning_layout = overlay::layout_warnings(
            &state.warnings,
            &self.config,
            bar_height(&self.style),
            width,
            gpu.text_measurer(),
        );
        match overlay::hit_test_warnings(&warning_layout, point) {
            Some(overlay::WarningHit::Close(index)) => {
                return Some(OverlayTarget::WarningClose(index));
            }
            Some(overlay::WarningHit::Body) => return None,
            None => {}
        }
        if let Some(search_pane) = state.search.as_ref().map(|search| search.pane()) {
            let box_rect = state.pane_box_rect(&self.style, search_pane);
            let layout = search_bar::layout_search_bar(box_rect, &self.style);
            let bar = layout.bar_rect;
            let inside_bar = point.0 >= bar.x
                && point.0 < bar.x + bar.width
                && point.1 >= bar.y
                && point.1 < bar.y + bar.height;
            if inside_bar {
                return match search_bar::search_bar_hit(&layout, point) {
                    Some(SearchBarHit::Field) | None => None,
                    Some(hit) => Some(OverlayTarget::Search(hit)),
                };
            }
        }
        state
            .status_bar_hit(
                &self.style,
                &self.git_remotes,
                self.startup_directory.as_deref(),
                gpu.text_measurer(),
                point,
            )
            .map(|_| OverlayTarget::GitIndicator)
    }

    /// Botão do mouse acionado. `replay` é o release que cumpre um press
    /// armado num overlay (ADR-0081): refaz o press, que age, sem rearmar.
    fn dispatch_mouse_input_impl(
        &mut self,
        window_id: WindowId,
        element_state: ElementState,
        button: MouseButton,
        event_loop: &ActiveEventLoop,
        replay: bool,
    ) {
        let pressed = element_state == ElementState::Pressed;
        // O menu do campo nunca sobrevive ao campo (ADR-0115 §7).
        if let Some(state) = self.windows.get_mut(&window_id) {
            state.drop_stale_field_menu();
        }
        // Botão e item de overlay só armam no press; quem age é o release
        // sobre o mesmo alvo (ADR-0081). Clique fora e campo de texto seguem
        // a cascata abaixo, já no press.
        if pressed && !replay {
            if let Some(state) = self.windows.get_mut(&window_id) {
                state.armed_overlay = None;
                state.overlay_press_consumed = state.modal_overlay_open();
            }
            // ADR-0115 §7: o clique direito num campo abre o menu do campo,
            // antes de qualquer outra regra de clique direito (menu de aba,
            // fechar o editor, fechar o popover...) e sem fechar a superfície
            // dona do campo.
            if self.try_open_field_menu(window_id, button) {
                return;
            }
            if button == MouseButton::Left
                && let Some(target) = self.overlay_target(window_id)
                && let Some(state) = self.windows.get_mut(&window_id)
            {
                state.animations.clear();
                state.armed_overlay = Some(target);
                state.overlay_press_consumed = true;
                state.window.request_redraw();
                return;
            }
        }
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        if pressed {
            // ADR-0022: qualquer clique descarta animação em curso.
            state.animations.clear();
        }

        if !pressed {
            state.mouse_button_down = None;
            if state.take_overlay_release() {
                // O press foi de um overlay: o release cumpre o que ele armou
                // (se o cursor ainda está sobre o mesmo alvo) ou é descartado
                // -- nunca chega ao terminal.
                let armed = state.armed_overlay.take();
                state.window.request_redraw();
                // ADR-0098 §5: the press on the task manager's footer toggle
                // is consumed like an overlay's; its release flips the key.
                if armed.is_none()
                    && button == MouseButton::Left
                    && state
                        .task_manager
                        .as_ref()
                        .is_some_and(|view| view.footer_pressed)
                {
                    let point = (
                        state.cursor_position.0 as f32 / state.scale,
                        state.cursor_position.1 as f32 / state.scale,
                    );
                    self.task_manager_release(window_id, point);
                    return;
                }
                if let Some(armed) = armed
                    && button == MouseButton::Left
                    && input::release_on_armed(Some(armed), self.overlay_target(window_id))
                        .is_some()
                {
                    self.dispatch_mouse_input_impl(
                        window_id,
                        ElementState::Pressed,
                        MouseButton::Left,
                        event_loop,
                        true,
                    );
                }
                return;
            }
            if button == MouseButton::Left && state.pressed_window_button.is_some() {
                // ADR-0027: o botão de janela dispara no release, não no
                // press. Fechar invalida `state`, então nada depois disto.
                if state.release_window_button(&self.style) {
                    self.request_close_window(window_id, event_loop);
                } else {
                    state.window.request_redraw();
                }
                return;
            }
            if button == MouseButton::Left && state.pressed_zone_button.is_some() {
                // Bookmark e engrenagem disparam no release, como os botões
                // de janela. `open_settings` precisa de `self`, então
                // `state` não é usado depois dele. Sessões (ADR-0055 §3):
                // "clicar de novo com o popover aberto fecha" segue de
                // graça -- `dispatch_session_picker_click` intercepta o
                // press antes de qualquer botão ser armado.
                match state.release_zone_button(&self.style) {
                    Some(tab_bar::ZoneButtonHit::Settings) => {
                        self.open_settings(event_loop, window_id);
                    }
                    Some(tab_bar::ZoneButtonHit::Sessions) => {
                        state.open_session_picker(false);
                        state.window.request_redraw();
                    }
                    // PRD-025 RF-25.13: the popover of the connected devices;
                    // like the sessions one, a click with it open closes it
                    // (`dispatch_devices_click` takes the press).
                    Some(tab_bar::ZoneButtonHit::Devices) => {
                        state.toggle_devices_popover();
                        state.hover.dismiss();
                        state.window.request_redraw();
                    }
                    // ADR-0095 §2 (supersedes ADR-0079 decision 5 in part):
                    // the app button toggles the task manager.
                    Some(tab_bar::ZoneButtonHit::AppMenu) => {
                        self.toggle_task_manager(window_id);
                    }
                    // ADR-0118: um passo da roda do mouse por clique; o
                    // redraw satura o deslocamento nas pontas.
                    Some(tab_bar::ZoneButtonHit::ScrollLeft) => {
                        state.scroll_offset -= self.style.overflow_scroll_step;
                        state.window.request_redraw();
                    }
                    Some(tab_bar::ZoneButtonHit::ScrollRight) => {
                        state.scroll_offset += self.style.overflow_scroll_step;
                        state.window.request_redraw();
                    }
                    None => {
                        state.window.request_redraw();
                    }
                }
                return;
            }
            if button == MouseButton::Left && state.pressed_bar_button.is_some() {
                let armed = state.pressed_bar_button.take();
                let logical_point = (
                    state.cursor_position.0 as f32 / state.scale,
                    state.cursor_position.1 as f32 / state.scale,
                );
                let released_on = match &mut self.gpu {
                    Some(gpu) => state.bar_button_hit_at(logical_point, gpu, &self.style),
                    None => None,
                };
                if released_on.is_some() && released_on == armed {
                    match armed {
                        Some(tab_bar::TabBarHit::UngroupedNewTab) => {
                            state.action_new_tab_ungrouped(
                                self.cell_metrics,
                                &self.proxy,
                                &self.startup_directory,
                                Instant::now(),
                                &self.style,
                                &self.term_params,
                                &self.config,
                                &self.config.project_file,
                            );
                        }
                        Some(tab_bar::TabBarHit::GroupNewTab(group)) => {
                            state.action_new_tab_in_group(
                                group,
                                self.cell_metrics,
                                &self.proxy,
                                &self.startup_directory,
                                Instant::now(),
                                &self.style,
                                &self.term_params,
                                &self.config,
                                &self.config.project_file,
                            );
                        }
                        // ADR-0129: the click on the button of a hidden tab is the
                        // click on a tab of the bar (RF-2.3): it activates it,
                        // which expands the group (RF-2.17).
                        Some(tab_bar::TabBarHit::CollapsedTab(id)) => {
                            state.activate_tab_by_click(id, self.gpu.as_mut(), &self.style);
                            state.task_manager_tab_click = true;
                        }
                        Some(tab_bar::TabBarHit::CloseButton(id)) => {
                            match state.close_tab_via_button(
                                id,
                                self.config.general.confirm_close_with_process,
                                &self.catalog,
                            ) {
                                Some(TabCloseOutcome::Dialog(dialog)) => {
                                    state.dialog = Some(dialog);
                                }
                                // `state` não vale mais depois disto.
                                Some(TabCloseOutcome::Closed { window_empty: true }) => {
                                    self.close_window_unconditionally(window_id, event_loop);
                                    return;
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                state.window.request_redraw();
                return;
            }
            // ADR-0091 §4: a drop decides by the global point -- the bar of
            // this window, the bar of another, a cancel or a new window --
            // and ADR-0087 §5: one that touches the pinned zone is applied by
            // `App` once `state` is out of use (it owns the list). All of it
            // is `App::release_drag`.
            if button == MouseButton::Left && !matches!(state.drag, Drag::Idle) {
                self.release_drag(window_id, event_loop);
                return;
            }
            // ADR-0095 §4: with the task manager open the release changes
            // nothing in the pane (the state of the button was zeroed above,
            // and a press of the manager marks its release as consumed, so
            // it never gets here after one).
            if state.task_manager.is_none()
                && !state.in_bar(state.cursor_position.1, &self.style)
                && !state.in_status_bar(state.cursor_position.1, &self.style)
            {
                // Solta o botão sobre o terminal: repassa ao programa (SGR/X10
                // release) se ele pediu mouse reporting, senão é o fim de uma
                // seleção local -- mesmo caminho do press, no painel **focado**
                // (o que recebeu o press que iniciou este gesto).
                let logical_point = (
                    state.cursor_position.0 as f32 / state.scale,
                    state.cursor_position.1 as f32 / state.scale,
                );
                let active_id = state.workspace.active_tab();
                let pane = active_id.and_then(|id| focused_pane(&state.workspace, id));
                if let Some(id) = active_id
                    && let Some(pane) = pane
                    && let Some(runtime) = state.panes.get(&(id, pane))
                {
                    let cell =
                        state.cell_in_pane(pane, &self.style, self.cell_metrics, logical_point);
                    input::handle_mouse_button(
                        &runtime.terminal,
                        &runtime.terminal.modes(),
                        button,
                        pressed,
                        pane,
                        cell,
                        state.modifiers,
                        &mut state.click_tracker,
                        self.config.terminal.selection.copy_on_select,
                    );
                }
            }
            state.window.request_redraw();
            return;
        }

        let logical_point = (
            state.cursor_position.0 as f32 / state.scale,
            state.cursor_position.1 as f32 / state.scale,
        );

        // Menu do campo (ADR-0115 §7): clique esquerdo num item habilitado o
        // aciona, qualquer outro clique -- fora do menu, num item esmaecido,
        // outro botão -- só o fecha, e o campo e a superfície dele ficam como
        // estavam. Mesmo padrão do menu do terminal, e acima do diálogo.
        if let Some(menu) = state.field_context_menu.take() {
            let items = state.field_menu_items(menu.target);
            let layout = overlay::layout_field_menu(
                menu.anchor,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            if button == MouseButton::Left
                && let Some(items) = items
                && let Some(index) = overlay::field_menu_hit(&layout, logical_point)
                && items[index].enabled
            {
                state.run_field_menu_action(menu.target, items[index].action, &mut SystemClipboard);
            }
            state.window.request_redraw();
            return;
        }

        // Diálogo modal captura todo clique enquanto aberto.
        if let Some(layout) = state.dialog.as_ref().and_then(|dialog| {
            let gpu = self.gpu.as_mut()?;
            Some(overlay::layout_dialog(
                state.logical_width,
                state.logical_height,
                dialog,
                &self.config,
                gpu.text_measurer(),
            ))
        }) {
            if button == MouseButton::Left {
                // Dentro do campo mascarado ou da caixa "Lembrar" (diálogo de
                // segredo): o clique é do diálogo, nunca o cancela.
                let secret_hit = state
                    .secret_field
                    .as_ref()
                    .and_then(|_| overlay::secret_hit(&layout, logical_point));
                // Conectar sem nada digitado não faz nada, como o `Enter`.
                let nothing_typed = state
                    .secret_field
                    .as_ref()
                    .is_some_and(|field| field.is_empty());
                let clicked_button = overlay::dialog_hit(&layout, logical_point);
                if let Some(hit) = secret_hit {
                    let dots = state.secret_field.as_ref().map_or(0, |field| field.len());
                    let scalar = match (hit, self.gpu.as_mut()) {
                        (overlay::SecretHit::Field, Some(gpu)) => overlay::secret_field_scalar_at(
                            &layout,
                            logical_point.0,
                            &self.config,
                            dots,
                            gpu.text_measurer(),
                        ),
                        _ => dots,
                    };
                    match hit {
                        overlay::SecretHit::Field => {
                            if let Some(dialog) = state.dialog.as_mut() {
                                dialog.focus_secret(dialog::SecretFocus::Field);
                            }
                            if let Some(field) = state.secret_field.as_mut() {
                                field.click_at_scalar(scalar);
                            }
                        }
                        overlay::SecretHit::Remember => {
                            if let Some(dialog) = state.dialog.as_mut() {
                                dialog.focus_secret(dialog::SecretFocus::Remember);
                                dialog.toggle_remember();
                            }
                        }
                    }
                } else if clicked_button == Some(DialogButton::Confirm) {
                    if !nothing_typed {
                        let action = state.dialog.as_ref().map(|d| d.action.clone());
                        // O diálogo de segredo segue de pé até a ação: ela lê a
                        // caixa "Lembrar" e leva o campo, movido.
                        if !matches!(action, Some(DialogAction::Secret(..))) {
                            state.dialog = None;
                        }
                        if let Some(action) = action {
                            self.run_dialog_action(window_id, action, event_loop);
                        }
                    }
                } else if clicked_button == Some(DialogButton::Discard)
                    && state
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.discard_action.is_some())
                {
                    let action = state
                        .dialog
                        .take()
                        .and_then(|d| d.discard_action)
                        .map(|action| *action);
                    if let Some(action) = action {
                        self.run_dialog_action(window_id, action, event_loop);
                    }
                } else {
                    // Cancelar, ou um clique fora de tudo.
                    if let Some(action) = state.dismiss_dialog() {
                        self.run_dialog_action(window_id, action, event_loop);
                    }
                }
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Menu de contexto: clique em item aciona, qualquer outro fecha.
        if let Some(menu) = state.context_menu {
            let layout = overlay::layout_context_menu(
                &menu,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let hit = overlay::context_menu_hit(&layout, logical_point);
            state.context_menu = None;
            if button == MouseButton::Left
                && let Some(index) = hit
                && menu.items()[index].enabled
            {
                self.run_menu_action(window_id, menu, menu.items()[index].action, event_loop);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Menu de contexto de grupo: mesmo padrão do menu de aba acima,
        // sem item desabilitado (`group_menu.rs`, nota do módulo).
        if let Some(menu) = state.group_context_menu {
            let is_collapsed = state
                .workspace
                .group(menu.group)
                .is_some_and(|g| g.is_collapsed());
            let tab_count = state
                .workspace
                .group(menu.group)
                .map(|g| g.tabs().len())
                .unwrap_or(0);
            let items = group_menu::group_action_items(&self.catalog, is_collapsed, tab_count);
            let layout = overlay::layout_group_menu(
                &menu,
                items.len(),
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let hit = overlay::group_menu_hit(&layout, logical_point);
            state.group_context_menu = None;
            let mut open_move = None;
            if button == MouseButton::Left
                && let Some(index) = hit
                && let Some(gpu) = &mut self.gpu
            {
                let outcome = state.run_group_action(
                    menu.group,
                    items[index].action,
                    gpu,
                    self.cell_metrics,
                    &self.proxy,
                    &self.startup_directory,
                    Instant::now(),
                    &self.style,
                    &self.term_params,
                    &self.config,
                    &self.config.project_file,
                    &self.catalog,
                );
                if outcome == GroupActionOutcome::OpenMoveToWindow {
                    open_move = Some((TransferPayload::Group(menu.group), menu.anchor));
                }
            }
            if let Some((payload, anchor)) = open_move {
                self.open_move_to_window(window_id, payload, anchor);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Menu de perfis: clique esquerdo numa linha a escolhe, qualquer outro
        // clique fecha.
        if let Some(menu) = state.profile_menu.take() {
            let layout = overlay::layout_profile_menu(
                &menu,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let chosen = (button == MouseButton::Left)
                .then(|| overlay::profile_menu_hit(&layout, logical_point))
                .flatten()
                .and_then(|index| menu.rows().get(index))
                .map(|row| row.kind.clone());
            if let Some(kind) = chosen
                && let Some(gpu) = &mut self.gpu
            {
                state.run_profile_menu_row(
                    menu.target,
                    kind,
                    gpu,
                    self.cell_metrics,
                    &self.proxy,
                    &self.startup_directory,
                    Instant::now(),
                    &self.style,
                    &self.term_params,
                    &self.config,
                    &self.config.project_file,
                    &self.catalog,
                );
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Menu de contexto do terminal: mesmo padrão dos dois acima.
        if let Some(menu) = state.terminal_context_menu {
            let items = match state.pane_and_rect_at(&self.style, menu.anchor) {
                Some((tab, pane, pane_rect)) => terminal_menu_context_items(
                    &state.panes,
                    tab,
                    &self.style,
                    self.cell_metrics,
                    pane_rect,
                    pane,
                    menu.anchor,
                ),
                None => terminal_menu_items(false, false),
            };
            let layout = overlay::layout_terminal_menu(
                &menu,
                items.len(),
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let hit = overlay::terminal_menu_hit(&layout, logical_point);
            state.terminal_context_menu = None;
            if button == MouseButton::Left
                && let Some(index) = hit
                && items[index].enabled
            {
                self.run_terminal_menu_action(window_id, menu, items[index].action);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Menu da linha do gerenciador de tarefas (PRD-024): clique esquerdo
        // num item habilitado aciona, qualquer outro clique fecha.
        if let Some(menu) = state.task_manager.as_ref().and_then(|view| view.menu) {
            let items = state.open_task_menu_items().unwrap_or_default();
            let layout = overlay::layout_anchored_menu(
                menu.anchor,
                items.len(),
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let hit = overlay::terminal_menu_hit(&layout, logical_point);
            if let Some(view) = state.task_manager.as_mut() {
                view.menu = None;
            }
            if button == MouseButton::Left
                && let Some(index) = hit
                && items[index].enabled
            {
                self.run_task_menu_action(window_id, menu.row, items[index].action);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Editor de grupo: clique no campo/swatch/ação; fora fecha.
        if state.group_editor.is_some() {
            self.dispatch_group_editor_click(window_id, logical_point, button);
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Popover de destino do `tab.move_to_group`: clique numa linha
        // move, qualquer outro fecha.
        if let Some(popover) = &state.move_to_group {
            let layout = overlay::layout_move_to_group(
                popover,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let hit = overlay::move_to_group_hit(&layout, logical_point);
            let tab = popover.tab;
            if button == MouseButton::Left
                && let Some(index) = hit
            {
                let mut popover_at_index = state.move_to_group.take().expect("checado acima");
                popover_at_index.set_highlight(index);
                let target = popover_at_index.selected();
                state.run_move_target(tab, target, &self.catalog);
            } else {
                state.move_to_group = None;
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // "Move to window...": a click on a row moves, any other closes.
        if let Some((_, popover)) = &state.move_to_window {
            let layout = overlay::layout_move_to_window(
                popover,
                &self.config,
                state.logical_width,
                state.logical_height,
            );
            let hit = overlay::move_to_group_hit(&layout, logical_point);
            let chosen = match (button, hit, state.move_to_window.take()) {
                (MouseButton::Left, Some(index), Some((payload, mut popover))) => {
                    popover.set_highlight(index);
                    Some((payload, popover.selected()))
                }
                _ => None,
            };
            state.move_to_window = None;
            if let Some((payload, target)) = chosen {
                self.run_move_to_window_choice(event_loop, window_id, payload, target);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Popover de sessões: ver `dispatch_session_picker_click`.
        if state.session_picker.is_some() {
            self.dispatch_session_picker_click(window_id, logical_point, button, event_loop);
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Popover de aparelhos conectados: ver `dispatch_devices_click`.
        if state.devices_popover.is_some() {
            self.dispatch_devices_click(window_id, logical_point, button, event_loop);
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        // Aviso: botão de fechar dispensa; corpo não faz nada além de
        // consumir o clique (não deixa passar pro que está atrás).
        if let Some(gpu) = self.gpu.as_mut() {
            let warning_layout = overlay::layout_warnings(
                &state.warnings,
                &self.config,
                bar_height(&self.style),
                state.logical_width,
                gpu.text_measurer(),
            );
            if let Some(hit) = overlay::hit_test_warnings(&warning_layout, logical_point) {
                if let overlay::WarningHit::Close(index) = hit {
                    state.warnings.dismiss(index);
                }
                state.window.request_redraw();
                return;
            }
        }

        // Barra de busca (ADR-0041 §3): captura parcial -- clique **dentro**
        // dela é dela (não é modal, mas a barra é opaca: o clique não vaza
        // pra grade por baixo); fora, cai pra barra de abas/grade como
        // sempre. Só o botão esquerdo age; qualquer outro é ignorado sem
        // fechar nada (mesma régua do editor de grupo).
        if let Some((search_tab, search_pane)) = state.search.as_ref().map(|s| (s.tab(), s.pane()))
        {
            // ADR-0053 §14: a busca se posiciona sobre o quadro do painel
            // em que foi aberta, não sobre a aba inteira.
            let box_rect = state.pane_box_rect(&self.style, search_pane);
            let layout = search_bar::layout_search_bar(box_rect, &self.style);
            let inside_bar = logical_point.0 >= layout.bar_rect.x
                && logical_point.0 < layout.bar_rect.x + layout.bar_rect.width
                && logical_point.1 >= layout.bar_rect.y
                && logical_point.1 < layout.bar_rect.y + layout.bar_rect.height;
            if inside_bar {
                if button == MouseButton::Left {
                    match search_bar::search_bar_hit(&layout, logical_point) {
                        Some(SearchBarHit::Close) => state.search = None,
                        Some(SearchBarHit::Toggle) => {
                            if let Some(rt) = state.panes.get(&(search_tab, search_pane))
                                && let Some(search) = state.search.as_mut()
                            {
                                search.toggle_regex(&rt.terminal, DEFAULT_SEARCH_LINES_PER_STEP);
                            }
                        }
                        Some(SearchBarHit::Prev) => {
                            state.advance_search(search_tab, false, self.cell_metrics);
                        }
                        Some(SearchBarHit::Next) => {
                            state.advance_search(search_tab, true, self.cell_metrics);
                        }
                        Some(SearchBarHit::Field) => {
                            if let Some(gpu) = &mut self.gpu {
                                let measurer = gpu.text_measurer();
                                if let Some(search) = state.search.as_mut() {
                                    let byte_index = app_field_menu::search_byte_at(
                                        search.field().text(),
                                        layout.field_rect,
                                        logical_point.0,
                                        measurer,
                                    );
                                    search.field_mut().click_at(byte_index);
                                    state.mouse_button_down = Some(button);
                                }
                            }
                        }
                        None => {}
                    }
                }
                state.window.request_redraw();
                return;
            }
        }

        // PRD-013/ADR-0052 §9: o indicador vence a faixa inteira dentro do
        // próprio retângulo -- resolvido **antes** do bloco de resize/
        // botão de janela logo abaixo, pela mesma razão que motiva
        // `over_window_button` ali (um alvo específico ganha, o resto da
        // faixa continua resize). **As duas precedências mudam juntas**
        // com `dispatch_cursor_moved` acima -- mesmo `status_bar_hit`,
        // para os dois nunca discordarem de onde o alvo está. Só o botão
        // esquerdo aciona.
        if button == MouseButton::Left {
            let ahead_behind_hit = if let Some(gpu) = &mut self.gpu {
                state
                    .status_bar_hit(
                        &self.style,
                        &self.git_remotes,
                        self.startup_directory.as_deref(),
                        gpu.text_measurer(),
                        logical_point,
                    )
                    .is_some()
            } else {
                false
            };
            if ahead_behind_hit {
                self.attempt_git_integration(window_id);
                if let Some(state) = self.windows.get(&window_id) {
                    state.window.request_redraw();
                }
                return;
            }
        }

        // Divisor entre painéis (ADR-0053 §7, RF-6.13/RF-6.16): vence a
        // borda de resize da janela **dentro** dos próprios limites --
        // resolvido antes dela, mesma ordem que o indicador de commits já
        // usa contra ela (`over_ahead_behind` em `dispatch_cursor_moved`).
        // As duas precedências (cursor e clique) usam a mesma decisão
        // (`divider_at_logical_point`), então nunca discordam de onde o
        // divisor está.
        if button == MouseButton::Left
            && let Some(divider) = state.divider_at_logical_point(&self.style, logical_point)
            && let Some(tab) = state.workspace.active_tab()
        {
            state.drag = Drag::PaneDividerPressed {
                tab,
                path: divider.path,
                depth: divider.depth,
                axis: divider.axis,
                start: logical_point,
            };
            state.window.request_redraw();
            return;
        }

        // Resize por borda (ADR-0027): janela inteira, fora de qualquer
        // popover/diálogo/menu (já resolvidos acima -- todos retornam
        // antes de chegar aqui). Mesma natureza bloqueante/modal de
        // `drag_window` (ver `WindowState::resolve_titlebar_drag`):
        // entrega o gesto ao loop não-client do SO, sem retorno síncrono.
        //
        // O canto onde o botão "fechar" encosta na borda direita
        // coincide com a zona de resize `NorthEast`/`East` -- o botão
        // vence: só considera resize se o ponto não está em cima de um
        // botão de janela (`handle_bar_click`, mais abaixo, resolve o
        // clique no botão do jeito de sempre).
        let over_window_button = tab_bar::point_in_window_button(
            &self.style,
            is_macos(),
            state.logical_width,
            bar_height(&self.style),
            logical_point,
        )
        .is_some();
        if button == MouseButton::Left
            && !over_window_button
            && let Some(direction) = titlebar::resize_direction_at(
                logical_point,
                state.logical_width,
                state.logical_height,
                state.occupies_the_whole_screen(),
                self.config.appearance.window_controls.resize_border as f32,
            )
        {
            let _ = state.window.drag_resize_window(direction);
            return;
        }

        if state.is_secondary_bar_click(button)
            && state.in_bar(state.cursor_position.1, &self.style)
        {
            state.hover.dismiss();
            if let Some(gpu) = &mut self.gpu
                && let NewTabRequest::OpenProfileMenu { target, anchor } =
                    state.handle_bar_click(logical_point, gpu, true, &self.style)
            {
                let rows = profile_menu::profile_menu_rows(
                    &self.config,
                    &self.catalog,
                    &self.keymap,
                    &self.detected_profiles,
                );
                state.open_profile_menu(target, anchor, rows, &self.config, gpu.text_measurer());
            }
            state.window.request_redraw();
            return;
        }

        if button == MouseButton::Left && state.in_bar(state.cursor_position.1, &self.style) {
            state.hover.dismiss();
            let Some(gpu) = &mut self.gpu else {
                return;
            };
            match state.handle_bar_click(logical_point, gpu, false, &self.style) {
                // O press só arma o "+"; quem abre a aba é o release sobre o
                // mesmo botão (mais abaixo, no ramo `!pressed`).
                NewTabRequest::Ungrouped => {
                    state.pressed_bar_button = Some(tab_bar::TabBarHit::UngroupedNewTab);
                    state.window.request_redraw();
                }
                NewTabRequest::InGroup(group) => {
                    state.pressed_bar_button = Some(tab_bar::TabBarHit::GroupNewTab(group));
                    state.window.request_redraw();
                }
                // Only the secondary click asks for the profile menu.
                NewTabRequest::None | NewTabRequest::OpenProfileMenu { .. } => {
                    state.window.request_redraw();
                }
            }
            return;
        }

        // PRD-024, ADR-0095 §4: a press on the content area with the task
        // manager open is the manager's -- row, header and charts -- and
        // never the terminal's (no selection, no hyperlink, no mouse report,
        // no terminal menu, no dormant SSH connect). Its release is marked as
        // consumed, like an overlay's, so it reaches no pane either. A press
        // on the bar and on the status bar kept the paths above.
        if state.task_manager.is_some() {
            let in_content = !state.in_bar(state.cursor_position.1, &self.style)
                && !state.in_status_bar(state.cursor_position.1, &self.style);
            if in_content {
                state.overlay_press_consumed = true;
                self.task_manager_press(window_id, logical_point, button);
            }
            if let Some(state) = self.windows.get(&window_id) {
                state.window.request_redraw();
            }
            return;
        }

        state.mouse_button_down = Some(button);
        // A barra de status não tem alvo clicável (ADR-0048 §5, o RF-9.7
        // ficou diferido) -- o que ela faz com o mouse é só impedir que o
        // clique chegue à grade, para não posicionar cursor nem iniciar
        // seleção numa faixa que não é terminal. Os 6px de resize da
        // janela continuam por cima dela, e são tratados antes daqui.
        if !state.in_bar(state.cursor_position.1, &self.style)
            && !state.in_status_bar(state.cursor_position.1, &self.style)
            && let Some((pane, cell)) = state.cell_at_cursor(self.cell_metrics, &self.style)
        {
            let active_id = state.workspace.active_tab();

            // Affordance de hyperlink (ADR-0042 §2/§3): o mesmo modificador
            // que já desenha o sublinhado. Vence a prioridade do programa
            // como o `Shift` já vence pra seleção (ADR-0013) -- é a razão
            // de existir de um modificador dedicado: um clique com ele é
            // sempre "abrir o link", nunca reportado ao programa. Mira o
            // painel **sob o cursor** (RF-6.21) -- não precisa focar antes
            // de abrir um link.
            let link_modifier = if is_macos() {
                state.modifiers.super_
            } else {
                state.modifiers.ctrl
            };
            if button == MouseButton::Left
                && self.config.terminal.hyperlinks.enabled
                && link_modifier
                && let Some(uri) = active_id
                    .and_then(|tab| state.panes.get(&(tab, pane)))
                    .and_then(|rt| hyperlink::uri_at(&rt.snapshot, cell.row, cell.col))
                    .map(str::to_string)
            {
                let outcome = hyperlink::open_hyperlink(&uri);
                state.report_link_outcome(outcome, &uri, Instant::now());
                state.window.request_redraw();
                return;
            }

            // Clique secundário (RF-11.14): só quando o terminal não faria
            // nada com ele mesmo -- programa com mouse reporting pedido
            // (sem `Shift`) continua ganhando a prioridade de sempre
            // (ADR-0013), a mesma regra que `input::handle_mouse_button`
            // já aplica pros outros botões. Mira o painel sob o cursor
            // (RF-6.21), sem focar -- o menu de contexto não é gesto de
            // foco.
            let program_wants_mouse = active_id.is_some_and(|tab| {
                state.panes.get(&(tab, pane)).is_some_and(|rt| {
                    !state.modifiers.shift
                        && rt.terminal.modes().mouse_reporting != MouseReporting::None
                })
            });
            if button == MouseButton::Right
                && !program_wants_mouse
                && let Some(id) = active_id
            {
                state.close_all_popovers();
                let pane_rect = state
                    .pane_and_rect_at(&self.style, logical_point)
                    .map_or(state.active_tab_box_rect(&self.style), |(_, _, r)| r);
                let items = terminal_menu_context_items(
                    &state.panes,
                    id,
                    &self.style,
                    self.cell_metrics,
                    pane_rect,
                    pane,
                    logical_point,
                );
                state.terminal_context_menu =
                    Some(TerminalContextMenu::new(id, logical_point, &items));
                state.hover.dismiss();
                state.window.request_redraw();
                return;
            }

            // RF-6.7: o clique esquerdo foca o painel sob o cursor **e** o
            // mesmo clique já é entregue a ele -- posicionar cursor ou
            // iniciar seleção funciona no primeiro clique, sem exigir um
            // clique de foco antes.
            if button == MouseButton::Left
                && let Some(id) = active_id
                && let Some(tab) = state.workspace.tab_mut(id)
                && tab.panes().focused_id() != pane
            {
                tab.panes_mut().focus(pane);
                state.sync_window_title();
                if let Some(search) = &state.search
                    && search.pane() != pane
                {
                    state.search = None;
                }
            }
            // RF-20.33: o clique num painel SSH restaurado é o gesto que o
            // conecta -- e é consumido por inteiro, não há programa a quem
            // entregá-lo.
            if button == MouseButton::Left
                && pressed
                && let Some(id) = active_id
                && state.is_dormant(id, pane)
            {
                if profile_spawn::gesture_connects(profile_spawn::PaneGesture::Click) {
                    state.connect_dormant_pane(
                        id,
                        pane,
                        &self.config,
                        &self.startup_directory,
                        Instant::now(),
                    );
                }
                state.window.request_redraw();
                return;
            }
            if let Some(runtime) = active_id.and_then(|tab| state.panes.get(&(tab, pane))) {
                input::handle_mouse_button(
                    &runtime.terminal,
                    &runtime.terminal.modes(),
                    button,
                    pressed,
                    pane,
                    cell,
                    state.modifiers,
                    &mut state.click_tracker,
                    self.config.terminal.selection.copy_on_select,
                );
            }
        }
        state.window.request_redraw();
    }

    fn redraw(&mut self, window_id: WindowId) {
        let font_size_px = self.effective_font_size_px();
        let cell_height = self.cell_metrics.height;
        // ADR-0110: the open settings screen blocks this window (ADR-0064).
        let modal_blocked = modal_mask::terminal_windows_blocked(self.settings.is_some());
        let Some(gpu) = &mut self.gpu else {
            return;
        };
        let Some(state) = self.windows.get_mut(&window_id) else {
            return;
        };
        // Minimizada não há o que mostrar, e o quadro apresentado iria para
        // uma janela de 160×28. A restauração traz um `Resized` que pede o
        // próximo.
        if state.window.is_minimized() == Some(true) {
            return;
        }
        if std::mem::take(&mut state.reveal_active_pending) {
            state.ensure_active_tab_visible(gpu, &self.style);
        }
        let mut frame = Frame::new();

        let style = &self.style;
        let pal = &self.pal;
        let config = &self.config;
        state.refresh_profile_badges(config);
        let bar_width = state.logical_width;
        let is_mac = is_macos();
        let pinned_count = state.workspace.pinned().len();
        let devices_button = state.devices_button();
        let trilha_width =
            tab_bar::trilha_width(style, bar_width, is_mac, pinned_count, devices_button);
        // Tela -> conteúdo é `x - track_left + scroll_offset`.
        let track_left = tab_bar::track_shift(style, is_mac, pinned_count);
        // ADR-0112 §2: the tabs a phone is viewing shorten their label and carry
        // the indicator, in the base layout and in every preview of a drag.
        let viewed_tabs = tab_bar::viewed_tabs(&state.remote_viewers);
        let base_layout =
            tab_bar::fit_width_viewed(&state.workspace, style, gpu.text_measurer(), &viewed_tabs);
        let overflow = state.update_overflow(style, &base_layout, trilha_width);

        // Hover dos botões de janela (ADR-0027): calculado do zero a cada
        // frame a partir da posição do cursor, mesmo padrão do resto do
        // hit-test da barra -- não é estado guardado, só a leitura de
        // `cursor_position` de sempre.
        let hover_window_button = if state.in_bar(state.cursor_position.1, style) {
            let cursor_logical = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            tab_bar::point_in_window_button(
                style,
                is_mac,
                bar_width,
                bar_height(style),
                cursor_logical,
            )
        } else {
            None
        };

        // ADR-0055 §1: hover do botão de sessões, mesmo padrão acima --
        // fora da `TabBarLayout` (zona fixa), calculado à parte de
        // `bar_hover` (que só cobre o que `hit_test` testa: trilha,
        // pílulas, abas).
        let hover_zone_button = if state.in_bar(state.cursor_position.1, style) {
            let cursor_logical = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            state.zone_button_at(style, cursor_logical)
        } else {
            None
        };

        // Hover por brilho (F4 etapa 6, espec §1.10): mesmo padrão do
        // hover dos botões de janela acima -- calculado fresco a cada
        // frame a partir do cursor, nunca guardado. `None` durante
        // arraste: o alvo já tem o fantasma como feedback próprio, e a
        // pílula/aba de origem não deveria brilhar por baixo dele.
        let bar_hover = if matches!(state.drag, Drag::Idle)
            && state.incoming.is_none()
            && state.in_bar(state.cursor_position.1, style)
        {
            let cursor_logical = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            let content_point = (
                cursor_logical.0 - track_left + state.scroll_offset,
                cursor_logical.1,
            );
            // ADR-0087 §4: a pinned box answers before the track, with the
            // same `TabBarHit::Tab` a track tab gives.
            if let Some(i) = tab_bar::point_in_pinned(style, is_mac, pinned_count, cursor_logical) {
                state
                    .workspace
                    .pinned()
                    .get(i)
                    .map(|&id| tab_bar::TabBarHit::Tab(id))
            } else if tab_bar::point_in_track(
                style,
                bar_width,
                is_mac,
                pinned_count,
                devices_button,
                cursor_logical.0,
            ) && !state.over_scroll_button(style, cursor_logical)
            {
                tab_bar::hit_test(&base_layout, content_point)
            } else {
                None
            }
        } else {
            None
        };

        // Durante um arraste, o `Workspace` de verdade não é tocado -- só
        // um clone com o preview aplicado é usado pra desenhar (espec
        // §2.19/§2.19.1: as vizinhas "deslizam" mostrando onde a aba/o
        // grupo cairia; o `Workspace` real só recebe a troca ao soltar).
        let mut drag_ghost = None;
        let mut group_drag_ghost = None;
        let mut drag_highlight = None;
        let now = Instant::now();
        // ADR-0091 §3: what this window paints when the drag is **not its own**.
        // A drag from another window that has the cursor over this bar is
        // painted from a preview of *this* workspace with the arrivals in it
        // (`preview_workspace`, which is also what the chrome reads the ghost's
        // state from); the origin, while the ghost is elsewhere, paints only
        // the hole of what left.
        let mut preview_workspace: Option<Workspace> = None;
        let mut incoming_icon: Option<(TabId, pinned::PinnedKey)> = None;
        let incoming_now = state.incoming.as_ref().map(|incoming| {
            (
                std::rc::Rc::clone(&incoming.content),
                incoming.logical,
                incoming.target,
            )
        });
        let hole_payload = if state.drag_elsewhere {
            self.cross_drag
                .as_ref()
                .map(|cross| cross.ghost.payload.clone())
        } else {
            None
        };
        let paint_layout = if let Some((content, logical, previous)) = incoming_now {
            let pinned: Vec<TabId> = state.workspace.pinned().to_vec();
            // `resolve_incoming_target` is the one place the target of an
            // incoming drag is read (stage 08 calls it on the drop too).
            let target = app_cross_drag::resolve_incoming_target(
                &content,
                logical.0,
                &base_layout,
                &pinned,
                state.scroll_offset,
                style,
                is_mac,
            );
            let env = app_cross_drag::ViewEnv {
                style,
                is_mac,
                bar_width,
                now,
            };
            let view = app_cross_drag::incoming_view(
                &content,
                logical.0,
                target,
                previous,
                &state.workspace,
                &mut state.animations,
                &env,
                gpu.text_measurer(),
            );
            if let Some(incoming) = &mut state.incoming {
                incoming.target = Some(target);
            }
            if let (Some(ghost), Some(key)) = (&view.ghost, content.icon_key) {
                incoming_icon = Some((ghost.tab, key));
            }
            drag_ghost = view.ghost;
            group_drag_ghost = view.group_ghost;
            drag_highlight = view.highlight;
            preview_workspace = Some(view.workspace);
            view.layout
        } else if let Some(payload) = hole_payload {
            let env = app_cross_drag::ViewEnv {
                style,
                is_mac,
                bar_width,
                now,
            };
            let hole = app_cross_drag::hole_view(
                &payload,
                &state.workspace,
                &base_layout,
                &env,
                gpu.text_measurer(),
            );
            drag_ghost = hole.ghost;
            hole.layout
        } else {
            match state.drag {
                Drag::TabDragging {
                    tab,
                    grab_offset,
                    target: previous_target,
                } => {
                    let cursor_logical_x = state.cursor_position.0 as f32 / state.scale;
                    let ghost_screen_x = cursor_logical_x - grab_offset;
                    let pinned: Vec<TabId> = state.workspace.pinned().to_vec();
                    let from_zone = state.workspace.is_pinned(tab);
                    // O fantasma mantém a forma de **origem** (ADR-0087 §5): a
                    // caixa quadrada para quem vem da zona, a aba de sempre para
                    // quem vem da trilha. `base_layout` (não o preview): a fonte
                    // do conteúdo do fantasma tem que existir sempre, mesmo
                    // quando o alvo corrente é um grupo colapsado -- lá o preview
                    // não gera `TabRect` nenhum pra esta aba (nota de
                    // `chrome::DragGhost`).
                    let source = if from_zone {
                        Some(GhostSource::Pinned)
                    } else {
                        base_layout
                            .groups
                            .iter()
                            .flat_map(|g| &g.tabs)
                            .find(|t| t.id == tab)
                            .cloned()
                            .map(GhostSource::Track)
                    };
                    let width = match &source {
                        Some(GhostSource::Pinned) => tab_bar::app_menu_button_size(style),
                        Some(GhostSource::Track(t)) => t.rect.width,
                        // `Hole` is only the origin's while the ghost is over
                        // another window; never produced here.
                        Some(GhostSource::Hole) | None => 0.0,
                    };
                    // O centro do fantasma, em coordenadas de **tela**: à esquerda
                    // de `track_shift` é a zona de fixadas, à direita o alvo de
                    // trilha de sempre (`tab_bar::tab_drag_target`).
                    let ghost_center = ghost_screen_x + width / 2.0;
                    // ADR-0091 §6: a dragged selection is the grabbed tab plus
                    // `drag_block`, in visual order. Its target is read against
                    // the layout of the workspace **without** any of them, the
                    // convention `Workspace::move_tabs` reads `at` in; a lone tab
                    // keeps `base_layout`, where it still sits.
                    let block_all: Vec<TabId> = if state.drag_block.is_empty() {
                        Vec::new()
                    } else {
                        state
                            .workspace
                            .track_order()
                            .filter(|&id| id == tab || state.drag_block.contains(&id))
                            .collect()
                    };
                    let target = if block_all.is_empty() {
                        tab_bar::tab_drag_target(
                            &base_layout,
                            style,
                            is_mac,
                            &pinned,
                            tab,
                            ghost_center,
                            state.scroll_offset,
                        )
                    } else {
                        let mut without_block = state.workspace.clone();
                        without_block.take_tabs(&block_all);
                        let target_layout = tab_bar::fit_width(
                            &without_block,
                            style,
                            bar_width,
                            gpu.text_measurer(),
                            is_mac,
                        );
                        tab_bar::tab_drag_target(
                            &target_layout,
                            style,
                            is_mac,
                            &pinned,
                            tab,
                            ghost_center,
                            state.scroll_offset,
                        )
                    };
                    // A zona como o arraste a mostra: o vão para a aba que chega,
                    // o buraco da caixa que sai. Quando muda, as caixas deslizam da
                    // posição em que estão agora para a nova (`.15s`). The same
                    // preview of the zone the bar of another window draws for a
                    // drag that arrives (`app_cross_drag::preview_zone`).
                    let dragged_all: Vec<TabId> = if block_all.is_empty() {
                        vec![tab]
                    } else {
                        block_all.clone()
                    };
                    let zone_after = app_cross_drag::preview_zone(
                        &mut state.animations,
                        now,
                        style,
                        is_mac,
                        &pinned,
                        &dragged_all,
                        previous_target,
                        target,
                    );
                    state.drag = Drag::TabDragging {
                        tab,
                        grab_offset,
                        target,
                    };
                    if let Some(source) = source {
                        let zone_highlight =
                            app_cross_drag::zone_highlight(style, is_mac, target, zone_after.len());
                        drag_ghost = Some(DragGhost {
                            tab,
                            screen_x: ghost_screen_x,
                            source,
                            pinned_order: zone_after,
                            zone_highlight,
                            hidden: block_all.iter().copied().filter(|&id| id != tab).collect(),
                            base_pinned: None,
                        });
                    }
                    drag_highlight = tab_bar::drag_highlight_rect(&base_layout, target);

                    if !block_all.is_empty() {
                        // The block lands as one unit (`Workspace::move_tabs`);
                        // the highlight is of the wrapper as the preview shapes it.
                        let preview = app_cross_drag::preview_tabs(
                            &state.workspace,
                            app_cross_drag::TabsArrival::LocalBlock {
                                grabbed: tab,
                                all: &block_all,
                            },
                            false,
                            target,
                        );
                        let preview_layout = tab_bar::fit_width_viewed(
                            &preview.workspace,
                            style,
                            gpu.text_measurer(),
                            &viewed_tabs,
                        );
                        drag_highlight = tab_bar::drag_highlight_rect(&preview_layout, target);
                        preview_layout
                    } else {
                        let preview = app_cross_drag::preview_tabs(
                            &state.workspace,
                            app_cross_drag::TabsArrival::Local { tab },
                            from_zone,
                            target,
                        );
                        tab_bar::fit_width_viewed(
                            &preview.workspace,
                            style,
                            gpu.text_measurer(),
                            &viewed_tabs,
                        )
                    }
                }
                Drag::GroupDragging {
                    group, grab_offset, ..
                } => {
                    let cursor_logical_x = state.cursor_position.0 as f32 / state.scale;
                    let ghost_screen_x = cursor_logical_x - grab_offset;
                    let ghost_content_x = ghost_screen_x - track_left + state.scroll_offset;
                    let width = tab_bar::pill_rect(&base_layout, group)
                        .map(|r| r.width)
                        .unwrap_or(0.0);
                    let ghost_center = ghost_content_x + width / 2.0;
                    let preview_index =
                        tab_bar::group_drag_target_index(&base_layout, group, ghost_center);
                    state.drag = Drag::GroupDragging {
                        group,
                        grab_offset,
                        preview_index,
                    };
                    group_drag_ghost = Some(GroupDragGhost {
                        group,
                        screen_x: ghost_screen_x,
                    });

                    let (preview, _) = app_cross_drag::preview_group(
                        &state.workspace,
                        app_cross_drag::GroupArrival::Local(group),
                        preview_index,
                    );
                    tab_bar::fit_width_viewed(&preview, style, gpu.text_measurer(), &viewed_tabs)
                }
                _ => base_layout,
            }
        };

        // PRD-018/ADR-0062 §2: a imagem da janela, ou `None`. Montada antes do
        // chrome porque a barra de abas precisa saber se ela está exibida
        // (§3), e empurrada depois como a **primeira** primitiva de
        // `Layer::Grid`. A área de conteúdo inteira em lógico, borda de 1px
        // da janela por cima (`Layer::Modal`).
        let window_rect = Rect {
            x: 0.0,
            y: 0.0,
            width: state.logical_width,
            height: state.logical_height,
        };
        let window_image = background_image::window_paint(
            &self.config.appearance.window.background_image,
            self.background_image
                .displayed(background_image::BackgroundImageSlot::Window),
            window_rect,
            state.scale,
        );
        // PRD-019/ADR-0068 §2 e §7: a fonte do desfoque desta janela, de novo a
        // cada frame que já ia ser desenhado -- `None` (acrílico desligado ou
        // bloqueado) a limpa. A `WindowSurface` só refaz o desfoque quando a
        // chave, o tamanho físico ou a escala mudam, então repetir não custa
        // um frame a mais nem um desfoque a mais: saída de PTY não entra.
        let blur_source =
            acrylic::blur_source(&self.config, pal.bar_background, window_image, window_rect);
        let acrylic_active = blur_source.is_some();
        state.window_surface.set_blur_source(blur_source);
        // ADR-0088 §5/§6: the own textures of this window's pinned tabs; the
        // others draw the app icon.
        let mut pinned_icons = pinned_icon::textures_for(
            &self.pinned,
            &self.pinned_icons,
            state.window.id(),
            state.workspace.pinned(),
        );
        // ADR-0091 §3: the ghost of a pinned box that arrives from another
        // window draws the icon it had there (the arrival has no entry of its
        // own in this window's list until the drop).
        if let Some((tab, key)) = incoming_icon
            && let Some(texture) = self.pinned_icons.texture_of(key)
        {
            pinned_icons.insert(tab, texture);
        }
        let chrome_primitives = chrome::paint(
            &paint_layout,
            preview_workspace.as_ref().unwrap_or(&state.workspace),
            state.workspace.active_tab(),
            &state.rename,
            &state.selection,
            state.group_editor.as_ref(),
            style,
            pal,
            &self.term_pal,
            bar_width,
            overflow,
            drag_ghost,
            group_drag_ghost,
            drag_highlight,
            &state.animations,
            now,
            gpu.text_measurer(),
            is_mac,
            state.occupies_the_whole_screen(),
            hover_window_button,
            state.pressed_window_button,
            bar_hover,
            hover_zone_button,
            state.pressed_zone_button,
            state.pressed_bar_button,
            window_image.is_some(),
            self.app_icon_image,
            &pinned_icons,
            // ADR-0096 §6: the app button is "on" while the mode is open.
            state.task_manager.is_some(),
            // ADR-0108 section 4: how many phones are connected; `0` has no
            // third button.
            state.connected_devices.len(),
            // ADR-0112: the phones viewing each tab (pinned boxes read it here;
            // the track tabs carry it in `paint_layout`).
            &state.remote_viewers,
        );
        frame.set_layer(Layer::Chrome, chrome_primitives);

        let h = bar_height(style);
        let status_bar_h = status_bar_height(style);
        // A busca é por painel (ADR-0053 §14) -- trocar de aba **ou** de
        // painel focado dentro da mesma aba fecha a que estava aberta, em
        // vez de continuar mostrando o realce/estado de um painel que não
        // é mais o focado.
        // ADR-0095 §4: with the task manager open the panes' loop, the search
        // and the blink clock do not run for the active tab.
        let task_manager_open = state.task_manager.is_some();
        if let Some(search) = &state.search {
            let still_focused = state.workspace.active_tab() == Some(search.tab())
                && state.focused_pane_of(search.tab()) == Some(search.pane());
            if !still_focused {
                state.search = None;
            }
        }

        // Affordance de hyperlink (ADR-0042 §3): calculada do zero a cada
        // frame a partir do cursor e do modificador, mesmo padrão de
        // `bar_hover`/`hover_window_button` acima -- nada guardado, só
        // recomputado. `enabled = false` desliga a affordance junto com o
        // resto do recurso (ADR-0042 §5). Qualquer popover que capturaria
        // o clique também suprime o hover -- ele não seria acionável ali.
        let link_modifier = if is_mac {
            state.modifiers.super_
        } else {
            state.modifiers.ctrl
        };
        let hyperlink_overlay_blocks_hover = state.dialog.is_some()
            || state.context_menu.is_some()
            || state.group_context_menu.is_some()
            || state.profile_menu.is_some()
            || state.terminal_context_menu.is_some()
            || state.field_context_menu.is_some()
            || state.group_editor.is_some()
            || state.move_to_group.is_some()
            || state.move_to_window.is_some()
            || state.session_picker.is_some()
            || state.devices_popover.is_some()
            || state.rename.editing_tab().is_some();
        let hovering_grid = !state.in_bar(state.cursor_position.1, style)
            && !state.in_status_bar(state.cursor_position.1, style);
        let logical_hover_cursor = (
            state.cursor_position.0 as f32 / state.scale,
            state.cursor_position.1 as f32 / state.scale,
        );

        // What does not depend on a tab lives out here: with every group
        // collapsed there is no active tab, yet the window image and the task
        // manager (ADR-0062 §2, ADR-0095 §4) still have to be painted.
        let box_rect = paint::terminal_box_rect(
            style,
            h,
            status_bar_h,
            state.logical_width,
            state.logical_height,
        );
        // A imagem da janela abre a lista: acima do `clear`, abaixo de
        // sombra, fundo, imagem do terminal e grade de todo quadro.
        let mut grid_primitives: Vec<porecatu_render::Primitive> = window_image
            .map(|image| image.primitive(window_rect, 0.0))
            .into_iter()
            .collect();
        // Fundo translúcido só substitui o que há atrás se a surface desta
        // janela compõe com o desktop e não há imagem da janela.
        let mut window_term_pal = self.term_pal.clone();
        window_term_pal.backdrop_punch = backdrop_punch(
            state.window_surface.is_transparent(),
            window_image_configured(&self.config),
        );
        window_term_pal.acrylic = acrylic_active;
        // PRD-017: a textura do processo, a mesma em toda janela e todo
        // painel (RF-17.18). `displayed` é a da chave atual se `Ready`, ou
        // a anterior enquanto a nova carrega; `Loading` sem anterior e
        // `Failed` dão `None`, e o painel desenha como sempre. Só o
        // `scale` é da janela -- ele decide o tamanho natural, e mudar de
        // monitor refaz a conta sem recarregar nada (RF-17.6).
        let background_image = self
            .background_image
            .displayed(background_image::BackgroundImageSlot::Terminal)
            .map(|texture| paint::BackgroundImagePaint {
                image: texture.id,
                size_px: texture.size,
                scale: state.scale,
            });

        if let Some(id) = state.workspace.active_tab()
            && let Some(tab) = state.workspace.tab(id)
        {
            // ADR-0053 §5: subdivide o retângulo do quadro pela árvore de
            // painéis da aba -- com um painel só, `pane_layout` tem uma
            // entrada, e ela é o `box_rect` inteiro (nenhum vão tirado).
            let focused_pane = tab.panes().focused_id();
            // ADR-0095 §4: no layout of panes while the task manager is
            // open; the loop below then has nothing to draw. The `box_rect`
            // is the same, so no PTY is resized by toggling the mode.
            let pane_layout = if task_manager_open {
                Vec::new()
            } else {
                panes::layout(tab.panes(), box_rect, style)
            };
            // RF-6.21: a affordance de hyperlink é gesto de mouse -- mira o
            // painel sob o cursor, não necessariamente o focado.
            let hover_pane = panes::pane_at(&pane_layout, logical_hover_cursor);
            let cursor_config = &self.config.terminal.cursor;
            let cursor_color = if cursor_config.follows_group_color {
                active_group_color(&state.workspace, pal)
            } else {
                None
            }
            .unwrap_or(self.term_pal.cursor);

            let mut cursor_blinks = false;
            for (pane_id, pane_rect) in &pane_layout {
                let pane_id = *pane_id;
                let Some(runtime) = state.panes.get_mut(&(id, pane_id)) else {
                    continue;
                };
                runtime.terminal.snapshot_into(&mut runtime.snapshot);

                // Busca (ADR-0041): amarrada ao painel focado -- os demais
                // não têm o que varrer. Mesmo comentário de antes: varre
                // mais um lote por frame sem travar a UI, pede outro
                // redraw se ainda não terminou, corta as ocorrências pela
                // vista sem realocar (ADR-0007).
                if pane_id == focused_pane
                    && let Some(search) = state.search.as_mut()
                {
                    if search.step(&runtime.terminal) {
                        state.window.request_redraw();
                    }
                    // PRD-011: the first occurrence of a new search comes
                    // into view by itself, as `search.next` does. This frame
                    // was snapshotted before the scroll, so ask for another.
                    if let Some(occurrence) = search.take_first_reveal() {
                        let delta = search_bar::scroll_delta_to_reveal(
                            occurrence.start.line,
                            runtime.snapshot.scroll_offset,
                            runtime.snapshot.rows,
                            search_bar::reserved_rows(cell_height),
                        );
                        if delta != 0 {
                            runtime.terminal.scroll(TermScroll::Lines(delta));
                            state.window.request_redraw();
                        }
                    }
                    let scroll_offset = runtime.snapshot.scroll_offset;
                    let rows = runtime.snapshot.rows;
                    search_bar::occurrences_in_view(
                        search.occurrences(),
                        search.active_index(),
                        scroll_offset,
                        rows,
                        &mut runtime.snapshot.occurrences,
                    );
                }

                // RF-6.9/ADR-0053 §4: o foco é o cursor, e só -- o painel
                // focado desenha cheio (sujeito à mesma regra de janela
                // sem foco, RF-5.24), os demais desenham o mesmo cursor
                // **sempre** vazado. Reusa `unfocused_hollow`: é o mesmo
                // `RoundedQuad` de raio 0 com borda, sem primitiva nova.
                let hollow =
                    pane_id != focused_pane || (!state.focused && cursor_config.unfocused_hollow);
                // Só o cursor cheio do painel focado, numa janela com foco,
                // pisca; vazado fica fixo (sem foco o ciclo nem corre).
                let blinking =
                    !hollow && runtime.snapshot.cursor.visible && runtime.snapshot.cursor.blinking;
                cursor_blinks |= blinking;
                let cursor = paint::CursorAppearance {
                    color: cursor_color,
                    width: cursor_config.width as f32,
                    hollow,
                    blink_on: !blinking || state.cursor_blink.is_on(),
                };

                let hyperlink_hover: Vec<HyperlinkSpan> = if Some(pane_id) == hover_pane
                    && self.config.terminal.hyperlinks.enabled
                    && link_modifier
                    && hovering_grid
                    && !hyperlink_overlay_blocks_hover
                {
                    let pane_content = paint::pane_content_rect(*pane_rect, style);
                    let (px, py) = input::logical_point_in_content(
                        logical_hover_cursor,
                        (pane_content.x, pane_content.y),
                    );
                    let cell = input::cell_at(
                        px,
                        py,
                        self.cell_metrics,
                        runtime.snapshot.rows.max(MIN_GRID),
                        runtime.snapshot.cols.max(MIN_GRID),
                    );
                    hyperlink::spans_sharing_id_at(&runtime.snapshot, cell.row, cell.col)
                } else {
                    Vec::new()
                };
                grid_primitives.extend(paint::build_primitives_with_image(
                    &runtime.snapshot,
                    self.cell_metrics,
                    font_size_px,
                    *pane_rect,
                    style,
                    &window_term_pal,
                    cursor,
                    gpu.text_measurer(),
                    &hyperlink_hover,
                    background_image,
                ));
            }
            // Liga/desliga o relógio do piscar conforme o que acabou de ser
            // desenhado; o prazo entra em `next_wake`, então cursor fixo
            // continua custando zero frame.
            let blink_interval = cursor_blinks.then(|| {
                Duration::from_millis(cursor_config.blink_interval_ms.max(MIN_CURSOR_BLINK_MS))
            });
            state
                .cursor_blink
                .set_interval(blink_interval, Instant::now());

            if !task_manager_open && let Some(search) = &state.search {
                let search_layout = search_bar::layout_search_bar(box_rect, style);
                let cursor_logical = (
                    state.cursor_position.0 as f32 / state.scale,
                    state.cursor_position.1 as f32 / state.scale,
                );
                let search_hover = search_bar::search_bar_hit(&search_layout, cursor_logical);
                let search_primitives = search_bar::paint_search_bar(
                    &search_layout,
                    search,
                    style,
                    pal,
                    &self.term_pal,
                    search_hover,
                    &self.catalog,
                    gpu.text_measurer(),
                );
                for primitive in search_primitives {
                    frame.push(Layer::Chrome, primitive);
                }
            }
        } else {
            // No active tab (every group collapsed): nothing to blink.
            state.cursor_blink.set_interval(None, Instant::now());
        }
        // ADR-0095 §4, ADR-0096 §1: the task manager takes the panes' place
        // in the same box and layer. The background of the frame goes
        // through the path of the panes' (color, opacity, image,
        // acrylic); the painting never draws it. Outside the active-tab
        // block on purpose: it needs the box, not a tab.
        if task_manager_open {
            app_task_manager::paint_task_manager(
                &mut grid_primitives,
                state,
                box_rect,
                style,
                config,
                pal,
                &window_term_pal,
                background_image,
                &self.catalog,
                gpu.text_measurer(),
            );
        }
        frame.set_layer(Layer::Grid, grid_primitives);

        // Barra de status (ADR-0048). Camada `Chrome`, como a busca: sem
        // camada nova. A altura dela já saiu da grade lá em cima, em
        // `terminal_box_rect` -- aqui é só desenho.
        if status_bar_h > 0.0 {
            let content =
                state.status_bar_content(self.startup_directory.as_deref(), &self.git_remotes);
            let status_layout = status_bar::layout_status_bar(
                &content,
                style,
                state.logical_width,
                state.logical_height,
                gpu.text_measurer(),
            );
            // ADR-0052 §8/§9: sublinhado sob o cursor -- mesmo
            // `status_bar::hit_test` que `dispatch_cursor_moved` e
            // `dispatch_mouse_input` usam para a forma do cursor e para o
            // clique, para os três nunca discordarem de onde o alvo está.
            let cursor_logical = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            let ahead_behind_hovered =
                status_bar::hit_test(&status_layout, cursor_logical).is_some();
            // Campos direto, não um método: `gpu` empresta `self.gpu` por
            // todo este trecho. Parado em `0.0` com as animações desligadas.
            let spin_phase = if self.config.appearance.window.animations {
                status_bar::spinner_phase(
                    Instant::now().saturating_duration_since(self.git_spinner_epoch),
                )
            } else {
                0.0
            };
            for primitive in
                status_bar::paint_status_bar(&status_layout, pal, ahead_behind_hovered, spin_phase)
            {
                frame.push(Layer::Chrome, primitive);
            }
        }

        if !state.warnings.is_empty() {
            let warning_layout = overlay::layout_warnings(
                &state.warnings,
                config,
                h,
                bar_width,
                gpu.text_measurer(),
            );
            let cursor_logical = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            // Hover and pressed of the "X" like the tab's close button: the
            // press arms `armed_overlay` (ADR-0081), the release acts.
            let close_button = warning_layout
                .entries
                .iter()
                .find(|entry| tab_bar::rect_contains(entry.close_button, cursor_logical))
                .map(|entry| {
                    let pressed =
                        state.armed_overlay == Some(OverlayTarget::WarningClose(entry.index));
                    (entry.index, pressed)
                });
            let primitives = overlay::paint_warnings(
                &warning_layout,
                &state.warnings,
                close_button,
                config,
                style,
                pal,
            );
            frame.set_layer(Layer::Warning, primitives);
        }

        let mut popover = Vec::new();
        if let Some((anchor, text)) = state.hover.visible() {
            popover.extend(overlay::paint_tooltip(
                anchor,
                text,
                config,
                pal,
                state.logical_width,
                state.logical_height,
                gpu.text_measurer(),
            ));
        }
        if let Some(menu) = &state.context_menu {
            let layout = overlay::layout_context_menu(
                menu,
                config,
                state.logical_width,
                state.logical_height,
            );
            popover.extend(overlay::paint_context_menu(
                &layout,
                menu,
                config,
                pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        if let Some(menu) = &state.group_context_menu {
            let is_collapsed = state
                .workspace
                .group(menu.group)
                .is_some_and(|g| g.is_collapsed());
            let tab_count = state
                .workspace
                .group(menu.group)
                .map(|g| g.tabs().len())
                .unwrap_or(0);
            let items = group_menu::group_action_items(&self.catalog, is_collapsed, tab_count);
            let layout = overlay::layout_group_menu(
                menu,
                items.len(),
                config,
                state.logical_width,
                state.logical_height,
            );
            popover.extend(overlay::paint_group_menu(
                &layout,
                &items,
                menu.highlighted(),
                config,
                pal,
                gpu.text_measurer(),
            ));
        }
        if let Some(menu) = &state.profile_menu {
            let layout = overlay::layout_profile_menu(
                menu,
                config,
                state.logical_width,
                state.logical_height,
            );
            // The badges take the color of the group the new tab joins.
            let badge_color = match menu.target {
                ProfileMenuTarget::Group(id) => state
                    .workspace
                    .group(id)
                    .and_then(|g| g.color())
                    .map(|c| pal.group_color(c))
                    .unwrap_or_else(|| pal.ungrouped_group_color()),
                ProfileMenuTarget::Ungrouped => pal.ungrouped_group_color(),
            };
            popover.extend(overlay::paint_profile_menu(
                &layout,
                menu,
                badge_color,
                config,
                pal,
                gpu.text_measurer(),
            ));
        }
        if let Some(menu) = &state.terminal_context_menu {
            let items = match state.pane_and_rect_at(style, menu.anchor) {
                Some((tab, pane, pane_rect)) => terminal_menu_context_items(
                    &state.panes,
                    tab,
                    style,
                    self.cell_metrics,
                    pane_rect,
                    pane,
                    menu.anchor,
                ),
                None => terminal_menu_items(false, false),
            };
            let layout = overlay::layout_terminal_menu(
                menu,
                items.len(),
                config,
                state.logical_width,
                state.logical_height,
            );
            popover.extend(overlay::paint_terminal_menu(
                &layout,
                &items,
                menu.highlighted(),
                config,
                pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        // PRD-024: row menu of the task manager, the same painting as the
        // terminal menu (a disabled item is dimmed, never absent).
        if let Some(menu) = state.task_manager.as_ref().and_then(|view| view.menu)
            && let Some(items) = state.open_task_menu_items()
        {
            let layout = overlay::layout_anchored_menu(
                menu.anchor,
                items.len(),
                config,
                state.logical_width,
                state.logical_height,
            );
            let entries: Vec<(String, bool)> = items
                .iter()
                .map(|item| (item.action.label(&self.catalog), item.enabled))
                .collect();
            popover.extend(overlay::paint_menu_entries(
                &layout,
                &entries,
                menu.highlighted(),
                config,
                pal,
                gpu.text_measurer(),
            ));
        }
        if let Some(editor) = &state.group_editor {
            let anchor_x = state.group_pill_screen_x(editor.group, gpu, style);
            let layout = overlay::layout_group_editor(
                anchor_x,
                h,
                config,
                state.logical_width,
                state.logical_height,
            );
            let current_color_index = state
                .workspace
                .group(editor.group)
                .and_then(|g| g.color())
                .map(GroupColor::index)
                .unwrap_or(0);
            let is_collapsed = state
                .workspace
                .group(editor.group)
                .is_some_and(|g| g.is_collapsed());
            let tab_count = state
                .workspace
                .group(editor.group)
                .map(|g| g.tabs().len())
                .unwrap_or(0);
            popover.extend(overlay::paint_group_editor(
                &layout,
                editor,
                current_color_index,
                is_collapsed,
                tab_count,
                config,
                pal,
                &self.term_pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        if let Some(mv) = &state.move_to_group {
            let layout = overlay::layout_move_to_group(
                mv,
                config,
                state.logical_width,
                state.logical_height,
            );
            popover.extend(overlay::paint_move_to_group(
                &layout,
                mv,
                &state.workspace,
                config,
                pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        if let Some((_, mv)) = &state.move_to_window {
            let layout = overlay::layout_move_to_window(
                mv,
                config,
                state.logical_width,
                state.logical_height,
            );
            popover.extend(overlay::paint_move_to_window(
                &layout,
                mv,
                config,
                pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        if let Some(picker) = &state.session_picker {
            let layout = overlay::layout_session_picker(
                picker,
                config,
                style,
                bar_width,
                h,
                is_mac,
                state.logical_width,
                state.logical_height,
            );
            // Hover por brilho, mesmo padrão de `hover_window_button`/
            // `hover_sessions_button` acima: calculado fresco do cursor a
            // cada frame, nunca guardado -- o `X` só tinge de destrutivo
            // quando o cursor está precisamente sobre ele, não em toda a
            // linha (ADR-0055 §2).
            let cursor_logical = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            // Pressed: the press armed this very "X" (ADR-0081) and the
            // cursor is still over it, as the tab's close button.
            let delete_button = layout
                .delete_button_rects
                .iter()
                .position(|&rect| tab_bar::rect_contains(rect, cursor_logical))
                .map(|i| {
                    let index = layout.first_visible_index + i;
                    let pressed = state.armed_overlay
                        == Some(OverlayTarget::Session(
                            overlay::SessionPickerHit::DeleteRow(index),
                        ));
                    (index, pressed)
                });
            // Chip do atalho (ADR-0055 §2): lido do mapa resolvido, some
            // se o usuário desvinculou `session.save_named`. Só faz
            // sentido em navegação -- em edição o item vira o campo.
            let save_chip_label = match picker.mode() {
                SessionMode::Browsing => {
                    keymap::chord_for_action(&self.keymap, Action::SessionSaveNamed)
                        .map(|chord| chord.label())
                }
                SessionMode::EditingName(_) => None,
            };
            popover.extend(overlay::paint_session_picker(
                &layout,
                picker,
                save_chip_label.as_deref(),
                delete_button,
                config,
                style,
                pal,
                &self.term_pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        if state.devices_popover.is_some() {
            let layout = overlay::layout_devices_popover(
                state.connected_devices.len(),
                &self.catalog,
                config,
                style,
                bar_width,
                h,
                is_mac,
                state.logical_width,
                state.logical_height,
                gpu.text_measurer(),
            );
            let highlighted = state
                .devices_popover
                .as_ref()
                .and_then(|popover| popover.highlighted(&state.connected_devices));
            popover.extend(overlay::paint_devices_popover(
                &layout,
                &state.connected_devices,
                highlighted,
                now,
                config,
                pal,
                &self.catalog,
                gpu.text_measurer(),
            ));
        }
        // Menu do campo (ADR-0115 §7): itens recomputados do campo vivo, e o
        // menu some se o campo some. Sem diálogo, é um popover como os outros
        // menus; com diálogo, o campo é o mascarado dele e o menu tem de
        // aparecer **por cima do diálogo** -- `Layer::Modal`, empurrado depois
        // dele (logo abaixo), é a camada acima da `Popover`.
        state.drop_stale_field_menu();
        let mut field_menu_primitives = Vec::new();
        if let Some(menu) = state.field_context_menu
            && let Some(items) = state.field_menu_items(menu.target)
        {
            let layout = overlay::layout_field_menu(
                menu.anchor,
                config,
                state.logical_width,
                state.logical_height,
            );
            field_menu_primitives = overlay::paint_field_menu(
                &layout,
                &items,
                menu.highlighted(),
                None,
                config,
                pal,
                &self.catalog,
                gpu.text_measurer(),
            );
        }
        let field_menu_over_dialog = state.dialog.is_some();
        if !field_menu_over_dialog {
            popover.append(&mut field_menu_primitives);
        }
        if !popover.is_empty() {
            frame.set_layer(Layer::Popover, popover);
        }

        if state.dialog.is_some() {
            let dialog_point = (
                state.cursor_position.0 as f32 / state.scale,
                state.cursor_position.1 as f32 / state.scale,
            );
            // Hover and pressed of the dialog buttons (ADR-0081), computed
            // fresh from the cursor each frame, never stored past it: the
            // press armed this very button (`armed_overlay`) and
            // `paint_dialog` only paints it pressed while the cursor is still
            // over it.
            let armed_button = match state.armed_overlay {
                Some(OverlayTarget::Dialog(button)) => Some(button),
                _ => None,
            };
            if let Some(dialog) = &state.dialog {
                let layout = overlay::layout_dialog(
                    state.logical_width,
                    state.logical_height,
                    dialog,
                    config,
                    gpu.text_measurer(),
                );
                let hovered = overlay::dialog_hit(&layout, dialog_point);
                if let Some(dialog) = state.dialog.as_mut() {
                    dialog.set_hovered(hovered);
                    dialog.set_pressed(armed_button);
                }
            }
        }
        if let Some(dialog) = &state.dialog {
            let layout = overlay::layout_dialog(
                state.logical_width,
                state.logical_height,
                dialog,
                config,
                gpu.text_measurer(),
            );
            let secret_view = state
                .secret_field
                .as_ref()
                .map(|field| overlay::SecretView {
                    field,
                    selection_color: self.term_pal.selection_background,
                });
            let primitives = overlay::paint_dialog(
                &layout,
                dialog,
                config,
                pal,
                state.logical_width,
                state.logical_height,
                secret_view.as_ref(),
                gpu.text_measurer(),
            );
            frame.set_layer(Layer::Modal, primitives);
        }
        for primitive in field_menu_primitives {
            frame.push(Layer::Modal, primitive);
        }

        // ADR-0110: the modal mask, over everything in the window (its own
        // dialog included, which is blocked too) and under the border.
        state.modal_mask.advance(
            modal_blocked,
            Instant::now(),
            modal_mask::fade_duration(config),
        );
        if let Some(mask) = state.modal_mask.paint(
            state.logical_width,
            state.logical_height,
            pal.dialog_overlay,
        ) {
            frame.push(Layer::Modal, mask);
        }

        // Borda de 1px da janela, por cima de tudo (um pouco mais escura que
        // o fundo da janela).
        for primitive in chrome::window_border(
            state.logical_width,
            state.logical_height,
            pal.bar_background,
        ) {
            frame.push(Layer::Modal, primitive);
        }

        // Fundo da margem entre a borda da janela e o box arredondado do
        // terminal (`style.terminal_frame_margin`): precisa de uma cor
        // diferente da do box para o quadro aparecer -- a mesma da barra de
        // abas, já que os dois formam o "quadro" do app.
        let window = &state.window;
        state.window_surface.render(
            gpu,
            pal.bar_background,
            &frame,
            self.config.appearance.window.opacity.clamp(0.0, 1.0) as f32,
            || window.pre_present_notify(),
        );
        if state.settle_frames > 0 {
            state.settle_frames -= 1;
            state.window.request_redraw();
        }

        // ADR-0022: enquanto há reflui em curso o próximo quadro sai daqui,
        // não só do `WaitUntil` de `schedule_next_wake`. O prazo dele é
        // recalculado como `agora + intervalo` a cada volta do event loop,
        // então qualquer fluxo de eventos mais rápido que o intervalo (saída
        // de PTY de outra aba, por exemplo) o empurra adiante sem nunca
        // deixá-lo vencer, e o colapso/expansão do grupo ficava parado até o
        // mouse mover. Encadear o redraw não depende de temporizador; o
        // quadro que remove o último reflui ainda pede mais um, que é o
        // final. Sem animação pendente, nada é pedido (ADR-0007).
        let was_animating = !state.animations.is_empty();
        state.animations.tick(Instant::now());
        // ADR-0110: the mask's fade chains its frames the same way.
        if was_animating || state.modal_mask.is_fading() {
            state.window.request_redraw();
        }

        // PRD-000/etapa 6 da F6: os três trechos que fecham aqui, no
        // primeiro `redraw` depois de cada armadilha -- nenhum consulta
        // `trace::enabled()` mais de uma vez por trecho, e nenhum sobrevive
        // além do primeiro relato (métrica é "primeiro X", não amostra
        // contínua, exceto tecla -> pixel, que é por natureza repetida).
        if trace::enabled() {
            if let Some(since) = state.key_trace_pending.take() {
                trace::report("tecla -> pixel", since);
            }
            if let Some(since) = self.pending_first_frame_since.take() {
                trace::report("primeiro byte do PTY -> primeiro frame", since);
            }
            if let Some((metric_window, since)) = self.pending_resumed_metric
                && metric_window == window_id
            {
                trace::report(
                    "resumed -> janela interativa (restauração de sessão)",
                    since,
                );
                self.pending_resumed_metric = None;
            }
        }
    }
}

/// Abre a janela principal do Porecatu e roda o event loop até todas as
/// janelas fecharem (ADR-0015). `cli_config`/`cli_directory` vêm do parse
/// de `argv` em `src/main.rs` (ADR-0040 §4) -- `--config` e o caminho
/// posicional do RF-3.12, já validados lá (caminho posicional inexistente
/// ou que não é diretório nunca chega até aqui). `process_start` é o
/// `Instant` do início de `main` -- ponto de partida de "tempo até o
/// primeiro prompt utilizável" (PRD-000, `PORECATU_TRACE`, etapa 6 da F6).
#[cfg(test)]
mod default_group_name_tests {
    use super::*;
    use porecatu_core::GroupColor;

    /// RF-15.16: "Novo grupo" é resolvido no idioma corrente **quando o
    /// grupo nasce** e daí em diante é dado do usuário -- gravado na sessão,
    /// nunca retraduzido por uma troca de idioma.
    #[test]
    fn the_default_name_is_frozen_at_creation() {
        let en = messages::test_support::en_us();
        let pt = messages::test_support::pt_br();

        let mut workspace = Workspace::new();
        let a = workspace.append_tab("zsh", None);
        let b = workspace.append_tab("zsh", None);
        let name_en = messages::msg::group_editor::default_name(&en);
        let created_in_english = workspace
            .group_tabs(&[a], &name_en, GroupColor::Red)
            .unwrap();
        assert_eq!(
            workspace.group(created_in_english).unwrap().name(),
            Some("New group")
        );

        // O idioma muda: o grupo que já existe fica como nasceu, e o novo
        // nasce no idioma novo.
        let name_pt = messages::msg::group_editor::default_name(&pt);
        let created_in_portuguese = workspace
            .group_tabs(&[b], &name_pt, GroupColor::Blue)
            .unwrap();
        assert_eq!(
            workspace.group(created_in_english).unwrap().name(),
            Some("New group")
        );
        assert_eq!(
            workspace.group(created_in_portuguese).unwrap().name(),
            Some("Novo grupo")
        );
    }

    #[test]
    fn the_popover_label_and_the_default_name_are_the_same_phrase_today() {
        for catalog in [
            messages::test_support::en_us(),
            messages::test_support::pt_br(),
        ] {
            assert_eq!(
                messages::msg::group_editor::default_name(&catalog),
                messages::msg::move_to_group::new_group(&catalog)
            );
        }
    }
}

/// O esquema de mensagens do app (ADR-0056 §1): todo identificador, com
/// marcadores e plural. É o que o teste de completude de `locales/` lê --
/// a lista mora no registro de `messages.rs`, num lugar só.
pub fn message_schema() -> porecatu_locale::Schema {
    messages::schema()
}

pub fn run(cli_config: Option<PathBuf>, cli_directory: Option<PathBuf>, process_start: Instant) {
    // Antes de tudo: sem console, um pânico sem registro some com o processo.
    crash_log::install();
    let event_loop = EventLoop::<Wakeup>::with_user_event()
        .build()
        .expect("falha ao criar event loop");
    let proxy = event_loop.create_proxy();
    let mut app = App::new(proxy, cli_config, cli_directory, process_start);
    event_loop
        .run_app(&mut app)
        .expect("event loop terminou com erro");
}

#[cfg(test)]
mod wakeup_size_tests {
    use std::mem::size_of;

    use super::{Wakeup, background_image::BackgroundImageResult};

    /// O que o `Box` de `Wakeup::BackgroundImageLoaded` garante (mesma
    /// medição do comentário de `GitQueryResult`): a variante não alarga o
    /// `Wakeup`, que continua do tamanho da maior das outras (mais, no máximo,
    /// a etiqueta). O resultado sem `Box` mede 88 bytes no Windows, contra 80
    /// do `AccessKit` -- mas `PathBuf` e `SystemTime` têm outro tamanho em
    /// cada plataforma (no macOS ele cabia em 80), então o teste confere o
    /// que importa em toda plataforma, e não o número do Windows.
    #[test]
    fn the_image_result_does_not_widen_wakeup() {
        let widest_other = [
            size_of::<accesskit_winit::Event>(),
            size_of::<crate::git::RemoteQueryResult>(),
            size_of::<crate::git::RemoteIntegrationResult>(),
        ]
        .into_iter()
        .max()
        .unwrap();
        // PRD-024: the sampler's answer travels boxed (ADR-0093 §5), a pointer
        // whatever the result holds.
        assert_eq!(
            size_of::<Box<porecatu_term::SampleResult<crate::app_reconnect::PaneKey>>>(),
            size_of::<usize>()
        );
        assert!(
            size_of::<Wakeup>() <= widest_other + size_of::<usize>(),
            "o `Wakeup` ({} bytes) passou da maior variante que já existia ({widest_other}): o resultado da imagem precisa ir em `Box`",
            size_of::<Wakeup>()
        );
        // E o `Box` é um ponteiro, qualquer que seja o resultado.
        assert_eq!(size_of::<Box<BackgroundImageResult>>(), size_of::<usize>());
        // PRD-025: the remote event travels boxed too, whatever the host sends.
        assert_eq!(
            size_of::<Box<porecatu_remote::RemoteEvent>>(),
            size_of::<usize>()
        );
        // ADR-0108: so does the answer of the vault thread of the settings.
        assert_eq!(
            size_of::<Box<crate::app_remote::VaultReport>>(),
            size_of::<usize>()
        );
    }
}
