// SPDX-License-Identifier: GPL-3.0-or-later

//! Árvore de acessibilidade (ADR-0043): projeção **pura** do estado que já
//! produz o desenho -- reusa `tab_bar::layout`/`overflow_state` (as mesmas
//! funções que `chrome.rs` chama para pintar) em vez de montar uma segunda
//! fonte de verdade. Nada aqui toca `winit::window::Window`, `wgpu` nem
//! agenda redraw -- só monta `accesskit::TreeUpdate` a partir de
//! referências emprestadas. É essa ausência estrutural de qualquer
//! referência a janela/GPU que garante o §3 do ADR ("nunca dentro do
//! caminho de render, nunca como razão para redesenhar"): esta função não
//! tem como fazer isso, mesmo por engano.
//!
//! Escopo do que é montado, §4 do ADR: barra de abas completa (abas, pílula,
//! botões, overflow, configurações, janela), os cinco widgets (aviso,
//! diálogo, menu de contexto -- três instâncias concretas --, editor de
//! grupo, e o popover de mover-para-grupo, estruturalmente idêntico a um
//! menu) e a barra de busca. A grade do terminal fica fora (§5, RF-11.19) --
//! nenhuma função aqui recebe `GridSnapshot`.
//!
//! Simplificações registradas (não é ADR novo, é a mesma disciplina de
//! "dívida nomeada" que o ADR-0043 §5 usa para a grade): sem `bounds` por
//! nó (não essencial pra navegação por cursor virtual/teclado, que é o
//! caminho que o NVDA verifica), sem `TextSelection` de caractere nos
//! campos de texto (só `Value`) e sem despacho de `ActionRequest` de volta
//! ao app (a árvore expõe, não interage -- RF-11.17/18 pedem o primeiro).

use std::collections::HashMap;

use accesskit::{Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
use porecatu_core::{GroupColor, GroupId, PaneId, TabId, Workspace};
use porecatu_locale::Catalog;
use porecatu_render::TextMeasurer;
use winit::window::WindowId;

use crate::context_menu::ContextMenu;
use crate::devices_popover::{self, DeviceEntry};
use crate::dialog::{ConfirmDialog, DialogButton, SecretFocus};
use crate::field_menu::FieldMenuItem;
use crate::group_editor::{EditorRegion, GroupEditor};
use crate::group_menu::{EDITOR_ACTION_ORDER, GroupContextMenu};
use crate::is_macos;
use crate::messages::msg;
use crate::move_to_group::MoveToGroupPopover;
use crate::move_to_window::MoveToWindowPopover;
use crate::profile_menu::ProfileMenu;
use crate::search_bar::SearchBarState;
use crate::session_picker::{self, SessionPicker};
use crate::settings::{
    Accessory, BannerView, ControlView, EDITOR_BUTTONS, EditorButton, EditorFocus, FOOTER_BUTTONS,
    FooterButton, Group, Layout as SettingsLayout, RowView,
};
use crate::status_bar::{SegmentRole, StatusBarLayout};
use crate::tab_bar::{self, Indicator, TabBarStyle};
use crate::task_manager::chart::Metric;
use crate::task_manager::menu::TaskMenuItem;
use crate::task_manager::rows::{Row, RowKind};
use crate::task_manager::{HistoryPoint, RowKey, format as tm_format};
use crate::terminal_menu::{TerminalContextMenu, terminal_menu_items};
use crate::warning::{Severity, WarningStack};

/// Namespacing de `NodeId`: os fixos vivem abaixo de [`FIRST_DYNAMIC_ID`],
/// os derivados de identidade de domínio (aba, grupo, item de lista) vivem
/// acima, cada categoria num múltiplo que nunca colide com as outras --
/// nenhuma categoria chega perto de mil entradas.
const ROOT_ID: NodeId = NodeId(0);
const TAB_LIST_ID: NodeId = NodeId(1);
const UNGROUPED_NEW_TAB_ID: NodeId = NodeId(2);
const SETTINGS_BUTTON_ID: NodeId = NodeId(3);
const WINDOW_MINIMIZE_ID: NodeId = NodeId(6);
const WINDOW_MAXIMIZE_ID: NodeId = NodeId(7);
const WINDOW_CLOSE_ID: NodeId = NodeId(8);
const SEARCH_BAR_ID: NodeId = NodeId(9);
const SEARCH_FIELD_ID: NodeId = NodeId(10);
const SEARCH_REGEX_TOGGLE_ID: NodeId = NodeId(11);
const WARNINGS_CONTAINER_ID: NodeId = NodeId(12);
const DIALOG_ID: NodeId = NodeId(13);
const DIALOG_CANCEL_ID: NodeId = NodeId(14);
const DIALOG_CONFIRM_ID: NodeId = NodeId(15);
const MENU_ID: NodeId = NodeId(16);
const GROUP_EDITOR_ID: NodeId = NodeId(17);
const GROUP_EDITOR_FIELD_ID: NodeId = NodeId(18);
const GROUP_EDITOR_SWATCHES_ID: NodeId = NodeId(19);
const GROUP_EDITOR_ACTIONS_ID: NodeId = NodeId(20);
const STATUS_BAR_ID: NodeId = NodeId(21);
const STATUS_BAR_FIRST_SEGMENT_ID: u64 = 22;
/// ADR-0054/ADR-0055: botão de sessões nomeadas. Longe da faixa dinâmica
/// de `STATUS_BAR_FIRST_SEGMENT_ID` (poucas unidades, um `id` por
/// segmento da barra de status) em vez de seguir logo depois dela, para
/// nunca colidir se essa faixa crescer.
const SESSIONS_BUTTON_ID: NodeId = NodeId(100);
/// ADR-0054/ADR-0055 §5: o popover em si -- mesma disciplina de
/// [`SESSIONS_BUTTON_ID`], longe da faixa dinâmica da barra de status.
const SESSION_PICKER_ID: NodeId = NodeId(101);
/// O item "Salvar esta janela..." em modo de edição vira o campo de
/// texto (mesmo molde de [`GROUP_EDITOR_FIELD_ID`]); em navegação, é
/// [`SESSION_PICKER_SAVE_ITEM_ID`] -- os dois nunca coexistem, então
/// dividir o `id` entre os dois estados não colide.
const SESSION_PICKER_FIELD_ID: NodeId = NodeId(102);
const SESSION_PICKER_SAVE_ITEM_ID: NodeId = NodeId(103);
/// O botão do meio do diálogo de três saídas (RF-16.4): fora da faixa dos
/// dois fixos, que ficam juntos em 14 e 15.
const DIALOG_DISCARD_ID: NodeId = NodeId(104);
/// O campo de senha e a caixa "Lembrar" do diálogo de segredo (RF-20.35).
const DIALOG_SECRET_FIELD_ID: NodeId = NodeId(105);
const DIALOG_SECRET_REMEMBER_ID: NodeId = NodeId(106);
/// ADR-0079/ADR-0095 §10: o botão do app, à esquerda da trilha, que alterna o
/// gerenciador de tarefas.
const TASK_MANAGER_BUTTON_ID: NodeId = NodeId(107);
/// ADR-0095 §10: o grupo do gerenciador aberto, a lista dele e os três
/// medidores (um id por gráfico, em sequência).
const TASK_MANAGER_ID: NodeId = NodeId(108);
const TASK_MANAGER_LIST_ID: NodeId = NodeId(109);
const TASK_MANAGER_METER_BASE: u64 = 110;
/// ADR-0098 §6: a alternância do rodapé da lista (monitoramento em segundo
/// plano), logo depois dos três medidores (110 a 112).
const TASK_MANAGER_BACKGROUND_ID: NodeId = NodeId(113);
/// PRD-025 RF-25.12, ADR-0108 section 4: the connected-devices button, right
/// after the fixed ids above. Present only while a phone is connected.
const DEVICES_BUTTON_ID: NodeId = NodeId(114);
/// ADR-0115 §7: the right-click menu of a text field and its four items, right
/// after the ids above. Own ids, not `MENU_ID`: it is added over a tree that may
/// already carry a menu-like surface (the group editor, the sessions popover).
const FIELD_MENU_ID: NodeId = NodeId(115);
const FIELD_MENU_ITEM_FIRST_ID: u64 = 116;
/// Linhas da lista do gerenciador: uma faixa de 2^40 ids, acima de tudo o que
/// as outras faixas usam. `PID` e instante de início não cabem num múltiplo
/// fixo como `TAB_STRIDE`, então o id sai de um hash da `RowKey` (ver
/// [`task_row_ids`]).
const TASK_ROW_BASE: u64 = 1 << 40;
const TASK_ROW_MASK: u64 = TASK_ROW_BASE - 1;

const FIRST_DYNAMIC_ID: u64 = 1_000;
const TAB_STRIDE: u64 = 10;
const GROUP_STRIDE: u64 = 10;

fn tab_node_id(id: TabId) -> NodeId {
    NodeId(FIRST_DYNAMIC_ID + u64::from(id.get()) * TAB_STRIDE)
}

fn tab_close_button_id(id: TabId) -> NodeId {
    NodeId(FIRST_DYNAMIC_ID + u64::from(id.get()) * TAB_STRIDE + 1)
}

const GROUP_ID_BASE: u64 = 200_000;

fn group_pill_id(id: GroupId) -> NodeId {
    NodeId(GROUP_ID_BASE + u64::from(id.get()) * GROUP_STRIDE)
}

fn group_new_tab_id(id: GroupId) -> NodeId {
    NodeId(GROUP_ID_BASE + u64::from(id.get()) * GROUP_STRIDE + 1)
}

/// ADR-0053 §13: painéis viram nós filhos do nó da aba, numa faixa própria
/// -- mesma disciplina de [`TAB_STRIDE`]/[`GROUP_ID_BASE`]. `PaneId` só é
/// único **dentro** de uma aba (`id.rs`), então o `NodeId` precisa das
/// duas identidades: `PANE_TAB_STRIDE` reserva espaço de sobra por aba
/// para os painéis dela nunca colidirem com os da aba seguinte.
const PANE_ID_BASE: u64 = 600_000;
const PANE_TAB_STRIDE: u64 = 1_000;

fn pane_node_id(tab: TabId, pane: PaneId) -> NodeId {
    NodeId(PANE_ID_BASE + u64::from(tab.get()) * PANE_TAB_STRIDE + u64::from(pane.get()))
}

const WARNING_ITEM_BASE: u64 = 300_000;
/// As linhas de dado e de aviso do diálogo de host desconhecido (ADR-0075 §3).
/// Fora das faixas dos painéis (até 1_600_000) e das configurações (2_000_000).
const DIALOG_LINE_BASE: u64 = 1_700_000;
const MENU_ITEM_BASE: u64 = 400_000;
const SWATCH_BASE: u64 = 500_000;
const EDITOR_ACTION_BASE: u64 = 500_100;
const MOVE_TARGET_BASE: u64 = 500_200;
const SESSION_PICKER_ROW_BASE: u64 = 500_300;

fn warning_item_id(index: usize) -> NodeId {
    NodeId(WARNING_ITEM_BASE + index as u64)
}

fn menu_item_id(index: usize) -> NodeId {
    NodeId(MENU_ITEM_BASE + index as u64)
}

fn swatch_id(index: usize) -> NodeId {
    NodeId(SWATCH_BASE + index as u64)
}

fn editor_action_id(index: usize) -> NodeId {
    NodeId(EDITOR_ACTION_BASE + index as u64)
}

fn move_target_id(index: usize) -> NodeId {
    NodeId(MOVE_TARGET_BASE + index as u64)
}

fn session_picker_row_id(index: usize) -> NodeId {
    NodeId(SESSION_PICKER_ROW_BASE + index as u64)
}

/// Nome falado da cor, do catálogo (tabela `color`) -- só rótulo acessível,
/// não valor de aparência (a regra do CLAUDE.md sobre "nenhuma cor
/// inventada" é sobre tokens visuais, não sobre o nome falado de uma cor já
/// escolhida).
fn color_name(catalog: &Catalog, color: GroupColor) -> String {
    match color {
        GroupColor::Red => msg::color::red(catalog),
        GroupColor::Orange => msg::color::orange(catalog),
        GroupColor::Yellow => msg::color::yellow(catalog),
        GroupColor::Green => msg::color::green(catalog),
        GroupColor::Teal => msg::color::teal(catalog),
        GroupColor::Cyan => msg::color::cyan(catalog),
        GroupColor::Blue => msg::color::blue(catalog),
        GroupColor::Indigo => msg::color::indigo(catalog),
        GroupColor::Purple => msg::color::purple(catalog),
        GroupColor::Pink => msg::color::pink(catalog),
    }
}

/// O que a árvore sabe do gerenciador de tarefas aberto (ADR-0095 §10): a
/// lista **inteira**, a seleção, o último ponto dos gráficos e o menu da linha,
/// se aberto. Montado por quem tem a janela; aqui só se projeta.
pub(crate) struct TaskManagerAccess<'a> {
    pub rows: &'a [Row],
    pub selection: Option<RowKey>,
    pub latest: Option<&'a HistoryPoint>,
    /// A linha em destaque do menu e os itens dele, quando aberto.
    pub menu: Option<(usize, Vec<TaskMenuItem>)>,
    /// `[task_manager] background_monitoring` do `Config` corrente: o estado
    /// da alternância do rodapé (ADR-0098 §6).
    pub background_monitoring: bool,
}

/// O id de nó de cada linha, na ordem de `rows`: estável por `RowKey` (o mesmo
/// processo tem o mesmo id a cada árvore, e o leitor de tela não perde o lugar
/// quando a lista é refeita). Uma colisão do hash -- praticamente impossível
/// em 2^40 -- anda para o id seguinte, de forma determinística para a mesma
/// lista.
pub(crate) fn task_row_ids(rows: &[Row]) -> Vec<NodeId> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut taken = std::collections::HashSet::with_capacity(rows.len());
    rows.iter()
        .map(|row| {
            let mut hasher = DefaultHasher::new();
            row.key.hash(&mut hasher);
            let mut slot = hasher.finish() & TASK_ROW_MASK;
            while !taken.insert(slot) {
                slot = (slot + 1) & TASK_ROW_MASK;
            }
            NodeId(TASK_ROW_BASE + slot)
        })
        .collect()
}

/// O que um pedido de ação do leitor de tela pede ao gerenciador de tarefas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskAccessAction {
    /// `Click` no botão do app: alterna o gerenciador, como o clique.
    Toggle,
    /// `Focus` numa linha: seleciona-a, como o teclado.
    SelectRow(RowKey),
    /// `ShowContextMenu` numa linha: seleciona-a e abre o menu dela, pelo mesmo
    /// caminho da tecla de menu.
    OpenRowMenu(RowKey),
    /// `Click` na alternância do rodapé: grava o `background_monitoring`
    /// invertido, pelo caminho do clique (ADR-0098 §4, §6).
    ToggleBackground,
}

/// ADR-0095 §10: traduz uma ação de acessibilidade (`target`, `action`) no que
/// o gerenciador faz. Pura: `rows` é a lista de agora (vazia com o gerenciador
/// fechado, e então nenhuma linha casa). Qualquer outra combinação é `None`.
pub(crate) fn task_manager_access_route(
    target: NodeId,
    action: accesskit::Action,
    rows: &[Row],
) -> Option<TaskAccessAction> {
    if target == TASK_MANAGER_BUTTON_ID {
        return (action == accesskit::Action::Click).then_some(TaskAccessAction::Toggle);
    }
    if target == TASK_MANAGER_BACKGROUND_ID {
        return (action == accesskit::Action::Click).then_some(TaskAccessAction::ToggleBackground);
    }
    let wants_menu = match action {
        accesskit::Action::Focus => false,
        accesskit::Action::ShowContextMenu => true,
        _ => return None,
    };
    let index = task_row_ids(rows).iter().position(|id| *id == target)?;
    let key = rows[index].key;
    Some(if wants_menu {
        TaskAccessAction::OpenRowMenu(key)
    } else {
        TaskAccessAction::SelectRow(key)
    })
}

/// The three charts' current values as the screen reader reads them
/// ("CPU, 12%"): the same formatting as the chart headers. No point yet (the
/// first sample has not arrived): the catalog's "no value" dash.
fn task_manager_meters(catalog: &Catalog, latest: Option<&HistoryPoint>) -> [(Metric, String); 3] {
    let dash = || msg::task_manager::no_value(catalog);
    [
        (
            Metric::Cpu,
            latest.map_or_else(dash, |p| tm_format::percent(catalog, p.cpu)),
        ),
        (
            Metric::Memory,
            latest.map_or_else(dash, |p| tm_format::bytes(catalog, p.memory)),
        ),
        (
            Metric::Disk,
            latest.map_or_else(dash, |p| tm_format::rate(catalog, p.disk_per_sec)),
        ),
    ]
}

/// The spoken text of a list row (ADR-0095 §10): "name, PID, CPU, memory,
/// disk" for a process, the title and the sum for a tab, the sentence for a
/// note. Also its level: ARIA's `aria-level` is 1-based, so the tab row is 1
/// and a process or note is `depth + 1`.
fn task_row_text_and_level(catalog: &Catalog, row: &Row) -> (String, usize) {
    match &row.kind {
        RowKind::Tab { title, totals, .. } => (
            msg::access::task_manager_tab_row(
                catalog,
                title,
                tm_format::percent(catalog, totals.cpu),
                tm_format::bytes(catalog, totals.memory),
                tm_format::rate(catalog, totals.disk_per_sec),
            ),
            1,
        ),
        RowKind::Process { stat, depth, .. } => (
            msg::access::task_manager_row(
                catalog,
                &stat.name,
                stat.pid,
                tm_format::percent(catalog, stat.cpu),
                tm_format::bytes(catalog, stat.memory),
                tm_format::rate(catalog, stat.disk_per_sec),
            ),
            depth + 1,
        ),
        RowKind::Note { kind, depth } => (tm_format::note_text(catalog, *kind), depth + 1),
    }
}

/// ADR-0095 §10: the task manager group that takes the panes' place in the
/// tree: the three meters and the list with **every** row (not only the ones
/// in view), each with its level, expanded, selected and the text that reads
/// the columns. Returns the node a screen reader should focus: the selected
/// row, if any.
fn build_task_manager(
    access: &TaskManagerAccess<'_>,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> Option<NodeId> {
    let mut children = Vec::new();
    for (index, (metric, value)) in task_manager_meters(catalog, access.latest)
        .into_iter()
        .enumerate()
    {
        let id = NodeId(TASK_MANAGER_METER_BASE + index as u64);
        nodes.push((
            id,
            leaf(
                Role::Meter,
                msg::access::task_manager_meter(
                    catalog,
                    tm_format::chart_title(catalog, metric),
                    value,
                ),
            ),
        ));
        children.push(id);
    }

    let ids = task_row_ids(access.rows);
    let mut focus = None;
    for (row, id) in access.rows.iter().zip(&ids) {
        let (text, level) = task_row_text_and_level(catalog, row);
        let mut node = leaf(Role::Row, text);
        node.set_level(level);
        node.set_expanded(true);
        let selected = access.selection == Some(row.key);
        node.set_selected(selected);
        node.add_action(accesskit::Action::Focus);
        node.add_action(accesskit::Action::ShowContextMenu);
        if selected {
            focus = Some(*id);
        }
        nodes.push((*id, node));
    }
    let mut list = container(Role::TreeGrid, ids);
    list.set_label(msg::access::task_manager_list(catalog));
    nodes.push((TASK_MANAGER_LIST_ID, list));
    children.push(TASK_MANAGER_LIST_ID);

    // ADR-0098 §6: a alternância do rodapé, irmã dos gráficos e da lista, com
    // o nome do rótulo e o estado do `Config`.
    let mut background = leaf(
        Role::Switch,
        msg::task_manager::background_monitoring(catalog),
    );
    background.set_toggled(if access.background_monitoring {
        accesskit::Toggled::True
    } else {
        accesskit::Toggled::False
    });
    background.add_action(accesskit::Action::Click);
    nodes.push((TASK_MANAGER_BACKGROUND_ID, background));
    children.push(TASK_MANAGER_BACKGROUND_ID);

    let mut group = container(Role::Group, children);
    group.set_label(msg::access::task_manager(catalog));
    nodes.push((TASK_MANAGER_ID, group));
    root_children.push(TASK_MANAGER_ID);
    focus
}

/// The row menu of the task manager, like the other context menus: one
/// `MenuItem` per item (a disabled one stays, announced as disabled) and the
/// highlighted item as the focus.
fn build_task_menu(
    highlighted: usize,
    items: &[TaskMenuItem],
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, item) in items.iter().enumerate() {
        let id = menu_item_id(index);
        let mut node = Node::new(Role::MenuItem);
        node.set_label(item.action.label(catalog));
        if !item.enabled {
            node.set_disabled();
        }
        nodes.push((id, node));
        children.push(id);
        if index == highlighted {
            focus = id;
        }
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

/// The right-click menu of a text field (ADR-0115 §7), added **on top of** a
/// finished tree: it is over whatever surface owns the field, so it gets its own
/// ids (the other menus share `MENU_ID`, because only one of them is ever open),
/// is appended to the root's children and takes the focus -- on the highlighted
/// item, or on the menu with none. The items come from the live field (a dimmed
/// Cut and Copy are disabled nodes).
pub(crate) fn add_field_menu(
    update: &mut TreeUpdate,
    highlighted: Option<usize>,
    items: &[FieldMenuItem],
    catalog: &Catalog,
) {
    let mut children = Vec::new();
    let mut focus = FIELD_MENU_ID;
    for (index, item) in items.iter().enumerate() {
        let id = NodeId(FIELD_MENU_ITEM_FIRST_ID + index as u64);
        let mut node = Node::new(Role::MenuItem);
        node.set_label(item.action.label(catalog));
        if !item.enabled {
            node.set_disabled();
        }
        update.nodes.push((id, node));
        children.push(id);
        if Some(index) == highlighted {
            focus = id;
        }
    }
    update
        .nodes
        .push((FIELD_MENU_ID, container(Role::Menu, children)));
    if let Some((_, root)) = update.nodes.iter_mut().find(|(id, _)| *id == ROOT_ID) {
        root.push_child(FIELD_MENU_ID);
    }
    update.focus = focus;
}

fn leaf(role: Role, label: impl Into<String>) -> Node {
    let mut node = Node::new(role);
    node.set_label(label.into());
    node
}

fn container(role: Role, children: Vec<NodeId>) -> Node {
    let mut node = Node::new(role);
    node.set_children(children);
    node
}

/// Entrada de todo o módulo: monta a árvore inteira do chrome de `state`,
/// no idioma `language` (BCP 47) do catálogo em uso,
/// sempre completa (nunca incremental) -- é o que `Adapter::update_if_
/// active` exige quando o adaptador foi criado com `with_event_loop_proxy`
/// (ver o comentário do próprio construtor).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_tree(
    workspace: &Workspace,
    warnings: &WarningStack,
    dialog: &Option<ConfirmDialog>,
    context_menu: &Option<ContextMenu>,
    group_context_menu: &Option<GroupContextMenu>,
    profile_menu: &Option<ProfileMenu>,
    terminal_context_menu: &Option<TerminalContextMenu>,
    group_editor: &Option<GroupEditor>,
    move_to_group: &Option<MoveToGroupPopover>,
    move_to_window: Option<&MoveToWindowPopover<WindowId>>,
    session_picker: &Option<SessionPicker>,
    search: &Option<SearchBarState>,
    status_bar: Option<&StatusBarLayout>,
    active_pane_order: Option<&[PaneId]>,
    task_manager: Option<&TaskManagerAccess<'_>>,
    devices: &[DeviceEntry],
    remote_viewers: &HashMap<TabId, Vec<String>>,
    style: &TabBarStyle,
    catalog: &Catalog,
    language: &str,
    measurer: &mut TextMeasurer,
) -> TreeUpdate {
    let is_mac = is_macos();
    let mut nodes: Vec<(NodeId, Node)> = Vec::new();
    let mut root_children: Vec<NodeId> = Vec::new();

    let layout = tab_bar::layout(workspace, style, measurer);

    // Primeiro na ordem de leitura, como é o primeiro da barra na tela.
    // Oculto (`show_app_menu_button = false`): sem nó.
    if style.show_app_menu_button {
        // ADR-0095 §10: the button toggles the task manager, so it is a
        // toggle button: pressed while this window shows the manager.
        let mut button = leaf(Role::Button, msg::access::task_manager_button(catalog));
        button.set_toggled(task_manager.is_some().into());
        button.add_action(accesskit::Action::Click);
        nodes.push((TASK_MANAGER_BUTTON_ID, button));
        root_children.push(TASK_MANAGER_BUTTON_ID);
    }

    // With the manager open the panes are not on screen, so they leave the
    // tree (ADR-0095 §10).
    let pane_order = if task_manager.is_some() {
        None
    } else {
        active_pane_order
    };
    build_tab_list(
        workspace,
        &layout,
        pane_order,
        remote_viewers,
        catalog,
        &mut nodes,
        &mut root_children,
    );

    if layout.ungrouped_new_tab_button.is_some() {
        nodes.push((
            UNGROUPED_NEW_TAB_ID,
            leaf(Role::Button, msg::access::new_tab_ungrouped(catalog)),
        ));
        root_children.push(UNGROUPED_NEW_TAB_ID);
    }

    // PRD-025 RF-25.12, ADR-0108 section 4: the connected-devices button,
    // left of the sessions one on the screen, so before it in the tree. It is
    // there while a phone is connected and gone with the last one, like the
    // button on the screen; its label is the text of its tooltip.
    if !devices.is_empty() {
        nodes.push((
            DEVICES_BUTTON_ID,
            leaf(
                Role::Button,
                devices_popover::summary_text(catalog, devices),
            ),
        ));
        root_children.push(DEVICES_BUTTON_ID);
    }

    // ADR-0054/ADR-0055: à esquerda da engrenagem na tela -- ordem do nó
    // na árvore segue a mesma ordem de leitura, como o resto da barra.
    nodes.push((
        SESSIONS_BUTTON_ID,
        leaf(Role::Button, msg::access::sessions_button(catalog)),
    ));
    root_children.push(SESSIONS_BUTTON_ID);

    nodes.push((
        SETTINGS_BUTTON_ID,
        leaf(Role::Button, msg::access::settings_button(catalog)),
    ));
    root_children.push(SETTINGS_BUTTON_ID);

    if !is_mac {
        // ADR-0126: num gerenciador de mosaico só o de fechar está na barra.
        if tab_bar::window_button_is_shown(style, tab_bar::WindowButtonHit::Minimize) {
            nodes.push((
                WINDOW_MINIMIZE_ID,
                leaf(Role::Button, msg::access::window_minimize(catalog)),
            ));
            root_children.push(WINDOW_MINIMIZE_ID);
        }
        if tab_bar::window_button_is_shown(style, tab_bar::WindowButtonHit::MaximizeRestore) {
            nodes.push((
                WINDOW_MAXIMIZE_ID,
                leaf(Role::Button, msg::access::window_maximize(catalog)),
            ));
            root_children.push(WINDOW_MAXIMIZE_ID);
        }
        nodes.push((
            WINDOW_CLOSE_ID,
            leaf(Role::Button, msg::access::window_close(catalog)),
        ));
        root_children.push(WINDOW_CLOSE_ID);
    }

    let mut focus = ROOT_ID;

    if let Some(access) = task_manager
        && let Some(row) = build_task_manager(access, catalog, &mut nodes, &mut root_children)
    {
        focus = row;
    }

    if let Some(state) = search {
        build_search_bar(state, catalog, &mut nodes, &mut root_children);
    }

    if let Some(layout) = status_bar {
        build_status_bar(layout, catalog, &mut nodes, &mut root_children);
    }

    if !warnings.is_empty() {
        build_warnings(warnings, catalog, &mut nodes, &mut root_children);
    }

    // No máximo um destes está `Some` de cada vez, por construção da
    // cadeia de captura do ADR-0008 -- mas a árvore só reflete o que
    // `state` de fato carrega, nunca presume exclusividade.
    if let Some(d) = dialog {
        focus = build_dialog(d, &mut nodes, &mut root_children);
    } else if let Some(m) = context_menu {
        focus = build_tab_menu(m, catalog, &mut nodes, &mut root_children);
    } else if let Some(m) = group_context_menu {
        focus = build_group_menu(m, workspace, catalog, &mut nodes, &mut root_children);
    } else if let Some(m) = profile_menu {
        focus = build_profile_menu(m, &mut nodes, &mut root_children);
    } else if let Some(m) = terminal_context_menu {
        focus = build_terminal_menu(m, catalog, &mut nodes, &mut root_children);
    } else if let Some(e) = group_editor {
        focus = build_group_editor(e, workspace, catalog, &mut nodes, &mut root_children);
    } else if let Some(p) = move_to_group {
        focus = build_move_to_group(p, workspace, catalog, &mut nodes, &mut root_children);
    } else if let Some(p) = move_to_window {
        focus = build_move_to_window(p, catalog, &mut nodes, &mut root_children);
    } else if let Some(p) = session_picker {
        focus = build_session_picker(p, catalog, &mut nodes, &mut root_children);
    } else if let Some((highlighted, items)) = task_manager.and_then(|tm| tm.menu.as_ref()) {
        focus = build_task_menu(*highlighted, items, catalog, &mut nodes, &mut root_children);
    }

    let mut root = Node::new(Role::Window);
    root.set_label("Porecatu");
    // ADR-0056 §11: sem o idioma na raiz, um leitor de tela em português
    // leria rótulos em inglês com a fonética portuguesa. `language` é o do
    // catálogo **efetivamente carregado**, em BCP 47.
    root.set_language(language);
    root.set_children(root_children);
    nodes.push((ROOT_ID, root));

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(ROOT_ID)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

fn build_tab_list(
    workspace: &Workspace,
    layout: &tab_bar::TabBarLayout,
    active_pane_order: Option<&[PaneId]>,
    remote_viewers: &HashMap<TabId, Vec<String>>,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) {
    let mut tab_list_children = Vec::new();

    // ADR-0087 §3: the pinned tabs come first in the list -- the order of
    // `visual_order()` -- and have no close button (RF-21.22).
    for &id in workspace.pinned() {
        let Some(tab) = workspace.tab(id) else {
            continue;
        };
        push_tab_node(
            workspace,
            id,
            tab,
            tab_bar::tab_indicator(tab),
            tab_bar::is_viewed(remote_viewers, id),
            active_pane_order,
            catalog,
            nodes,
        );
        tab_list_children.push(tab_node_id(id));
    }

    for group_wrapper in &layout.groups {
        let group = workspace.group(group_wrapper.id);

        if let Some(pill) = &group_wrapper.pill
            && let Some(group) = group
        {
            // Uma frase por combinação de colapsado e cor (a ordem das
            // palavras é do tradutor), em vez de pedaços colados.
            let name = group.name().unwrap_or(&pill.name);
            let label = match (group.is_collapsed(), group.color()) {
                (false, None) => msg::access::group(catalog, name),
                (true, None) => msg::access::group_collapsed(catalog, name),
                (false, Some(color)) => {
                    msg::access::group_colored(catalog, name, color_name(catalog, color))
                }
                (true, Some(color)) => {
                    msg::access::group_collapsed_colored(catalog, name, color_name(catalog, color))
                }
            };
            nodes.push((group_pill_id(group_wrapper.id), leaf(Role::Button, label)));
            tab_list_children.push(group_pill_id(group_wrapper.id));
        }

        for tab_rect in &group_wrapper.tabs {
            let Some(tab) = workspace.tab(tab_rect.id) else {
                continue;
            };
            push_tab_node(
                workspace,
                tab_rect.id,
                tab,
                tab_rect.indicator,
                tab_bar::is_viewed(remote_viewers, tab_rect.id),
                active_pane_order,
                catalog,
                nodes,
            );
            tab_list_children.push(tab_node_id(tab_rect.id));
        }

        if group_wrapper.new_tab_button.is_some() {
            let id = group_new_tab_id(group_wrapper.id);
            nodes.push((
                id,
                leaf(Role::Button, msg::access::new_tab_in_group(catalog)),
            ));
            tab_list_children.push(id);
        }
    }

    nodes.push((TAB_LIST_ID, container(Role::TabList, tab_list_children)));
    root_children.push(TAB_LIST_ID);
}

/// The node of one tab -- a track tab or a pinned box -- and its children:
/// the close button (not for a pinned tab, RF-21.22) and the panes of the
/// active tab. The caller adds the id to the tab list.
#[allow(clippy::too_many_arguments)]
fn push_tab_node(
    workspace: &Workspace,
    tab_id: TabId,
    tab: &porecatu_core::Tab,
    indicator: Option<Indicator>,
    remote_viewed: bool,
    active_pane_order: Option<&[PaneId]>,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
) {
    let active_tab = workspace.active_tab();
    let pinned = workspace.is_pinned(tab_id);
    let mut node = Node::new(Role::Tab);
    // O título vem primeiro; cada estado é uma peça do catálogo
    // (`access.state_*`) encaixada por `access.tab_state`, então a
    // ordem das palavras **dentro** de cada peça é do tradutor. A
    // ordem título-depois-estados e a soma de até cinco estados
    // ficam no código: as combinações passam de dez, e uma frase
    // por combinação seria pior que a ordem fixa.
    let mut label = tab.title().to_owned();
    let mut push_state = |state: String| {
        label.push_str(&msg::access::tab_state(catalog, state));
    };
    if Some(tab_id) == active_tab {
        node.set_selected(true);
        push_state(msg::access::state_active(catalog));
    }
    if pinned {
        push_state(msg::access::state_pinned(catalog));
    }
    if tab.is_not_started() {
        push_state(msg::access::state_not_started(catalog));
    }
    match indicator {
        Some(Indicator::Bell) => push_state(msg::access::state_bell(catalog)),
        Some(Indicator::Activity) => push_state(msg::access::state_activity(catalog)),
        None => {}
    }
    // ADR-0112 section 4: the state of the tab, not a node of the indicator.
    if remote_viewed {
        push_state(msg::access::state_remote_viewing(catalog));
    }
    node.set_label(label);
    // ADR-0070 §7: the profile's name is the **description**; the
    // name stays the title.
    if let Some(profile) = tab.profile_badge() {
        node.set_description(profile.name.clone());
    }
    node.add_action(accesskit::Action::Focus);
    let close_id = tab_close_button_id(tab_id);
    let mut children = if pinned { Vec::new() } else { vec![close_id] };
    // ADR-0053 §13: painéis como filhos do nó da aba, projeção da
    // mesma ordem de travessia que `panes::layout` usa para
    // desenhar (nunca uma segunda descrição da árvore). Só para a
    // aba **ativa** -- é a única com painéis de verdade em tela; e
    // só com dois ou mais, mesma regra de ausência do segmento de
    // contagem da barra de status (RF-6.20): um painel só não diz
    // nada que o próprio nó da aba já não diga.
    if Some(tab_id) == active_tab
        && let Some(order) = active_pane_order
        && order.len() > 1
    {
        let focused = tab.panes().focused_id();
        for &pane_id in order {
            let Some(pane) = tab.panes().pane(pane_id) else {
                continue;
            };
            let label = if pane_id == focused {
                msg::access::pane_focused(catalog, pane.title())
            } else {
                pane.title().to_owned()
            };
            let id = pane_node_id(tab_id, pane_id);
            nodes.push((id, leaf(Role::GenericContainer, label)));
            children.push(id);
        }
    }
    node.set_children(children);
    nodes.push((tab_node_id(tab_id), node));
    if !pinned {
        nodes.push((
            close_id,
            leaf(Role::Button, msg::access::tab_close(catalog)),
        ));
    }
}

fn build_search_bar(
    state: &SearchBarState,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) {
    let (counter, _is_error) = state.counter_display(catalog);
    let mut field = Node::new(Role::SearchInput);
    field.set_value(state.field().text());
    if !counter.is_empty() {
        field.set_description(counter);
    }
    nodes.push((SEARCH_FIELD_ID, field));

    let mut toggle = Node::new(Role::Switch);
    toggle.set_label(msg::access::regex_toggle(catalog));
    toggle.set_toggled(state.is_regex().into());
    nodes.push((SEARCH_REGEX_TOGGLE_ID, toggle));

    nodes.push((
        SEARCH_BAR_ID,
        container(Role::Search, vec![SEARCH_FIELD_ID, SEARCH_REGEX_TOGGLE_ID]),
    ));
    root_children.push(SEARCH_BAR_ID);
}

/// Barra de status (ADR-0048 §11). Como todo o resto do chrome, é
/// **projeção do layout puro** -- os rótulos e a ordem saem do mesmo
/// `StatusBarLayout` que o pintor consome, nunca de uma segunda travessia
/// do estado: árvore construída à parte divergiria do desenho, e árvore
/// que mente é pior que ausente.
fn build_status_bar(
    layout: &StatusBarLayout,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) {
    let mut children = Vec::new();
    for (i, segment) in layout.segments.iter().enumerate() {
        let id = NodeId(STATUS_BAR_FIRST_SEGMENT_ID + i as u64);
        // ADR-0052 §9: o indicador de commits atrás/à frente é o
        // **primeiro nó de chrome com ação que não é da barra de abas** --
        // papel de botão, porque o que a cor e o sublinhado dizem (é
        // clicável, integra) não chega a quem não vê a tela.
        let role = match segment.role {
            SegmentRole::AheadBehind { .. } => Role::Button,
            _ => Role::Label,
        };
        let mut node = Node::new(role);
        node.set_value(segment.text.clone());
        node.set_label(segment_label(catalog, segment.role));
        // RF-9.4: sem isto, o leitor de tela lê o caminho como se fosse o
        // atual -- que é exatamente o mal-entendido que a barra existe
        // para desfazer. O alfa não chega a quem não vê a tela.
        if matches!(segment.role, SegmentRole::Cwd { stale: true }) {
            node.set_description(msg::access::cwd_stale(catalog));
        }
        if let SegmentRole::AheadBehind { clickable } = segment.role {
            node.set_description(if clickable {
                msg::access::ahead_behind_clickable(catalog)
            } else {
                msg::access::ahead_behind_blocked(catalog)
            });
        }
        nodes.push((id, node));
        children.push(id);
    }
    nodes.push((STATUS_BAR_ID, container(Role::Status, children)));
    root_children.push(STATUS_BAR_ID);
}

fn segment_label(catalog: &Catalog, role: SegmentRole) -> String {
    match role {
        SegmentRole::Shell => msg::access::segment_shell(catalog),
        SegmentRole::Cwd { .. } => msg::access::segment_cwd(catalog),
        SegmentRole::GitBranch => msg::access::segment_branch(catalog),
        // ADR-0101: o pull em andamento é o mesmo indicador, só que sem ação --
        // `Label` (não `Button`), com o texto "Atualizando repositório" no valor.
        SegmentRole::AheadBehind { .. } | SegmentRole::Updating => {
            msg::access::segment_ahead_behind(catalog)
        }
        SegmentRole::Group => msg::access::segment_group(catalog),
        SegmentRole::PaneCount => msg::access::segment_pane_count(catalog),
        SegmentRole::Encoding => msg::access::segment_encoding(catalog),
        SegmentRole::System => msg::access::segment_system(catalog),
        SegmentRole::Clock => msg::access::segment_clock(catalog),
    }
}

fn build_warnings(
    warnings: &WarningStack,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) {
    let mut children = Vec::new();
    for (index, item) in warnings.items().iter().enumerate() {
        let severity = match item.severity {
            Severity::Error => msg::access::severity_error(catalog),
            Severity::Warning => msg::access::severity_warning(catalog),
            Severity::Info => msg::access::severity_info(catalog),
        };
        let id = warning_item_id(index);
        nodes.push((
            id,
            leaf(
                Role::Alert,
                msg::access::warning(catalog, severity, &item.title, &item.body),
            ),
        ));
        children.push(id);
    }
    nodes.push((
        WARNINGS_CONTAINER_ID,
        container(Role::GenericContainer, children),
    ));
    root_children.push(WARNINGS_CONTAINER_ID);
}

fn build_dialog(
    dialog: &ConfirmDialog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    // Qual dos dois está com foco não é propriedade de nó no accesskit --
    // é `TreeUpdate::focus`, devolvido por esta função (o valor de retorno
    // abaixo).
    let focused_id = match dialog.focused() {
        DialogButton::Cancel => DIALOG_CANCEL_ID,
        DialogButton::Discard => DIALOG_DISCARD_ID,
        DialogButton::Confirm => DIALOG_CONFIRM_ID,
    };
    let mut buttons = vec![DIALOG_CANCEL_ID];
    nodes.push((
        DIALOG_CANCEL_ID,
        leaf(Role::Button, dialog.cancel_label.clone()),
    ));
    if let Some(label) = &dialog.discard_label {
        nodes.push((DIALOG_DISCARD_ID, leaf(Role::Button, label.clone())));
        buttons.push(DIALOG_DISCARD_ID);
    }
    if dialog.has_confirm() {
        nodes.push((
            DIALOG_CONFIRM_ID,
            leaf(Role::Button, dialog.confirm_label.clone()),
        ));
        buttons.push(DIALOG_CONFIRM_ID);
    }

    // As linhas de dado e de aviso entram como texto, antes dos botões: o
    // leitor de tela lê a impressão digital que o usuário vai confiar.
    let mut children = Vec::new();
    for (index, line) in dialog.lines.iter().enumerate() {
        let id = NodeId(DIALOG_LINE_BASE + index as u64);
        nodes.push((id, leaf(Role::Label, line.text.clone())));
        children.push(id);
    }
    // Diálogo de segredo (RF-20.35): o campo é um campo de **senha**, sem valor
    // exposto -- nem o texto, nem os pontos --, e a caixa "Lembrar" uma
    // alternância. O foco inicial é o campo.
    let mut focused_id = focused_id;
    // A caixa de marcar do diálogo de excluir perfil: uma alternância.
    if let Some(checkbox) = &dialog.checkbox {
        let mut node = leaf(Role::Switch, checkbox.label.clone());
        node.set_toggled(if checkbox.checked {
            accesskit::Toggled::True
        } else {
            accesskit::Toggled::False
        });
        nodes.push((DIALOG_SECRET_REMEMBER_ID, node));
        children.push(DIALOG_SECRET_REMEMBER_ID);
    }
    if let Some(facts) = &dialog.secret {
        let mut field = Node::new(Role::PasswordInput);
        field.set_label(dialog.title.clone());
        nodes.push((DIALOG_SECRET_FIELD_ID, field));
        children.push(DIALOG_SECRET_FIELD_ID);

        let mut remember = leaf(Role::Switch, facts.remember_label.clone());
        remember.set_toggled(if facts.remember {
            accesskit::Toggled::True
        } else {
            accesskit::Toggled::False
        });
        if !facts.vault_available {
            remember.set_disabled();
            remember.set_description(facts.unavailable_note.clone());
        }
        nodes.push((DIALOG_SECRET_REMEMBER_ID, remember));
        children.push(DIALOG_SECRET_REMEMBER_ID);

        focused_id = match facts.focus {
            SecretFocus::Field => DIALOG_SECRET_FIELD_ID,
            SecretFocus::Remember => DIALOG_SECRET_REMEMBER_ID,
            SecretFocus::Buttons => focused_id,
        };
    }
    children.extend(buttons);

    let mut node = Node::new(Role::Dialog);
    node.set_modal();
    node.set_label(dialog.title.clone());
    node.set_description(dialog.body.clone());
    node.set_children(children);
    nodes.push((DIALOG_ID, node));
    root_children.push(DIALOG_ID);
    focused_id
}

fn build_tab_menu(
    menu: &ContextMenu,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, item) in menu.items().iter().enumerate() {
        let id = menu_item_id(index);
        let mut node = Node::new(Role::MenuItem);
        node.set_label(item.action.label(catalog));
        if !item.enabled {
            node.set_disabled();
        }
        nodes.push((id, node));
        children.push(id);
        if index == menu.highlighted() {
            focus = id;
        }
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

fn build_group_menu(
    menu: &GroupContextMenu,
    workspace: &Workspace,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let is_collapsed = workspace
        .group(menu.group)
        .is_some_and(|g| g.is_collapsed());
    let tab_count = workspace.group(menu.group).map_or(0, |g| g.tabs().len());
    let items = crate::group_menu::group_action_items(catalog, is_collapsed, tab_count);
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, item) in items.iter().enumerate() {
        let id = menu_item_id(index);
        nodes.push((id, leaf(Role::MenuItem, item.label.clone())));
        children.push(id);
        if index == menu.highlighted() {
            focus = id;
        }
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

/// The profile menu enters the tree like the other context menus; each item's
/// name is the profile name (ADR-0070 §6), not the badge.
fn build_profile_menu(
    menu: &ProfileMenu,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, row) in menu.rows().iter().enumerate() {
        let id = menu_item_id(index);
        nodes.push((id, leaf(Role::MenuItem, row.label.clone())));
        children.push(id);
        if index == menu.highlighted() {
            focus = id;
        }
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

fn build_terminal_menu(
    menu: &TerminalContextMenu,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    // A composição real dos itens (com/sem seleção, com/sem link sob o
    // clique) depende de `Terminal`/hyperlink, que este módulo não tem à
    // mão -- usa a forma "sem seleção, sem link" como base estável; o rótulo
    // de cada item não muda por isso, só o estado habilitado de "Copiar"
    // poderia, e a árvore erraria esse único bit até a próxima ida por este
    // caminho com o estado certo (dívida registrada, sem risco de mentir
    // sobre o que existe -- só sobre um habilitado/desabilitado).
    let items = terminal_menu_items(false, false);
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, item) in items.iter().enumerate() {
        let id = menu_item_id(index);
        let mut node = Node::new(Role::MenuItem);
        node.set_label(item.action.label(catalog));
        if !item.enabled {
            node.set_disabled();
        }
        nodes.push((id, node));
        children.push(id);
        if index == menu.highlighted() {
            focus = id;
        }
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

fn build_group_editor(
    editor: &GroupEditor,
    workspace: &Workspace,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut field = Node::new(Role::TextInput);
    field.set_value(editor.name_buffer());
    nodes.push((GROUP_EDITOR_FIELD_ID, field));

    let mut swatch_children = Vec::new();
    for (index, color) in GroupColor::ALL.iter().enumerate() {
        let id = swatch_id(index);
        let mut node = Node::new(Role::RadioButton);
        node.set_label(color_name(catalog, *color));
        if index == editor.swatch_highlight() {
            node.set_toggled(accesskit::Toggled::True);
        }
        nodes.push((id, node));
        swatch_children.push(id);
    }
    nodes.push((
        GROUP_EDITOR_SWATCHES_ID,
        container(Role::RadioGroup, swatch_children),
    ));

    let mut action_children = Vec::new();
    for (index, action) in EDITOR_ACTION_ORDER.iter().enumerate() {
        let label = crate::group_menu::group_action_items(
            catalog,
            workspace
                .group(editor.group)
                .is_some_and(|g| g.is_collapsed()),
            workspace.group(editor.group).map_or(0, |g| g.tabs().len()),
        )
        .into_iter()
        .find(|item| item.action == *action)
        .map(|item| item.label)
        .unwrap_or_default();
        let id = editor_action_id(index);
        nodes.push((id, leaf(Role::MenuItem, label)));
        action_children.push(id);
    }
    nodes.push((
        GROUP_EDITOR_ACTIONS_ID,
        container(Role::Menu, action_children),
    ));

    let mut node = Node::new(Role::Group);
    node.set_label(msg::access::group_editor(catalog));
    node.set_children(vec![
        GROUP_EDITOR_FIELD_ID,
        GROUP_EDITOR_SWATCHES_ID,
        GROUP_EDITOR_ACTIONS_ID,
    ]);
    nodes.push((GROUP_EDITOR_ID, node));
    root_children.push(GROUP_EDITOR_ID);

    match editor.focus() {
        EditorRegion::Name => GROUP_EDITOR_FIELD_ID,
        EditorRegion::Swatches => swatch_id(editor.swatch_highlight()),
        EditorRegion::Actions => {
            editor_action_id(editor.action_highlight().min(EDITOR_ACTION_ORDER.len() - 1))
        }
    }
}

fn build_move_to_group(
    popover: &MoveToGroupPopover,
    workspace: &Workspace,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, group_id) in popover.targets().iter().enumerate() {
        let name = workspace
            .group(*group_id)
            .and_then(porecatu_core::Group::name)
            .map_or_else(|| msg::access::unnamed_group(catalog), str::to_owned);
        let id = move_target_id(index);
        nodes.push((id, leaf(Role::MenuItem, name)));
        children.push(id);
        if index == popover.highlighted() {
            focus = id;
        }
    }
    let new_group_index = popover.targets().len();
    let id = move_target_id(new_group_index);
    nodes.push((
        id,
        leaf(Role::MenuItem, msg::move_to_group::new_group(catalog)),
    ));
    children.push(id);
    if popover.highlighted() == new_group_index {
        focus = id;
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

/// PRD-022 RF-22.21: the "Move to window..." popover, one `MenuItem` per row
/// (the title of the window's active tab and its tab count, as the row reads
/// on screen) and "New window" last -- the same shape as
/// [`build_move_to_group`].
fn build_move_to_window<W: Copy>(
    popover: &MoveToWindowPopover<W>,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut children = Vec::new();
    let mut focus = MENU_ID;
    for (index, row) in popover.rows().iter().enumerate() {
        let label = format!(
            "{}, {}",
            row.title,
            msg::move_to_window::tab_count(catalog, row.tab_count)
        );
        let id = move_target_id(index);
        nodes.push((id, leaf(Role::MenuItem, label)));
        children.push(id);
        if index == popover.highlighted() {
            focus = id;
        }
    }
    let new_window_index = popover.rows().len();
    let id = move_target_id(new_window_index);
    nodes.push((
        id,
        leaf(Role::MenuItem, msg::move_to_window::new_window(catalog)),
    ));
    children.push(id);
    if popover.highlighted() == new_window_index {
        focus = id;
    }
    nodes.push((MENU_ID, container(Role::Menu, children)));
    root_children.push(MENU_ID);
    focus
}

/// ADR-0054/ADR-0055 §5: projeção do popover de sessões, a partir do
/// mesmo `SessionPicker` que `overlay::layout_session_picker`/
/// `paint_session_picker` consomem em `lib.rs` -- nunca uma segunda
/// árvore. Em modo de edição, o item de salvar vira o campo de texto
/// (mesmo molde de [`build_group_editor`]); em navegação, é um item de
/// menu com o rótulo fixo. Lista vazia projeta a linha "nenhuma sessão
/// salva" como um item sem alvo -- ela nunca é `Highlight::Row`
/// (`session_picker.rs`), então nunca ganha foco.
fn build_session_picker(
    picker: &SessionPicker,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
    root_children: &mut Vec<NodeId>,
) -> NodeId {
    let mut children = Vec::new();
    let mut focus = SESSION_PICKER_ID;

    let save_id = match picker.mode() {
        session_picker::Mode::EditingName(field) => {
            let mut node = Node::new(Role::TextInput);
            node.set_value(field.text());
            nodes.push((SESSION_PICKER_FIELD_ID, node));
            SESSION_PICKER_FIELD_ID
        }
        session_picker::Mode::Browsing => {
            nodes.push((
                SESSION_PICKER_SAVE_ITEM_ID,
                leaf(Role::MenuItem, msg::session_picker::save_item(catalog)),
            ));
            SESSION_PICKER_SAVE_ITEM_ID
        }
    };
    children.push(save_id);
    if picker.highlighted() == session_picker::Highlight::Save {
        focus = save_id;
    }

    if picker.entries().is_empty() {
        let id = session_picker_row_id(0);
        nodes.push((
            id,
            leaf(Role::MenuItem, msg::session_picker::empty_list(catalog)),
        ));
        children.push(id);
    } else {
        for (index, entry) in picker.entries().iter().enumerate() {
            let id = session_picker_row_id(index);
            nodes.push((id, leaf(Role::MenuItem, entry.name.clone())));
            children.push(id);
            if picker.highlighted() == session_picker::Highlight::Row(index) {
                focus = id;
            }
        }
    }

    nodes.push((SESSION_PICKER_ID, container(Role::Menu, children)));
    root_children.push(SESSION_PICKER_ID);
    focus
}

// ---- Janela de configurações (ADR-0059 §5)

/// Bloco de `NodeId` da janela de configurações: acima de tudo o que a árvore
/// da janela de terminal usa (a maior base dela é `PANE_ID_BASE` + 1_000 por
/// aba). Cada janela tem a sua árvore, então a colisão não seria um erro --
/// mas um bloco separado evita confundir um nó com o de outra janela em teste
/// e em log.
const SETTINGS_ID_BASE: u64 = 2_000_000;
const SETTINGS_ROOT_ID: NodeId = NodeId(SETTINGS_ID_BASE);
const SETTINGS_GROUP_LIST_ID: NodeId = NodeId(SETTINGS_ID_BASE + 1);
const SETTINGS_PANEL_ID: NodeId = NodeId(SETTINGS_ID_BASE + 2);
const SETTINGS_FOOTER_ID: NodeId = NodeId(SETTINGS_ID_BASE + 3);
const SETTINGS_FILTER_ID: NodeId = NodeId(SETTINGS_ID_BASE + 4);
/// A faixa de arquivo e, logo depois, os botões dela (um id por botão).
const SETTINGS_BANNER_ID: NodeId = NodeId(SETTINGS_ID_BASE + 5);
const SETTINGS_FOOTER_BUTTON_BASE: u64 = SETTINGS_ID_BASE + 10;
const SETTINGS_WINDOW_MINIMIZE_ID: NodeId = NodeId(SETTINGS_ID_BASE + 20);
const SETTINGS_WINDOW_MAXIMIZE_ID: NodeId = NodeId(SETTINGS_ID_BASE + 21);
const SETTINGS_WINDOW_CLOSE_ID: NodeId = NodeId(SETTINGS_ID_BASE + 22);
const SETTINGS_GROUP_ITEM_BASE: u64 = SETTINGS_ID_BASE + 100;
/// Uma faixa de mil `NodeId` por linha de opção: o nó da linha, mais os dos
/// itens de uma lista ou das duas metades de `git.remote_poll_interval_secs`.
const SETTINGS_ROW_BASE: u64 = SETTINGS_ID_BASE + 10_000;
const SETTINGS_ROW_STRIDE: u64 = 1_000;

fn settings_group_item_id(index: usize) -> NodeId {
    NodeId(SETTINGS_GROUP_ITEM_BASE + index as u64)
}

fn settings_footer_button_id(button: FooterButton) -> NodeId {
    let index = FOOTER_BUTTONS
        .iter()
        .position(|candidate| *candidate == button)
        .expect("todo botão do rodapé está em FOOTER_BUTTONS");
    NodeId(SETTINGS_FOOTER_BUTTON_BASE + index as u64)
}

/// Monta a árvore da janela de configurações: projeção do mesmo `Layout` que
/// a pintura consome (ADR-0043 §2: árvore é projeção do layout, não uma
/// segunda descrição). Existem nesta etapa a janela -- com o idioma do
/// catálogo em uso --, a guia como lista com os nove grupos selecionáveis, o
/// painel e os três botões do rodapé; as opções entram com o layout delas.
///
/// `has_pending` diz se há alteração pendente: sem ela, Descartar e Salvar
/// são anunciados como indisponíveis (RF-16.14, "esmaecidos, nunca
/// ausentes"). `rows` são as linhas de opção do grupo em vista, as mesmas que
/// a pintura lê: cada uma vira um nó com o papel do controle, o nome, a
/// descrição inteira (a pintura a corta, a árvore não) e o valor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_settings_tree(
    layout: &SettingsLayout,
    groups: &[Group],
    selected: Group,
    has_pending: bool,
    rows: &[&RowView],
    filter: Option<&str>,
    banner: Option<&BannerView>,
    dialog: Option<&ConfirmDialog>,
    catalog: &Catalog,
    language: &str,
) -> TreeUpdate {
    let mut nodes: Vec<(NodeId, Node)> = Vec::new();
    let mut root_children: Vec<NodeId> = Vec::new();

    // Onde a decoração é do sistema (macOS) não há cabeçalho nosso e, com
    // ele, não há botão de janela nosso.
    if layout.header.is_some() {
        // ADR-0126: num gerenciador de mosaico só o de fechar está no cabeçalho.
        let close_only = crate::tiling_wm::is_tiling();
        for (id, label, is_close) in [
            (
                SETTINGS_WINDOW_MINIMIZE_ID,
                msg::access::window_minimize(catalog),
                false,
            ),
            (
                SETTINGS_WINDOW_MAXIMIZE_ID,
                msg::access::window_maximize(catalog),
                false,
            ),
            (
                SETTINGS_WINDOW_CLOSE_ID,
                msg::access::window_close(catalog),
                true,
            ),
        ] {
            if close_only && !is_close {
                continue;
            }
            nodes.push((id, leaf(Role::Button, label)));
            root_children.push(id);
        }
    }

    let mut item_ids = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let id = settings_group_item_id(index);
        let mut node = leaf(Role::ListBoxOption, group.label(catalog));
        node.set_selected(*group == selected);
        node.add_action(accesskit::Action::Focus);
        nodes.push((id, node));
        item_ids.push(id);
    }
    let mut list = container(Role::ListBox, item_ids);
    list.set_label(msg::access::settings_groups(catalog));
    nodes.push((SETTINGS_GROUP_LIST_ID, list));
    root_children.push(SETTINGS_GROUP_LIST_ID);

    let mut footer_children = Vec::new();
    for button in FOOTER_BUTTONS {
        let (label, available) = match button {
            FooterButton::OpenFile => (msg::settings::button::open_file(catalog), true),
            FooterButton::Discard => (msg::settings::button::discard(catalog), has_pending),
            FooterButton::Save => (msg::settings::button::save(catalog), has_pending),
        };
        let id = settings_footer_button_id(button);
        let mut node = leaf(Role::Button, label);
        if !available {
            node.set_disabled();
        }
        nodes.push((id, node));
        footer_children.push(id);
    }
    nodes.push((SETTINGS_FOOTER_ID, container(Role::Group, footer_children)));

    let mut panel_children = Vec::new();
    // A faixa de arquivo alterado fora ou inválido (RF-16.22, RF-16.23): um
    // alerta com os botões dela, antes de tudo -- é o que se decide primeiro.
    // Em somente leitura (arquivo inválido) os controles dizem que o são.
    let read_only = banner.is_some_and(|banner| banner.error);
    if let Some(banner) = banner {
        let mut children = Vec::new();
        for (index, button) in banner.buttons.iter().enumerate() {
            let id = NodeId(SETTINGS_BANNER_ID.0 + 1 + index as u64);
            nodes.push((id, leaf(Role::Button, button.label.clone())));
            children.push(id);
        }
        let mut node = container(Role::Alert, children);
        node.set_label(banner.title.clone());
        if let Some(body) = &banner.body {
            node.set_description(body.clone());
        }
        nodes.push((SETTINGS_BANNER_ID, node));
        panel_children.push(SETTINGS_BANNER_ID);
    }
    // O filtro do grupo Atalhos (RF-16.28).
    if let Some(value) = filter {
        let mut node = leaf(
            Role::SearchInput,
            msg::settings::shortcut::filter_placeholder(catalog),
        );
        node.set_value(value.to_owned());
        nodes.push((SETTINGS_FILTER_ID, node));
        panel_children.push(SETTINGS_FILTER_ID);
    }
    for (index, row) in rows.iter().enumerate() {
        panel_children.push(settings_row_node(
            index, row, read_only, catalog, &mut nodes,
        ));
    }
    panel_children.push(SETTINGS_FOOTER_ID);

    // O painel é o do grupo escolhido -- o rótulo diz qual.
    let mut panel = container(Role::TabPanel, panel_children);
    panel.set_label(format!(
        "{}: {}",
        msg::access::settings_panel(catalog),
        selected.label(catalog)
    ));
    nodes.push((SETTINGS_PANEL_ID, panel));
    root_children.push(SETTINGS_PANEL_ID);

    // O diálogo de pendências (RF-16.4) é modal: o foco vai para o botão
    // focado dele, como nas janelas de terminal.
    let focus = match dialog {
        Some(dialog) => build_dialog(dialog, &mut nodes, &mut root_children),
        None => SETTINGS_ROOT_ID,
    };

    let mut root = Node::new(Role::Window);
    root.set_label(msg::settings::window_title(catalog));
    // ADR-0056 §11: o idioma do catálogo **efetivamente carregado**.
    root.set_language(language);
    root.set_children(root_children);
    nodes.push((SETTINGS_ROOT_ID, root));

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(SETTINGS_ROOT_ID)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

// ---- Janela do editor de perfil (ADR-0080 §8)

/// Bloco de `NodeId` do editor de perfil, acima do da tela de configurações:
/// cada janela tem a sua árvore, e o bloco próprio evita confundir um nó com o
/// de outra em teste e em log (o princípio de `SETTINGS_ID_BASE`).
const PROFILE_EDITOR_ID_BASE: u64 = 4_000_000;
const PROFILE_EDITOR_ROOT_ID: NodeId = NodeId(PROFILE_EDITOR_ID_BASE);
const PROFILE_EDITOR_FOOTER_ID: NodeId = NodeId(PROFILE_EDITOR_ID_BASE + 1);
const PROFILE_EDITOR_WINDOW_CLOSE_ID: NodeId = NodeId(PROFILE_EDITOR_ID_BASE + 2);
const PROFILE_EDITOR_FORM_ID: NodeId = NodeId(PROFILE_EDITOR_ID_BASE + 3);
const PROFILE_EDITOR_FOOTER_BUTTON_BASE: u64 = PROFILE_EDITOR_ID_BASE + 10;
/// Uma faixa de mil `NodeId` por linha do formulário, como a tela faz com as
/// linhas de opção: o nó do controle, mais os itens de uma lista, e -- no fim da
/// faixa -- o nó do rótulo a que o controle se liga.
const PROFILE_EDITOR_ROW_BASE: u64 = PROFILE_EDITOR_ID_BASE + 10_000;
const PROFILE_EDITOR_ROW_STRIDE: u64 = 1_000;

fn profile_editor_row_id(index: usize) -> NodeId {
    NodeId(PROFILE_EDITOR_ROW_BASE + index as u64 * PROFILE_EDITOR_ROW_STRIDE)
}

/// O nó do rótulo da linha `index`: o último da faixa dela.
fn profile_editor_label_id(index: usize) -> NodeId {
    NodeId(profile_editor_row_id(index).0 + PROFILE_EDITOR_ROW_STRIDE - 1)
}

fn profile_editor_button_id(button: EditorButton) -> NodeId {
    let index = EDITOR_BUTTONS
        .iter()
        .position(|candidate| *candidate == button)
        .expect("todo botão do editor está em EDITOR_BUTTONS");
    NodeId(PROFILE_EDITOR_FOOTER_BUTTON_BASE + index as u64)
}

/// Monta a árvore da janela do editor de perfil: projeção do mesmo `Layout` que
/// a pintura consome (ADR-0043 §2). Nesta etapa existem a janela -- com o título
/// e o idioma do catálogo em uso --, o botão de fechar (só onde o cabeçalho é
/// nosso, e **só ele**, ADR-0080 §3), o formulário e o rodapé (`footer`: os
/// botões que existem e se cada um está disponível). O formulário é uma projeção do mesmo `FormView` que a pintura lê: cada
/// linha vira um rótulo -- o texto **acima** do campo -- e o nó do controle,
/// com o mesmo papel que a tela dá a ele, ligado ao rótulo (`labelled_by`) e,
/// quando o campo está recusado, com a razão como descrição. O foco vai para a
/// linha ou o botão focado, ou para a janela.
pub(crate) fn build_profile_editor_tree(
    layout: &SettingsLayout,
    title: &str,
    rows: &[RowView],
    footer: &[(EditorButton, bool)],
    focused: Option<EditorFocus>,
    catalog: &Catalog,
    language: &str,
) -> TreeUpdate {
    let mut nodes: Vec<(NodeId, Node)> = Vec::new();
    let mut root_children: Vec<NodeId> = Vec::new();

    if layout.header.is_some() {
        nodes.push((
            PROFILE_EDITOR_WINDOW_CLOSE_ID,
            leaf(Role::Button, msg::access::window_close(catalog)),
        ));
        root_children.push(PROFILE_EDITOR_WINDOW_CLOSE_ID);
    }

    // O formulário: um grupo com as linhas, na ordem em que aparecem.
    let mut form_children = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let label_id = profile_editor_label_id(index);
        nodes.push((label_id, leaf(Role::Label, row.name.clone())));
        form_children.push(label_id);
        let id = profile_editor_row_id(index);
        // A razão de um campo recusado é a descrição dele.
        row_control_node(
            id,
            row,
            row.invalid.as_deref().unwrap_or(""),
            false,
            catalog,
            &mut nodes,
        );
        if let Some((_, node)) = nodes.iter_mut().rev().find(|(node_id, _)| *node_id == id) {
            node.set_labelled_by(vec![label_id]);
        }
        form_children.push(id);
    }
    let mut form = container(Role::Group, form_children);
    form.set_label(title.to_owned());
    nodes.push((PROFILE_EDITOR_FORM_ID, form));
    root_children.push(PROFILE_EDITOR_FORM_ID);

    // O rodapé: os botões que existem, da esquerda para a direita. Um "Esquecer"
    // sem o que esquecer é anunciado como indisponível, como na tela.
    let mut footer_children = Vec::new();
    for (button, available) in footer {
        let id = profile_editor_button_id(*button);
        let mut node = leaf(Role::Button, button.label(catalog));
        if !available {
            node.set_disabled();
        }
        nodes.push((id, node));
        footer_children.push(id);
    }
    nodes.push((
        PROFILE_EDITOR_FOOTER_ID,
        container(Role::Group, footer_children),
    ));
    root_children.push(PROFILE_EDITOR_FOOTER_ID);

    let mut root = Node::new(Role::Window);
    root.set_label(title.to_owned());
    // ADR-0056 §11: o idioma do catálogo **efetivamente carregado**.
    root.set_language(language);
    root.set_children(root_children);
    nodes.push((PROFILE_EDITOR_ROOT_ID, root));

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(PROFILE_EDITOR_ROOT_ID)),
        tree_id: TreeId::ROOT,
        focus: match focused {
            Some(EditorFocus::Row(index)) if index < rows.len() => profile_editor_row_id(index),
            Some(EditorFocus::Button(button)) => profile_editor_button_id(button),
            _ => PROFILE_EDITOR_ROOT_ID,
        },
    }
}

/// Um nó por linha de opção, com o papel que o controle pede (ADR-0059 §5):
/// alternância é `Switch`, campo de texto `TextInput`, numérico `SpinButton`,
/// escolha `ComboBox`, lista `List`. Devolve o id do nó da linha e empilha os
/// nós dela em `nodes`.
fn settings_row_node(
    index: usize,
    row: &RowView,
    read_only: bool,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
) -> NodeId {
    let id = NodeId(SETTINGS_ROW_BASE + index as u64 * SETTINGS_ROW_STRIDE);
    // A descrição inteira, com o escopo de classe C depois dela: quem ouve o
    // leitor de tela não vê o corte nem a posição do escopo.
    let description = match &row.scope {
        Some((scope, _)) if !row.description_full.is_empty() => {
            format!("{} ({scope})", row.description_full)
        }
        Some((scope, _)) => scope.clone(),
        None => row.description_full.clone(),
    };
    // O aviso de uma linha de atalho (conflito, tecla perdida pelo terminal)
    // é lido junto da descrição.
    let description = match &row.notice {
        Some(notice) if description.is_empty() => notice.clone(),
        Some(notice) => format!("{description} {notice}"),
        None => description,
    };
    // A nota de uma linha indisponível por dependência (ADR-0068 §10) também é
    // lida junto da descrição: o leitor de tela diz o que falta, e o nó vai
    // desabilitado.
    let description = match &row.unavailable {
        Some(note) if description.is_empty() => note.clone(),
        Some(note) => format!("{description} {note}"),
        None => description,
    };
    // O ponto de estado do relay, ao lado do endereço, não é lido por si: a frase
    // do estado vai junto da descrição da linha, como `Estado: Conectado`.
    let description = match &row.accessory {
        Some(Accessory::Status { text, .. }) => {
            let status = format!("{}: {text}", msg::settings::remote::status_label(catalog));
            if description.is_empty() {
                status
            } else {
                format!("{description} {status}")
            }
        }
        _ => description,
    };
    row_control_node(id, row, &description, read_only, catalog, nodes);
    id
}

/// O nó do controle de `row`, com `description` como descrição: o papel que o
/// controle pede (ADR-0059 §5). A tela e o editor de perfil (ADR-0080 §8) usam
/// a mesma função, então o mesmo controle tem o mesmo papel nas duas.
fn row_control_node(
    id: NodeId,
    row: &RowView,
    description: &str,
    read_only: bool,
    catalog: &Catalog,
    nodes: &mut Vec<(NodeId, Node)>,
) {
    let describe = |node: &mut Node| {
        if !description.is_empty() {
            node.set_description(description.to_owned());
        }
        if row.unavailable.is_some() {
            node.set_disabled();
        }
        // Valor recusado (RF-16.18): o leitor de tela o anuncia como inválido.
        if row.invalid.is_some() {
            node.set_invalid(accesskit::Invalid::True);
        }
        if read_only {
            node.set_read_only();
        }
    };
    match &row.control {
        ControlView::Toggle { on } => {
            let mut node = leaf(Role::Switch, row.name.clone());
            node.set_toggled(if *on {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            });
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::Field {
            text,
            right_aligned,
            ..
        } => {
            let mut node = if *right_aligned {
                let mut node = leaf(Role::SpinButton, row.name.clone());
                if let Ok(number) = text.parse::<f64>() {
                    node.set_numeric_value(number);
                }
                node
            } else {
                leaf(Role::TextInput, row.name.clone())
            };
            node.set_value(text.clone());
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::Segmented {
            labels, selected, ..
        } => {
            let mut node = leaf(Role::ComboBox, row.name.clone());
            node.set_value(labels.get(*selected).cloned().unwrap_or_default());
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::Choice { text } => {
            let mut node = leaf(Role::ComboBox, row.name.clone());
            node.set_value(text.clone());
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::List {
            items, two_fields, ..
        } => {
            let mut children = Vec::new();
            for (item_index, item) in items.iter().enumerate() {
                let item_id = NodeId(id.0 + 1 + item_index as u64);
                // Uma variável de ambiente é lida como `NOME=valor`.
                let label = if *two_fields {
                    format!("{}={}", item.first, item.second)
                } else {
                    item.first.clone()
                };
                let mut node = leaf(Role::ListItem, label);
                if item.invalid {
                    node.set_invalid(accesskit::Invalid::True);
                }
                nodes.push((item_id, node));
                children.push(item_id);
            }
            let mut node = container(Role::List, children);
            node.set_label(row.name.clone());
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::Chips { chips } => {
            // Os atalhos da ação, um botão por chip (RF-16.29: clicar entra
            // em captura).
            let mut children = Vec::new();
            for (chip_index, chip) in chips.iter().enumerate() {
                let chip_id = NodeId(id.0 + 1 + chip_index as u64);
                nodes.push((chip_id, leaf(Role::Button, chip.text.clone())));
                children.push(chip_id);
            }
            let mut node = container(Role::Group, children);
            node.set_label(row.name.clone());
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::Themes { selected, .. } => {
            let mut node = leaf(Role::ListBoxOption, row.name.clone());
            node.set_selected(*selected);
            nodes.push((id, node));
        }
        // Um perfil da lista (ADR-0075 §6): uma opção de lista, escolhida ou
        // não, com o lápis -- o botão "Editar <nome>" (ADR-0080 §8) -- dentro
        // dela; a descrição diz o programa ou o destino.
        ControlView::ProfileItem { selected, .. } => {
            let edit_id = NodeId(id.0 + 1);
            nodes.push((
                edit_id,
                leaf(
                    Role::Button,
                    msg::settings::profiles::edit_profile(catalog, &row.value_text),
                ),
            ));
            let mut node = container(Role::ListBoxOption, vec![edit_id]);
            node.set_label(row.name.clone());
            node.set_selected(*selected);
            describe(&mut node);
            nodes.push((id, node));
        }
        // O token do relay (ADR-0108 §1): um campo de senha. O conteúdo nunca é
        // exposto -- só se está preenchido, na descrição.
        ControlView::Secret { filled, .. } => {
            // Com um token guardado a linha leva ao lado a lixeira que o apaga
            // ao salvar: um grupo com o campo e o botão -- o campo é o nó da
            // linha, o botão vem depois dele. Sem token guardado, só o campo.
            let trash = matches!(
                row.accessory,
                Some(Accessory::TrashToken {
                    available: true,
                    ..
                })
            );
            let (input_id, trash_id) = (NodeId(id.0 + 1), NodeId(id.0 + 2));
            let target_id = if trash { input_id } else { id };
            let mut node = leaf(Role::PasswordInput, row.name.clone());
            let state = if *filled > 0 {
                msg::settings::remote::access_secret_filled(catalog)
            } else {
                msg::settings::remote::access_secret_empty(catalog)
            };
            let description = if description.is_empty() {
                state
            } else {
                format!("{description} {state}")
            };
            node.set_description(description);
            if row.unavailable.is_some() {
                node.set_disabled();
            }
            if row.invalid.is_some() {
                node.set_invalid(accesskit::Invalid::True);
            }
            if read_only {
                node.set_read_only();
            }
            nodes.push((target_id, node));
            if trash {
                let armed = matches!(
                    row.accessory,
                    Some(Accessory::TrashToken { armed: true, .. })
                );
                let mut button = leaf(Role::Button, msg::settings::remote::delete_button(catalog));
                button.set_description(msg::settings::remote::delete_description(catalog));
                if armed {
                    button.set_toggled(accesskit::Toggled::True);
                }
                if read_only {
                    button.set_read_only();
                }
                nodes.push((trash_id, button));
                let mut group = container(Role::Group, vec![input_id, trash_id]);
                group.set_label(row.name.clone());
                nodes.push((id, group));
            }
        }
        // O QR de pareamento (ADR-0108 §2) não é uma imagem na árvore: o nó é
        // um botão "Copiar link de pareamento", e a descrição diz quando o
        // código vence. Nada do link, que carrega o token, aparece aqui.
        ControlView::Qr { .. } => {
            let mut node = leaf(Role::Button, msg::settings::remote::qr_copy(catalog));
            describe(&mut node);
            nodes.push((id, node));
        }
        // Um aparelho pareado: um item de lista, com o botão de revogar dentro
        // dele; a descrição diz plataforma e datas, e se está conectado agora.
        ControlView::Device { connected } => {
            let revoke_id = NodeId(id.0 + 1);
            let mut revoke = leaf(
                Role::Button,
                msg::settings::remote::device_revoke(catalog, &row.value_text),
            );
            if read_only {
                revoke.set_read_only();
            }
            nodes.push((revoke_id, revoke));
            let mut node = container(Role::ListItem, vec![revoke_id]);
            node.set_label(row.value_text.clone());
            let state = if *connected {
                msg::settings::remote::device_connected(catalog)
            } else {
                String::new()
            };
            let detail = match (description.is_empty(), state.is_empty()) {
                (_, true) => description.to_owned(),
                (true, false) => state,
                (false, false) => format!("{description} {state}"),
            };
            if !detail.is_empty() {
                node.set_description(detail);
            }
            nodes.push((id, node));
        }
        // O botão destrutivo ("Recriar identidade"): um botão, desabilitado
        // quando a linha está indisponível.
        ControlView::Danger { label, .. } => {
            let mut node = leaf(Role::Button, label.clone());
            describe(&mut node);
            nodes.push((id, node));
        }
        ControlView::GitPoll { on, seconds, .. } => {
            let switch_id = NodeId(id.0 + 1);
            let mut switch = leaf(Role::Switch, row.name.clone());
            switch.set_toggled(if *on {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            });
            nodes.push((switch_id, switch));
            let seconds_id = NodeId(id.0 + 2);
            let mut number = leaf(Role::SpinButton, row.name.clone());
            number.set_value(seconds.clone());
            if let Ok(value) = seconds.parse::<f64>() {
                number.set_numeric_value(value);
            }
            nodes.push((seconds_id, number));
            let mut node = container(Role::Group, vec![switch_id, seconds_id]);
            node.set_label(row.name.clone());
            describe(&mut node);
            nodes.push((id, node));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use porecatu_core::{GroupColor, Workspace};

    use super::*;
    use crate::context_menu::{ContextMenu, MenuAction, PINNED_TAB_MENU_ITEMS, TAB_MENU_ITEMS};
    use crate::dialog::DialogAction;

    fn measurer() -> TextMeasurer {
        TextMeasurer::new()
    }

    fn node(update: &TreeUpdate, id: NodeId) -> &Node {
        &update
            .nodes
            .iter()
            .find(|(n, _)| *n == id)
            .unwrap_or_else(|| panic!("nó {id:?} ausente da árvore"))
            .1
    }

    fn build(ws: &Workspace) -> TreeUpdate {
        build_in(ws, "pt-BR")
    }

    fn build_in(ws: &Workspace, language: &str) -> TreeUpdate {
        build_tree(
            ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            language,
            &mut measurer(),
        )
    }

    // ---- ADR-0108 §4: botão de aparelhos conectados

    fn connected(names: &[&str]) -> Vec<DeviceEntry> {
        names
            .iter()
            .enumerate()
            .map(|(i, name)| DeviceEntry {
                client: porecatu_remote::ClientId(i as u64 + 1),
                name: (*name).to_owned(),
                platform: porecatu_remote::DevicePlatform::Android,
                connected_at: std::time::Instant::now(),
            })
            .collect()
    }

    fn build_with_devices(ws: &Workspace, devices: &[DeviceEntry]) -> TreeUpdate {
        build_tree(
            ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            devices,
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        )
    }

    fn build_with_viewers(ws: &Workspace, viewers: &HashMap<TabId, Vec<String>>) -> TreeUpdate {
        build_tree(
            ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            viewers,
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        )
    }

    /// ADR-0112 section 4: the node `Tab` of a tab a phone is viewing -- on the
    /// track or pinned -- carries the state "vista no celular" in its label,
    /// the others do not, and the indicator has no node of its own.
    #[test]
    fn a_tab_viewed_on_a_phone_has_the_state_and_no_node_of_its_own() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let c = ws.append_tab("fish", None);
        ws.pin_tab(c, 0);

        let none = build_with_viewers(&ws, &HashMap::new());
        let viewers = HashMap::from([
            (a, vec!["Pixel".to_owned()]),
            (c, vec!["Pixel".to_owned(), "iPad".to_owned()]),
            (b, Vec::new()),
        ]);
        let viewed = build_with_viewers(&ws, &viewers);

        fn label(update: &TreeUpdate, id: TabId) -> &str {
            node(update, tab_node_id(id)).label().unwrap()
        }
        assert!(
            label(&viewed, a).contains("(vista no celular)"),
            "{}",
            label(&viewed, a)
        );
        assert!(label(&viewed, c).contains("(vista no celular)"));
        assert!(label(&viewed, c).contains("(fixada)"), "the states add up");
        assert!(
            !label(&viewed, b).contains("celular"),
            "an empty list is nobody"
        );
        assert!(!label(&none, a).contains("celular"));
        assert_eq!(viewed.nodes.len(), none.nodes.len(), "no node for the icon");
    }

    /// The button of the connected devices is in the tree while a phone is
    /// connected -- with the text of its tooltip, left of the sessions button
    /// in reading order -- and gone with the last one, like on the screen.
    #[test]
    fn the_connected_devices_button_is_present_and_absent_with_the_button() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);

        let none = build_with_devices(&ws, &[]);
        assert!(
            !none.nodes.iter().any(|(id, _)| *id == DEVICES_BUTTON_ID),
            "no phone, no node"
        );

        let one = build_with_devices(&ws, &connected(&["Pixel"]));
        let button = node(&one, DEVICES_BUTTON_ID);
        assert_eq!(button.role(), Role::Button);
        assert_eq!(button.label(), Some("1 aparelho conectado: Pixel"));

        let three = build_with_devices(&ws, &connected(&["Pixel", "iPad", "Galaxy"]));
        assert_eq!(
            node(&three, DEVICES_BUTTON_ID).label(),
            Some("3 aparelhos conectados: Pixel, iPad, Galaxy")
        );

        // Reading order: before the sessions button, like the screen.
        let root = node(&one, ROOT_ID);
        let children = root.children();
        let at = |id| children.iter().position(|c| *c == id).unwrap();
        assert!(at(DEVICES_BUTTON_ID) < at(SESSIONS_BUTTON_ID));
        assert!(at(SESSIONS_BUTTON_ID) < at(SETTINGS_BUTTON_ID));
    }

    /// The id is free: none of the fixed or ranged ids of the module takes it.
    #[test]
    fn the_connected_devices_button_id_collides_with_no_other_fixed_id() {
        let fixed = [
            ROOT_ID,
            TAB_LIST_ID,
            UNGROUPED_NEW_TAB_ID,
            SETTINGS_BUTTON_ID,
            WINDOW_MINIMIZE_ID,
            WINDOW_MAXIMIZE_ID,
            WINDOW_CLOSE_ID,
            SEARCH_BAR_ID,
            SEARCH_FIELD_ID,
            SEARCH_REGEX_TOGGLE_ID,
            WARNINGS_CONTAINER_ID,
            DIALOG_ID,
            DIALOG_CANCEL_ID,
            DIALOG_CONFIRM_ID,
            MENU_ID,
            GROUP_EDITOR_ID,
            GROUP_EDITOR_FIELD_ID,
            GROUP_EDITOR_SWATCHES_ID,
            GROUP_EDITOR_ACTIONS_ID,
            STATUS_BAR_ID,
            SESSIONS_BUTTON_ID,
            SESSION_PICKER_ID,
            SESSION_PICKER_FIELD_ID,
            SESSION_PICKER_SAVE_ITEM_ID,
            DIALOG_DISCARD_ID,
            DIALOG_SECRET_FIELD_ID,
            DIALOG_SECRET_REMEMBER_ID,
            TASK_MANAGER_BUTTON_ID,
            TASK_MANAGER_ID,
            TASK_MANAGER_LIST_ID,
            TASK_MANAGER_BACKGROUND_ID,
        ];
        assert!(!fixed.contains(&DEVICES_BUTTON_ID));
        let meters = TASK_MANAGER_METER_BASE..TASK_MANAGER_METER_BASE + 3;
        assert!(!meters.contains(&DEVICES_BUTTON_ID.0));
        const {
            assert!(DEVICES_BUTTON_ID.0 < FIRST_DYNAMIC_ID);
            assert!(
                DEVICES_BUTTON_ID.0 > STATUS_BAR_FIRST_SEGMENT_ID,
                "away from the dynamic range of the status bar segments"
            );
        }
    }

    // ---- ADR-0095 §10: gerenciador de tarefas

    fn proc_row(tab: TabId, pid: u32, depth: usize, is_root: bool) -> Row {
        Row {
            key: RowKey::Process {
                tab,
                pane: PaneId::new(0),
                pid,
                start_time: 7,
            },
            kind: RowKind::Process {
                stat: porecatu_term::ProcessStat {
                    pid,
                    parent: None,
                    start_time: 7,
                    name: format!("proc{pid}"),
                    cpu: Some(0.25),
                    memory: 2048,
                    disk_per_sec: 0.0,
                },
                depth,
                is_root,
                descendants: 0,
            },
        }
    }

    /// A tab row, a root, a child (depth 2) and a note: the shapes of the list.
    fn task_rows(tab: TabId) -> Vec<Row> {
        vec![
            Row {
                key: RowKey::Tab(tab),
                kind: RowKind::Tab {
                    tab,
                    title: "zsh".to_owned(),
                    group_color: None,
                    totals: crate::task_manager::Totals {
                        cpu: Some(0.5),
                        memory: 4096,
                        disk_per_sec: 0.0,
                    },
                },
            },
            proc_row(tab, 10, 1, true),
            proc_row(tab, 11, 2, false),
            Row {
                key: RowKey::Note(tab, PaneId::new(1)),
                kind: RowKind::Note {
                    kind: crate::task_manager::rows::NoteKind::Ssh,
                    depth: 1,
                },
            },
        ]
    }

    fn build_with_manager(
        ws: &Workspace,
        order: Option<&[PaneId]>,
        access: Option<&TaskManagerAccess<'_>>,
    ) -> TreeUpdate {
        build_tree(
            ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            order,
            access,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        )
    }

    fn nodes_with_role(update: &TreeUpdate, role: Role) -> Vec<NodeId> {
        update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == role)
            .map(|(id, _)| *id)
            .collect()
    }

    #[test]
    fn the_app_button_is_the_task_manager_toggle_in_both_states() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);

        let closed = build(&ws);
        let button = node(&closed, TASK_MANAGER_BUTTON_ID);
        assert_eq!(button.role(), Role::Button);
        assert_eq!(button.label(), Some("Gerenciador de tarefas"));
        assert_eq!(button.toggled(), Some(accesskit::Toggled::False));
        assert!(button.supports_action(accesskit::Action::Click));

        let access = TaskManagerAccess {
            rows: &[],
            selection: None,
            latest: None,
            menu: None,
            background_monitoring: false,
        };
        let open = build_with_manager(&ws, None, Some(&access));
        let button = node(&open, TASK_MANAGER_BUTTON_ID);
        assert_eq!(button.label(), Some("Gerenciador de tarefas"));
        assert_eq!(button.toggled(), Some(accesskit::Toggled::True));
    }

    #[test]
    fn a_hidden_app_button_has_no_task_manager_node() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let style = TabBarStyle {
            show_app_menu_button: false,
            ..TabBarStyle::DEFAULT
        };
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &style,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        assert!(
            !update
                .nodes
                .iter()
                .any(|(id, _)| *id == TASK_MANAGER_BUTTON_ID)
        );
    }

    #[test]
    fn with_the_manager_open_the_panes_leave_and_the_meters_and_the_list_enter() {
        use porecatu_core::SplitAxis;

        let mut ws = Workspace::new();
        let tab_id = ws.append_tab("zsh", None);
        let left = ws.tab(tab_id).unwrap().panes().focused_id();
        let right = ws
            .tab_mut(tab_id)
            .unwrap()
            .panes_mut()
            .split(left, SplitAxis::Vertical, "bash", None)
            .unwrap();
        let order = [left, right];

        // Closed: the panes are children of the tab node, no manager group.
        let closed = build_with_manager(&ws, Some(&order), None);
        assert!(
            closed
                .nodes
                .iter()
                .any(|(id, _)| *id == pane_node_id(tab_id, left))
        );
        assert!(!closed.nodes.iter().any(|(id, _)| *id == TASK_MANAGER_ID));

        let rows = task_rows(tab_id);
        let point = HistoryPoint {
            at: Instant::now(),
            cpu: Some(0.12),
            memory: 1_048_576,
            disk_per_sec: 2048.0,
        };
        let access = TaskManagerAccess {
            rows: &rows,
            selection: Some(rows[2].key),
            latest: Some(&point),
            menu: None,
            background_monitoring: false,
        };
        let open = build_with_manager(&ws, Some(&order), Some(&access));

        for pane in order {
            assert!(
                !open
                    .nodes
                    .iter()
                    .any(|(id, _)| *id == pane_node_id(tab_id, pane)),
                "no pane node with the manager open"
            );
        }
        assert!(node(&open, ROOT_ID).children().contains(&TASK_MANAGER_ID));
        let group = node(&open, TASK_MANAGER_ID);
        assert_eq!(group.label(), Some("Gerenciador de tarefas"));

        // Three meters, with the name and the current value as text.
        let meters = nodes_with_role(&open, Role::Meter);
        assert_eq!(meters.len(), 3);
        let labels: Vec<&str> = meters
            .iter()
            .map(|id| node(&open, *id).label().unwrap())
            .collect();
        assert_eq!(labels[0], "CPU, 12%");
        assert!(labels[1].starts_with("Memória, 1"), "{}", labels[1]);
        assert!(labels[2].starts_with("Disco, "), "{}", labels[2]);

        // The list: one row per list row, in order, with the level.
        let grid = node(&open, TASK_MANAGER_LIST_ID);
        assert_eq!(grid.role(), Role::TreeGrid);
        assert_eq!(grid.children().len(), rows.len());
        let row_nodes: Vec<&Node> = grid.children().iter().map(|id| node(&open, *id)).collect();
        assert!(row_nodes.iter().all(|n| n.role() == Role::Row));
        let levels: Vec<Option<usize>> = row_nodes.iter().map(|n| n.level()).collect();
        assert_eq!(levels, [Some(1), Some(2), Some(3), Some(2)]);
        assert!(row_nodes.iter().all(|n| n.is_expanded() == Some(true)));
        let selected: Vec<bool> = row_nodes
            .iter()
            .map(|n| n.is_selected() == Some(true))
            .collect();
        assert_eq!(selected, [false, false, true, false]);
        assert_eq!(
            row_nodes[0].label(),
            Some("zsh, CPU 50%, memória 4,0 KB, disco 0 B/s")
        );
        assert_eq!(
            row_nodes[1].label(),
            Some("proc10, PID 10, CPU 25%, memória 2,0 KB, disco 0 B/s")
        );
        assert!(row_nodes[3].label().unwrap().contains("remotos"));
        // The selected row is the focus.
        assert_eq!(open.focus, grid.children()[2]);
    }

    #[test]
    fn the_list_holds_every_row_not_only_the_ones_in_view() {
        let mut ws = Workspace::new();
        let tab_id = ws.append_tab("zsh", None);
        let mut rows = vec![task_rows(tab_id)[0].clone()];
        for pid in 100..400 {
            rows.push(proc_row(tab_id, pid, 1, false));
        }
        let access = TaskManagerAccess {
            rows: &rows,
            selection: None,
            latest: None,
            menu: None,
            background_monitoring: false,
        };
        let update = build_with_manager(&ws, None, Some(&access));
        assert_eq!(nodes_with_role(&update, Role::Row).len(), rows.len());
        // Ids are unique: a duplicated one would silently drop a row.
        let ids = task_row_ids(&rows);
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), rows.len());
        // And stable: the same list gives the same ids, and a row keeps its id
        // when others come and go around it.
        assert_eq!(ids, task_row_ids(&rows));
        let kept = rows[7].key;
        let fewer: Vec<Row> = rows.iter().skip(5).cloned().collect();
        let position = fewer.iter().position(|row| row.key == kept).unwrap();
        assert_eq!(task_row_ids(&fewer)[position], ids[7]);
    }

    #[test]
    fn a_meter_without_a_point_reads_the_no_value_dash() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let access = TaskManagerAccess {
            rows: &[],
            selection: None,
            latest: None,
            menu: None,
            background_monitoring: false,
        };
        let update = build_with_manager(&ws, None, Some(&access));
        let labels: Vec<String> = nodes_with_role(&update, Role::Meter)
            .iter()
            .map(|id| node(&update, *id).label().unwrap().to_owned())
            .collect();
        assert_eq!(labels, ["CPU, —", "Memória, —", "Disco, —"]);
    }

    #[test]
    fn the_row_menu_enters_the_tree_like_the_other_menus() {
        use crate::task_manager::menu::{TaskMenuAction, task_menu_items};

        let mut ws = Workspace::new();
        let tab_id = ws.append_tab("zsh", None);
        let rows = task_rows(tab_id);
        let items = task_menu_items(&rows[1]); // the root: "End process" disabled
        let access = TaskManagerAccess {
            rows: &rows,
            selection: Some(rows[1].key),
            latest: None,
            menu: Some((0, items.clone())),
            background_monitoring: false,
        };
        let update = build_with_manager(&ws, None, Some(&access));
        let menu = node(&update, MENU_ID);
        assert_eq!(menu.role(), Role::Menu);
        assert_eq!(menu.children().len(), 2);
        let end = node(&update, menu.children()[1]);
        assert_eq!(items[1].action, TaskMenuAction::EndProcess);
        assert_eq!(end.label(), Some("Encerrar processo"));
        assert!(end.is_disabled());
        assert_eq!(update.focus, menu.children()[0]);
    }

    #[test]
    fn access_actions_reach_the_manager_by_route() {
        let mut ws = Workspace::new();
        let tab_id = ws.append_tab("zsh", None);
        let rows = task_rows(tab_id);
        let ids = task_row_ids(&rows);

        assert_eq!(
            task_manager_access_route(TASK_MANAGER_BUTTON_ID, accesskit::Action::Click, &[]),
            Some(TaskAccessAction::Toggle)
        );
        assert_eq!(
            task_manager_access_route(TASK_MANAGER_BUTTON_ID, accesskit::Action::Focus, &[]),
            None
        );
        // ADR-0098 §6: the footer's switch flips the key on `Click`.
        assert_eq!(
            task_manager_access_route(TASK_MANAGER_BACKGROUND_ID, accesskit::Action::Click, &[]),
            Some(TaskAccessAction::ToggleBackground)
        );
        assert_eq!(
            task_manager_access_route(TASK_MANAGER_BACKGROUND_ID, accesskit::Action::Focus, &[]),
            None
        );
        assert_eq!(
            task_manager_access_route(ids[2], accesskit::Action::Focus, &rows),
            Some(TaskAccessAction::SelectRow(rows[2].key))
        );
        assert_eq!(
            task_manager_access_route(ids[3], accesskit::Action::ShowContextMenu, &rows),
            Some(TaskAccessAction::OpenRowMenu(rows[3].key))
        );
        // Any other action, and a node that is not a row (or a list that is
        // not on screen: closed manager, no rows), do nothing.
        assert_eq!(
            task_manager_access_route(ids[2], accesskit::Action::Click, &rows),
            None
        );
        assert_eq!(
            task_manager_access_route(ids[2], accesskit::Action::Focus, &[]),
            None
        );
        assert_eq!(
            task_manager_access_route(TAB_LIST_ID, accesskit::Action::Focus, &rows),
            None
        );
    }

    /// ADR-0095 §10: the old identifier is gone from every catalog.
    #[test]
    fn the_app_menu_button_phrase_is_in_no_locale_file() {
        for (name, text) in [
            ("pt_BR", include_str!("../../../locales/pt_BR.toml")),
            ("en_US", include_str!("../../../locales/en_US.toml")),
            ("es_ES", include_str!("../../../locales/es_ES.toml")),
            ("fr_FR", include_str!("../../../locales/fr_FR.toml")),
            ("de_DE", include_str!("../../../locales/de_DE.toml")),
        ] {
            assert!(
                !text
                    .lines()
                    .any(|line| line.trim_start().starts_with("app_menu_button")),
                "{name}"
            );
            assert!(text.contains("task_manager_button = "), "{name}");
        }
    }

    /// A afirmação central do ADR-0043 §3: montar a árvore é uma função
    /// pura de `(Workspace, ..., TextMeasurer)` -- nenhum parâmetro é uma
    /// janela ou um contexto de GPU, então não existe caminho por onde
    /// esta função possa pedir um frame ou desenhar algo. Chamá-la duas
    /// vezes com estado diferente e comparar a saída é o mais perto que dá
    /// de testar "não solicita frame" sem um `winit::window::Window` de
    /// verdade (fronteira que `WindowState`/`App` já não cruzam em teste
    /// nenhum do projeto).
    #[test]
    fn building_the_tree_never_touches_window_or_gpu() {
        let mut empty = Workspace::new();
        let tree_before = build(&empty);
        empty.append_tab("zsh", None);
        let tree_after = build(&empty);
        assert_ne!(
            tree_before, tree_after,
            "a árvore reflete a mudança de estado"
        );
    }

    /// ADR-0056 §11: a raiz declara o idioma do catálogo carregado, e a
    /// árvore montada de novo com outro idioma (a troca ao vivo) o atualiza.
    #[test]
    fn the_root_declares_the_language_of_the_loaded_catalog() {
        let ws = Workspace::new();
        assert_eq!(
            node(&build_in(&ws, "pt-BR"), ROOT_ID).language(),
            Some("pt-BR")
        );
        assert_eq!(
            node(&build_in(&ws, "en-US"), ROOT_ID).language(),
            Some("en-US")
        );
        // O rótulo da raiz é nome próprio: não muda com o idioma.
        assert_eq!(
            node(&build_in(&ws, "en-US"), ROOT_ID).label(),
            Some("Porecatu")
        );
    }

    #[test]
    fn tab_titles_and_active_state_are_exposed() {
        let mut ws = Workspace::new();
        // `append_tab` ativa a aba recém-criada -- a última é a ativa.
        ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let update = build(&ws);
        let b_node = node(&update, tab_node_id(b));
        assert_eq!(b_node.role(), Role::Tab);
        assert!(b_node.label().unwrap().contains("bash"));
        assert!(b_node.is_selected().unwrap_or(false));
    }

    /// ADR-0070 §7: the profile's name is the node's **description**; the
    /// name stays the title. A tab without a badge has no description.
    #[test]
    fn the_profile_name_is_the_tab_description_not_its_name() {
        let mut ws = Workspace::new();
        let plain = ws.append_tab("zsh", None);
        let wsl = ws.append_tab("bash", None);
        for pane in ws.tab_mut(wsl).unwrap().panes_mut().panes_mut() {
            pane.set_profile_badge(Some(porecatu_core::ProfileBadge {
                badge: "WSL".to_owned(),
                name: "Ubuntu-24.04".to_owned(),
            }));
        }
        let update = build(&ws);
        let badged = node(&update, tab_node_id(wsl));
        assert_eq!(badged.description(), Some("Ubuntu-24.04"));
        assert!(!badged.label().unwrap().contains("Ubuntu"));
        assert!(!badged.label().unwrap().contains("WSL"));
        assert_eq!(node(&update, tab_node_id(plain)).description(), None);
    }

    #[test]
    fn tab_list_order_matches_visual_order() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("first", None);
        let b = ws.append_tab("second", None);
        let update = build(&ws);
        let list = node(&update, TAB_LIST_ID);
        let children = list.children();
        let pos_a = children
            .iter()
            .position(|id| *id == tab_node_id(a))
            .unwrap();
        let pos_b = children
            .iter()
            .position(|id| *id == tab_node_id(b))
            .unwrap();
        assert!(pos_a < pos_b);
    }

    /// ADR-0087 §3: a pinned tab is a `Tab` node of the same list, **before**
    /// the tabs of the track (the order of `visual_order()`), with the "fixada"
    /// piece in its name and no close button (RF-21.22).
    #[test]
    fn a_pinned_tab_node_comes_first_in_the_list_with_the_pinned_state() {
        let mut ws = Workspace::new();
        let track = ws.append_tab("track", None);
        let pinned = ws.append_tab("fixed", None);
        assert!(ws.pin_tab(pinned, 0));
        let update = build(&ws);

        let children = node(&update, TAB_LIST_ID).children().to_vec();
        let pos_pinned = children
            .iter()
            .position(|id| *id == tab_node_id(pinned))
            .unwrap();
        let pos_track = children
            .iter()
            .position(|id| *id == tab_node_id(track))
            .unwrap();
        assert!(pos_pinned < pos_track);

        let pinned_node = node(&update, tab_node_id(pinned));
        assert_eq!(pinned_node.role(), Role::Tab);
        let label = pinned_node.label().unwrap();
        assert!(label.starts_with("fixed"));
        assert!(label.contains("(fixada)"), "{label}");
        assert!(
            pinned_node.children().is_empty(),
            "fixada não tem botão de fechar"
        );
        assert!(
            !update
                .nodes
                .iter()
                .any(|(id, _)| *id == tab_close_button_id(pinned)),
            "nenhum nó de fechar para a fixada"
        );
        // The track tab keeps its close button and no pinned piece.
        let track_node = node(&update, tab_node_id(track));
        assert!(!track_node.label().unwrap().contains("fixada"));
        assert_eq!(track_node.children(), [tab_close_button_id(track)]);
        // The app button still comes before the list.
        let root = node(&update, ROOT_ID).children().to_vec();
        let app = root
            .iter()
            .position(|id| *id == TASK_MANAGER_BUTTON_ID)
            .unwrap();
        let list = root.iter().position(|id| *id == TAB_LIST_ID).unwrap();
        assert!(app < list);
    }

    /// ADR-0053 §13: com dois ou mais painéis na aba ativa, cada um vira
    /// um nó filho do nó da aba, na ordem de `active_pane_order` (a mesma
    /// que `panes::layout` produz) -- e o focado carrega a marca no
    /// rótulo.
    #[test]
    fn active_tab_exposes_its_panes_as_children_with_focus_marked() {
        use porecatu_core::SplitAxis;

        let mut ws = Workspace::new();
        let tab_id = ws.append_tab("zsh", None);
        let left = ws.tab(tab_id).unwrap().panes().focused_id();
        let right = ws
            .tab_mut(tab_id)
            .unwrap()
            .panes_mut()
            .split(left, SplitAxis::Vertical, "bash", None)
            .unwrap();
        let order = [left, right];

        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            Some(&order),
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );

        let tab_node = node(&update, tab_node_id(tab_id));
        let close_id = tab_close_button_id(tab_id);
        let pane_children: Vec<NodeId> = tab_node
            .children()
            .iter()
            .copied()
            .filter(|id| *id != close_id)
            .collect();
        assert_eq!(
            pane_children,
            vec![pane_node_id(tab_id, left), pane_node_id(tab_id, right)]
        );

        let focused_node = node(&update, pane_node_id(tab_id, right));
        assert!(focused_node.label().unwrap().contains("(foco)"));
        let unfocused_node = node(&update, pane_node_id(tab_id, left));
        assert!(!unfocused_node.label().unwrap().contains("(foco)"));
    }

    /// RF-6.20 (mesma regra do segmento de contagem na barra de status):
    /// um painel só não ganha nó filho -- o próprio nó da aba já diz tudo
    /// que haveria a dizer.
    #[test]
    fn a_single_pane_tab_gets_no_pane_children() {
        let mut ws = Workspace::new();
        let tab_id = ws.append_tab("zsh", None);
        let focused = ws.tab(tab_id).unwrap().panes().focused_id();
        let order = [focused];

        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            Some(&order),
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );

        let tab_node = node(&update, tab_node_id(tab_id));
        assert_eq!(
            tab_node.children(),
            vec![tab_close_button_id(tab_id)],
            "sem painéis: só o botão de fechar"
        );
    }

    #[test]
    fn group_pill_names_color_and_collapsed_state() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("a", None);
        let group = ws.group_tabs(&[a], "api", GroupColor::Blue).unwrap();
        ws.set_group_color(group, GroupColor::Blue);
        let update = build(&ws);
        let pill = node(&update, group_pill_id(group));
        let label = pill.label().unwrap();
        assert!(label.contains("api"));
        assert!(label.contains("Azul"));
        assert!(!label.contains("colapsado"));
    }

    #[test]
    fn warnings_become_alert_nodes_with_severity_in_the_label() {
        let mut warnings = WarningStack::default();
        warnings.push(
            Severity::Error,
            "Config inválida",
            "detalhe",
            Instant::now(),
        );
        let ws = Workspace::new();
        let update = build_tree(
            &ws,
            &warnings,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        let item = node(&update, warning_item_id(0));
        assert_eq!(item.role(), Role::Alert);
        let label = item.label().unwrap();
        assert!(label.starts_with("Erro:"));
        assert!(label.contains("Config inválida"));
    }

    #[test]
    fn status_bar_projects_the_layout_and_names_the_stale_cwd() {
        // ADR-0048 §11 e RF-9.4: o alfa que marca o diretório de origem
        // não chega a quem não vê a tela, então a distinção tem de estar
        // na descrição do nó -- sem ela, o leitor de tela apresenta um
        // caminho possivelmente velho como se fosse o atual.
        let ws = Workspace::new();
        let content = crate::status_bar::StatusBarContent {
            shell: "pwsh".to_owned(),
            cwd: "~/projetos".to_owned(),
            cwd_is_stale: true,
            git_branch: None,
            ahead_behind: None,
            updating: None,
            group: None,
            pane_count_label: None,
            system: "windows - 0.7.0".to_owned(),
            clock: None,
        };
        let layout = crate::status_bar::layout_status_bar(
            &content,
            &TabBarStyle::DEFAULT,
            800.0,
            600.0,
            &mut measurer(),
        );
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            Some(&layout),
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );

        let bar = node(&update, STATUS_BAR_ID);
        assert_eq!(bar.role(), Role::Status);
        assert_eq!(
            bar.children().len(),
            layout.segments.len(),
            "um nó por segmento desenhado, nem mais nem menos"
        );

        let cwd_index = layout
            .segments
            .iter()
            .position(|s| matches!(s.role, SegmentRole::Cwd { .. }))
            .expect("o diretório está no layout");
        let cwd = node(
            &update,
            NodeId(STATUS_BAR_FIRST_SEGMENT_ID + cwd_index as u64),
        );
        assert_eq!(cwd.label(), Some("diretório"));
        assert_eq!(cwd.value(), Some("~/projetos"));
        assert!(
            cwd.description()
                .is_some_and(|d| d.contains("não informa o atual")),
            "o RF-9.4 precisa ser audível, não só visível"
        );
    }

    #[test]
    fn ahead_behind_projects_as_a_button_with_the_count_in_the_description() {
        // ADR-0052 §9: primeiro nó de chrome com ação fora da barra de
        // abas -- o que a cor e o sublinhado dizem (é clicável, integra)
        // não chega a quem não vê a tela.
        let ws = Workspace::new();
        let content = crate::status_bar::StatusBarContent {
            git_branch: Some("main".to_owned()),
            ahead_behind: Some(crate::status_bar::AheadBehindContent {
                label: "3 commits atrás".to_owned(),
                clickable: true,
            }),
            ..Default::default()
        };
        let layout = crate::status_bar::layout_status_bar(
            &content,
            &TabBarStyle::DEFAULT,
            800.0,
            600.0,
            &mut measurer(),
        );
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            Some(&layout),
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        let index = layout
            .segments
            .iter()
            .position(|s| matches!(s.role, SegmentRole::AheadBehind { .. }))
            .expect("o indicador está no layout");
        let node = node(&update, NodeId(STATUS_BAR_FIRST_SEGMENT_ID + index as u64));
        assert_eq!(node.role(), Role::Button);
        assert_eq!(node.value(), Some("3 commits atrás"));
        assert!(
            node.description()
                .is_some_and(|d| d.contains("fast-forward"))
        );
    }

    #[test]
    fn a_running_pull_projects_as_a_plain_label_not_a_button() {
        // ADR-0101: com o pull rodando o indicador não tem ação -- o leitor de
        // tela não pode anunciá-lo como botão.
        let ws = Workspace::new();
        let content = crate::status_bar::StatusBarContent {
            git_branch: Some("main".to_owned()),
            updating: Some("Atualizando repositório".to_owned()),
            ..Default::default()
        };
        let layout = crate::status_bar::layout_status_bar(
            &content,
            &TabBarStyle::DEFAULT,
            800.0,
            600.0,
            &mut measurer(),
        );
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            Some(&layout),
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        let index = layout
            .segments
            .iter()
            .position(|s| s.role == SegmentRole::Updating)
            .expect("o indicador está no layout");
        let node = node(&update, NodeId(STATUS_BAR_FIRST_SEGMENT_ID + index as u64));
        assert_eq!(node.role(), Role::Label);
        assert_eq!(node.value(), Some("Atualizando repositório"));
    }

    #[test]
    fn fresh_cwd_carries_no_stale_description() {
        let ws = Workspace::new();
        let content = crate::status_bar::StatusBarContent {
            cwd: "~/projetos".to_owned(),
            cwd_is_stale: false,
            ..Default::default()
        };
        let layout = crate::status_bar::layout_status_bar(
            &content,
            &TabBarStyle::DEFAULT,
            800.0,
            600.0,
            &mut measurer(),
        );
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            Some(&layout),
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        let cwd_index = layout
            .segments
            .iter()
            .position(|s| matches!(s.role, SegmentRole::Cwd { .. }))
            .expect("o diretório está no layout");
        let cwd = node(
            &update,
            NodeId(STATUS_BAR_FIRST_SEGMENT_ID + cwd_index as u64),
        );
        assert_eq!(cwd.description(), None);
    }

    #[test]
    fn dialog_is_modal_and_focus_follows_the_focused_button() {
        let ws = Workspace::new();
        let dialog = Some(ConfirmDialog::new(
            "Fechar janela?",
            "Duas abas abertas.",
            "Fechar",
            "Cancelar",
            DialogAction::CloseWindow,
        ));
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &dialog,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        let dialog_node = node(&update, DIALOG_ID);
        assert_eq!(dialog_node.role(), Role::Dialog);
        assert!(dialog_node.is_modal());
        // Foco inicial é o cancelar (ADR-0014).
        assert_eq!(update.focus, DIALOG_CANCEL_ID);
    }

    /// ADR-0075 §3, acessibilidade: as linhas de dado e de aviso entram como
    /// texto dentro do diálogo, antes dos botões -- o leitor de tela lê a
    /// impressão digital que o usuário vai confiar --, e o foco inicial é o
    /// cancelar.
    #[test]
    fn the_host_key_dialog_exposes_its_data_lines_as_text_before_the_buttons() {
        use crate::dialog::HostKeyFacts;
        use porecatu_core::{PaneId, TabId};
        use porecatu_term::PromptId;

        let pt = crate::messages::test_support::pt_br();
        let dialog = Some(ConfirmDialog::host_key(
            &pt,
            &HostKeyFacts {
                host: "10.4.1.20".to_owned(),
                algorithm: "ssh-ed25519".to_owned(),
                fingerprint: "SHA256:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AbCdE".to_owned(),
                known_types: vec!["ssh-rsa".to_owned()],
                skipped_lines: 2,
            },
            DialogAction::HostKey(TabId::new(0), PaneId::new(0), PromptId::new(1)),
        ));
        let ws = Workspace::new();
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &dialog,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &pt,
            "pt-BR",
            &mut measurer(),
        );

        let dialog_node = node(&update, DIALOG_ID);
        assert_eq!(dialog_node.role(), Role::Dialog);
        assert!(dialog_node.is_modal());
        assert_eq!(dialog_node.label(), Some("Host desconhecido: 10.4.1.20"));
        // Five lines (type, label, fingerprint, other type, skipped), then the
        // two buttons.
        let children = dialog_node.children();
        assert_eq!(children.len(), 7);
        let labels: Vec<String> = children
            .iter()
            .take(5)
            .map(|id| node(&update, *id).label().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(labels[0], "Tipo: ssh-ed25519");
        assert_eq!(labels[1], "Impressão digital:");
        assert_eq!(
            labels[2],
            "SHA256:AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/AbCdE"
        );
        assert_eq!(labels[3], "Outro tipo já registrado: ssh-rsa");
        assert_eq!(labels[4], "2 linhas do known_hosts não puderam ser lidas.");
        assert!(
            children[..5]
                .iter()
                .all(|id| node(&update, *id).role() == Role::Label)
        );
        assert_eq!(children[5], DIALOG_CANCEL_ID);
        assert_eq!(children[6], DIALOG_CONFIRM_ID);
        // The initial focus is on Cancel, as in every dialog (ADR-0014).
        assert_eq!(update.focus, DIALOG_CANCEL_ID);
    }

    fn secret_tree(vault_available: bool, remember: bool) -> TreeUpdate {
        use porecatu_core::{PaneId, TabId};
        use porecatu_term::{PromptId, SecretLabel};

        let pt = crate::messages::test_support::pt_br();
        let mut dialog = ConfirmDialog::secret(
            &pt,
            &SecretLabel::Password {
                user: "deploy".to_owned(),
                host: "10.4.1.20".to_owned(),
            },
            vault_available,
            false,
            DialogAction::Secret(TabId::new(0), PaneId::new(0), PromptId::new(1)),
        );
        if remember {
            dialog.toggle_remember();
        }
        build_tree(
            &Workspace::new(),
            &WarningStack::default(),
            &Some(dialog),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &pt,
            "pt-BR",
            &mut measurer(),
        )
    }

    #[test]
    fn the_secret_field_is_a_password_input_with_no_value_and_it_starts_focused() {
        let update = secret_tree(true, false);

        let field = node(&update, DIALOG_SECRET_FIELD_ID);
        assert_eq!(field.role(), Role::PasswordInput);
        assert_eq!(field.label(), Some("Senha para deploy@10.4.1.20"));
        // RF-20.35: nothing of what is typed -- not the text, not the dots --
        // is exposed.
        assert_eq!(field.value(), None);
        assert_eq!(field.description(), None);
        assert_eq!(update.focus, DIALOG_SECRET_FIELD_ID);
        // Field, box, then the buttons.
        let children = node(&update, DIALOG_ID).children().to_vec();
        assert_eq!(
            children,
            [
                DIALOG_SECRET_FIELD_ID,
                DIALOG_SECRET_REMEMBER_ID,
                DIALOG_CANCEL_ID,
                DIALOG_CONFIRM_ID
            ]
        );
    }

    #[test]
    fn the_remember_box_is_a_switch_that_follows_its_state_and_the_vault() {
        let on = secret_tree(true, true);
        let remember = node(&on, DIALOG_SECRET_REMEMBER_ID);
        assert_eq!(remember.role(), Role::Switch);
        assert_eq!(remember.label(), Some("Lembrar no cofre do sistema"));
        assert_eq!(remember.toggled(), Some(accesskit::Toggled::True));
        assert!(!remember.is_disabled());

        let off = secret_tree(true, false);
        assert_eq!(
            node(&off, DIALOG_SECRET_REMEMBER_ID).toggled(),
            Some(accesskit::Toggled::False)
        );

        let no_vault = secret_tree(false, true);
        let disabled = node(&no_vault, DIALOG_SECRET_REMEMBER_ID);
        assert!(disabled.is_disabled());
        assert_eq!(
            disabled.toggled(),
            Some(accesskit::Toggled::False),
            "without a vault the box cannot be ticked"
        );
        assert_eq!(
            disabled.description(),
            Some("O cofre do sistema não está disponível.")
        );
    }

    #[test]
    fn tab_menu_disabled_item_stays_in_the_tree_but_marked_disabled() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("a", None);
        let menu = Some(ContextMenu::new(a, (0.0, 0.0)));
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &menu,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );
        let menu_node = node(&update, MENU_ID);
        assert_eq!(menu_node.role(), Role::Menu);
        assert_eq!(menu_node.children().len(), TAB_MENU_ITEMS.len());
        let move_index = TAB_MENU_ITEMS
            .iter()
            .position(|item| item.action == MenuAction::MoveToGroup)
            .unwrap();
        let move_item = node(&update, menu_item_id(move_index));
        assert_eq!(move_item.is_disabled(), !TAB_MENU_ITEMS[move_index].enabled);
    }

    /// ADR-0115 §7: the field menu is added over a finished tree, with its own
    /// ids, under the root, with the focus on the highlighted item; a dimmed
    /// Cut and Copy stay in it, disabled.
    #[test]
    fn the_field_menu_is_added_over_the_tree_with_the_focus_on_its_item() {
        let mut ws = Workspace::new();
        ws.append_tab("a", None);
        let mut update = build(&ws);
        let nodes_before = update.nodes.len();
        let items = crate::field_menu::field_menu_items(false, false);
        add_field_menu(
            &mut update,
            Some(2),
            &items,
            &crate::messages::test_support::pt_br(),
        );
        assert_eq!(update.nodes.len(), nodes_before + items.len() + 1);

        let menu = node(&update, FIELD_MENU_ID);
        assert_eq!(menu.role(), Role::Menu);
        assert_eq!(menu.children().len(), items.len());
        assert!(node(&update, ROOT_ID).children().contains(&FIELD_MENU_ID));

        let cut = node(&update, NodeId(FIELD_MENU_ITEM_FIRST_ID));
        assert_eq!(cut.role(), Role::MenuItem);
        assert!(cut.is_disabled());
        assert_eq!(cut.label(), Some("Recortar"));
        let paste = node(&update, NodeId(FIELD_MENU_ITEM_FIRST_ID + 2));
        assert!(!paste.is_disabled());
        assert_eq!(update.focus, NodeId(FIELD_MENU_ITEM_FIRST_ID + 2));

        // With no item highlighted the focus is the menu itself.
        let mut bare = build(&ws);
        add_field_menu(
            &mut bare,
            None,
            &items,
            &crate::messages::test_support::pt_br(),
        );
        assert_eq!(bare.focus, FIELD_MENU_ID);
    }

    /// RF-21.12 (ADR-0087 §6): o menu de uma fixada mantém "Mover para grupo"
    /// na árvore, esmaecido, e troca "Fixar" por "Desafixar".
    #[test]
    fn pinned_tab_menu_dims_move_to_group_and_offers_unpin() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("a", None);
        let menu = Some(ContextMenu::for_tab(a, (0.0, 0.0), false, true));
        let catalog = crate::messages::test_support::pt_br();
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &menu,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &None,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &catalog,
            "pt-BR",
            &mut measurer(),
        );
        let menu_node = node(&update, MENU_ID);
        assert_eq!(menu_node.children().len(), PINNED_TAB_MENU_ITEMS.len());
        for (index, item) in PINNED_TAB_MENU_ITEMS.iter().enumerate() {
            let menu_item = node(&update, menu_item_id(index));
            assert_eq!(menu_item.is_disabled(), !item.enabled, "{:?}", item.action);
            assert_eq!(
                menu_item.label(),
                Some(item.action.label(&catalog).as_str()),
                "{:?}",
                item.action
            );
        }
        assert!(
            PINNED_TAB_MENU_ITEMS
                .iter()
                .any(|item| item.action == MenuAction::Unpin)
        );
        assert!(
            PINNED_TAB_MENU_ITEMS
                .iter()
                .all(|item| item.action != MenuAction::Pin)
        );
    }

    /// ADR-0054/ADR-0055 §5: em navegação, o item de salvar é um item de
    /// menu com o rótulo fixo, e cada linha da lista vira um `MenuItem`
    /// com o nome da sessão -- a mesma lista que `overlay::
    /// layout_session_picker` desenharia, nunca uma segunda fonte.
    #[test]
    fn session_picker_browsing_projects_rows_and_focuses_the_highlighted_one() {
        use porecatu_session::named::{EntryStatus, NamedSessionEntry};
        use std::path::PathBuf;

        let ws = Workspace::new();
        let entries = vec![
            NamedSessionEntry {
                name: "api".to_string(),
                file: PathBuf::from("api.json"),
                saved_at: Some(2),
                status: EntryStatus::Ok,
            },
            NamedSessionEntry {
                name: "infra".to_string(),
                file: PathBuf::from("infra.json"),
                saved_at: Some(1),
                status: EntryStatus::Ok,
            },
        ];
        let picker = Some(SessionPicker::open_browsing(entries));
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &picker,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );

        let save_item = node(&update, SESSION_PICKER_SAVE_ITEM_ID);
        assert_eq!(save_item.role(), Role::MenuItem);
        let first_row = node(&update, session_picker_row_id(0));
        assert_eq!(first_row.label(), Some("api"));
        // Realce inicial de `open_browsing` é a primeira linha.
        assert_eq!(update.focus, session_picker_row_id(0));
    }

    /// Modo de edição vira campo de texto -- mesmo molde do editor de
    /// grupo, e o foco segue para lá (o item de salvar realçado é o
    /// estado de abertura de `session.save_named`, RF-14.1/RF-14.2).
    #[test]
    fn session_picker_editing_projects_a_text_field_in_focus() {
        let ws = Workspace::new();
        let picker = Some(SessionPicker::open_editing(vec![]));
        let update = build_tree(
            &ws,
            &WarningStack::default(),
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            &None,
            None,
            &picker,
            &None,
            None,
            None,
            None,
            &[],
            &HashMap::new(),
            &TabBarStyle::DEFAULT,
            &crate::messages::test_support::pt_br(),
            "pt-BR",
            &mut measurer(),
        );

        let field = node(&update, SESSION_PICKER_FIELD_ID);
        assert_eq!(field.role(), Role::TextInput);
        assert_eq!(update.focus, SESSION_PICKER_FIELD_ID);
        // Lista vazia: linha "nenhuma sessão salva" sem ser alvo de foco.
        let empty_row = node(&update, session_picker_row_id(0));
        assert_eq!(empty_row.label(), Some("nenhuma sessão salva"));
    }
}

#[cfg(test)]
mod settings_tree_tests {
    use super::*;
    use crate::messages::test_support;
    use crate::settings::{ListItemView, layout_for_test, rows_for_test};

    fn tree(selected: Group, has_pending: bool, with_header: bool, language: &str) -> TreeUpdate {
        tree_with_rows(selected, has_pending, with_header, language, &[])
    }

    fn tree_with_rows(
        selected: Group,
        has_pending: bool,
        with_header: bool,
        language: &str,
        rows: &[RowView],
    ) -> TreeUpdate {
        let layout = layout_for_test(with_header);
        let refs: Vec<&RowView> = rows.iter().collect();
        build_settings_tree(
            &layout,
            &Group::ALL,
            selected,
            has_pending,
            &refs,
            None,
            None,
            None,
            &test_support::pt_br(),
            language,
        )
    }

    fn node(update: &TreeUpdate, id: NodeId) -> &Node {
        &update
            .nodes
            .iter()
            .find(|(n, _)| *n == id)
            .expect("nó ausente")
            .1
    }

    /// A lixeira ao lado do token é um botão dentro do grupo da linha, depois do
    /// campo; sem token guardado a linha é só o campo, e o estado do relay vai na
    /// descrição do endereço.
    #[test]
    fn the_token_row_has_the_trash_button_beside_the_field_and_the_address_reads_the_state() {
        let base = rows_for_test(Group::General).remove(0);
        let secret = |accessory| RowView {
            control: ControlView::Secret {
                filled: 0,
                width: 100.0,
                placeholder: String::new(),
            },
            accessory: Some(accessory),
            ..base.clone()
        };
        let id = NodeId(SETTINGS_ROW_BASE);

        let rows = [secret(Accessory::TrashToken {
            available: true,
            armed: true,
        })];
        let update = tree_with_rows(Group::General, false, true, "pt-BR", &rows);
        let group = node(&update, id);
        assert_eq!(group.role(), Role::Group);
        assert_eq!(group.children(), [NodeId(id.0 + 1), NodeId(id.0 + 2)]);
        assert_eq!(node(&update, NodeId(id.0 + 1)).role(), Role::PasswordInput);
        let button = node(&update, NodeId(id.0 + 2));
        assert_eq!(button.role(), Role::Button);
        assert_eq!(button.label(), Some("Apagar"));
        assert_eq!(button.toggled(), Some(accesskit::Toggled::True));

        let rows = [secret(Accessory::TrashToken {
            available: false,
            armed: false,
        })];
        let update = tree_with_rows(Group::General, false, true, "pt-BR", &rows);
        assert_eq!(node(&update, id).role(), Role::PasswordInput);

        let rows = [RowView {
            accessory: Some(Accessory::Status {
                tone: crate::settings::StatusTone::Connected,
                text: "Conectado".to_owned(),
            }),
            ..base.clone()
        }];
        let update = tree_with_rows(Group::General, false, true, "pt-BR", &rows);
        let described = node(&update, id).description().unwrap_or_default();
        assert!(described.ends_with("Estado: Conectado"), "{described}");
    }

    #[test]
    fn the_root_is_a_window_with_the_language_of_the_catalog() {
        let update = tree(Group::General, false, true, "pt-BR");
        let root = node(&update, SETTINGS_ROOT_ID);
        assert_eq!(root.role(), Role::Window);
        assert_eq!(root.label(), Some("Configurações"));
        assert_eq!(root.language(), Some("pt-BR"));
        assert_eq!(update.tree.as_ref().unwrap().root, SETTINGS_ROOT_ID);
        assert_eq!(update.focus, SETTINGS_ROOT_ID);
    }

    #[test]
    fn the_sidebar_is_a_list_with_the_twelve_groups_and_one_selected() {
        let update = tree(Group::Terminal, false, true, "pt-BR");
        let list = node(&update, SETTINGS_GROUP_LIST_ID);
        assert_eq!(list.role(), Role::ListBox);
        let items: Vec<&Node> = list
            .children()
            .iter()
            .map(|id| node(&update, *id))
            .collect();
        let labels: Vec<&str> = items.iter().map(|n| n.label().unwrap()).collect();
        assert_eq!(
            labels,
            [
                "Geral",
                "Shell",
                "Perfis",
                "Acesso remoto",
                "Terminal",
                "Aparência",
                "Sessão",
                "Projeto",
                "Git",
                "Painéis",
                "Gerenciador de tarefas",
                "Atalhos"
            ]
        );
        assert!(items.iter().all(|n| n.role() == Role::ListBoxOption));
        let selected: Vec<&str> = items
            .iter()
            .filter(|n| n.is_selected() == Some(true))
            .map(|n| n.label().unwrap())
            .collect();
        assert_eq!(selected, ["Terminal"]);
    }

    #[test]
    fn the_panel_names_the_selected_group_and_holds_the_footer() {
        let update = tree(Group::Git, false, true, "pt-BR");
        let panel = node(&update, SETTINGS_PANEL_ID);
        assert_eq!(panel.role(), Role::TabPanel);
        assert!(panel.label().unwrap().ends_with("Git"));
        assert_eq!(panel.children(), [SETTINGS_FOOTER_ID]);
        let footer = node(&update, SETTINGS_FOOTER_ID);
        let labels: Vec<&str> = footer
            .children()
            .iter()
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(labels, ["Abrir arquivo no editor", "Descartar", "Salvar"]);
    }

    #[test]
    fn discard_and_save_are_disabled_without_pending_changes() {
        let disabled = |update: &TreeUpdate| -> Vec<bool> {
            node(update, SETTINGS_FOOTER_ID)
                .children()
                .iter()
                .map(|id| node(update, *id).is_disabled())
                .collect()
        };
        assert_eq!(
            disabled(&tree(Group::General, false, true, "pt-BR")),
            [false, true, true]
        );
        assert_eq!(
            disabled(&tree(Group::General, true, true, "pt-BR")),
            [false, false, false]
        );
    }

    #[test]
    fn window_buttons_exist_only_with_our_header() {
        let with = tree(Group::General, false, true, "pt-BR");
        let without = tree(Group::General, false, false, "pt-BR");
        let root_children =
            |update: &TreeUpdate| node(update, SETTINGS_ROOT_ID).children().to_vec();
        assert!(root_children(&with).contains(&SETTINGS_WINDOW_CLOSE_ID));
        assert!(!root_children(&without).contains(&SETTINGS_WINDOW_CLOSE_ID));
        assert_eq!(
            root_children(&with).len(),
            root_children(&without).len() + 3
        );
    }

    #[test]
    fn every_node_id_is_unique_and_inside_the_settings_block() {
        let update = tree(Group::General, true, true, "pt-BR");
        let mut ids: Vec<u64> = update.nodes.iter().map(|(id, _)| id.0).collect();
        assert!(ids.iter().all(|id| *id >= SETTINGS_ID_BASE));
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
        // Acima de todo bloco da janela de terminal.
        const { assert!(SETTINGS_ID_BASE > PANE_ID_BASE + 1_000 * 1_000) };
    }

    #[test]
    fn every_child_is_a_node_of_the_tree() {
        let update = tree(Group::General, true, true, "pt-BR");
        let ids: Vec<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
        for (_, node) in &update.nodes {
            for child in node.children() {
                assert!(ids.contains(child), "filho {child:?} fora da árvore");
            }
        }
    }

    /// Os perfis da lista como a árvore os projeta: cada um é uma opção de lista.
    fn profile_options(update: &TreeUpdate) -> Vec<&Node> {
        update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .filter(|node| node.role() == Role::ListBoxOption && !node.children().is_empty())
            .collect()
    }

    #[test]
    fn each_profile_row_stays_a_list_option_with_the_pencil_as_a_button_inside() {
        let rows = crate::settings::profile_list_rows_for_test();
        let update = tree_with_rows(Group::Profiles, false, true, "pt-BR", &rows);
        let options = profile_options(&update);
        assert_eq!(options.len(), 2, "one option per profile");
        for (option, (name, button)) in options.iter().zip([
            ("WSL Ubuntu", "Editar WSL Ubuntu"),
            ("prod-web-01", "Editar prod-web-01"),
        ]) {
            assert_eq!(option.label(), Some(name));
            assert_eq!(option.children().len(), 1, "the pencil, and only it");
            let pencil = node(&update, option.children()[0]);
            assert_eq!(pencil.role(), Role::Button);
            assert_eq!(pencil.label(), Some(button));
        }
    }

    #[test]
    fn the_chosen_profile_is_the_selected_option_and_the_pencil_is_not_selected() {
        let rows = crate::settings::profile_list_rows_for_test();
        let update = tree_with_rows(Group::Profiles, false, true, "pt-BR", &rows);
        let options = profile_options(&update);
        assert_eq!(
            options.iter().map(|o| o.is_selected()).collect::<Vec<_>>(),
            [Some(false), Some(true)]
        );
        let pencil = node(&update, options[1].children()[0]);
        assert_eq!(pencil.is_selected(), None);
    }

    #[test]
    fn the_pencil_name_follows_the_language() {
        let rows = crate::settings::profile_list_rows_for_test();
        let layout = layout_for_test(true);
        let refs: Vec<&RowView> = rows.iter().collect();
        let update = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::Profiles,
            false,
            &refs,
            None,
            None,
            None,
            &test_support::en_us(),
            "en-US",
        );
        let labels: Vec<&str> = profile_options(&update)
            .iter()
            .map(|option| node(&update, option.children()[0]).label().unwrap())
            .collect();
        assert_eq!(labels, ["Edit WSL Ubuntu", "Edit prod-web-01"]);
    }

    // ---- o pareamento e os aparelhos (ADR-0108 §1, §2)

    #[test]
    fn the_qr_is_a_copy_link_button_and_never_an_image() {
        let rows = crate::settings::remote_pairing_rows_for_test();
        let update = tree_with_rows(Group::RemoteAccess, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let copy = labelled(&nodes, "Copiar link de pareamento");
        assert_eq!(copy.role(), Role::Button);
        // The countdown is its description; no node reads like the link.
        assert_eq!(copy.description(), Some("Expira em 4:32"));
        assert!(
            update
                .nodes
                .iter()
                .all(|(_, node)| node.role() != Role::Image)
        );
        assert!(update.nodes.iter().all(|(_, node)| {
            [node.label(), node.description(), node.value()]
                .into_iter()
                .flatten()
                .all(|text| !text.contains("porecatu://"))
        }));
    }

    #[test]
    fn a_device_is_a_list_item_with_a_revoke_button_and_says_when_it_is_connected() {
        let rows = crate::settings::remote_pairing_rows_for_test();
        let update = tree_with_rows(Group::RemoteAccess, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let pixel = labelled(&nodes, "Pixel");
        assert_eq!(pixel.role(), Role::ListItem);
        assert!(
            pixel
                .description()
                .unwrap()
                .starts_with("Android · pareado em ")
        );
        assert!(pixel.description().unwrap().ends_with("conectado agora"));
        let revoke = node(&update, pixel.children()[0]);
        assert_eq!(revoke.role(), Role::Button);
        assert_eq!(revoke.label(), Some("Revogar Pixel"));

        // The other one is not connected: nothing says so.
        let ipad = labelled(&nodes, "iPad");
        assert!(!ipad.description().unwrap().contains("conectado agora"));
    }

    #[test]
    fn the_recreate_button_is_a_button_and_is_enabled_with_a_host() {
        let rows = crate::settings::remote_pairing_rows_for_test();
        let update = tree_with_rows(Group::RemoteAccess, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let recreate = labelled(&nodes, "Recriar identidade");
        assert_eq!(recreate.role(), Role::Button);
        assert!(!recreate.is_disabled());
    }

    #[test]
    fn only_a_profile_row_has_a_pencil() {
        let rows = crate::settings::profile_list_rows_for_test();
        let update = tree_with_rows(Group::Profiles, false, true, "pt-BR", &rows);
        let pencils = update
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == Role::Button
                    && node
                        .label()
                        .is_some_and(|label| label.starts_with("Editar "))
            })
            .count();
        assert_eq!(pencils, 2, "the buttons row and the options carry none");
    }

    #[test]
    fn a_language_switch_changes_the_labels_and_the_language() {
        let layout = layout_for_test(true);
        let en = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::General,
            false,
            &[],
            None,
            None,
            None,
            &test_support::en_us(),
            "en-US",
        );
        let root = node(&en, SETTINGS_ROOT_ID);
        assert_eq!(root.label(), Some("Settings"));
        assert_eq!(root.language(), Some("en-US"));
        assert_eq!(
            node(&en, settings_group_item_id(0)).label(),
            Some("General")
        );
    }

    // ---- linhas de opção

    fn row_nodes(update: &TreeUpdate) -> Vec<&Node> {
        node(update, SETTINGS_PANEL_ID)
            .children()
            .iter()
            .filter(|id| **id != SETTINGS_FOOTER_ID)
            .map(|id| node(update, *id))
            .collect()
    }

    fn labelled<'a>(nodes: &[&'a Node], label: &str) -> &'a Node {
        nodes
            .iter()
            .find(|node| node.label() == Some(label))
            .unwrap_or_else(|| panic!("{label}"))
    }

    #[test]
    fn each_option_row_becomes_a_node_with_the_role_of_its_control() {
        let rows = rows_for_test(Group::Terminal);
        let update = tree_with_rows(Group::Terminal, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        assert_eq!(nodes.len(), rows.len());
        // alternância, campo numérico, campo de texto, escolha.
        assert_eq!(labelled(&nodes, "Piscar").role(), Role::Switch);
        assert_eq!(labelled(&nodes, "Tamanho").role(), Role::SpinButton);
        assert_eq!(labelled(&nodes, "Família").role(), Role::TextInput);
        assert_eq!(labelled(&nodes, "Forma").role(), Role::ComboBox);
    }

    #[test]
    fn a_row_with_a_refused_value_is_announced_as_invalid() {
        let mut rows = rows_for_test(Group::Terminal);
        let size = rows
            .iter_mut()
            .find(|row| row.option == Some("font_size"))
            .unwrap();
        size.invalid = Some("Número inválido.".to_owned());
        let update = tree_with_rows(Group::Terminal, true, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        assert_eq!(
            labelled(&nodes, "Tamanho").invalid(),
            Some(accesskit::Invalid::True)
        );
        assert_eq!(labelled(&nodes, "Piscar").invalid(), None);
    }

    #[test]
    fn rows_expose_name_description_and_value() {
        let rows = rows_for_test(Group::Terminal);
        let update = tree_with_rows(Group::Terminal, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let size = labelled(&nodes, "Tamanho");
        assert_eq!(size.value(), Some("14"));
        assert_eq!(size.numeric_value(), Some(14.0));
        assert_eq!(
            size.description(),
            Some("Tamanho da fonte do terminal, em pixels lógicos.")
        );
        assert_eq!(
            labelled(&nodes, "Piscar").toggled(),
            Some(accesskit::Toggled::False)
        );
        assert_eq!(labelled(&nodes, "Forma").value(), Some("Bloco"));
    }

    #[test]
    fn a_class_c_option_announces_its_scope_in_the_description() {
        let rows = rows_for_test(Group::Shell);
        let update = tree_with_rows(Group::Shell, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let program = labelled(&nodes, "Programa");
        assert!(
            program
                .description()
                .unwrap()
                .ends_with("(vale em aba nova)")
        );
    }

    #[test]
    fn a_list_row_has_its_items_as_children() {
        let mut rows = rows_for_test(Group::Shell);
        let args = rows
            .iter_mut()
            .find(|row| row.option == Some("shell_args"))
            .unwrap();
        let item = |first: &str, second: &str, invalid: bool| ListItemView {
            first: first.to_owned(),
            second: second.to_owned(),
            invalid,
        };
        args.control = ControlView::List {
            items: vec![item("-l", "", false), item("-i", "", false)],
            two_fields: false,
            add_label: "Adicionar".to_owned(),
        };
        let update = tree_with_rows(Group::Shell, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let list = labelled(&nodes, "Argumentos");
        assert_eq!(list.role(), Role::List);
        let items: Vec<&str> = list
            .children()
            .iter()
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(items, ["-l", "-i"]);
    }

    #[test]
    fn an_env_item_is_read_as_name_equals_value_and_a_refused_one_is_invalid() {
        let mut rows = rows_for_test(Group::Shell);
        let env = rows
            .iter_mut()
            .find(|row| row.option == Some("shell_env"))
            .unwrap();
        env.control = ControlView::List {
            items: vec![
                ListItemView {
                    first: "EDITOR".to_owned(),
                    second: "vim".to_owned(),
                    invalid: false,
                },
                ListItemView {
                    first: String::new(),
                    second: "x".to_owned(),
                    invalid: true,
                },
            ],
            two_fields: true,
            add_label: "Adicionar".to_owned(),
        };
        let update = tree_with_rows(Group::Shell, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let list = nodes
            .iter()
            .find(|node| node.role() == Role::List && node.children().len() == 2)
            .expect("a lista de variáveis");
        let items: Vec<&Node> = list
            .children()
            .iter()
            .map(|id| node(&update, *id))
            .collect();
        assert_eq!(items[0].label(), Some("EDITOR=vim"));
        assert_eq!(items[0].invalid(), None);
        assert_eq!(items[1].invalid(), Some(accesskit::Invalid::True));
    }

    #[test]
    fn a_shortcut_row_has_its_chips_as_buttons_and_the_group_has_a_filter() {
        use crate::settings::{ChipTone, ChipView};
        let mut rows = rows_for_test(Group::Shell);
        let program = rows
            .iter_mut()
            .find(|row| row.option == Some("shell_program"))
            .unwrap();
        program.control = ControlView::Chips {
            chips: vec![
                ChipView {
                    text: "Ctrl+Shift+T".to_owned(),
                    width: 80.0,
                    tone: ChipTone::Normal,
                },
                ChipView {
                    text: "Ctrl+Shift+J".to_owned(),
                    width: 80.0,
                    tone: ChipTone::Normal,
                },
            ],
        };
        program.notice = Some("Já em uso por Renomear aba.".to_owned());
        let layout = layout_for_test(true);
        let refs: Vec<&RowView> = rows.iter().collect();
        let update = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::Shortcuts,
            false,
            &refs,
            Some("aba"),
            None,
            None,
            &test_support::pt_br(),
            "pt-BR",
        );
        let group = row_nodes(&update)
            .into_iter()
            .find(|node| node.role() == Role::Group && node.children().len() == 2)
            .expect("a linha de atalho");
        let chips: Vec<&str> = group
            .children()
            .iter()
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(chips, ["Ctrl+Shift+T", "Ctrl+Shift+J"]);
        assert!(
            group
                .description()
                .is_some_and(|text| text.contains("Já em uso por Renomear aba."))
        );
        let filter = node(&update, SETTINGS_FILTER_ID);
        assert_eq!(filter.role(), Role::SearchInput);
        assert_eq!(filter.value(), Some("aba"));
    }

    #[test]
    fn a_banner_is_an_alert_with_its_buttons_and_an_invalid_file_makes_the_rows_read_only() {
        use crate::settings::{BannerView, content_banner_for_test};
        let rows = rows_for_test(Group::Terminal);
        let layout = layout_for_test(true);
        let refs: Vec<&RowView> = rows.iter().collect();
        let banner: BannerView = content_banner_for_test(true);
        let update = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::Terminal,
            false,
            &refs,
            None,
            Some(&banner),
            None,
            &test_support::pt_br(),
            "pt-BR",
        );
        let alert = node(&update, SETTINGS_BANNER_ID);
        assert_eq!(alert.role(), Role::Alert);
        assert!(alert.label().is_some_and(|l| l.contains("inválido")));
        assert!(
            alert
                .description()
                .is_some_and(|d| d.starts_with("linha 1"))
        );
        let buttons: Vec<&str> = alert
            .children()
            .iter()
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(buttons, ["Abrir arquivo no editor"]);
        // Arquivo inválido: toda linha é somente leitura.
        let rows_only = |update: &TreeUpdate| -> Vec<bool> {
            row_nodes(update)
                .into_iter()
                .filter(|node| node.role() != Role::Alert)
                .map(|node| node.is_read_only())
                .collect()
        };
        let flags = rows_only(&update);
        assert!(!flags.is_empty());
        assert!(flags.iter().all(|read_only| *read_only));
        // Conflito não bloqueia: as linhas seguem editáveis.
        let conflict = content_banner_for_test(false);
        let update = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::Terminal,
            false,
            &refs,
            None,
            Some(&conflict),
            None,
            &test_support::pt_br(),
            "pt-BR",
        );
        assert!(rows_only(&update).iter().all(|read_only| !read_only));
    }

    /// ADR-0068 §10: a linha indisponível por dependência é um nó **desabilitado**
    /// que lê a nota do motivo junto da descrição; as outras linhas do grupo
    /// seguem habilitadas. (Com a config padrão não há imagem da janela, então as
    /// duas do acrílico nascem indisponíveis.)
    #[test]
    fn an_unavailable_row_is_a_disabled_node_that_reads_its_note() {
        let rows = rows_for_test(Group::Appearance);
        assert!(
            rows.iter()
                .any(|row| row.option == Some("acrylic_blur") && row.unavailable.is_some())
        );
        let layout = layout_for_test(true);
        let refs: Vec<&RowView> = rows.iter().collect();
        let update = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::Appearance,
            false,
            &refs,
            None,
            None,
            None,
            &test_support::pt_br(),
            "pt-BR",
        );
        let nodes = row_nodes(&update);
        let named = |label: &str| {
            nodes
                .iter()
                .find(|node| node.label() == Some(label))
                .unwrap_or_else(|| panic!("{label}"))
        };
        for label in ["Efeito acrílico", "Desfoque do acrílico"] {
            let node = named(label);
            assert!(node.is_disabled(), "{label}");
            assert!(
                node.description()
                    .is_some_and(|text| text.ends_with("Exige uma imagem de fundo da janela")),
                "{label}: {:?}",
                node.description()
            );
        }
        // Só elas: a tela não ficou desabilitada.
        let animations = named("Animações");
        assert!(!animations.is_disabled());
    }

    #[test]
    fn the_pending_dialog_adds_three_buttons_and_moves_the_focus_to_the_focused_one() {
        let layout = layout_for_test(true);
        let dialog = ConfirmDialog::settings_pending(&test_support::pt_br(), 2);
        let update = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::General,
            true,
            &[],
            None,
            None,
            Some(&dialog),
            &test_support::pt_br(),
            "pt-BR",
        );
        let node_of = |id: NodeId| node(&update, id);
        let dialog_node = node_of(DIALOG_ID);
        assert_eq!(dialog_node.role(), Role::Dialog);
        assert!(dialog_node.is_modal());
        let buttons: Vec<&str> = dialog_node
            .children()
            .iter()
            .map(|id| node_of(*id).label().unwrap())
            .collect();
        assert_eq!(
            buttons,
            ["Cancelar", "Descartar e fechar", "Salvar e fechar"]
        );
        assert_eq!(update.focus, DIALOG_CANCEL_ID, "foco inicial no cancelar");
        // Sem diálogo o foco é da janela.
        let without = build_settings_tree(
            &layout,
            &Group::ALL,
            Group::General,
            true,
            &[],
            None,
            None,
            None,
            &test_support::pt_br(),
            "pt-BR",
        );
        assert_eq!(without.focus, SETTINGS_ROOT_ID);
    }

    #[test]
    fn theme_rows_are_selectable_options_and_the_git_row_has_two_halves() {
        let rows = rows_for_test(Group::Appearance);
        let update = tree_with_rows(Group::Appearance, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let themes: Vec<&&Node> = nodes
            .iter()
            .filter(|node| node.role() == Role::ListBoxOption)
            .collect();
        assert!(themes.len() >= 2);
        assert_eq!(
            themes
                .iter()
                .filter(|node| node.is_selected() == Some(true))
                .count(),
            1
        );

        let rows = rows_for_test(Group::Git);
        let update = tree_with_rows(Group::Git, false, true, "pt-BR", &rows);
        let nodes = row_nodes(&update);
        let git = nodes[0];
        assert_eq!(git.role(), Role::Group);
        let roles: Vec<Role> = git
            .children()
            .iter()
            .map(|id| node(&update, *id).role())
            .collect();
        assert_eq!(roles, [Role::Switch, Role::SpinButton]);
    }

    #[test]
    fn row_ids_stay_unique_across_every_group() {
        for group in Group::ALL {
            let rows = rows_for_test(group);
            let update = tree_with_rows(group, true, true, "pt-BR", &rows);
            let mut ids: Vec<u64> = update.nodes.iter().map(|(id, _)| id.0).collect();
            let total = ids.len();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), total, "{group:?}");
            let known: Vec<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
            for (_, node) in &update.nodes {
                for child in node.children() {
                    assert!(known.contains(child), "{group:?}: filho {child:?} fora");
                }
            }
        }
    }
}

#[cfg(test)]
mod profile_editor_tree_tests {
    use super::*;
    use crate::messages::test_support;
    use crate::settings::{profile_editor_layout_for_test, profile_editor_rows_for_test};

    fn tree(
        with_header: bool,
        rows: &[RowView],
        focused: Option<EditorFocus>,
        catalog: &Catalog,
    ) -> TreeUpdate {
        build_profile_editor_tree(
            &profile_editor_layout_for_test(with_header),
            "Editar perfil — prod",
            rows,
            &[(EditorButton::Cancel, true), (EditorButton::Ok, true)],
            focused,
            catalog,
            "pt-BR",
        )
    }

    fn node(update: &TreeUpdate, id: NodeId) -> &Node {
        &update
            .nodes
            .iter()
            .find(|(n, _)| *n == id)
            .expect("nó ausente")
            .1
    }

    fn pt() -> Catalog {
        test_support::pt_br()
    }

    #[test]
    fn the_root_is_a_window_titled_after_the_profile() {
        let update = tree(true, &[], None, &pt());
        let root = node(&update, PROFILE_EDITOR_ROOT_ID);
        assert_eq!(root.role(), Role::Window);
        assert_eq!(root.label(), Some("Editar perfil — prod"));
        assert_eq!(root.language(), Some("pt-BR"));
        assert_eq!(update.tree.as_ref().unwrap().root, PROFILE_EDITOR_ROOT_ID);
        assert_eq!(update.focus, PROFILE_EDITOR_ROOT_ID);
    }

    #[test]
    fn the_footer_has_cancel_then_ok_and_the_focused_one_takes_the_focus() {
        let update = tree(
            true,
            &[],
            Some(EditorFocus::Button(EditorButton::Ok)),
            &pt(),
        );
        let footer = node(&update, PROFILE_EDITOR_FOOTER_ID);
        let labels: Vec<&str> = footer
            .children()
            .iter()
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(labels, ["Cancelar", "OK"]);
        assert_eq!(update.focus, profile_editor_button_id(EditorButton::Ok));
    }

    #[test]
    fn the_only_window_button_is_close_and_only_with_our_header() {
        let with = tree(true, &[], None, &pt());
        let without = tree(false, &[], None, &pt());
        let children =
            |update: &TreeUpdate| node(update, PROFILE_EDITOR_ROOT_ID).children().to_vec();
        assert!(children(&with).contains(&PROFILE_EDITOR_WINDOW_CLOSE_ID));
        assert!(!children(&without).contains(&PROFILE_EDITOR_WINDOW_CLOSE_ID));
        // Fechar, o formulário e o rodapé: nenhum minimizar nem maximizar.
        assert_eq!(children(&with).len(), 3);
        assert_eq!(children(&without).len(), 2);
    }

    #[test]
    fn the_forget_buttons_come_first_and_a_missing_secret_makes_one_disabled() {
        let footer = [
            (EditorButton::ForgetPassword, true),
            (EditorButton::ForgetPassphrase, false),
            (EditorButton::Cancel, true),
            (EditorButton::Ok, true),
        ];
        let update = build_profile_editor_tree(
            &profile_editor_layout_for_test(true),
            "Editar perfil — prod",
            &[],
            &footer,
            None,
            &pt(),
            "pt-BR",
        );
        let group = node(&update, PROFILE_EDITOR_FOOTER_ID);
        let buttons: Vec<(&str, bool)> = group
            .children()
            .iter()
            .map(|id| {
                let button = node(&update, *id);
                (button.label().unwrap(), button.is_disabled())
            })
            .collect();
        assert_eq!(
            buttons,
            [
                ("Esquecer senha", false),
                ("Esquecer passphrase", true),
                ("Cancelar", false),
                ("OK", false),
            ]
        );
    }

    #[test]
    fn a_language_switch_changes_the_button_labels() {
        let update = tree(true, &[], None, &test_support::en_us());
        let footer = node(&update, PROFILE_EDITOR_FOOTER_ID);
        let labels: Vec<&str> = footer
            .children()
            .iter()
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(labels, ["Cancel", "OK"]);
    }

    #[test]
    fn every_field_is_tied_to_the_label_above_it() {
        let rows = profile_editor_rows_for_test(true, false);
        let update = tree(true, &rows, None, &pt());
        for (index, row) in rows.iter().enumerate() {
            let label = node(&update, profile_editor_label_id(index));
            assert_eq!(label.role(), Role::Label);
            assert_eq!(label.label(), Some(row.name.as_str()), "row {index}");
            let control = node(&update, profile_editor_row_id(index));
            assert_eq!(
                control.labelled_by(),
                [profile_editor_label_id(index)],
                "{} must be labelled by its label",
                row.name
            );
        }
    }

    #[test]
    fn the_form_rows_come_in_the_order_the_form_shows_them() {
        let rows = profile_editor_rows_for_test(true, false);
        let update = tree(true, &rows, None, &pt());
        let form = node(&update, PROFILE_EDITOR_FORM_ID);
        let labels: Vec<&str> = form
            .children()
            .iter()
            .filter(|id| node(&update, **id).role() == Role::Label)
            .map(|id| node(&update, *id).label().unwrap())
            .collect();
        assert_eq!(
            labels,
            [
                "Nome",
                "Identificador",
                "Badge",
                "Host",
                "Porta",
                "Usuário",
                "Autenticação",
                "Arquivo da chave"
            ]
        );
    }

    #[test]
    fn the_roles_are_the_ones_the_settings_screen_gives_the_same_controls() {
        let rows = profile_editor_rows_for_test(true, false);
        let update = tree(true, &rows, None, &pt());
        let role_of = |name: &str| {
            let index = rows.iter().position(|row| row.name == name).unwrap();
            node(&update, profile_editor_row_id(index)).role()
        };
        assert_eq!(role_of("Nome"), Role::TextInput);
        assert_eq!(role_of("Host"), Role::TextInput);
        assert_eq!(role_of("Porta"), Role::SpinButton);
        assert_eq!(role_of("Autenticação"), Role::ComboBox);
        let local = profile_editor_rows_for_test(false, false);
        let update = tree(true, &local, None, &pt());
        let args = local
            .iter()
            .position(|row| row.name == "Argumentos")
            .unwrap();
        assert_eq!(
            node(&update, profile_editor_row_id(args)).role(),
            Role::List
        );
    }

    #[test]
    fn a_refused_field_is_invalid_and_its_reason_is_the_description() {
        let rows = profile_editor_rows_for_test(true, true);
        let update = tree(true, &rows, None, &pt());
        let refused: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.invalid.is_some())
            .map(|(index, _)| index)
            .collect();
        assert_eq!(refused.len(), 1, "the fixture refuses exactly one field");
        let index = refused[0];
        let control = node(&update, profile_editor_row_id(index));
        assert_eq!(control.description(), rows[index].invalid.as_deref());
        assert_eq!(control.invalid(), Some(accesskit::Invalid::True));
        // E nenhum dos outros leva descrição nem marca de inválido.
        for (other, _) in rows.iter().enumerate().filter(|(i, _)| *i != index) {
            let control = node(&update, profile_editor_row_id(other));
            assert_eq!(control.description(), None, "row {other}");
            assert_eq!(control.invalid(), None, "row {other}");
        }
    }

    #[test]
    fn the_focused_row_takes_the_accessibility_focus() {
        let rows = profile_editor_rows_for_test(true, false);
        let update = tree(true, &rows, Some(EditorFocus::Row(2)), &pt());
        assert_eq!(update.focus, profile_editor_row_id(2));
        // Uma linha que não existe não deixa o foco solto.
        let update = tree(true, &rows, Some(EditorFocus::Row(99)), &pt());
        assert_eq!(update.focus, PROFILE_EDITOR_ROOT_ID);
    }

    #[test]
    fn every_node_id_is_unique_and_inside_the_editor_block() {
        let rows = profile_editor_rows_for_test(false, true);
        let update = tree(
            true,
            &rows,
            Some(EditorFocus::Button(EditorButton::Cancel)),
            &pt(),
        );
        let mut ids: Vec<u64> = update.nodes.iter().map(|(id, _)| id.0).collect();
        assert!(ids.iter().all(|id| *id >= PROFILE_EDITOR_ID_BASE));
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
        // Acima do bloco da tela de configurações, inclusive das linhas dela.
        const { assert!(PROFILE_EDITOR_ID_BASE > SETTINGS_ROW_BASE + 1_000 * SETTINGS_ROW_STRIDE) };
        let known: Vec<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();
        for (_, node) in &update.nodes {
            for child in node.children() {
                assert!(known.contains(child), "filho {child:?} fora da árvore");
            }
        }
    }

    /// PRD-022 RF-22.21: the popover of destinations is a menu with one item
    /// per window (title and count) and "Nova janela" last, focus on the
    /// highlighted one.
    #[test]
    fn the_move_to_window_popover_is_a_menu_of_windows_and_new_window() {
        use crate::move_to_window::WindowRow;
        let mut popover = MoveToWindowPopover::new(
            (0.0, 0.0),
            vec![
                WindowRow {
                    window: 1u8,
                    title: "vim".to_owned(),
                    tab_count: 2,
                },
                WindowRow {
                    window: 2u8,
                    title: "zsh".to_owned(),
                    tab_count: 1,
                },
            ],
        );
        popover.set_highlight(1);
        let catalog = crate::messages::test_support::pt_br();
        let mut nodes = Vec::new();
        let mut root_children = Vec::new();
        let focus = build_move_to_window(&popover, &catalog, &mut nodes, &mut root_children);

        let find = |id: NodeId| &nodes.iter().find(|(n, _)| *n == id).unwrap().1;
        assert_eq!(find(MENU_ID).role(), Role::Menu);
        assert_eq!(find(MENU_ID).children().len(), 3);
        assert_eq!(find(move_target_id(0)).role(), Role::MenuItem);
        assert_eq!(find(move_target_id(0)).label(), Some("vim, 2 abas"));
        assert_eq!(find(move_target_id(1)).label(), Some("zsh, 1 aba"));
        assert_eq!(find(move_target_id(2)).label(), Some("Nova janela"));
        assert_eq!(focus, move_target_id(1));
        assert_eq!(root_children, [MENU_ID]);
    }
}
