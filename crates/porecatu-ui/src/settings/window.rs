// SPDX-License-Identifier: GPL-3.0-or-later

//! `SettingsWindow`: a janela do SO da tela de configurações (ADR-0059 §1).
//! Guarda a própria `WindowSurface` -- o `GpuContext` e o atlas de glyphs são
//! os do processo, como para toda janela (ADR-0015) --, a geometria, o estado
//! de ponteiro e de teclado, o rascunho das alterações e o conteúdo medido do
//! grupo em vista; o desenho sai pela mesma pipeline de camadas das janelas de
//! terminal (ADR-0018), só que sem workspace do outro lado.
//!
//! Fora do macOS a janela não tem decoração nativa (ADR-0027): o cabeçalho
//! carrega o título, a drag region e os três botões de janela, com a mesma
//! geometria e o mesmo `resize_direction_at` da barra de abas. No macOS a
//! decoração é nativa e esta janela só desenha guia e painel.
//!
//! **A janela só produz edições.** Alterar um controle muda o rascunho
//! (`Draft`); gravar é do Salvar, que devolve `Press::Save` a quem possui a
//! janela -- ela não sabe onde o arquivo está, nem tem canal de avisos. Nada é
//! aplicado ao `Config` daqui: a recarga a quente é quem aplica (ADR-0058 §6).
//!
//! **Medir texto é caro.** O conteúdo do painel (texto cortado, larguras de
//! botão e de segmento) é medido por `content::build` uma vez e guardado; só
//! volta a ser medido quando a chave muda -- grupo, largura do painel, idioma,
//! config, ou uma mudança no rascunho. Nenhum caminho de pintura ou de hit-test
//! mede texto, salvo o do campo que está recebendo teclas.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use porecatu_config::{Config, Edit, EditValue};
use porecatu_core::Action;
use porecatu_locale::Catalog;
use porecatu_render::{
    Frame, GpuContext, Layer, Primitive, Quad, Rect, TextMeasurer, TextRun, WindowSurface, icon,
};
use porecatu_term::Modifiers;
use winit::dpi::PhysicalPosition;
use winit::event::{KeyEvent, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowId};

use super::catalog::{self, Control, OptionDef};
use super::choice_list::{self, ChoiceItem, ChoiceLayout, ChoiceList};
use super::content::{
    self, Accessory, Block, ChipTone, Content, ContentKey, ControlView, ProfileTarget,
    RemoteTarget, RowView, ShortcutsView, ViewExtras, choice_label,
};
use super::draft::Draft;
use super::editor_modal;
use super::field_edit::{EditPart, Editing, MenuField, field_menu_target_alive};
use super::file_state::{Banner, Disk, Effect, FileState};
use super::import_list::ImportList;
use super::interact;
use super::layout::{
    self, BannerButton, BlockGeometry, ControlPart, Focus, FooterButton, Hit, Layout, Metrics,
    banner_geometry, focus_order_with_banner, footer_buttons, group_items, hit_test, next_focus,
};
use super::paint;
use super::profile_editor::ProfileEditor;
use super::profile_window::ProfileEditorWindow;
use super::profiles_draft::{Forget, ProfilesDraft};
use super::remote_access::{QrView, RemoteAccessView, RemoteToken, TokenWrite};
use super::remote_pairing::{
    DeviceRow, PairingPanel, RemoteRequest, dialog_request, host_present, platform_text,
};
use super::save::Saved;
use super::shortcuts::{Capturing, Conflict, Shortcuts};
use super::{Group, HEADER_GAP_PX, TITLE_SIZE_PX};

/// O badge de um perfil local novo: um dado (o mesmo `SH` que o menu de perfis
/// usa para um shell sem badge), não uma frase.
const NEW_LOCAL_BADGE: &str = "SH";
/// Aponta o "Importar" para outro arquivo no lugar do `~/.ssh/config`: é como
/// a verificação ao vivo usa um arquivo de prova sem tocar no do usuário.
const SSH_CONFIG_ENV: &str = "PORECATU_SSH_CONFIG";

/// O cofre esquece o que a exclusão de um perfil pediu (ADR-0073 §4). Esquecer o
/// que não existe não é erro, e uma falha do cofre não desfaz a gravação do
/// arquivo, que já aconteceu.
pub(super) fn forget_in_vault(target: &Forget) {
    match target {
        Forget::Password(destination) => {
            let _ = porecatu_term::forget_password(destination);
        }
        Forget::Passphrase(path) => {
            let _ = porecatu_term::forget_passphrase(path);
        }
    }
}
use super::content::BODY_FONT;
use crate::clipboard::SystemClipboard;
use crate::dialog::{ConfirmDialog, DialogAction, DialogButton};
use crate::field_clipboard::edit_field_key;
use crate::field_menu::{
    FIELD_MENU_ITEM_COUNT, FieldContextMenu, FieldMenuAction, FieldMenuItem, FieldMenuKey,
    field_menu_key,
};
use crate::input::modifiers_from;
use crate::keymap::{Capture, Chord, Platform};
use crate::masked_field::MaskedKey;
use crate::messages::msg;
use crate::palette::{ResolvedPalette, ResolvedTermPalette};
use crate::remote::RemoteStatus;
use crate::tab_bar::{self, TabBarStyle, WindowButtonHit};
use crate::tooltip::{Hover, HoverKey};
use crate::{
    DOUBLE_CLICK_THRESHOLD, access, bar_height, chrome, is_macos, language, overlay, titlebar,
};

/// O que a janela de configurações lê do processo, por chamada: o estilo da
/// barra (que ela reaproveita para o cabeçalho) e o `Config` em vigor.
#[derive(Clone, Copy)]
pub(crate) struct Env<'a> {
    pub style: &'a TabBarStyle,
    pub config: &'a Config,
}

/// O que um clique ou uma tecla pede a quem possui a janela. A janela não se
/// fecha, não abre arquivo nem grava sozinha: quem a guarda (`App`) é quem
/// sabe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    Nothing,
    /// Pedido de fechar sem nada pendente: o botão de fechar do cabeçalho, o
    /// gesto do sistema ou `Esc`. Com pendências a janela abre o diálogo de
    /// três saídas (RF-16.4) e responde por [`Press::Answer`].
    Close,
    /// A resposta do diálogo de pendências.
    Answer(DialogAnswer),
    /// "Abrir arquivo no editor" (RF-16.14).
    OpenFile,
    /// Salvar, pelo botão ou por `Ctrl+S`/`Cmd+S` (RF-16.14). Só sai com
    /// pendência e nenhuma recusada; as edições estão em
    /// [`SettingsWindow::edits`].
    Save,
    /// O botão de minimizar do cabeçalho. Quem minimiza é `App`: no
    /// Windows esta janela é possuída pela de terminal (ADR-0064) e some
    /// junto com ela, que é o que tem botão na barra de tarefas para voltar.
    Minimize,
}

/// O alvo que um press esquerdo armou (ADR-0081). Dois press-release só
/// disparam se o release cai no mesmo alvo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Armed {
    /// Um botão, item ou controle do painel, da guia, do rodapé ou da faixa.
    Hit(Hit),
    /// Um botão do diálogo de pendências ou de excluir perfil.
    DialogButton(DialogButton),
    /// A caixa de marcar do diálogo de excluir perfil.
    DialogCheckbox,
    /// O item `n` da lista aberta de um botão de escolha.
    ChoiceItem(usize),
    /// O item `n` do menu de clique direito de um campo (ADR-0115 §7).
    FieldMenuItem(usize),
}

/// O que o usuário respondeu ao diálogo de pendências (RF-16.4). Cancelar
/// vale também para fechar a janela do sistema durante o diálogo, e para
/// "Salvar e fechar" com um valor recusado -- a tela volta para o usuário
/// corrigi-lo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogAnswer {
    Cancel,
    /// O rascunho já foi descartado; quem recebe conclui o fechamento.
    Discard,
    /// As edições estão em [`SettingsWindow::edits`]; quem recebe grava e,
    /// se deu certo, conclui o fechamento.
    Save,
}

/// O que o Salvar grava e sobre o quê.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavePlan {
    /// O texto que a tela viu do arquivo; `None` se ele não existia, e aí o
    /// Salvar parte do exemplo embutido (RF-16.21).
    pub base: Option<String>,
    pub edits: Vec<Edit>,
}

pub(crate) struct SettingsWindow {
    window: Arc<Window>,
    surface: WindowSurface,
    /// Pixels físicos por pixel lógico. Tudo aqui trabalha em lógico; só
    /// `WindowSurface` converte para físico (ADR-0018).
    scale: f32,
    logical_width: f32,
    logical_height: f32,
    /// Quadros que ainda faltam redesenhar sem que nada tenha mudado: o
    /// primeiro present de uma surface recém-criada não chega à tela no
    /// Windows (janela preta até a primeira interação), o segundo chega.
    settle_frames: u8,
    /// Última posição do cursor, em pixels físicos -- `winit` só a entrega em
    /// `CursorMoved`, não em `MouseInput`.
    cursor_position: (f64, f64),
    /// Botão de janela sob o cursor, para o hover.
    hovered_button: Option<WindowButtonHit>,
    /// Instante do último clique na drag region, para o duplo clique que
    /// maximiza/restaura -- o mesmo padrão de `WindowState::
    /// last_titlebar_click`.
    last_titlebar_click: Option<Instant>,
    /// O mesmo `Arc<Catalog>` do processo (`App::catalog`); a troca de idioma
    /// o substitui aqui junto com as janelas de terminal.
    catalog: Arc<Catalog>,
    /// Adaptador de acessibilidade (ADR-0043 §1, ADR-0059 §5): um por janela,
    /// criado antes de ela ficar visível. Sem leitor de tela conectado, a
    /// árvore nem é montada (`update_if_active`).
    access_adapter: accesskit_winit::Adapter,
    /// O grupo escolhido na guia (RF-16.7). Começa no último escolhido na
    /// execução, que `App` guarda (RF-16.9).
    selected_group: Group,
    focus: Focus,
    /// Rolagem vertical do painel, em pixels lógicos de conteúdo.
    scroll: f32,
    /// Modificadores do teclado: `Shift+Tab`, `Ctrl+S`, e os do campo de
    /// texto.
    modifiers: Modifiers,
    /// O alvo sob o cursor: realce de item e de botão.
    hovered: Option<Hit>,
    /// Tooltip da descrição cortada e do botão de restaurar (ADR-0019,
    /// ADR-0060 §2).
    hover: Hover,
    /// O conteúdo medido do grupo em vista; refeito quando a chave muda.
    content: Option<Content>,
    /// Sobe a cada troca de catálogo, a cada recarga de config e a cada
    /// mudança no rascunho, e invalida o conteúdo guardado.
    generation: u64,
    /// O que o usuário mudou e ainda não gravou (RF-16.15).
    draft: Draft,
    /// O campo que está recebendo teclas, se algum.
    editing: Option<Editing>,
    /// O botão do mouse segue apertado dentro de um campo em edição: o
    /// arraste seleciona texto (ADR-0035).
    dragging_field: bool,
    /// Botão de janela (ADR-0027) sob o press esquerdo: o press só arma, e
    /// o release sobre o mesmo botão é que dispara
    /// (`tab_bar::window_button_release`).
    pressed_window_button: Option<WindowButtonHit>,
    /// O botão ou item do painel sob o press esquerdo (ADR-0081): o press só
    /// arma, e o release sobre o mesmo alvo é que age.
    armed: Option<Armed>,
    /// A lista de um botão de escolha, aberta.
    choice: Option<ChoiceList>,
    /// O menu de clique direito de um campo de texto (ADR-0115 §7), aberto.
    /// O alvo é só um nome ([`MenuField`]): cada uso o resolve de novo no
    /// estado vivo, e o menu cai com o campo (`drop_stale_field_menu`).
    field_menu: Option<FieldContextMenu<MenuField>>,
    /// Onde procurar arquivos de idioma, para a lista do idioma.
    locale_dirs: Vec<PathBuf>,
    /// O tema que `theme.cycle` pôs na sessão, se pôs: não é pendência, só a
    /// linha abaixo da lista de temas (RF-16.25).
    session_theme: Option<String>,
    /// O diálogo de pendências, aberto ao fechar com alterações (RF-16.4).
    /// Modal: enquanto existe, só ele recebe ponteiro e teclado.
    dialog: Option<ConfirmDialog>,
    /// O grupo Atalhos: a tabela da plataforma em edição (RF-16.31).
    shortcuts: Shortcuts,
    /// O grupo Perfis: a lista e o formulário em edição (ADR-0075 §6).
    profiles: ProfilesDraft,
    /// "Importar do ~/.ssh/config" está aberto: o que o leitor achou e o que
    /// está marcado (ADR-0075 §7). Ocupa o lugar do formulário.
    import: Option<ImportList>,
    /// O texto do filtro do grupo Atalhos (RF-16.28); vale a cada tecla e
    /// vive enquanto a janela vive.
    filter: String,
    /// A captura de atalho em curso, se alguma (RF-16.29).
    capturing: Option<Capturing>,
    /// O que a tela sabe do arquivo: a base do Salvar e a faixa (RF-16.21 a
    /// RF-16.23).
    file: FileState,
    /// O arquivo de configuração em uso (`App::config_path`): a base de um
    /// caminho relativo da imagem de fundo, para a nota de "não encontrado"
    /// (RF-17.21).
    config_path: Option<PathBuf>,
    /// O editor de perfil, janela filha e modal desta (ADR-0080 §1). Campo
    /// **daqui**, não de `App`: ele não tem sentido sem a tela e cai com ela.
    profile_editor: Option<ProfileEditorWindow>,
    /// ADR-0110: the mask over this screen while the profile editor blocks it.
    modal_mask: crate::modal_mask::ModalMask,
    /// The arrow is already showing over this screen while the profile editor
    /// blocks it (see `show_blocked_cursor`).
    blocked_cursor_shown: bool,
    /// Um editor que a tela pediu e `App` ainda não abriu: criar a janela do SO
    /// precisa do `event_loop` e do `GpuContext`, que a tela não tem.
    editor_request: Option<ProfileEditor>,
    /// O último clique simples numa linha de perfil, para o duplo clique que abre
    /// o editor: a linha (o índice na lista) e o instante.
    last_profile_click: Option<(usize, Instant)>,
    /// O token do relay (ADR-0108 §1): o campo mascarado, a pendência e o que o
    /// cofre guarda. Fora do rascunho de opções -- ele não vai para o arquivo.
    token: RemoteToken,
    /// O estado do relay, como `App` o lê (a linha "Estado" do grupo "Acesso
    /// remoto"): `App` o repassa a cada mudança.
    remote_status: RemoteStatus,
    /// O pareamento e a lista de aparelhos (ADR-0108 §1 a §3): o QR, o pedido que
    /// espera a resposta e o que a tela pede ao host. `App` repassa o que o host
    /// diz e atende o que a tela pede.
    pairing: PairingPanel,
}

impl SettingsWindow {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        window: Arc<Window>,
        surface: WindowSurface,
        scale: f32,
        catalog: Arc<Catalog>,
        access_adapter: accesskit_winit::Adapter,
        initial_group: Group,
        config: &Config,
        locale_dirs: Vec<PathBuf>,
        config_path: Option<PathBuf>,
        disk: &Disk,
        remote_status: RemoteStatus,
    ) -> Self {
        let size = window.inner_size();
        Self {
            window,
            surface,
            scale,
            logical_width: size.width as f32 / scale,
            logical_height: size.height as f32 / scale,
            settle_frames: 1,
            cursor_position: (0.0, 0.0),
            hovered_button: None,
            last_titlebar_click: None,
            catalog,
            access_adapter,
            selected_group: initial_group,
            focus: Focus::Sidebar,
            scroll: 0.0,
            modifiers: Modifiers::NONE,
            hovered: None,
            hover: Hover::default(),
            content: None,
            generation: 0,
            draft: Draft::new(config),
            editing: None,
            dragging_field: false,
            pressed_window_button: None,
            armed: None,
            choice: None,
            field_menu: None,
            locale_dirs,
            session_theme: None,
            dialog: None,
            shortcuts: Shortcuts::new(config, Platform::current()),
            profiles: ProfilesDraft::new(&config.profiles.list),
            import: None,
            filter: String::new(),
            capturing: None,
            file: FileState::new(disk),
            config_path,
            profile_editor: None,
            modal_mask: crate::modal_mask::ModalMask::default(),
            blocked_cursor_shown: false,
            editor_request: None,
            last_profile_click: None,
            token: {
                let mut token = RemoteToken::new();
                if initial_group == Group::RemoteAccess {
                    token.want_probe();
                }
                token
            },
            remote_status,
            pairing: PairingPanel::new(),
        }
    }

    // ---- o editor de perfil (ADR-0080)

    pub(crate) fn window(&self) -> &Window {
        &self.window
    }

    /// O id da janela do editor, se ele existe: o roteamento do topo de
    /// `window_event` o testa antes do da tela.
    pub(crate) fn profile_editor_id(&self) -> Option<WindowId> {
        self.profile_editor
            .as_ref()
            .map(|editor| editor.window_id())
    }

    /// A janela do editor, se ele existe, só para ler a geometria dela (o
    /// arraste entre janelas, ADR-0091 §4).
    pub(crate) fn profile_editor_window(&self) -> Option<&Window> {
        self.profile_editor
            .as_ref()
            .map(ProfileEditorWindow::window)
    }

    /// Dá a `f` a janela do editor e o rascunho de perfis **só para leitura**:
    /// o editor edita a cópia, e do rascunho lê os `id` que ela não pode repetir
    /// e a validação de OK. É um empréstimo dividido de dois campos da tela, que
    /// duas chamadas de método não conseguiriam.
    pub(crate) fn with_profile_editor<R>(
        &mut self,
        f: impl FnOnce(&mut ProfileEditorWindow, &ProfilesDraft) -> R,
    ) -> Option<R> {
        let editor = self.profile_editor.as_mut()?;
        Some(f(editor, &self.profiles))
    }

    /// O editor que a tela pediu e ainda não tem janela, uma vez só.
    pub(crate) fn take_editor_request(&mut self) -> Option<ProfileEditor> {
        self.editor_request.take()
    }

    /// Pede o editor do perfil `item` do rascunho: o lápis, o duplo clique e o
    /// `Enter` (ADR-0080 §7). Com um já aberto, o traz para a frente em vez de
    /// abrir outro (§1: no máximo um).
    fn request_profile_editor(&mut self, item: usize) {
        if let Some(editor) = &self.profile_editor {
            editor.bring_to_front();
            return;
        }
        self.editor_request = self.profiles.open_editor(item);
    }

    /// A janela do editor, já criada por `App`. A tela fica desabilitada
    /// enquanto ele existe (§2); as de terminal já estão, pela própria tela.
    pub(crate) fn attach_profile_editor(&mut self, editor: ProfileEditorWindow) {
        self.set_enabled(false);
        self.profile_editor = Some(editor);
        // The pointer may rest on the screen with the icon of what it clicked
        // (the pencil, a text field): no move comes to replace it.
        self.blocked_cursor_shown = false;
        self.show_blocked_cursor();
        self.hovered = None;
        self.hover.dismiss();
        self.window.request_redraw();
    }

    /// Fecha o editor **descartando** a cópia: Cancelar, `Esc`, o botão de
    /// fechar, e a tela que fecha por baixo dele. A tela é reabilitada **antes**
    /// de a janela do editor ser destruída: com a dona desabilitada, o Windows
    /// passaria o foco a outro programa (ADR-0064 §2).
    pub(crate) fn close_profile_editor(&mut self) {
        self.set_enabled(true);
        self.profile_editor = None;
        self.blocked_cursor_shown = false;
        self.editor_request = None;
        self.window.request_redraw();
    }

    /// ADR-0110: moves the mask toward "blocked by the profile editor" before
    /// the paint, which draws it.
    pub(crate) fn advance_modal_mask(&mut self, now: Instant, fade: std::time::Duration) {
        self.modal_mask
            .advance(self.profile_editor.is_some(), now, fade);
    }

    /// The mask's fade is running: the screen chains the next frame.
    pub(crate) fn modal_mask_fading(&self) -> bool {
        self.modal_mask.is_fading()
    }

    /// OK (§6): valida a cópia contra o rascunho com ela no lugar. Sem problema,
    /// ela vira pendência da tela -- nada vai ao disco -- e o editor fecha; com
    /// problema, o editor não fecha e guarda os campos.
    pub(crate) fn confirm_profile_editor(&mut self) {
        let Some(window) = &self.profile_editor else {
            return;
        };
        match self.profiles.apply_editor(window.editor()) {
            Ok(_) => {
                self.import = None;
                self.close_profile_editor();
                self.invalidate();
            }
            Err(problems) => {
                if let Some(window) = &mut self.profile_editor {
                    window.refuse(&problems);
                }
            }
        }
    }

    /// Modalidade do SO, onde há: a tela desabilitada enquanto o editor existe.
    /// Nas outras plataformas a modalidade é lógica (`editor_modal::gate`).
    ///
    /// No X11 não há "desabilitar", mas a tela deixa de ser alvo do ponteiro
    /// (região de entrada vazia): o clique atravessa para a janela de terminal
    /// de baixo, que o descarta. Só descartar na tela não bastava: o
    /// gerenciador, ao ver o clique, focava e **subia** a tela por cima do
    /// editor (as duas flutuam no i3), e o editor só reaparecia quando o app
    /// lhe devolvia o foco -- o pisca. No Wayland a modalidade é do
    /// compositor (`xdg_dialog_v1`, ADR-0125), e a região vazia só entra sob
    /// um compositor de mosaico (sway, Hyprland...), que ignora o `set_modal`
    /// e sobe a tela clicada por cima do editor (`editor_modal::screen_drops_pointer`).
    fn set_enabled(&self, enabled: bool) {
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            self.window.set_enable(enabled);
        }
        #[cfg(not(windows))]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(handle) = self.window.window_handle()
                && editor_modal::screen_drops_pointer(
                    matches!(
                        handle.as_raw(),
                        RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
                    ),
                    matches!(handle.as_raw(), RawWindowHandle::Wayland(_)),
                    crate::tiling_wm::is_tiling(),
                )
            {
                // Falhar não é grave: o portão lógico segue valendo.
                let _ = self.window.set_cursor_hittest(enabled);
            }
        }
    }

    /// Descarta o evento de entrada se o editor está aberto (§2). `true` quando
    /// descartou; um clique, antes, traz o editor para a frente.
    fn discards(&mut self, input: editor_modal::Input) -> bool {
        match editor_modal::gate(self.profile_editor.is_some(), input) {
            editor_modal::Gate::Pass => false,
            editor_modal::Gate::Discard {
                bring_editor_to_front,
                show_arrow,
            } => {
                if bring_editor_to_front && let Some(editor) = &self.profile_editor {
                    editor.bring_to_front();
                }
                if show_arrow {
                    self.show_blocked_cursor();
                }
                true
            }
        }
    }

    /// The arrow over the screen while the profile editor blocks it, set once
    /// (`blocked_cursor_shown`) and not on every pointer move: the screen
    /// discards the move, so nothing else would replace the pointer it had.
    fn show_blocked_cursor(&mut self) {
        if !self.blocked_cursor_shown {
            self.blocked_cursor_shown = true;
            self.window.set_cursor(CursorIcon::Default);
        }
    }

    /// Fechar a tela fecha antes o editor aberto, como Cancelar (§6).
    fn close_editor_before(&mut self, reason: editor_modal::CloseReason) {
        if editor_modal::closes_editor_first(self.profile_editor.is_some(), reason) {
            self.close_profile_editor();
        }
    }

    pub(crate) fn window_id(&self) -> WindowId {
        self.window.id()
    }

    /// O grupo escolhido, que `App` lembra até o fim da execução (RF-16.9).
    pub(crate) fn selected_group(&self) -> Group {
        self.selected_group
    }

    /// ADR-0043 §1: o adaptador precisa ver todo `WindowEvent` da janela,
    /// antes de ele ser tratado.
    pub(crate) fn process_access_event(&mut self, event: &WindowEvent) {
        self.access_adapter.process_event(&self.window, event);
    }

    /// RF-16.2: a janela já aberta vem para a frente em vez de abrir outra.
    /// Uma janela minimizada é restaurada antes -- `focus_window` sozinho não
    /// a tira da barra de tarefas.
    pub(crate) fn minimize(&self) {
        self.window.set_minimized(true);
    }

    pub(crate) fn bring_to_front(&self) {
        if self.window.is_minimized() == Some(true) {
            self.window.set_minimized(false);
        }
        self.window.focus_window();
    }

    /// ADR-0124: a blocked terminal window was clicked, asked to close or
    /// gained the focus -- the modal on top comes to the front instead: the
    /// profile editor when it is open (it blocks this screen too), else this
    /// screen.
    pub(crate) fn bring_modal_to_front(&self) {
        match &self.profile_editor {
            Some(editor) => editor.bring_to_front(),
            None => self.bring_to_front(),
        }
    }

    /// Há alteração não gravada? É a pergunta que `App` faz antes de
    /// encerrar o processo (ADR-0059 §2). Um campo em edição com o texto
    /// mexido conta: é uma alteração que só falta confirmar.
    pub(crate) fn has_pending_changes(&self) -> bool {
        self.draft.is_dirty()
            || self.shortcuts.is_dirty()
            || self.profiles.is_dirty()
            || self.token.is_dirty()
            || self
                .editing
                .as_ref()
                .is_some_and(|editing| editing.part != EditPart::Filter && editing.changed())
    }

    /// Há alteração no rascunho ou nos atalhos, com nenhum campo em edição por
    /// confirmar: o que o diálogo de pendências conta.
    fn has_unsaved(&self) -> bool {
        self.draft.is_dirty()
            || self.shortcuts.is_dirty()
            || self.profiles.is_dirty()
            || self.token.is_dirty()
    }

    /// O Salvar tem o que gravar e nada que o bloqueie: há pendência, e
    /// nenhuma foi recusada (RF-16.18).
    pub(crate) fn can_save(&self) -> bool {
        self.file.allows_edit() && self.has_unsaved() && !self.has_invalid()
    }

    /// Algum valor pendente foi recusado -- uma opção, ou o token do relay: o
    /// Salvar fica indisponível (RF-16.18).
    fn has_invalid(&self) -> bool {
        self.draft.has_invalid() || self.token.has_invalid()
    }

    /// A linha `index` não aceita gesto: a tela está em somente leitura
    /// (RF-16.22), ou a linha está indisponível por dependência
    /// (ADR-0068 §10, RF-19.19) -- clique, `Enter`, `Espaço`, setas e Restaurar
    /// padrão não agem. O `Draft` recusa a mudança também
    /// (`Draft::set`/`reset`); esta guarda poupa abrir um campo ou uma lista
    /// que não poderia ser confirmado.
    fn row_blocked(&self, index: usize) -> bool {
        let row = self.content.as_ref().and_then(|content| content.row(index));
        // Os gestos imediatos do acesso remoto não editam o arquivo: o arquivo
        // inválido não os bloqueia.
        let immediate = row.is_some_and(|row| row.remote.is_some_and(RemoteTarget::is_immediate));
        (!self.file.allows_edit() && !immediate) || row.is_some_and(|row| row.unavailable.is_some())
    }

    /// As edições do rascunho, na ordem do catálogo: o que o Salvar grava.
    pub(crate) fn edits(&self) -> Vec<Edit> {
        let mut edits = self.draft.edits();
        edits.extend(self.shortcuts.edits());
        // Os perfis por último: `[profiles] default` (do rascunho) pode apontar
        // para um perfil que este mesmo Salvar acrescenta.
        edits.extend(self.profiles.edits());
        edits
    }

    /// O Salvar gravou: o arquivo agora diz `saved`, e nenhuma pendência
    /// sobra. A tela mostra isso na hora, sem esperar a recarga a quente.
    /// O que o Salvar manda ao cofre, **movido** para fora do campo (ADR-0108
    /// §1, ADR-0106 §7): `App` o chama no Salvar, depois de o arquivo ter sido
    /// gravado (ou sem arquivo a gravar), e faz a gravação numa thread curta.
    /// Sem pendência do token, `None`.
    pub(crate) fn take_token_write(&mut self) -> Option<TokenWrite> {
        let write = self.token.take_write();
        if write.is_some() {
            self.invalidate();
        }
        write
    }

    /// A gravação no cofre terminou (`ok`, ou não): a tela passa a mostrar o que
    /// o cofre guarda.
    pub(crate) fn token_written(&mut self, deleted: bool, ok: bool) {
        self.token.written(deleted, ok);
        self.invalidate();
    }

    /// `App` atende a consulta ao cofre que a tela pediu (ao abrir o grupo): se
    /// há uma a fazer, devolve `true` e a marca em voo.
    pub(crate) fn take_vault_probe_request(&mut self) -> bool {
        let wanted = self.token.take_probe_request();
        if wanted {
            self.invalidate();
        }
        wanted
    }

    /// A resposta de `operator_token_present`.
    pub(crate) fn set_token_presence(&mut self, result: Result<bool, porecatu_remote::VaultError>) {
        self.token.set_presence(result);
        self.invalidate();
    }

    /// O estado do relay mudou: a linha "Estado" acompanha. Sem mudança, nada é
    /// refeito.
    pub(crate) fn set_remote_status(&mut self, status: RemoteStatus) {
        if self.remote_status != status {
            self.remote_status = status;
            // Sem o relay conectado o QR não serve a ninguém: ele sai, e o token
            // do host é descartado.
            if status != RemoteStatus::Connected {
                self.pairing.drop_qr(true);
            }
            self.invalidate();
        }
    }

    // ---- o pareamento e os aparelhos (ADR-0108 §1 a §3)

    /// A lista de aparelhos pareados mudou (o host a manda inteira): a tela a
    /// refaz. Sem mudança, nada é refeito.
    pub(crate) fn set_remote_devices(&mut self, rows: Vec<DeviceRow>) {
        if self.pairing.set_devices(rows) {
            self.invalidate();
        }
    }

    /// O host mandou o QR: ele ocupa o lugar do botão, com a contagem. O que havia
    /// foi invalidado pelo host. A URI carrega o token e nunca é impressa.
    pub(crate) fn show_pairing_qr(&mut self, uri: String, expires_at: Instant, now: Instant) {
        // O QR chegou depois de o grupo ter saído de vista: ninguém o veria, e sair
        // do grupo invalida o token (RF-25.6).
        if self.selected_group != Group::RemoteAccess {
            self.pairing.request(RemoteRequest::CancelPairing);
            return;
        }
        self.pairing.show_qr(uri, expires_at, now);
        self.invalidate();
    }

    /// Um aparelho leu o QR e pede para parear: o diálogo modal abre aqui (ou, se
    /// outro diálogo está aberto, assim que ele fechar) e o token já foi consumido,
    /// então o QR sai.
    pub(crate) fn pairing_requested(
        &mut self,
        pending: crate::remote::PendingPairing,
        now: Instant,
    ) {
        self.pairing.prompt_arrived(pending, now);
        self.invalidate();
        self.ensure_pairing_dialog();
        self.window.request_redraw();
    }

    /// O canal do pedido morreu antes da resposta: o diálogo fecha, sem resposta a
    /// dar.
    pub(crate) fn pairing_closed(&mut self, id: porecatu_remote::PairingId) {
        if self.pairing.prompt_closed(id) {
            self.close_pairing_dialog();
            self.window.request_redraw();
        }
    }

    /// O que a tela pediu ao host desde a última vez, na ordem; `App` atende.
    pub(crate) fn take_remote_requests(&mut self) -> Vec<RemoteRequest> {
        self.pairing.take_requests()
    }

    /// A tela vai fechar: o pedido de pareamento em espera é recusado e o QR, se
    /// há um, cancelado. `App` atende os pedidos que isso deixa.
    pub(crate) fn close_remote(&mut self) {
        self.pairing.close();
    }

    /// O QR à vista, e o link dele (para a área de transferência).
    fn pairing_link(&self) -> Option<&str> {
        self.pairing.qr().map(|qr| qr.uri())
    }

    /// O diálogo do pedido de pareamento, se há pedido e nenhum outro diálogo
    /// aberto: não há fila (ADR-0106 §3), e o pedido espera o diálogo da frente.
    fn ensure_pairing_dialog(&mut self) {
        if self.dialog.is_some() {
            return;
        }
        let Some(prompt) = self.pairing.prompt() else {
            return;
        };
        self.choice = None;
        self.editing = None;
        self.token.blur();
        self.dialog = Some(ConfirmDialog::pair_device(
            &self.catalog,
            prompt.id,
            &prompt.device_name,
            &platform_text(&self.catalog, prompt.platform),
            &prompt.fingerprint,
        ));
        self.hover.dismiss();
    }

    /// Fecha o diálogo do pedido de pareamento, se é ele que está aberto.
    fn close_pairing_dialog(&mut self) {
        if self
            .dialog
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.action, DialogAction::PairDevice(_)))
        {
            self.dialog = None;
        }
    }

    pub(crate) fn save_succeeded(&mut self, saved: &Saved) {
        self.editing = None;
        self.choice = None;
        self.dialog = None;
        self.capturing = None;
        // O texto gravado é a base de agora: a recarga que ele dispara chega
        // igual a ela e nunca é lida como conflito (ADR-0058 §3).
        self.file.saved(saved.text.clone());
        self.draft.commit(&saved.config);
        self.shortcuts.commit(&saved.config);
        // É aqui, e só aqui, que o cofre esquece o que uma exclusão pediu
        // (ADR-0075 §6, RF-20.4). Esquecer o que não existe não é erro.
        self.profiles
            .commit(&saved.config.profiles.list, forget_in_vault);
        self.invalidate();
    }

    /// O que o Salvar vai gravar e sobre qual texto -- ou `None` se não há o
    /// que gravar. Com a faixa de conflito à vista, Salvar equivale a Manter
    /// minhas alterações (RF-16.23): a base passa a ser o arquivo como está, e
    /// as pendências se aplicam por cima, chave a chave.
    pub(crate) fn prepare_save(&mut self) -> Option<SavePlan> {
        if !self.can_save() {
            return None;
        }
        self.keep_my_changes();
        let edits = self.edits();
        // Só o token do relay pendente: não há o que gravar no arquivo, mas há
        // o que gravar no cofre (`App` trata a lista vazia).
        if edits.is_empty() && !self.token.is_dirty() {
            return None;
        }
        Some(SavePlan {
            base: self.file.base().map(str::to_owned),
            edits,
        })
    }

    /// O disco foi lido de novo (uma recarga, ou um Salvar que achou o arquivo
    /// mudado): a decisão é por conteúdo (ADR-0059 §4) -- a própria gravação
    /// só atualiza o que se mostra, sem pendências a base troca em silêncio, e
    /// com pendências sobe a faixa de conflito. Arquivo inválido põe a tela
    /// em somente leitura até um texto válido (RF-16.22).
    pub(crate) fn observe_disk(&mut self, disk: &Disk) {
        let pending = self.has_pending_changes();
        match self.file.observe(disk, pending) {
            Effect::Show(config) => {
                self.draft.rebase(&config);
                // A linha em captura não muda com a recarga (ADR-0059 §3): ela
                // guarda os atalhos que tinha ao começar.
                self.shortcuts.rebase(&config);
                self.profiles.rebase(&config.profiles.list);
            }
            Effect::Conflict => {}
            Effect::ReadOnly => {
                self.editing = None;
                self.choice = None;
                self.capturing = None;
                self.dragging_field = false;
                self.token.blur();
            }
        }
        self.invalidate();
    }

    /// Manter minhas alterações: o arquivo como está vira a base, e as
    /// pendências ficam (as que o arquivo novo já tem somem).
    fn keep_my_changes(&mut self) {
        if let Some(config) = self.file.accept_disk() {
            self.draft.rebase(&config);
            self.shortcuts.rebase(&config);
            self.profiles.rebase(&config.profiles.list);
            self.invalidate();
        }
    }

    /// Recarregar: o arquivo como está vira a base, e as pendências são
    /// descartadas.
    fn reload_from_disk(&mut self) {
        if let Some(config) = self.file.accept_disk() {
            self.editing = None;
            self.choice = None;
            self.capturing = None;
            self.draft.discard();
            self.shortcuts.discard();
            self.profiles.discard();
            self.token.discard();
            self.draft.rebase(&config);
            self.shortcuts.rebase(&config);
            self.profiles.rebase(&config.profiles.list);
            self.invalidate();
        }
    }

    /// O tema que a sessão usa mudou (`theme.cycle`, restauração, ou o tema
    /// que sumiu do arquivo): a linha abaixo da lista de temas acompanha
    /// (RF-16.25). Sem mudança, nada é refeito.
    pub(crate) fn set_session_theme(&mut self, theme: Option<&str>) {
        if self.session_theme.as_deref() != theme {
            self.session_theme = theme.map(str::to_owned);
            self.invalidate();
        }
    }

    // ---- fechar com pendências (RF-16.4, RF-16.5)

    /// O usuário pediu para fechar -- botão do cabeçalho, gesto do sistema ou
    /// `Esc`. Sem pendências fecha; com elas abre o diálogo de três saídas, e
    /// com o diálogo já aberto o pedido conta como Cancelar.
    pub(crate) fn request_close(&mut self) -> Press {
        self.close_editor_before(editor_modal::CloseReason::Request);
        if self.dialog.as_ref().is_some_and(|dialog| {
            matches!(
                dialog.action,
                DialogAction::RevokeDevice(_)
                    | DialogAction::RecreateIdentity
                    | DialogAction::PairDevice(_)
            )
        }) {
            // Fechar com um pedido de pareamento em espera o recusa (nada de
            // pedido sem resposta); revogar e recriar não acontecem.
            return self.answer_action_dialog(false);
        }
        if self.dialog.is_some() {
            return self.answer(DialogAnswer::Cancel);
        }
        self.commit_edit();
        if self.has_unsaved() {
            self.open_dialog();
            Press::Nothing
        } else {
            Press::Close
        }
    }

    /// O app vai encerrar (a última janela de terminal fechou, ou `app.quit`):
    /// com pendências a janela vem para a frente com o diálogo e o
    /// encerramento espera pela resposta (RF-16.5). Devolve se há o que
    /// perguntar; sem pendências, quem chama encerra direto.
    pub(crate) fn ask_before_quit(&mut self) -> bool {
        self.close_editor_before(editor_modal::CloseReason::Quit);
        self.commit_edit();
        if !self.has_unsaved() {
            return false;
        }
        self.bring_to_front();
        if self.dialog.is_none() {
            self.open_dialog();
        }
        true
    }

    fn open_dialog(&mut self) {
        self.choice = None;
        self.editing = None;
        self.dialog = Some(ConfirmDialog::settings_pending(
            &self.catalog,
            self.draft.pending_count()
                + self.shortcuts.pending_actions().len()
                + self.profiles.pending_count()
                + self.token.pending_count(),
        ));
        self.hover.dismiss();
        self.window.request_redraw();
    }

    /// Fecha o diálogo com a resposta `answer`. "Descartar e fechar" descarta
    /// o rascunho aqui mesmo; "Salvar e fechar" com um valor recusado volta à
    /// tela como Cancelar (nada a gravar enquanto houver recusa).
    fn answer(&mut self, answer: DialogAnswer) -> Press {
        self.dialog = None;
        self.ensure_pairing_dialog();
        self.window.request_redraw();
        match answer {
            DialogAnswer::Discard => {
                self.discard();
                Press::Answer(DialogAnswer::Discard)
            }
            DialogAnswer::Save if !self.can_save() => Press::Answer(DialogAnswer::Cancel),
            other => Press::Answer(other),
        }
    }

    /// A resposta que o botão `button` do diálogo dá.
    fn button_answer(button: DialogButton) -> DialogAnswer {
        match button {
            DialogButton::Cancel => DialogAnswer::Cancel,
            DialogButton::Discard => DialogAnswer::Discard,
            DialogButton::Confirm => DialogAnswer::Save,
        }
    }

    /// Onde o diálogo aberto fica. Mede o texto dos botões -- o diálogo é
    /// transitório, e a pintura dele sempre mediu, como a dos de terminal.
    fn dialog_layout(
        &self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
    ) -> Option<overlay::DialogLayout> {
        let dialog = self.dialog.as_ref()?;
        Some(overlay::layout_dialog(
            self.logical_width,
            self.logical_height,
            dialog,
            env.config,
            measurer,
        ))
    }

    /// Ponteiro com o diálogo aberto: o realce acompanha o botão sob o cursor.
    fn dialog_hover(&mut self, env: Env<'_>, measurer: &mut TextMeasurer, point: (f32, f32)) {
        let Some(layout) = self.dialog_layout(env, measurer) else {
            return;
        };
        let hit = overlay::dialog_hit(&layout, point);
        if let Some(dialog) = &mut self.dialog
            && dialog.hovered() != hit
        {
            dialog.set_hovered(hit);
            self.window.request_redraw();
        }
        self.window.set_cursor(if hit.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        });
    }

    /// Teclas com o diálogo aberto (ADR-0014): `Esc` cancela, `Enter` aciona o
    /// botão focado -- o Cancelar, de início --, e `Tab`/setas andam entre os
    /// três.
    fn dialog_key(&mut self, key: &Key) -> Press {
        let action = self.is_action_dialog();
        let delete = self.is_delete_dialog();
        let Some(dialog) = &mut self.dialog else {
            return Press::Nothing;
        };
        match key {
            Key::Named(NamedKey::Escape) if action => return self.answer_action_dialog(false),
            Key::Named(NamedKey::Escape) => return self.answer(DialogAnswer::Cancel),
            Key::Named(NamedKey::Enter) if action => {
                let confirm = dialog.focused() == DialogButton::Confirm;
                return self.answer_action_dialog(confirm);
            }
            Key::Named(NamedKey::Enter) => {
                let answer = Self::button_answer(dialog.focused());
                return self.answer(answer);
            }
            // A caixa de marcar do diálogo de excluir: `Espaço` alterna.
            Key::Named(NamedKey::Space) if delete => dialog.toggle_checkbox(),
            Key::Named(NamedKey::Tab) => {
                dialog.step_focus(if self.modifiers.shift { -1 } else { 1 });
            }
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => dialog.step_focus(1),
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => dialog.step_focus(-1),
            _ => return Press::Nothing,
        }
        self.window.request_redraw();
        Press::Nothing
    }

    /// Troca de idioma ao vivo (ADR-0056 §9): o catálogo novo vale no próximo
    /// quadro, e o título da janela do SO -- que não é desenhado, é do
    /// sistema -- acompanha agora. O conteúdo medido é refeito, porque o texto
    /// mudou de largura, e a árvore de acessibilidade na próxima volta do
    /// event loop.
    pub(crate) fn set_catalog(&mut self, catalog: &Arc<Catalog>) {
        self.catalog = Arc::clone(catalog);
        self.window
            .set_title(&msg::settings::window_title(&self.catalog));
        // O editor é desta tela: a troca de idioma chega nele também.
        if let Some(editor) = &mut self.profile_editor {
            editor.set_catalog(catalog);
        }
        // A lista aberta tem os rótulos cortados no idioma antigo.
        self.choice = None;
        self.field_menu = None;
        self.invalidate();
    }

    /// O conteúdo mostrado mudou -- config, idioma, ou rascunho --, e o
    /// medido é refeito no próximo quadro.
    pub(crate) fn invalidate(&mut self) {
        self.generation += 1;
        // Um botão de rodapé que deixou de estar disponível não segura foco, e
        // nem um da faixa que já não existe.
        if let Focus::Footer(button) = self.focus
            && !self.available_buttons().contains(&button)
        {
            self.focus = Focus::Sidebar;
        }
        if let Focus::Banner(button) = self.focus
            && !self.banner_kinds().contains(&button)
        {
            self.focus = Focus::Sidebar;
        }
        self.window.request_redraw();
    }

    /// Pede quadro à tela e ao editor, se ele existe: recarga de config e troca
    /// de tema chegam às duas (ADR-0080 §2).
    pub(crate) fn request_redraw(&self) {
        self.window.request_redraw();
        if let Some(editor) = &self.profile_editor {
            editor.request_redraw();
        }
    }

    pub(crate) fn is_minimized(&self) -> bool {
        self.window.is_minimized() == Some(true)
    }

    /// A janela voltou à tela (a dona foi restaurada) sem necessariamente
    /// receber um `Resized` próprio: o primeiro present pode não chegar à
    /// tela no Windows, então dois quadros, mesma causa do `settle_frames`.
    pub(crate) fn refresh_after_show(&mut self) {
        self.settle_frames = 1;
        self.window.request_redraw();
        if let Some(editor) = &mut self.profile_editor {
            editor.refresh_after_show();
        }
    }

    /// Acompanha o tamanho físico novo da janela. Minimizada, o Windows
    /// relata o tamanho do ícone, e a surface fica como estava; o `Resized`
    /// da restauração traz o tamanho real (mesma regra da janela de
    /// terminal, `window_size_is_usable`).
    pub(crate) fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) {
        if !crate::window_size_is_usable(width, height, self.window.is_minimized()) {
            return;
        }
        self.surface.resize(gpu, width, height, self.scale);
        self.settle_frames = 1;
        self.logical_width = width as f32 / self.scale;
        self.logical_height = height as f32 / self.scale;
        self.choice = None;
        self.field_menu = None;
        self.window.request_redraw();
    }

    /// A janela foi para um monitor de outra escala: o tamanho físico
    /// continua o que o SO deu, o lógico é que muda.
    pub(crate) fn rescale(&mut self, gpu: &GpuContext, scale: f32) {
        self.scale = scale;
        let size = self.window.inner_size();
        self.resize(gpu, size.width, size.height);
    }

    // ---- geometria

    fn metrics(&self, env: Env<'_>) -> Metrics {
        Metrics {
            // O QR alinha os módulos ao pixel físico (ADR-0108 §2).
            scale: f64::from(self.scale),
            ..Metrics::from_config(env.config, header_height(env.style))
        }
    }

    fn layout(&self, env: Env<'_>) -> Layout {
        let m = self.metrics(env);
        let banner_height = self.file.banner().map_or(0.0, |banner| {
            m.banner_height(matches!(banner, Banner::Invalid(_)))
        });
        layout::layout_with_banner(
            self.logical_width,
            self.logical_height,
            m.header_height,
            m.sidebar_width,
            m.footer_height(),
            banner_height,
        )
    }

    /// Os botões que a faixa do estado do arquivo oferece, na ordem.
    fn banner_kinds(&self) -> Vec<BannerButton> {
        match self.file.banner() {
            None => Vec::new(),
            Some(Banner::Conflict) => vec![BannerButton::Reload, BannerButton::Keep],
            Some(Banner::Invalid(_)) => vec![BannerButton::OpenFile],
        }
    }

    /// Os retângulos dos botões da faixa, em coordenadas de janela.
    fn banner_buttons(&self, env: Env<'_>) -> Vec<(BannerButton, Rect)> {
        let (Some(banner), Some(rect)) = (
            self.content.as_ref().and_then(|c| c.banner.as_ref()),
            self.layout(env).banner,
        ) else {
            return Vec::new();
        };
        let widths: Vec<f32> = banner.buttons.iter().map(|b| b.width).collect();
        let geometry = banner_geometry(&self.metrics(env), rect, &widths, banner.body.is_some());
        banner
            .buttons
            .iter()
            .zip(geometry.buttons)
            .map(|(view, rect)| (view.button, rect))
            .collect()
    }

    /// Um clique (ou `Enter`) num botão da faixa (RF-16.22, RF-16.23).
    fn press_banner(&mut self, button: BannerButton) -> Press {
        self.focus = Focus::Banner(button);
        match button {
            BannerButton::Reload => self.reload_from_disk(),
            BannerButton::Keep => self.keep_my_changes(),
            BannerButton::OpenFile => return Press::OpenFile,
        }
        self.window.request_redraw();
        Press::Nothing
    }

    fn cursor_logical(&self) -> (f32, f32) {
        (
            self.cursor_position.0 as f32 / self.scale,
            self.cursor_position.1 as f32 / self.scale,
        )
    }

    /// Garante o conteúdo do grupo em vista e a rolagem dentro do possível.
    /// É o único ponto que mede texto.
    fn ensure_content(&mut self, env: Env<'_>, measurer: &mut TextMeasurer) {
        let m = self.metrics(env);
        let layout = self.layout(env);
        let key = ContentKey {
            group: self.selected_group,
            panel_width_bits: layout.panel.width.to_bits(),
            generation: self.generation,
        };
        if self.content.as_ref().map(|c| c.key) != Some(key) {
            let view = ShortcutsView {
                state: &self.shortcuts,
                filter: &self.filter,
                capturing: self.capturing.as_ref(),
            };
            let banner = self.file.banner();
            let remote_view = RemoteAccessView {
                status: self.remote_status,
                token: self.token.view(),
                qr: self.pairing.qr().map(|qr| QrView {
                    matrix: qr.matrix(),
                    secs: qr.shown_secs(),
                }),
                devices: self.pairing.devices(),
            };
            let extras = ViewExtras {
                session_theme: self.session_theme.as_deref(),
                shortcuts: Some(&view),
                banner: banner.as_ref(),
                config_path: self.config_path.as_deref(),
                profiles: Some(&self.profiles),
                import: self.import.as_ref(),
                remote: Some(&remote_view),
            };
            self.content = Some(content::build(
                key,
                &self.draft,
                &extras,
                &self.catalog,
                &m,
                measurer,
            ));
        }
        if let Some(content) = &self.content {
            self.scroll = layout::clamp_scroll(
                self.scroll,
                content.geometry.content_height,
                layout.panel_body.height,
            );
        }
    }

    fn content(&self) -> &Content {
        self.content
            .as_ref()
            .expect("ensure_content roda antes de qualquer leitura")
    }

    /// A opção que a linha `block` edita, se ela é de opção.
    fn option_at(&self, block: usize) -> Option<&'static OptionDef> {
        let id = self.content.as_ref()?.row(block)?.option?;
        catalog::option(id)
    }

    /// Quais botões do rodapé estão disponíveis, na ordem de
    /// `FOOTER_BUTTONS`: Abrir arquivo sempre; Descartar com pendência;
    /// Salvar com pendência e nenhuma recusada (RF-16.14, RF-16.18).
    fn available_footer(&self) -> [bool; 3] {
        let pending = self.has_pending_changes() && self.file.allows_edit();
        [true, pending, pending && !self.has_invalid()]
    }

    fn available_buttons(&self) -> Vec<FooterButton> {
        layout::FOOTER_BUTTONS
            .iter()
            .zip(self.available_footer())
            .filter(|(_, available)| *available)
            .map(|(button, _)| *button)
            .collect()
    }

    /// O alvo sob `point`: guia, rodapé, ou -- numa linha do painel -- o botão
    /// de restaurar, uma parte do controle, ou o fundo da linha.
    fn hit_at(&self, env: Env<'_>, point: (f32, f32)) -> Option<Hit> {
        let m = self.metrics(env);
        let layout = self.layout(env);
        let content = self.content();
        let items = group_items(layout.sidebar, m.sidebar_padding, m.sidebar_item_height);
        let footer = footer_buttons(&m, layout.footer, content.footer_widths);
        if let Some((button, _)) = self
            .banner_buttons(env)
            .into_iter()
            .find(|(_, rect)| tab_bar::rect_contains(*rect, point))
        {
            return Some(Hit::Banner(button));
        }
        let hit = hit_test(
            &layout,
            &items,
            &footer,
            &content.geometry,
            self.scroll,
            point,
        );
        match hit {
            Some(Hit::Row(index)) => Some(self.refine_row_hit(env, index, point)),
            other => other,
        }
    }

    /// Dentro de uma linha: o botão de restaurar vence o controle, que vence o
    /// fundo.
    fn refine_row_hit(&self, env: Env<'_>, index: usize, point: (f32, f32)) -> Hit {
        let m = self.metrics(env);
        let layout = self.layout(env);
        let content = self.content();
        let (Some(row), Some(BlockGeometry::Row(geometry))) =
            (content.row(index), content.geometry.blocks.get(index))
        else {
            return Hit::Row(index);
        };
        let (dx, dy) = (layout.panel_body.x, layout.panel_body.y - self.scroll);
        let shift = |rect: Rect| Rect {
            x: rect.x + dx,
            y: rect.y + dy,
            ..rect
        };
        if row.can_reset && tab_bar::rect_contains(shift(geometry.restore), point) {
            return Hit::Restore(index);
        }
        // A lixeira do token é o único acessório que se clica; o ponto de estado
        // só tem tooltip, e a lixeira sem token guardado não é alvo de nada.
        if matches!(
            row.accessory,
            Some(Accessory::TrashToken {
                available: true,
                ..
            })
        ) && tab_bar::rect_contains(shift(geometry.accessory), point)
        {
            return Hit::Accessory(index);
        }
        match row.control.part_at(shift(geometry.control), &m, point) {
            Some(part) => Hit::Control(index, part),
            None => Hit::Row(index),
        }
    }

    /// O retângulo de um controle da linha `block`, em coordenadas de janela.
    fn control_rect(&self, env: Env<'_>, block: usize) -> Option<Rect> {
        let layout = self.layout(env);
        let BlockGeometry::Row(geometry) = self.content().geometry.blocks.get(block)? else {
            return None;
        };
        Some(Rect {
            x: geometry.control.x + layout.panel_body.x,
            y: geometry.control.y + layout.panel_body.y - self.scroll,
            ..geometry.control
        })
    }

    /// O campo que recebe o texto de `part`, em coordenadas de janela: o
    /// controle inteiro, ou -- no Git -- o número, à direita da alternância.
    fn field_rect(&self, env: Env<'_>, block: usize, part: EditPart) -> Option<Rect> {
        if part == EditPart::Filter {
            let layout = self.layout(env);
            let BlockGeometry::Filter { rect } = self.content().geometry.blocks.get(block)? else {
                return None;
            };
            return Some(Rect {
                x: rect.x + layout.panel_body.x,
                y: rect.y + layout.panel_body.y - self.scroll,
                ..*rect
            });
        }
        let control = self.control_rect(env, block)?;
        Some(match part {
            EditPart::Field => control,
            EditPart::GitSeconds => {
                let width = self.metrics(env).number_field_width;
                Rect {
                    x: control.x + control.width - width,
                    width,
                    ..control
                }
            }
            EditPart::Filter => return None,
            EditPart::ListFirst(item) | EditPart::ListSecond(item) => {
                let ControlView::List {
                    items, two_fields, ..
                } = &self.content().row(block)?.control
                else {
                    return None;
                };
                let geometry =
                    layout::list_geometry(control, &self.metrics(env), items.len(), *two_fields);
                let rects = geometry.items.get(item)?;
                if matches!(part, EditPart::ListSecond(_)) {
                    rects.second?
                } else {
                    rects.first
                }
            }
        })
    }

    // ---- ponteiro

    /// Borda de resize sob o ponto, se alguma: a mesma regra das janelas de
    /// terminal (ADR-0027) -- o botão de janela vence a borda no canto, e a
    /// janela maximizada não tem borda. Nunca no macOS (decoração nativa).
    fn resize_direction(
        &self,
        style: &TabBarStyle,
        resize_border: f32,
        point: (f32, f32),
    ) -> Option<winit::window::ResizeDirection> {
        if is_macos() || self.window.is_maximized() {
            return None;
        }
        let over_button = tab_bar::point_in_window_button(
            style,
            false,
            self.logical_width,
            bar_height(style),
            point,
        )
        .is_some();
        if over_button {
            return None;
        }
        titlebar::resize_direction_at(
            point,
            self.logical_width,
            self.logical_height,
            false,
            resize_border,
        )
    }

    /// Movimento do cursor: guarda a posição, escolhe a forma do cursor (setas
    /// de resize nas bordas, mão sobre o que se clica, I sobre campo de
    /// texto), atualiza o realce e o tooltip, arrasta a seleção de um campo em
    /// edição, e pede quadro só se algo visível mudou.
    pub(crate) fn cursor_moved(
        &mut self,
        position: PhysicalPosition<f64>,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        now: Instant,
    ) {
        self.cursor_position = (position.x, position.y);
        if self.discards(editor_modal::Input::MouseMove) {
            return;
        }
        self.ensure_content(env, measurer);
        let point = self.cursor_logical();
        let resize_border = env.config.appearance.window_controls.resize_border as f32;

        // O menu do campo cobre o resto: só ele reage ao ponteiro.
        self.drop_stale_field_menu();
        if self.field_menu.is_some() {
            self.field_menu_hover(env, point);
            return;
        }

        if self.dragging_field {
            self.drag_selection(env, measurer, point);
            return;
        }

        let hovered_button = if is_macos() {
            None
        } else {
            tab_bar::point_in_window_button(
                env.style,
                false,
                self.logical_width,
                bar_height(env.style),
                point,
            )
        };

        // O diálogo de pendências cobre a janela: só ele reage ao ponteiro.
        if self.dialog.is_some() {
            self.dialog_hover(env, measurer, point);
            return;
        }

        // A lista aberta cobre o resto: só ela reage ao ponteiro.
        if self.choice.is_some() {
            let highlighted_before = self.choice.as_ref().map(|list| list.highlighted);
            if let (Some(layout), Some(list)) = (self.choice_layout(env), self.choice.as_mut())
                && let Some(index) = choice_list::hit(&layout, point)
            {
                list.highlighted = index;
            }
            self.window.set_cursor(CursorIcon::Default);
            if highlighted_before != self.choice.as_ref().map(|list| list.highlighted) {
                self.window.request_redraw();
            }
            return;
        }

        let hit = self.hit_at(env, point);
        // Descartar e Salvar indisponíveis não realçam.
        let hit = match hit {
            Some(Hit::Footer(button)) if !self.available_buttons().contains(&button) => None,
            other => other,
        };
        let cursor = match self.resize_direction(env.style, resize_border, point) {
            Some(direction) => CursorIcon::from(direction),
            None => self.cursor_for(hit),
        };
        self.window.set_cursor(cursor);

        let before = (
            self.hovered,
            self.hovered_button,
            self.hover.visible().is_some(),
        );
        self.hovered = hit;
        self.hovered_button = hovered_button;
        let target = self.tooltip_target(env, point, hit);
        self.hover.update(target, now);
        let after = (
            self.hovered,
            self.hovered_button,
            self.hover.visible().is_some(),
        );
        if before != after {
            self.window.request_redraw();
        }
    }

    /// A forma do cursor sobre `hit`: I sobre campo de texto, mão sobre o que
    /// se clica.
    fn cursor_for(&self, hit: Option<Hit>) -> CursorIcon {
        match hit {
            Some(
                Hit::Group(_)
                | Hit::Footer(_)
                | Hit::Restore(_)
                | Hit::Accessory(_)
                | Hit::Banner(_),
            ) => CursorIcon::Pointer,
            Some(Hit::Control(index, part)) => {
                match self.content().row(index).map(|row| &row.control) {
                    Some(ControlView::Field { .. } | ControlView::Secret { .. }) => {
                        CursorIcon::Text
                    }
                    Some(ControlView::List { .. }) => match part {
                        ControlPart::ListField { .. } => CursorIcon::Text,
                        _ => CursorIcon::Pointer,
                    },
                    Some(ControlView::Themes { .. }) | None => CursorIcon::Default,
                    Some(_) => CursorIcon::Pointer,
                }
            }
            // A linha de um tema é toda alvo do clique (RF-16.24).
            Some(Hit::Row(index)) => {
                if matches!(
                    self.content().row(index).map(|row| &row.control),
                    Some(ControlView::Themes { .. } | ControlView::ProfileItem { .. })
                ) {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
            None => CursorIcon::Default,
        }
    }

    /// O alvo do tooltip: o botão de restaurar sob o cursor (um ícone sem
    /// texto) ou a descrição de uma linha cujo texto foi cortado. Descrição que
    /// cabe inteira não tem tooltip (ADR-0019).
    fn tooltip_target(
        &self,
        env: Env<'_>,
        point: (f32, f32),
        hit: Option<Hit>,
    ) -> Option<(HoverKey, Rect, String)> {
        let m = self.metrics(env);
        let layout = self.layout(env);
        let content = self.content();
        match hit? {
            Hit::Restore(index) => {
                let BlockGeometry::Row(geometry) = content.geometry.blocks.get(index)? else {
                    return None;
                };
                let area = Rect {
                    x: geometry.restore.x + layout.panel_body.x,
                    y: geometry.restore.y + layout.panel_body.y - self.scroll,
                    ..geometry.restore
                };
                Some((
                    HoverKey::SettingsRestore(index),
                    area,
                    msg::settings::button::restore_default(&self.catalog),
                ))
            }
            // Só a lixeira do token é alvo (`refine_row_hit`); o ponto de estado
            // do relay tem o tooltip dele no ramo `Hit::Row`, abaixo.
            Hit::Accessory(index) => {
                if !matches!(
                    content.row(index)?.accessory,
                    Some(Accessory::TrashToken { .. })
                ) {
                    return None;
                }
                let BlockGeometry::Row(geometry) = content.geometry.blocks.get(index)? else {
                    return None;
                };
                let area = Rect {
                    x: geometry.accessory.x + layout.panel_body.x,
                    y: geometry.accessory.y + layout.panel_body.y - self.scroll,
                    ..geometry.accessory
                };
                Some((
                    HoverKey::SettingsAccessory(index),
                    area,
                    msg::settings::remote::delete_description(&self.catalog),
                ))
            }
            Hit::Row(index) => {
                let row = content.row(index)?;
                let BlockGeometry::Row(geometry) = content.geometry.blocks.get(index)? else {
                    return None;
                };
                if let Some(Accessory::Status { text, .. }) = &row.accessory {
                    let area = Rect {
                        x: geometry.accessory.x + layout.panel_body.x,
                        y: geometry.accessory.y + layout.panel_body.y - self.scroll,
                        ..geometry.accessory
                    };
                    if tab_bar::rect_contains(area, point) {
                        return Some((HoverKey::SettingsAccessory(index), area, text.clone()));
                    }
                }
                if !row.description_truncated {
                    return None;
                }
                let area = Rect {
                    x: geometry.description_origin.0 + layout.panel_body.x,
                    y: geometry.description_origin.1 + layout.panel_body.y - self.scroll,
                    width: geometry.left_width,
                    height: m.description_size,
                };
                tab_bar::rect_contains(area, point).then(|| {
                    (
                        HoverKey::SettingsRow(index),
                        area,
                        row.description_full.clone(),
                    )
                })
            }
            _ => None,
        }
    }

    /// O cursor saiu da janela: somem os realces e o tooltip.
    pub(crate) fn cursor_left(&mut self) {
        let changed = self.hovered.take().is_some()
            || self.hovered_button.take().is_some()
            || self.hover.visible().is_some();
        self.hover.dismiss();
        if changed {
            self.window.request_redraw();
        }
    }

    /// Roda do mouse sobre o painel: rola na vertical, limitada ao fim do
    /// conteúdo (RF-16.8).
    pub(crate) fn wheel(
        &mut self,
        delta: MouseScrollDelta,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
    ) {
        if self.discards(editor_modal::Input::Wheel) {
            return;
        }
        // O menu é ancorado ao campo: rolar o deixaria solto.
        if self.field_menu.take().is_some() {
            self.window.request_redraw();
        }
        self.ensure_content(env, measurer);
        let layout = self.layout(env);
        if !tab_bar::rect_contains(layout.panel_body, self.cursor_logical()) {
            return;
        }
        let pixels = match delta {
            MouseScrollDelta::LineDelta(_, lines) => lines * env.style.overflow_scroll_step,
            MouseScrollDelta::PixelDelta(position) => position.y as f32 / self.scale,
        };
        let content_height = self.content().geometry.content_height;
        self.scroll = layout::clamp_scroll(
            self.scroll - pixels,
            content_height,
            layout.panel_body.height,
        );
        // A lista é ancorada à linha: rolar a deixaria solta.
        self.choice = None;
        self.hover.dismiss();
        self.window.request_redraw();
    }

    /// Clique esquerdo (ADR-0027): botão de janela, borda de resize ou drag
    /// region do cabeçalho; depois o que o painel tem -- um grupo da guia, o
    /// rodapé, o controle de uma linha.
    pub(crate) fn left_pressed(&mut self, env: Env<'_>, measurer: &mut TextMeasurer) -> Press {
        if self.discards(editor_modal::Input::MousePress) {
            return Press::Nothing;
        }
        self.ensure_content(env, measurer);
        self.hover.dismiss();
        let style = env.style;
        let resize_border = env.config.appearance.window_controls.resize_border as f32;
        let point = self.cursor_logical();
        // O menu do campo aberto é modal para o mouse: um clique num item o
        // arma (age no release), qualquer outro só o fecha, e em nenhum dos
        // dois casos chega ao que está por baixo.
        self.drop_stale_field_menu();
        if self.field_menu.is_some() {
            self.press_field_menu(env, point);
            return Press::Nothing;
        }
        // No macOS, `Ctrl`+clique esquerdo é o clique secundário.
        if is_macos() && self.modifiers.ctrl && self.open_field_menu(env, measurer) {
            return Press::Nothing;
        }
        if !is_macos() {
            if let Some(hit) = tab_bar::point_in_window_button(
                style,
                false,
                self.logical_width,
                bar_height(style),
                point,
            ) {
                // Só arma: dispara no release (`left_released`). O
                // redraw mostra o estado pressionado (ADR-0066).
                self.pressed_window_button = Some(hit);
                self.window.request_redraw();
                return Press::Nothing;
            }
            if let Some(direction) = self.resize_direction(style, resize_border, point) {
                let _ = self.window.drag_resize_window(direction);
                return Press::Nothing;
            }
            if point.1 < header_height(style) {
                titlebar_drag(&self.window, &mut self.last_titlebar_click, true);
                return Press::Nothing;
            }
        }
        // O diálogo de pendências cobre a janela inteira: só ele recebe o
        // clique.
        if self.dialog.is_some() {
            self.arm_dialog(env, measurer, point);
            return Press::Nothing;
        }
        // A lista aberta é modal: um clique escolhe um item (no release) ou a
        // fecha (no press), e em nenhum dos dois casos chega ao que está por
        // baixo.
        if self.choice.is_some() {
            self.arm_choice(env, point);
            return Press::Nothing;
        }
        let hit = self.hit_at(env, point);
        // Um clique fora do chip e dos botões do conflito cancela a captura.
        if self.capturing.is_some()
            && !matches!(
                hit,
                Some(Hit::Control(
                    _,
                    ControlPart::Chip(_) | ControlPart::Segment(_)
                ))
            )
        {
            self.capturing = None;
            self.invalidate();
        }
        // Botão e item só armam: agem no release (ADR-0081). O que recebe o
        // foco ou o arraste de texto age já no press.
        match hit {
            Some(hit) if self.defers(hit) => {
                self.armed = Some(Armed::Hit(hit));
                self.window.request_redraw();
                Press::Nothing
            }
            hit => self.activate_hit(env, measurer, hit, point),
        }
    }

    /// O alvo do clique age (no release, ou no press se for de texto).
    fn activate_hit(
        &mut self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        hit: Option<Hit>,
        point: (f32, f32),
    ) -> Press {
        match hit {
            Some(Hit::Group(group)) => {
                self.focus = Focus::Sidebar;
                self.select_group(group);
                Press::Nothing
            }
            Some(Hit::Footer(button)) => self.press_footer(button),
            Some(Hit::Banner(button)) => {
                self.commit_edit();
                self.press_banner(button)
            }
            // Somente leitura (RF-16.22) ou linha indisponível por dependência
            // (ADR-0068 §10): o clique só leva o foco à linha.
            Some(Hit::Restore(index) | Hit::Control(index, _) | Hit::Accessory(index))
                if self.row_blocked(index) =>
            {
                self.commit_edit();
                self.focus = Focus::Row(index);
                self.window.request_redraw();
                Press::Nothing
            }
            Some(Hit::Restore(index)) => {
                self.commit_edit();
                self.focus = Focus::Row(index);
                if let Some(action) = self.content().row(index).and_then(|row| row.action) {
                    self.shortcuts.reset(action);
                } else if let Some(option) = self.option_at(index) {
                    self.draft.reset(option);
                }
                self.invalidate();
                Press::Nothing
            }
            // A lixeira ao lado do token: alterna o "apagar o guardado".
            Some(Hit::Accessory(index)) => {
                self.commit_edit();
                self.focus = Focus::Row(index);
                self.token.blur();
                self.toggle_token_delete();
                self.window.request_redraw();
                Press::Nothing
            }
            Some(Hit::Control(index, part)) => {
                self.click_control(env, measurer, index, part, point);
                Press::Nothing
            }
            Some(Hit::Row(index)) => {
                // O campo de filtro: o clique começa a digitar.
                if matches!(self.content().blocks.get(index), Some(Block::Filter { .. })) {
                    self.focus = Focus::Row(index);
                    self.begin_or_continue_edit(env, measurer, index, EditPart::Filter, point);
                    self.window.request_redraw();
                    return Press::Nothing;
                }
                self.commit_edit();
                self.focus = Focus::Row(index);
                // A linha de um tema escolhe o tema; a de um perfil, o perfil (e,
                // no duplo clique, abre o editor).
                let profile = self.profile_of_row(index);
                if !(self.file.allows_edit()
                    && (self.choose_theme(index) || self.choose_profile(index)))
                {
                    self.window.request_redraw();
                } else if let Some(item) = profile {
                    self.note_profile_click(item);
                }
                Press::Nothing
            }
            None => {
                self.commit_edit();
                Press::Nothing
            }
        }
    }

    /// O botão esquerdo foi solto: acaba o arraste de seleção de um campo e
    /// dispara o botão de janela armado pelo press, se o cursor ainda está
    /// sobre ele -- disparar no press deixava o release cair na janela de
    /// trás.
    pub(crate) fn left_released(&mut self, env: Env<'_>, measurer: &mut TextMeasurer) -> Press {
        if self.discards(editor_modal::Input::MouseRelease) {
            return Press::Nothing;
        }
        self.dragging_field = false;
        self.clear_dialog_pressed();
        if let Some(armed) = self.armed.take() {
            // Apaga o estado armado mesmo sem disparar.
            self.window.request_redraw();
            return self.release_armed(env, measurer, armed);
        }
        let armed = self.pressed_window_button.take();
        if armed.is_none() || is_macos() {
            return Press::Nothing;
        }
        // Apaga o estado pressionado (ADR-0066) mesmo sem disparar.
        self.window.request_redraw();
        let style = env.style;
        let released_over = tab_bar::point_in_window_button(
            style,
            false,
            self.logical_width,
            bar_height(style),
            self.cursor_logical(),
        );
        match tab_bar::window_button_release(armed, released_over) {
            Some(WindowButtonHit::Minimize) => Press::Minimize,
            Some(WindowButtonHit::MaximizeRestore) => {
                self.window.set_maximized(!self.window.is_maximized());
                Press::Nothing
            }
            Some(WindowButtonHit::Close) => self.request_close(),
            None => Press::Nothing,
        }
    }

    /// A janela perdeu o foco: um press armado num botão de janela não
    /// recebe mais o release correspondente.
    pub(crate) fn focus_lost(&mut self) {
        let window_button = self.pressed_window_button.take().is_some();
        self.clear_dialog_pressed();
        let armed = self.armed.take().is_some();
        // O menu do campo não sobrevive a perder o foco.
        let menu = self.field_menu.take().is_some();
        if window_button || armed || menu {
            self.window.request_redraw();
        }
    }

    /// O alvo sob `point` no mesmo tipo de `armed`, para comparar com ele.
    fn armed_at(
        &mut self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        armed: Armed,
        point: (f32, f32),
    ) -> Option<Armed> {
        match armed {
            Armed::Hit(_) => {
                self.ensure_content(env, measurer);
                self.hit_at(env, point).map(Armed::Hit)
            }
            Armed::DialogButton(_) | Armed::DialogCheckbox => {
                let layout = self.dialog_layout(env, measurer)?;
                Self::dialog_target(&layout, point)
            }
            Armed::ChoiceItem(_) => {
                let layout = self.choice_layout(env)?;
                choice_list::hit(&layout, point).map(Armed::ChoiceItem)
            }
            Armed::FieldMenuItem(_) => {
                let (_, items, layout) = self.field_menu_view(env)?;
                overlay::field_menu_hit(&layout, point)
                    .filter(|&index| items[index].enabled)
                    .map(Armed::FieldMenuItem)
            }
        }
    }

    /// O release (ou a perda de foco) desarma o botão do diálogo.
    fn clear_dialog_pressed(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            dialog.set_pressed(None);
        }
    }

    /// O botão ou a caixa de marcar do diálogo sob `point`.
    fn dialog_target(layout: &overlay::DialogLayout, point: (f32, f32)) -> Option<Armed> {
        if overlay::checkbox_hit(layout, point) {
            Some(Armed::DialogCheckbox)
        } else {
            overlay::dialog_hit(layout, point).map(Armed::DialogButton)
        }
    }

    /// O release de um alvo armado: age se o cursor ainda está sobre ele.
    fn release_armed(&mut self, env: Env<'_>, measurer: &mut TextMeasurer, armed: Armed) -> Press {
        let point = self.cursor_logical();
        let over = self.armed_at(env, measurer, armed, point);
        match crate::input::release_on_armed(Some(armed), over) {
            Some(Armed::Hit(hit)) => self.activate_hit(env, measurer, Some(hit), point),
            Some(Armed::DialogButton(button)) if self.dialog.is_some() => {
                if self.is_action_dialog() {
                    self.answer_action_dialog(button == DialogButton::Confirm)
                } else {
                    self.answer(Self::button_answer(button))
                }
            }
            // A caixa de marcar do diálogo de excluir alterna sem fechá-lo.
            Some(Armed::DialogCheckbox) => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.toggle_checkbox();
                }
                self.window.request_redraw();
                Press::Nothing
            }
            Some(Armed::ChoiceItem(index)) => {
                if let Some(list) = &mut self.choice {
                    list.highlighted = index;
                }
                self.select_choice();
                Press::Nothing
            }
            // O item do menu do campo age e fecha o menu; solto fora do item,
            // o menu fica como estava.
            Some(Armed::FieldMenuItem(index)) => {
                self.run_field_menu_item(env, index);
                Press::Nothing
            }
            Some(Armed::DialogButton(_)) | None => Press::Nothing,
        }
    }

    /// O clique neste alvo só age no release (ADR-0081)? Campos de texto,
    /// não: o press leva o foco e começa o arraste de seleção.
    fn defers(&self, hit: Hit) -> bool {
        match hit {
            Hit::Row(index) => {
                !matches!(self.content().blocks.get(index), Some(Block::Filter { .. }))
            }
            Hit::Control(index, part) => !self.edits_text(index, part),
            _ => true,
        }
    }

    /// A parte do controle é um campo de texto da linha `index`?
    fn edits_text(&self, index: usize, part: ControlPart) -> bool {
        self.edit_part_for(index, part).is_some()
    }

    /// O campo de texto que a parte do controle da linha `index` edita, se
    /// ela é um (as linhas de atalho, de perfil e de acesso remoto têm o
    /// clique delas). O clique esquerdo e o direito leem daqui.
    fn edit_part_for(&self, index: usize, part: ControlPart) -> Option<EditPart> {
        let row = self.content().row(index)?;
        if row.action.is_some() || row.profile.is_some() || row.remote.is_some() {
            return None;
        }
        edit_part_at(&row.control, part)
    }

    /// Press com o diálogo aberto: arma o botão ou a caixa sob o cursor; fora
    /// deles, nada.
    fn arm_dialog(&mut self, env: Env<'_>, measurer: &mut TextMeasurer, point: (f32, f32)) {
        let Some(layout) = self.dialog_layout(env, measurer) else {
            return;
        };
        self.armed = Self::dialog_target(&layout, point);
        let pressed = match self.armed {
            Some(Armed::DialogButton(button)) => Some(button),
            _ => None,
        };
        if let Some(dialog) = &mut self.dialog {
            dialog.set_pressed(pressed);
        }
        self.window.request_redraw();
    }

    /// Press com a lista aberta: arma o item sob o cursor; fora do menu a
    /// fecha já no press.
    fn arm_choice(&mut self, env: Env<'_>, point: (f32, f32)) {
        let Some(layout) = self.choice_layout(env) else {
            self.choice = None;
            return;
        };
        match choice_list::hit(&layout, point) {
            Some(index) => self.armed = Some(Armed::ChoiceItem(index)),
            None if choice_list::contains(&layout, point) => {}
            None => self.choice = None,
        }
        self.window.request_redraw();
    }

    /// Clique num botão do rodapé. Descartar e Salvar indisponíveis não fazem
    /// nada. Salvar confirma antes o campo em edição -- o que está digitado
    /// entra no que se grava -- e só sai se nada ficou recusado.
    fn press_footer(&mut self, button: FooterButton) -> Press {
        match button {
            FooterButton::OpenFile => {
                self.focus = Focus::Footer(FooterButton::OpenFile);
                self.window.request_redraw();
                Press::OpenFile
            }
            FooterButton::Discard if self.available_buttons().contains(&button) => {
                self.focus = Focus::Footer(button);
                self.discard();
                Press::Nothing
            }
            FooterButton::Save if self.available_buttons().contains(&button) => {
                self.focus = Focus::Footer(button);
                self.commit_edit();
                if self.can_save() {
                    Press::Save
                } else {
                    Press::Nothing
                }
            }
            FooterButton::Discard | FooterButton::Save => Press::Nothing,
        }
    }

    /// Descartar (RF-16.15): nenhuma pendência, e a tela volta a mostrar o que
    /// o arquivo diz.
    fn discard(&mut self) {
        self.editing = None;
        self.choice = None;
        self.dragging_field = false;
        self.capturing = None;
        self.draft.discard();
        self.shortcuts.discard();
        self.profiles.discard();
        self.token.discard();
        self.import = None;
        self.invalidate();
    }

    /// Clique numa parte do controle da linha `index`.
    fn click_control(
        &mut self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        index: usize,
        part: ControlPart,
        point: (f32, f32),
    ) {
        self.focus = Focus::Row(index);
        // Uma linha de atalho: o chip entra em captura, e os dois botões do
        // conflito respondem (RF-16.29, RF-16.30).
        if let Some(action) = self.content().row(index).and_then(|row| row.action) {
            self.commit_edit();
            match part {
                ControlPart::Chip(chip) => self.click_chip(index, chip, action),
                ControlPart::Segment(button) => self.answer_conflict(button == 0),
                _ => {}
            }
            self.window.request_redraw();
            return;
        }
        // Uma linha do grupo Perfis: os três botões, ou o `X` de um perfil.
        if let Some(target) = self.content().row(index).and_then(|row| row.profile) {
            self.commit_edit();
            self.click_profile(index, target, part);
            self.window.request_redraw();
            return;
        }
        // Uma linha do grupo "Acesso remoto": o campo do token, ou o botão que
        // apaga o guardado.
        if let Some(target) = self.content().row(index).and_then(|row| row.remote) {
            self.click_remote(target, part);
            self.window.request_redraw();
            return;
        }
        let Some(option) = self.option_at(index) else {
            self.commit_edit();
            return;
        };
        let control = self.content().row(index).map(|row| row.control.clone());
        // Um campo de texto: o clique leva o foco e põe o cursor onde se clicou.
        if let Some(edit) = control
            .as_ref()
            .and_then(|control| edit_part_at(control, part))
        {
            self.begin_or_continue_edit(env, measurer, index, edit, point);
            self.window.request_redraw();
            return;
        }
        match (control, part) {
            (Some(ControlView::Toggle { .. }), _) => {
                self.commit_edit();
                self.toggle(option);
            }
            (Some(ControlView::Segmented { .. }), ControlPart::Segment(segment)) => {
                self.commit_edit();
                self.choose_segment(option, segment);
            }
            (Some(ControlView::Choice { .. }), _) => {
                self.commit_edit();
                self.open_choice(env, measurer, index);
            }
            (Some(ControlView::GitPoll { .. }), ControlPart::GitToggle) => {
                self.commit_edit();
                self.toggle_git(option);
            }
            (Some(ControlView::List { .. }), ControlPart::ListRemove(item)) => {
                self.commit_edit();
                if interact::list_remove(&mut self.draft, option, item) {
                    self.invalidate();
                }
            }
            (Some(ControlView::List { .. }), ControlPart::ListAdd) => {
                self.commit_edit();
                self.add_list_item(index, option);
            }
            _ => self.commit_edit(),
        }
        self.window.request_redraw();
    }

    /// Clique numa linha do grupo "Acesso remoto" (ADR-0108 §1). O campo do
    /// token recebe o foco (a edição confirma o que estava em outro campo
    /// antes); o botão alterna o "apagar o guardado" pendente; o estado é só
    /// texto.
    fn click_remote(&mut self, target: RemoteTarget, part: ControlPart) {
        self.commit_edit();
        match (target, part) {
            (RemoteTarget::Token, _) => self.token.focus(),
            (RemoteTarget::Pair, ControlPart::Segment(0)) => self.toggle_pairing(),
            (RemoteTarget::Qr, _) => self.copy_pairing_link(),
            (RemoteTarget::Device(item), ControlPart::ListRemove(_)) => self.revoke_device(item),
            (RemoteTarget::Recreate, _) => self.recreate_identity(),
            (RemoteTarget::Pair | RemoteTarget::Device(_), _) => {}
        }
    }

    /// "Mostrar QR code" pede o QR ao host (um gesto imediato, não uma pendência);
    /// com o QR à vista o mesmo botão é o "Cancelar" e o descarta.
    fn toggle_pairing(&mut self) {
        if self.pairing.qr().is_some() {
            self.pairing.drop_qr(true);
            self.invalidate();
        } else {
            self.pairing.request_show(self.remote_status);
        }
    }

    /// O clique no QR (e `Enter` na linha dele) põe o link de pareamento na área de
    /// transferência: o caminho de quem não pode apontar a câmera (ADR-0108 §2).
    fn copy_pairing_link(&self) {
        if let Some(link) = self.pairing_link() {
            crate::clipboard::copy(link);
        }
    }

    /// O `X` de um aparelho: o diálogo de revogar (destrutivo), com o aparelho que a
    /// linha mostra agora.
    fn revoke_device(&mut self, item: usize) {
        if !host_present(self.remote_status) {
            return;
        }
        let Some(device) = self.pairing.devices().get(item) else {
            return;
        };
        let dialog = ConfirmDialog::revoke_device(&self.catalog, &device.name, device.key);
        self.open_action_dialog(dialog);
    }

    /// "Recriar identidade": o diálogo que diz que todos terão de parear de novo.
    fn recreate_identity(&mut self) {
        if !host_present(self.remote_status) {
            return;
        }
        let dialog = ConfirmDialog::recreate_identity(&self.catalog);
        self.open_action_dialog(dialog);
    }

    fn open_action_dialog(&mut self, dialog: ConfirmDialog) {
        // Um pedido de pareamento em espera já tem o diálogo da frente.
        if self.dialog.is_some() {
            return;
        }
        self.choice = None;
        self.editing = None;
        self.dialog = Some(dialog);
        self.hover.dismiss();
        self.window.request_redraw();
    }

    /// Alterna o "apagar o token guardado" pendente: o rascunho do token muda,
    /// e a tela refaz as linhas.
    fn toggle_token_delete(&mut self) {
        if self.token.toggle_delete() {
            self.invalidate();
        }
    }

    /// Teclas com o campo do token em foco: `Enter`, `Esc` e `Tab` saem do
    /// campo (o que está digitado fica pendente, para o Salvar; só Descartar o
    /// tira), o resto edita o texto mascarado -- colar traz a área de
    /// transferência, que é zerada assim que entra.
    fn key_token(&mut self, event: &KeyEvent, env: Env<'_>) {
        match &event.logical_key {
            Key::Named(NamedKey::Escape | NamedKey::Enter) => self.token.blur(),
            Key::Named(NamedKey::Tab) => {
                self.token.blur();
                self.move_focus(env, self.modifiers.shift);
            }
            key => {
                if self.token.key(key, event.text.as_deref(), self.modifiers) == MaskedKey::Paste {
                    self.token.paste_from(&mut SystemClipboard);
                }
            }
        }
        // O número de pontos e a validação saem do conteúdo.
        self.invalidate();
    }

    /// O índice do bloco da linha do token, se o grupo em vista a tem.
    fn token_block(&self) -> Option<usize> {
        self.content.as_ref()?.blocks.iter().position(
            |block| matches!(block, Block::Row(row) if row.remote == Some(RemoteTarget::Token)),
        )
    }

    /// Acrescenta um item vazio ao fim da lista da linha `index` e põe o
    /// primeiro campo dele em edição. O conteúdo medido ainda é o antigo --
    /// a edição nasce direto, sem lê-lo.
    fn add_list_item(&mut self, index: usize, option: &OptionDef) {
        if let Some(item) = interact::list_add(&mut self.draft, option) {
            self.invalidate();
            self.editing = Some(Editing::new(
                index,
                EditPart::ListFirst(item),
                String::new(),
            ));
        }
    }

    /// O perfil da lista que a linha `index` mostra, se a linha é de perfil.
    fn profile_of_row(&self, index: usize) -> Option<usize> {
        match self.content().row(index)?.profile? {
            ProfileTarget::Item(item) => Some(item),
            _ => None,
        }
    }

    /// Escolhe o perfil da linha `index`, se a linha é de perfil: a linha inteira
    /// é o alvo do clique, como a de um tema. **Só escolhe** (o destaque e o
    /// alvo do teclado): abrir o editor é do lápis, do duplo clique e do `Enter`
    /// (ADR-0080 §7).
    fn choose_profile(&mut self, index: usize) -> bool {
        let Some(item) = self.profile_of_row(index) else {
            return false;
        };
        self.profiles.select(item);
        self.import = None;
        self.invalidate();
        true
    }

    /// Um clique simples numa linha de perfil: se completa um duplo clique com
    /// o anterior -- na mesma linha, dentro do `DOUBLE_CLICK_THRESHOLD` do app,
    /// o mesmo da barra de abas --, abre o editor.
    fn note_profile_click(&mut self, item: usize) {
        let (double, next) = interact::profile_row_click(
            self.last_profile_click,
            item,
            Instant::now(),
            DOUBLE_CLICK_THRESHOLD,
        );
        self.last_profile_click = next;
        if double {
            self.request_profile_editor(item);
        }
    }

    /// O clique numa parte de uma linha do grupo Perfis. Os controles do
    /// formulário (campo, autenticação, listas, "Esquecer") são da janela do
    /// editor, que os trata; esta tela só vê os botões, o lápis e o `X` de um
    /// perfil, e a lista de importar.
    fn click_profile(&mut self, index: usize, target: ProfileTarget, part: ControlPart) {
        match content::profile_click(target, part) {
            content::ProfileClick::AddLocal => self.add_profile(false),
            content::ProfileClick::AddSsh => self.add_profile(true),
            content::ProfileClick::OpenImport => self.open_import(),
            content::ProfileClick::ToggleCandidate(item) => {
                if let Some(list) = &mut self.import {
                    list.toggle(item);
                    self.invalidate();
                }
            }
            content::ProfileClick::ImportChecked => self.import_checked(),
            content::ProfileClick::CancelImport => {
                self.import = None;
                self.invalidate();
            }
            content::ProfileClick::Delete(item) => {
                self.profiles.select(item);
                self.delete_profile(item);
            }
            // O lápis: escolhe a linha e abre o editor.
            content::ProfileClick::EditProfile(item) => {
                self.choose_profile(index);
                self.request_profile_editor(item);
            }
            content::ProfileClick::Select => {
                self.choose_profile(index);
            }
            content::ProfileClick::Edit(_)
            | content::ProfileClick::OpenAuth
            | content::ProfileClick::ListRemove(..)
            | content::ProfileClick::ListAdd(_)
            | content::ProfileClick::Nothing => {}
        }
    }

    /// "+ Perfil local" e "+ Perfil SSH" abrem o editor com um perfil **novo**
    /// daquele tipo. Nada entra na lista antes do OK (ADR-0080 §7): cancelar não
    /// cria nada.
    fn add_profile(&mut self, ssh: bool) {
        use msg::settings::profiles as p;
        self.import = None;
        if self.profile_editor.is_some() {
            return;
        }
        self.editor_request = Some(if ssh {
            self.profiles
                .open_editor_new_ssh(&p::new_ssh_name(&self.catalog))
        } else {
            self.profiles
                .open_editor_new_local(&p::new_local_name(&self.catalog), NEW_LOCAL_BADGE)
        });
        self.invalidate();
    }

    /// "Importar do ~/.ssh/config": lê o arquivo e abre a lista no lugar do
    /// formulário. `PORECATU_SSH_CONFIG` aponta para outro arquivo (a prova de
    /// verificação); o `~` e os `Include` seguem a pasta pessoal de verdade.
    fn open_import(&mut self) {
        let result = match dirs::home_dir() {
            Some(home) => {
                let path = std::env::var_os(SSH_CONFIG_ENV)
                    .map(PathBuf::from)
                    .unwrap_or_else(|| porecatu_config::default_ssh_config_path(&home));
                porecatu_config::read_ssh_config(
                    &path,
                    &home,
                    &porecatu_config::local_user_name(),
                    &self.profiles.ssh_destinations(),
                )
            }
            None => Ok(porecatu_config::SshConfigImport {
                file_found: false,
                candidates: Vec::new(),
            }),
        };
        self.import = Some(ImportList::from_result(result));
        self.invalidate();
    }

    /// "Importar marcados": um perfil SSH por linha marcada, nas alterações
    /// pendentes. Sem nada marcado, a lista fica como está.
    fn import_checked(&mut self) {
        let Some(list) = self.import.take() else {
            return;
        };
        let chosen = list.chosen();
        if chosen.is_empty() {
            self.import = Some(list);
            return;
        }
        self.profiles.add_imported(&chosen);
        self.invalidate();
    }

    /// O `X` de um perfil: abre o diálogo de excluir (RF-20.4). Num perfil SSH
    /// que nenhum outro compartilha, o diálogo leva a caixa "Apagar também a
    /// senha e a passphrase salvas", marcada.
    fn delete_profile(&mut self, item: usize) {
        let Some(info) = self.profiles.delete_info(item) else {
            return;
        };
        self.choice = None;
        self.editing = None;
        self.dialog = Some(ConfirmDialog::delete_profile(
            &self.catalog,
            &info.name,
            item,
            info.offers_forget,
        ));
        self.hover.dismiss();
        self.window.request_redraw();
    }

    /// Resposta de um diálogo de ação -- o de excluir perfil, o de revogar, o de
    /// recriar a identidade e o de pareamento. Excluir tira o perfil da lista --
    /// uma alteração pendente: o arquivo só muda no Salvar, e o cofre só esquece o
    /// que a caixa pediu **nesse** Salvar. Revogar e recriar são gestos imediatos:
    /// o pedido sai para o host (`RemoteRequest`). Parear aceita o pedido de
    /// pareamento; recusar e `Esc` o recusam. Cancelar não faz nada.
    fn answer_action_dialog(&mut self, confirm: bool) -> Press {
        let Some(dialog) = self.dialog.take() else {
            return Press::Nothing;
        };
        match dialog.action {
            DialogAction::DeleteProfile(item) if confirm => {
                self.profiles.delete(item, dialog.checkbox_checked());
                self.invalidate();
            }
            DialogAction::RevokeDevice(_) | DialogAction::RecreateIdentity => {
                if let Some(request) = dialog_request(&dialog.action, confirm) {
                    self.pairing.request(request);
                }
            }
            DialogAction::PairDevice(_) => self.pairing.answer_prompt(confirm),
            _ => {}
        }
        // Um pedido de pareamento que esperava este diálogo passa à frente.
        self.ensure_pairing_dialog();
        self.window.request_redraw();
        Press::Nothing
    }

    /// O diálogo aberto é um de ação (e não o de pendências)?
    fn is_action_dialog(&self) -> bool {
        self.dialog.as_ref().is_some_and(|dialog| {
            matches!(
                dialog.action,
                DialogAction::DeleteProfile(_)
                    | DialogAction::RevokeDevice(_)
                    | DialogAction::RecreateIdentity
                    | DialogAction::PairDevice(_)
            )
        })
    }

    /// O diálogo aberto tem a caixa de marcar do excluir perfil? `Espaço` só a
    /// alterna nele.
    fn is_delete_dialog(&self) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(|dialog| matches!(dialog.action, DialogAction::DeleteProfile(_)))
    }

    /// Escolhe o tema da linha `index`, se a linha é de tema (RF-16.24): a
    /// linha inteira é o alvo do clique.
    fn choose_theme(&mut self, index: usize) -> bool {
        let Some(ControlView::Themes { name, .. }) =
            self.content().row(index).map(|row| row.control.clone())
        else {
            return false;
        };
        let Some(option) = self.option_at(index) else {
            return false;
        };
        interact::choose_value(&mut self.draft, option, &name);
        self.invalidate();
        true
    }

    /// Clique na parte de um campo: se o campo já é o que está em edição, só
    /// move o cursor (e arma o arraste); senão confirma o outro e começa a
    /// editar este, com o cursor onde se clicou.
    fn begin_or_continue_edit(
        &mut self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        index: usize,
        part: EditPart,
        point: (f32, f32),
    ) {
        if !self.enter_field(index, part) {
            return;
        }
        if let Some(byte) = self.byte_at(env, measurer, point)
            && let Some(editing) = &mut self.editing
        {
            editing.state.click_at(byte);
            self.dragging_field = true;
        }
    }

    /// Põe `part` da linha `index` em edição, confirmando antes o outro campo
    /// se era outro. `false` se o campo não tem texto para editar. O que o
    /// clique esquerdo e o direito têm em comum; o cursor é de cada um.
    fn enter_field(&mut self, index: usize, part: EditPart) -> bool {
        let already = self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.block == index && editing.part == part);
        if !already {
            self.commit_edit();
            let Some(initial) = self.edit_initial(index, part) else {
                return false;
            };
            self.editing = Some(Editing::new(index, part, initial));
        }
        true
    }

    /// O texto com que a edição de `part` na linha `index` começa: o que o
    /// campo mostra (escrito, se a opção escreve os controles; o digitado, se
    /// foi recusado).
    fn edit_initial(&self, index: usize, part: EditPart) -> Option<String> {
        if part == EditPart::Filter {
            return Some(self.filter.clone());
        }
        match (&self.content().row(index)?.control, part) {
            (ControlView::Field { text, .. }, EditPart::Field) => Some(text.clone()),
            (ControlView::GitPoll { seconds, .. }, EditPart::GitSeconds) => Some(seconds.clone()),
            (ControlView::List { items, .. }, EditPart::ListFirst(item)) => {
                items.get(item).map(|item| item.first.clone())
            }
            (ControlView::List { items, .. }, EditPart::ListSecond(item)) => {
                items.get(item).map(|item| item.second.clone())
            }
            _ => None,
        }
    }

    /// A posição, em bytes, do texto do campo em edição que o ponteiro
    /// aponta. Converte o x do mouse com o **mesmo** `editing_text_x` que a
    /// pintura usa.
    fn byte_at(
        &self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        point: (f32, f32),
    ) -> Option<usize> {
        let editing = self.editing.as_ref()?;
        let rect = self.field_rect(env, editing.block, editing.part)?;
        let m = self.metrics(env);
        Some(text_index_in_field(
            &m,
            measurer,
            rect,
            editing.state.text(),
            BODY_FONT,
            point.0,
        ))
    }

    /// O escalar (um ponto) do campo do token que o ponteiro aponta: o texto
    /// mascarado não se mede, mede-se os pontos que a pintura desenha, com a
    /// mesma conta do campo de texto.
    fn token_scalar_at(
        &self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        point: (f32, f32),
    ) -> Option<usize> {
        let block = self.token_block()?;
        let rect = self.control_rect(env, block)?;
        let m = self.metrics(env);
        let byte = text_index_in_field(
            &m,
            measurer,
            rect,
            self.token.display().text(),
            overlay::MASK_FONT,
            point.0,
        );
        Some(byte / crate::masked_field::MASK_CHAR.len_utf8())
    }

    /// O arraste com o botão apertado dentro de um campo: estende a seleção.
    fn drag_selection(&mut self, env: Env<'_>, measurer: &mut TextMeasurer, point: (f32, f32)) {
        if let Some(byte) = self.byte_at(env, measurer, point)
            && let Some(editing) = &mut self.editing
        {
            editing.state.drag_to(byte);
            self.window.request_redraw();
        }
    }

    /// Confirma o campo em edição: o texto vira pendência (ou recusa) no
    /// rascunho. Texto que não mudou desde o começo não cria nada.
    fn commit_edit(&mut self) {
        self.dragging_field = false;
        // O campo do token também é um campo em edição: clicar em outro lugar,
        // `Tab` ou Salvar o confirma -- o que está digitado já é pendência.
        self.token.blur();
        let Some(editing) = self.editing.take() else {
            return;
        };
        // O filtro já valeu a cada tecla: nada a confirmar no rascunho.
        if editing.part == EditPart::Filter {
            self.window.request_redraw();
            return;
        }
        if editing.changed()
            && let Some(option) = self.option_at(editing.block)
        {
            // Um valor recusado fica no rascunho, marcado na linha.
            match editing.part {
                EditPart::ListFirst(item) => {
                    interact::list_set_text(
                        &mut self.draft,
                        option,
                        item,
                        false,
                        editing.state.text(),
                    );
                }
                EditPart::ListSecond(item) => {
                    interact::list_set_text(
                        &mut self.draft,
                        option,
                        item,
                        true,
                        editing.state.text(),
                    );
                }
                EditPart::Field | EditPart::GitSeconds | EditPart::Filter => {
                    interact::commit_text(&mut self.draft, option, editing.state.text());
                }
            }
            self.invalidate();
        } else {
            self.window.request_redraw();
        }
    }

    /// `Up`/`Down` num campo numérico: o passo da opção sobre o texto, que é
    /// confirmado na hora -- o campo segue em edição.
    fn step_edit(&mut self, direction: i32) {
        let Some(editing) = &self.editing else {
            return;
        };
        let Some(option) = self.option_at(editing.block) else {
            return;
        };
        let (block, part) = (editing.block, editing.part);
        let Some(next) =
            interact::step_text(&mut self.draft, option, editing.state.text(), direction)
        else {
            return;
        };
        let mut stepped = Editing::new(block, part, next.clone());
        stepped.initial = next;
        self.editing = Some(stepped);
        self.invalidate();
    }

    /// `Up`/`Down` numa linha numérica com o foco, fora de edição.
    fn step_row(&mut self, index: usize, direction: i32) {
        if self.row_blocked(index) {
            return;
        }
        let Some(option) = self.option_at(index) else {
            return;
        };
        let Some(ControlView::Field { text, .. }) = self.content().row(index).map(|r| &r.control)
        else {
            return;
        };
        let text = text.clone();
        if interact::step_text(&mut self.draft, option, &text, direction).is_some() {
            self.invalidate();
        }
    }

    /// Alterna uma opção booleana.
    fn toggle(&mut self, option: &OptionDef) {
        if interact::toggle(&mut self.draft, option) {
            self.invalidate();
        }
    }

    /// Escolhe o valor `segment` de um segmentado.
    fn choose_segment(&mut self, option: &OptionDef, segment: usize) {
        if interact::choose_segment(&mut self.draft, option, segment) {
            self.invalidate();
        }
    }

    /// A alternância do Git: desligar grava `0`; ligar volta ao padrão.
    fn toggle_git(&mut self, option: &OptionDef) {
        if interact::toggle_git(&mut self.draft, option) {
            self.invalidate();
        }
    }

    // ---- lista de escolha

    /// Abre a lista da linha `index`: os idiomas achados nos diretórios de
    /// `locales/` (com o do valor em vista, mesmo que o arquivo dele tenha
    /// sumido), ou os valores nomeados da opção.
    fn open_choice(&mut self, env: Env<'_>, measurer: &mut TextMeasurer, index: usize) {
        let Some(option) = self.option_at(index) else {
            return;
        };
        let EditValue::String(current) = self.draft.value(option) else {
            return;
        };
        let values: Vec<String> = match option.control {
            Control::Language => {
                let mut found = language::available_languages(&self.locale_dirs);
                if !found.contains(&current) {
                    found.push(current.clone());
                    found.sort();
                }
                found
            }
            Control::Choice(choices) => choices.iter().map(|c| (*c).to_owned()).collect(),
            // O `[shell]` (vazio) e os perfis declarados, na ordem do arquivo;
            // o valor em vista entra mesmo que o perfil dele tenha sumido.
            Control::ProfileChoice => {
                let mut found = vec![String::new()];
                found.extend(
                    self.draft
                        .file_config()
                        .profiles
                        .list
                        .iter()
                        .map(|profile| profile.id.clone()),
                );
                if !found.contains(&current) {
                    found.push(current.clone());
                }
                found
            }
            _ => return,
        };
        let profiles = self.draft.file_config().profiles.list.clone();
        let Some(anchor) = self.control_rect(env, index) else {
            return;
        };
        let items = values
            .into_iter()
            .map(|value| {
                let label = match option.control {
                    Control::Language => value.clone(),
                    Control::ProfileChoice => {
                        content::profile_choice_label(&self.catalog, &profiles, &value)
                    }
                    _ => choice_label(&self.catalog, &value),
                };
                ChoiceItem {
                    label: choice_list::fit_label(&label, env.config, anchor.width, measurer),
                    value,
                }
            })
            .collect();
        self.choice = Some(ChoiceList::open(index, items, &current));
        self.window.request_redraw();
    }

    /// Onde a lista aberta fica, ancorada ao controle da linha dela.
    fn choice_layout(&self, env: Env<'_>) -> Option<ChoiceLayout> {
        let list = self.choice.as_ref()?;
        let anchor = self.control_rect(env, list.block)?;
        Some(choice_list::layout(
            list,
            anchor,
            env.config,
            self.logical_width,
            self.logical_height,
        ))
    }

    /// Escolhe o item realçado da lista e a fecha.
    fn select_choice(&mut self) {
        let Some(list) = self.choice.take() else {
            return;
        };
        if let (Some(option), Some(value)) = (self.option_at(list.block), list.highlighted_value())
        {
            interact::choose_value(&mut self.draft, option, value);
            self.invalidate();
        }
        self.window.request_redraw();
    }

    // ---- menu de clique direito do campo (ADR-0115 §7, RF-10.31)

    /// Uma superfície modal é dona da janela: o diálogo de pendências ou de
    /// ação, a lista de escolha, uma captura de atalho ou o editor de perfil.
    /// Com uma delas aberta o botão direito não faz nada, e o menu que
    /// estivesse aberto cai.
    fn field_menu_blocked(&self) -> bool {
        self.dialog.is_some()
            || self.choice.is_some()
            || self.capturing.is_some()
            || self.profile_editor.is_some()
    }

    /// Fecha o menu se o campo dele sumiu (a edição acabou, o grupo mudou, o
    /// token perdeu o foco) ou se uma superfície modal tomou a janela. Chamada
    /// no começo de cada evento que olha o menu e de cada quadro.
    fn drop_stale_field_menu(&mut self) {
        if let Some(menu) = self.field_menu
            && !field_menu_target_alive(
                menu.target,
                self.editing.is_some(),
                self.token.is_focused(),
                self.field_menu_blocked(),
            )
        {
            self.field_menu = None;
        }
    }

    /// As linhas do menu de `target`, do campo vivo; `None` se o campo sumiu.
    fn field_menu_items_for(
        &self,
        target: MenuField,
    ) -> Option<[FieldMenuItem; FIELD_MENU_ITEM_COUNT]> {
        match target {
            MenuField::Editing => self.editing.as_ref().map(Editing::menu_items),
            MenuField::Token => self.token.is_focused().then(|| self.token.menu_items()),
        }
    }

    /// O menu aberto, as linhas dele e onde ficam na janela -- a única
    /// geometria para o realce, o clique e a pintura.
    fn field_menu_view(
        &self,
        env: Env<'_>,
    ) -> Option<(
        FieldContextMenu<MenuField>,
        [FieldMenuItem; FIELD_MENU_ITEM_COUNT],
        overlay::TerminalMenuLayout,
    )> {
        let menu = self.field_menu?;
        let items = self.field_menu_items_for(menu.target)?;
        let layout = overlay::layout_field_menu(
            menu.anchor,
            env.config,
            self.logical_width,
            self.logical_height,
        );
        Some((menu, items, layout))
    }

    /// O campo de texto sob `point`, com o mesmo teste do clique esquerdo
    /// (`hit_at` e a regra de cada linha): um campo que o clique esquerdo
    /// não poria em edição -- linha somente leitura, ou indisponível -- não é
    /// alvo do direito também.
    fn field_target_at(&self, env: Env<'_>, point: (f32, f32)) -> Option<FieldTarget> {
        match self.hit_at(env, point)? {
            Hit::Control(index, part) => {
                if self.row_blocked(index) {
                    return None;
                }
                if self.content().row(index)?.remote == Some(RemoteTarget::Token) {
                    // Sem cofre o campo não aceita foco, nem menu.
                    return (!self.token.unavailable()).then_some(FieldTarget::Token(index));
                }
                self.edit_part_for(index, part)
                    .map(|part| FieldTarget::Edit(index, part))
            }
            // O filtro do grupo Atalhos: a linha inteira é o campo.
            Hit::Row(index)
                if matches!(self.content().blocks.get(index), Some(Block::Filter { .. })) =>
            {
                Some(FieldTarget::Edit(index, EditPart::Filter))
            }
            _ => None,
        }
    }

    /// O botão direito (e `Ctrl`+clique no macOS, por `left_pressed`): abre o
    /// menu do campo sob o cursor. Com o menu já aberto, fecha-o, como todo
    /// clique fora; fora de um campo, não faz nada.
    pub(crate) fn right_pressed(&mut self, env: Env<'_>, measurer: &mut TextMeasurer) -> Press {
        if self.discards(editor_modal::Input::MousePress) {
            return Press::Nothing;
        }
        self.ensure_content(env, measurer);
        self.hover.dismiss();
        self.drop_stale_field_menu();
        if self.field_menu.take().is_some() {
            self.window.request_redraw();
            return Press::Nothing;
        }
        self.open_field_menu(env, measurer);
        Press::Nothing
    }

    /// Abre o menu sobre o campo sob o cursor, dando ao campo o foco que um
    /// clique esquerdo daria -- confirma o outro campo em edição, põe este em
    /// edição -- e o cursor pela regra do clique direito: **dentro** da
    /// seleção ela fica (o menu corta ou copia o que se vê selecionado),
    /// **fora** o cursor vai ao ponto. Abre com o primeiro item habilitado
    /// realçado, como o menu do terminal. `false` se não há campo ali.
    fn open_field_menu(&mut self, env: Env<'_>, measurer: &mut TextMeasurer) -> bool {
        if self.field_menu_blocked() {
            return false;
        }
        let point = self.cursor_logical();
        let Some(target) = self.field_target_at(env, point) else {
            return false;
        };
        let field = match target {
            FieldTarget::Edit(block, part) => {
                self.focus = Focus::Row(block);
                if !self.enter_field(block, part) {
                    return false;
                }
                if let Some(byte) = self.byte_at(env, measurer, point)
                    && let Some(editing) = &mut self.editing
                {
                    editing.place_caret_for_menu(byte);
                }
                MenuField::Editing
            }
            FieldTarget::Token(block) => {
                // O ponto é medido antes de confirmar o outro campo, que
                // invalida o conteúdo medido.
                let scalar = self.token_scalar_at(env, measurer, point);
                self.focus = Focus::Row(block);
                self.commit_edit();
                self.token.focus();
                if let Some(scalar) = scalar {
                    self.token.place_caret_for_menu(scalar);
                }
                MenuField::Token
            }
        };
        // O direito não começa arraste de seleção.
        self.dragging_field = false;
        let Some(items) = self.field_menu_items_for(field) else {
            return false;
        };
        let mut menu = FieldContextMenu::new(field, point);
        menu.highlight_first_enabled(&items);
        self.field_menu = Some(menu);
        self.hover.dismiss();
        self.window.request_redraw();
        true
    }

    /// Press esquerdo com o menu aberto: num item habilitado o arma (age no
    /// release, ADR-0081); fora do menu, num item esmaecido ou no divisor,
    /// só fecha o menu -- e o clique não chega ao que está por baixo.
    fn press_field_menu(&mut self, env: Env<'_>, point: (f32, f32)) {
        let Some((_, items, layout)) = self.field_menu_view(env) else {
            self.field_menu = None;
            return;
        };
        match overlay::field_menu_hit(&layout, point) {
            Some(index) if items[index].enabled => self.armed = Some(Armed::FieldMenuItem(index)),
            _ => self.field_menu = None,
        }
        self.window.request_redraw();
    }

    /// O ponteiro sobre o menu: o item habilitado sob ele é o realce; fora
    /// das linhas o realce some, e sobre um item esmaecido não muda.
    fn field_menu_hover(&mut self, env: Env<'_>, point: (f32, f32)) {
        let Some((mut menu, items, layout)) = self.field_menu_view(env) else {
            self.field_menu = None;
            return;
        };
        let before = menu.highlighted();
        match overlay::field_menu_hit(&layout, point) {
            Some(index) => menu.set_highlight_item(index, &items),
            None => menu.set_highlight(None),
        }
        self.field_menu = Some(menu);
        self.window.set_cursor(CursorIcon::Default);
        if menu.highlighted() != before {
            self.window.request_redraw();
        }
    }

    /// O teclado do menu aberto: setas e `Enter` como nos outros menus, `Esc`
    /// fecha só o menu, o resto é engolido.
    fn key_field_menu(&mut self, key: &Key) {
        let Some(mut menu) = self.field_menu else {
            return;
        };
        let Some(items) = self.field_menu_items_for(menu.target) else {
            self.field_menu = None;
            return;
        };
        match field_menu_key(&mut menu, key, &items) {
            FieldMenuKey::Nothing => self.field_menu = Some(menu),
            FieldMenuKey::Close => self.field_menu = None,
            FieldMenuKey::Run(action) => {
                self.field_menu = None;
                self.run_field_menu_action(menu.target, action);
            }
        }
        self.window.request_redraw();
    }

    /// O release sobre o item `index` armado: age e fecha o menu.
    fn run_field_menu_item(&mut self, env: Env<'_>, index: usize) {
        let Some((menu, items, _)) = self.field_menu_view(env) else {
            return;
        };
        self.field_menu = None;
        if let Some(item) = items.get(index).filter(|item| item.enabled) {
            self.run_field_menu_action(menu.target, item.action);
        }
        self.window.request_redraw();
    }

    /// Aplica a ação ao campo vivo, com os efeitos de uma tecla de edição: o
    /// filtro reage ao texto (`sync_filter`), o token refaz o número de
    /// pontos e a validação (`invalidate`), e a janela redesenha.
    fn run_field_menu_action(&mut self, target: MenuField, action: FieldMenuAction) {
        match target {
            MenuField::Editing => {
                if let Some(editing) = &mut self.editing {
                    editing.run_menu_action(action, &mut SystemClipboard);
                }
                self.sync_filter();
            }
            MenuField::Token => {
                self.token.run_menu_action(action, &mut SystemClipboard);
                self.invalidate();
            }
        }
        self.window.request_redraw();
    }

    // ---- teclado

    pub(crate) fn modifiers_changed(&mut self, state: ModifiersState) {
        self.modifiers = modifiers_from(state);
    }

    /// `Ctrl` no Windows e no Linux, `Cmd` no macOS: o modificador de
    /// `Ctrl+S` (RF-16.10), o mesmo que o campo de texto lê para `Ctrl+A`.
    fn primary(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.modifiers.super_
        } else {
            self.modifiers.ctrl
        }
    }

    /// Teclas da janela (RF-16.10, ADR-0059 §3): modo de captura -- o mapa de
    /// teclas do processo não é consultado aqui. `Tab`/`Shift+Tab` percorrem
    /// guia, linhas e rodapé; as setas andam na guia e entre as opções de uma
    /// escolha; `Espaço` alterna; `Enter` confirma campo; `Ctrl+S` salva;
    /// `Esc` fecha -- ou, com um campo ou uma lista abertos, cancela só eles.
    pub(crate) fn key(
        &mut self,
        event: &KeyEvent,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
    ) -> Press {
        if event.state != winit::event::ElementState::Pressed {
            return Press::Nothing;
        }
        if self.discards(editor_modal::Input::Key) {
            return Press::Nothing;
        }
        self.ensure_content(env, measurer);
        self.hover.dismiss();

        // O menu do campo aberto fica com o teclado inteiro: setas e `Enter`
        // andam e acionam, `Esc` fecha **só o menu** (a edição segue, e a
        // janela também), e toda outra tecla -- as de clipboard e `Ctrl+S`
        // inclusive -- é engolida.
        self.drop_stale_field_menu();
        if self.field_menu.is_some() {
            self.key_field_menu(&event.logical_key);
            return Press::Nothing;
        }

        // O diálogo de pendências é modal: só ele lê o teclado.
        if self.dialog.is_some() {
            return self.dialog_key(&event.logical_key);
        }
        // A captura de atalho consome a próxima combinação inteira, inclusive
        // o que seria tecla da própria tela -- `Ctrl+S`, `Esc` (ADR-0059 §3).
        if self.capturing.is_some() {
            return self.capture_key(event);
        }

        let is_save = matches!(
            &event.logical_key,
            Key::Character(text) if text.eq_ignore_ascii_case("s")
        );
        if self.primary() && is_save {
            self.commit_edit();
            return if self.can_save() {
                Press::Save
            } else {
                Press::Nothing
            };
        }
        if self.choice.is_some() {
            self.key_choice(&event.logical_key);
            return Press::Nothing;
        }
        if self.editing.is_some() {
            self.key_editing(event, env);
            return Press::Nothing;
        }
        if self.token.is_focused() {
            self.key_token(event, env);
            return Press::Nothing;
        }

        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.request_close(),
            Key::Named(NamedKey::Tab) => {
                self.move_focus(env, self.modifiers.shift);
                Press::Nothing
            }
            Key::Named(NamedKey::ArrowDown) if self.focus == Focus::Sidebar => {
                self.step_group(1);
                Press::Nothing
            }
            Key::Named(NamedKey::ArrowUp) if self.focus == Focus::Sidebar => {
                self.step_group(-1);
                Press::Nothing
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => self.activate(env, measurer),
            Key::Named(NamedKey::ArrowLeft) => {
                self.step_segmented(-1);
                Press::Nothing
            }
            Key::Named(NamedKey::ArrowRight) => {
                self.step_segmented(1);
                Press::Nothing
            }
            Key::Named(NamedKey::ArrowUp) => {
                if let Focus::Row(index) = self.focus {
                    self.step_row(index, 1);
                }
                Press::Nothing
            }
            Key::Named(NamedKey::ArrowDown) => {
                if let Focus::Row(index) = self.focus {
                    self.step_row(index, -1);
                }
                Press::Nothing
            }
            // O caminho do teclado até a lixeira ao lado do token: `Delete` na
            // linha do token (fora do campo) alterna o "apagar o guardado".
            Key::Named(NamedKey::Delete) => {
                if let Focus::Row(index) = self.focus
                    && !self.row_blocked(index)
                    && self
                        .content()
                        .row(index)
                        .is_some_and(|row| row.remote == Some(RemoteTarget::Token))
                {
                    self.toggle_token_delete();
                }
                Press::Nothing
            }
            _ => Press::Nothing,
        }
    }

    /// `Enter`/`Espaço` no que tem o foco: o botão do rodapé, ou o controle da
    /// linha -- alterna, começa a editar o campo, abre a lista.
    fn activate(&mut self, env: Env<'_>, measurer: &mut TextMeasurer) -> Press {
        match self.focus {
            Focus::Footer(button) => self.press_footer(button),
            Focus::Banner(button) => self.press_banner(button),
            Focus::Row(index) => {
                self.activate_row(env, measurer, index);
                Press::Nothing
            }
            Focus::Sidebar => Press::Nothing,
        }
    }

    fn activate_row(&mut self, env: Env<'_>, measurer: &mut TextMeasurer, index: usize) {
        // O filtro do grupo Atalhos: `Enter` começa a digitar.
        if matches!(self.content().blocks.get(index), Some(Block::Filter { .. })) {
            self.start_edit(index, EditPart::Filter);
            self.window.request_redraw();
            return;
        }
        // Somente leitura (RF-16.22) ou linha indisponível por dependência:
        // nada abre nem alterna.
        if self.row_blocked(index) {
            return;
        }
        // Uma linha de atalho: `Enter` entra em captura do primeiro atalho --
        // ou acrescenta um, se a ação não tem nenhum (RF-16.29).
        if let Some(action) = self.content().row(index).and_then(|row| row.action) {
            let first = self.shortcuts.chords(action).first().copied();
            self.start_capture(action, first);
            return;
        }
        // Uma linha do grupo Perfis: `Enter` num perfil o escolhe e abre o editor
        // (ADR-0080 §7); numa linha da importação, marca ou desmarca.
        if let Some(target) = self.content().row(index).and_then(|row| row.profile) {
            match target {
                ProfileTarget::Item(item) => {
                    self.choose_profile(index);
                    self.request_profile_editor(item);
                }
                ProfileTarget::Candidate(item) => {
                    if let Some(list) = &mut self.import {
                        list.toggle(item);
                        self.invalidate();
                    }
                }
                // O formulário é da janela do editor, e os botões, do clique.
                ProfileTarget::Actions
                | ProfileTarget::ImportActions
                | ProfileTarget::Field(_)
                | ProfileTarget::Auth
                | ProfileTarget::List(_) => {}
            }
            self.window.request_redraw();
            return;
        }
        // Uma linha do grupo "Acesso remoto": `Enter` entra no campo do token
        // (`Delete`, na linha, alterna o "apagar o guardado"), pareia, copia o
        // link, revoga ou recria.
        if let Some(target) = self.content().row(index).and_then(|row| row.remote) {
            match target {
                RemoteTarget::Token => self.token.focus(),
                RemoteTarget::Pair => self.toggle_pairing(),
                RemoteTarget::Qr => self.copy_pairing_link(),
                RemoteTarget::Device(item) => self.revoke_device(item),
                RemoteTarget::Recreate => self.recreate_identity(),
            }
            self.window.request_redraw();
            return;
        }
        let Some(option) = self.option_at(index) else {
            return;
        };
        let Some(control) = self.content().row(index).map(|row| row.control.clone()) else {
            return;
        };
        match control {
            ControlView::Toggle { .. } => self.toggle(option),
            ControlView::GitPoll { on, .. } => {
                if on {
                    self.start_edit(index, EditPart::GitSeconds);
                } else {
                    self.toggle_git(option);
                }
            }
            ControlView::Field { .. } => self.start_edit(index, EditPart::Field),
            ControlView::Choice { .. } => self.open_choice(env, measurer, index),
            // Uma lista com itens abre o primeiro para edição; vazia, ganha o
            // primeiro item -- é o caminho do teclado até o "Adicionar".
            ControlView::List { items, .. } => {
                if items.is_empty() {
                    self.add_list_item(index, option);
                } else {
                    self.start_edit(index, EditPart::ListFirst(0));
                }
            }
            ControlView::Themes { .. } => {
                self.choose_theme(index);
            }
            ControlView::ProfileItem { .. } => {
                self.choose_profile(index);
            }
            ControlView::Segmented { .. }
            | ControlView::Chips { .. }
            | ControlView::Secret { .. }
            | ControlView::Qr { .. }
            | ControlView::Device { .. }
            | ControlView::Danger { .. } => {}
        }
        self.window.request_redraw();
    }

    /// Começa a editar o campo da linha pelo teclado: o cursor no fim.
    fn start_edit(&mut self, index: usize, part: EditPart) {
        if let Some(initial) = self.edit_initial(index, part) {
            self.editing = Some(Editing::new(index, part, initial));
        }
    }

    /// Setas esquerda e direita sobre um segmentado com o foco.
    fn step_segmented(&mut self, delta: i32) {
        let Focus::Row(index) = self.focus else {
            return;
        };
        if self.row_blocked(index) {
            return;
        }
        let Some(ControlView::Segmented {
            selected, labels, ..
        }) = self.content().row(index).map(|row| row.control.clone())
        else {
            return;
        };
        let next = (selected as i32 + delta).clamp(0, labels.len() as i32 - 1) as usize;
        if next != selected
            && let Some(option) = self.option_at(index)
        {
            self.choose_segment(option, next);
        }
    }

    /// Teclas com a lista aberta: setas movem o realce, `Enter` e `Espaço`
    /// escolhem, `Esc` fecha. O resto é engolido.
    fn key_choice(&mut self, key: &Key) {
        match key {
            Key::Named(NamedKey::Escape) => {
                self.choice = None;
                self.window.request_redraw();
            }
            Key::Named(NamedKey::ArrowUp) => {
                if let Some(list) = &mut self.choice {
                    list.move_highlight(-1);
                }
                self.window.request_redraw();
            }
            Key::Named(NamedKey::ArrowDown) => {
                if let Some(list) = &mut self.choice {
                    list.move_highlight(1);
                }
                self.window.request_redraw();
            }
            Key::Named(NamedKey::Enter | NamedKey::Space) => self.select_choice(),
            _ => {}
        }
    }

    /// Teclas com um campo em edição: `Enter` confirma, `Esc` descarta a
    /// digitação, `Tab` confirma e segue, `Up`/`Down` somam o passo num campo
    /// numérico, e o resto edita o texto.
    fn key_editing(&mut self, event: &KeyEvent, env: Env<'_>) {
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.editing = None;
                self.dragging_field = false;
                self.window.request_redraw();
            }
            Key::Named(NamedKey::Enter) => self.commit_edit(),
            Key::Named(NamedKey::Tab) => {
                // Numa lista, `Tab` anda pelos campos dos itens; nas pontas
                // dela sai como de qualquer campo.
                if !self.walk_list_field(self.modifiers.shift) {
                    self.commit_edit();
                    self.move_focus(env, self.modifiers.shift);
                }
            }
            // `Alt+Up`/`Alt+Down` reordenam o item em edição (RF-16.26).
            Key::Named(NamedKey::ArrowUp) if self.modifiers.alt => self.move_list_item(-1),
            Key::Named(NamedKey::ArrowDown) if self.modifiers.alt => self.move_list_item(1),
            Key::Named(NamedKey::ArrowUp) => self.step_edit(1),
            Key::Named(NamedKey::ArrowDown) => self.step_edit(-1),
            Key::Named(NamedKey::Backspace) => {
                if let Some(editing) = &mut self.editing {
                    editing.state.backspace();
                }
                self.window.request_redraw();
            }
            key => {
                if let Some(editing) = &mut self.editing
                    && edit_field_key(
                        &mut editing.state,
                        key,
                        event.text.as_deref(),
                        self.modifiers,
                        None,
                        &mut SystemClipboard,
                    )
                {
                    self.window.request_redraw();
                }
            }
        }
        self.sync_filter();
    }

    /// O filtro vale a cada tecla: o texto do campo em edição vira o filtro e
    /// a lista é refeita (RF-16.28).
    fn sync_filter(&mut self) {
        let Some(editing) = &self.editing else {
            return;
        };
        if editing.part == EditPart::Filter && editing.state.text() != self.filter {
            self.filter = editing.state.text().to_owned();
            self.scroll = 0.0;
            self.invalidate();
        }
    }

    // ---- atalhos (RF-16.28 a RF-16.31)

    /// Entra em captura na linha de `action`: o chip `replacing` é o que a
    /// próxima combinação substitui, ou -- sem ele -- um atalho a acrescentar.
    fn start_capture(&mut self, action: Action, replacing: Option<Chord>) {
        self.commit_edit();
        self.choice = None;
        self.capturing = Some(Capturing {
            action,
            replacing,
            frozen: self.shortcuts.chords(action),
            conflict: None,
        });
        self.invalidate();
    }

    /// Clique no chip `chip` da linha `block`: o chip que mostra uma combinação
    /// a substitui; o "Nenhum atalho" e o chip em captura acrescentam um.
    fn click_chip(&mut self, block: usize, chip: usize, action: Action) {
        let shown = match &self.capturing {
            Some(capturing) if capturing.action == action => capturing.frozen.clone(),
            _ => self.shortcuts.chords(action),
        };
        let tone = match self.content().row(block).map(|row| &row.control) {
            Some(ControlView::Chips { chips }) => chips.get(chip).map(|chip| chip.tone),
            _ => None,
        };
        let replacing = match tone {
            Some(ChipTone::Normal) => shown.get(chip).copied(),
            _ => None,
        };
        self.start_capture(action, replacing);
    }

    /// Substituir (`true`) ou Cancelar (`false`) o conflito pendente
    /// (RF-16.30): substituir dá a combinação à ação e a tira da outra.
    fn answer_conflict(&mut self, replace: bool) {
        let Some(capturing) = self.capturing.take() else {
            return;
        };
        if replace && let Some(conflict) = capturing.conflict {
            self.shortcuts
                .bind(capturing.action, capturing.replacing, conflict.chord);
        }
        self.invalidate();
    }

    /// Uma tecla com a captura em curso (RF-16.29): `Esc` cancela, `Backspace`
    /// remove o atalho, modificador sozinho, tecla morta e o que a gramática
    /// não escreve são ignorados, e uma combinação vira o atalho -- ou, se é
    /// de outra ação, um conflito à espera de resposta.
    fn capture_key(&mut self, event: &KeyEvent) -> Press {
        if event.repeat {
            return Press::Nothing;
        }
        let Some(capturing) = self.capturing.clone() else {
            return Press::Nothing;
        };
        if capturing.conflict.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.answer_conflict(false),
                Key::Named(NamedKey::Enter) => self.answer_conflict(true),
                _ => {}
            }
            return Press::Nothing;
        }
        match Chord::capture(&event.logical_key, self.modifiers) {
            Capture::Ignored => return Press::Nothing,
            Capture::Cancel => self.capturing = None,
            Capture::Remove => {
                if let Some(old) = capturing.replacing {
                    self.shortcuts.unbind(capturing.action, old);
                }
                self.capturing = None;
            }
            Capture::Chord(chord) => match self.shortcuts.holder(chord) {
                // Já é dela: nada muda.
                Some(holder) if holder == capturing.action => self.capturing = None,
                Some(other) => {
                    if let Some(state) = &mut self.capturing {
                        state.conflict = Some(Conflict { chord, other });
                    }
                }
                None => {
                    self.shortcuts
                        .bind(capturing.action, capturing.replacing, chord);
                    self.capturing = None;
                }
            },
        }
        self.invalidate();
        Press::Nothing
    }

    /// `Tab`/`Shift+Tab` num campo de lista: confirma o campo e passa para o
    /// próximo -- nome, valor, próximo item. Devolve `false` nas pontas da
    /// lista, ou fora de uma, e quem chama segue como de qualquer campo.
    fn walk_list_field(&mut self, backwards: bool) -> bool {
        let Some(editing) = &self.editing else {
            return false;
        };
        let block = editing.block;
        let Some(ControlView::List {
            items, two_fields, ..
        }) = self.content().row(block).map(|row| &row.control)
        else {
            return false;
        };
        let Some(next) = editing
            .part
            .next_in_list(items.len(), *two_fields, backwards)
        else {
            return false;
        };
        self.commit_edit();
        if let Some(initial) = self.edit_initial(block, next) {
            self.editing = Some(Editing::new(block, next, initial));
        }
        self.window.request_redraw();
        true
    }

    /// `Alt+Up`/`Alt+Down` com um item de lista em edição: o confirma e o move
    /// uma posição, e a edição o segue. Na ponta da lista não faz nada.
    fn move_list_item(&mut self, delta: i32) {
        let Some(editing) = &self.editing else {
            return;
        };
        let (block, part) = (editing.block, editing.part);
        let Some(item) = part.list_item() else {
            return;
        };
        let Some(option) = self.option_at(block) else {
            return;
        };
        let text = editing.state.text().to_owned();
        let second = matches!(part, EditPart::ListSecond(_));
        interact::list_set_text(&mut self.draft, option, item, second, &text);
        let moved = interact::list_move(&mut self.draft, option, item, delta);
        let part = part.at_item(moved.unwrap_or(item));
        // O texto já está no rascunho: a edição recomeça dele, no item novo.
        self.editing = Some(Editing::new(block, part, text));
        self.invalidate();
    }

    /// Passa o foco ao próximo ponto de parada e leva a linha à vista.
    fn move_focus(&mut self, env: Env<'_>, backwards: bool) {
        let content = self.content();
        let order = focus_order_with_banner(
            &self.banner_kinds(),
            &content.row_indices(),
            &self.available_buttons(),
        );
        self.focus = next_focus(&order, self.focus, backwards);
        if let Focus::Row(index) = self.focus {
            let layout = self.layout(env);
            let content = self.content();
            if let Some(BlockGeometry::Row(row)) = content.geometry.blocks.get(index) {
                self.scroll = layout::clamp_scroll(
                    layout::scroll_to_reveal(
                        self.scroll,
                        row.rect.y,
                        row.rect.height,
                        layout.panel_body.height,
                    ),
                    content.geometry.content_height,
                    layout.panel_body.height,
                );
            }
        }
        self.window.request_redraw();
    }

    /// Seta na guia: o grupo vizinho, parando nas pontas.
    fn step_group(&mut self, delta: i32) {
        let index = Group::ALL
            .iter()
            .position(|group| *group == self.selected_group)
            .unwrap_or(0) as i32;
        let next = (index + delta).clamp(0, Group::ALL.len() as i32 - 1) as usize;
        self.select_group(Group::ALL[next]);
    }

    /// Escolhe o grupo: o painel volta ao topo (RF-16.9). O campo em edição
    /// é confirmado antes -- ele é do grupo que se deixa. É também o que `App`
    /// chama para abrir a tela já num grupo (`open_settings_at`).
    pub(crate) fn select_group(&mut self, group: Group) {
        if group != self.selected_group {
            self.commit_edit();
            self.choice = None;
            self.capturing = None;
            // RF-25.6: sair do grupo invalida o QR.
            if self.selected_group == Group::RemoteAccess && self.pairing.leave_group() {
                self.invalidate();
            }
            self.selected_group = group;
            self.scroll = 0.0;
            self.hover.dismiss();
        }
        // O que o cofre guarda é perguntado a cada vez que o grupo vem à vista
        // (ADR-0108 §1), não em segundo plano.
        if group == Group::RemoteAccess {
            self.token.want_probe();
        }
        if matches!(self.focus, Focus::Row(_)) {
            self.focus = Focus::Sidebar;
        }
        self.window.request_redraw();
    }

    // ---- tooltip no relógio do processo

    /// O próximo prazo da tela: o do tooltip, a próxima virada da contagem do QR
    /// (no máximo 1 s, e só enquanto ele está à vista) e os 120 s do pedido de
    /// pareamento. Sem nada disso, nenhum.
    pub(crate) fn next_wake(&self) -> Option<Instant> {
        [self.hover.next_deadline(), self.pairing.next_wake()]
            .into_iter()
            .flatten()
            .min()
    }

    pub(crate) fn tick(&mut self, now: Instant) {
        let was_visible = self.hover.visible().is_some();
        self.hover.tick(now);
        if was_visible != self.hover.visible().is_some() {
            self.window.request_redraw();
        }
        let tick = self.pairing.tick(now);
        if tick.prompt_expired {
            self.close_pairing_dialog();
        }
        if tick.redraw {
            self.invalidate();
            self.window.request_redraw();
        }
    }

    // ---- acessibilidade

    /// Monta a árvore de acessibilidade e a entrega -- só se houver cliente
    /// conectado, e nunca pede quadro (ADR-0043 §3). Parte do mesmo layout e
    /// do mesmo conteúdo que a pintura lê.
    pub(crate) fn refresh_access_tree(
        &mut self,
        env: Env<'_>,
        measurer: &mut TextMeasurer,
        language: &str,
    ) {
        self.ensure_content(env, measurer);
        let m = self.metrics(env);
        let layout = self.layout(env);
        let groups: Vec<Group> =
            group_items(layout.sidebar, m.sidebar_padding, m.sidebar_item_height)
                .into_iter()
                .map(|(group, _)| group)
                .collect();
        let selected = self.selected_group;
        let has_pending = self.has_pending_changes();
        let catalog = &self.catalog;
        let dialog = self.dialog.as_ref();
        let filter = (selected == Group::Shortcuts).then_some(self.filter.as_str());
        let banner = self
            .content
            .as_ref()
            .and_then(|content| content.banner.as_ref());
        let rows: Vec<&RowView> = self
            .content
            .as_ref()
            .map(|content| {
                content
                    .blocks
                    .iter()
                    .filter_map(|block| match block {
                        Block::Row(row) => Some(&**row),
                        Block::Section(_) | Block::Note { .. } | Block::Filter { .. } => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.access_adapter.update_if_active(|| {
            access::build_settings_tree(
                &layout,
                &groups,
                selected,
                has_pending,
                &rows,
                filter,
                banner,
                dialog,
                catalog,
                language,
            )
        });
    }

    // ---- pintura

    /// Pinta o quadro: painel ao fundo, guia, corpo e rodapé, e -- fora do
    /// macOS -- o cabeçalho por cima. Tudo na camada `Chrome` (ADR-0060 §4); o
    /// tooltip e a lista de escolha na `Popover`. Camada nova nenhuma.
    pub(crate) fn paint(
        &mut self,
        env: Env<'_>,
        pal: &ResolvedPalette,
        term_pal: &ResolvedTermPalette,
        measurer: &mut TextMeasurer,
    ) -> Frame {
        self.ensure_content(env, measurer);
        self.drop_stale_field_menu();
        let m = self.metrics(env);
        let layout = self.layout(env);
        let content = self.content();
        let items = group_items(layout.sidebar, m.sidebar_padding, m.sidebar_item_height);
        let footer = footer_buttons(&m, layout.footer, content.footer_widths);
        let mut pending_groups = self.draft.pending_groups();
        if self.shortcuts.is_dirty() {
            pending_groups.push(Group::Shortcuts);
        }
        // A lista de perfis também marca o grupo (ADR-0060 §2), sem repetir o
        // ponto que as duas opções do topo já acenderam.
        if self.profiles.is_dirty() && !pending_groups.contains(&Group::Profiles) {
            pending_groups.push(Group::Profiles);
        }
        // O token do relay pendente marca o grupo dele, sem repetir o ponto das
        // opções do grupo.
        if self.token.is_dirty() && !pending_groups.contains(&Group::RemoteAccess) {
            pending_groups.push(Group::RemoteAccess);
        }
        // O campo do token em foco se pinta como um campo em edição: os pontos,
        // o cursor e a seleção do `MaskedFieldState` -- nunca o texto.
        let token_editing = if self.token.is_focused() {
            self.token_block().map(|block| Editing {
                block,
                part: EditPart::Field,
                state: self.token.display().clone(),
                initial: String::new(),
            })
        } else {
            None
        };

        let mut out = vec![
            quad(layout.panel, pal.settings_panel_background),
            quad(layout.sidebar, pal.bar_background),
            quad(layout.sidebar_separator, pal.editor_divider),
        ];
        out.extend(paint::paint_body(
            &paint::Input {
                layout: &layout,
                metrics: &m,
                content,
                items: &items,
                footer: &footer,
                selected: self.selected_group,
                focus: self.focus,
                hovered: self.hovered,
                pressed: match self.armed {
                    Some(Armed::Hit(hit)) => Some(hit),
                    _ => None,
                },
                scroll: self.scroll,
                pending_groups: &pending_groups,
                editing: self.editing.as_ref().or(token_editing.as_ref()),
                selection_color: term_pal.selection_background,
                footer_available: self.available_footer(),
                read_only: !self.file.allows_edit(),
                style: env.style,
                pal,
                config: env.config,
                catalog: &self.catalog,
            },
            measurer,
        ));
        if let Some(header) = layout.header {
            out.push(quad(header, pal.bar_background));
            paint_header_title(
                header,
                env.style,
                pal,
                Some(icon::SETTINGS),
                &msg::settings::window_title(&self.catalog),
                &mut out,
            );
            chrome::paint_window_buttons(
                env.style,
                pal,
                self.logical_width,
                header.height,
                self.window.is_maximized(),
                self.hovered_button,
                self.pressed_window_button,
                &mut out,
            );
        }
        let mut frame = Frame::new();
        frame.set_layer(Layer::Chrome, out);
        let mut popover = Vec::new();
        // Borda de 1px da janela, na camada mais alta (um pouco mais escura
        // que o fundo do painel).
        let border = chrome::window_border(
            self.logical_width,
            self.logical_height,
            pal.settings_panel_background,
        );
        if let Some((anchor, text)) = self.hover.visible() {
            popover.extend(overlay::paint_tooltip(
                anchor,
                text,
                env.config,
                pal,
                self.logical_width,
                self.logical_height,
                measurer,
            ));
        }
        if let (Some(list), Some(list_layout)) = (&self.choice, self.choice_layout(env)) {
            popover.extend(choice_list::paint(
                list,
                &list_layout,
                match self.armed {
                    Some(Armed::ChoiceItem(index)) => Some(index),
                    _ => None,
                },
                env.config,
                pal,
            ));
        }
        // O menu do campo (ADR-0115 §7): por cima de tudo na janela, da lista
        // de escolha inclusive -- que nunca está aberta junto com ele.
        if let Some((menu, items, layout)) = self.field_menu_view(env) {
            popover.extend(overlay::paint_field_menu(
                &layout,
                &items,
                menu.highlighted(),
                match self.armed {
                    Some(Armed::FieldMenuItem(index)) => Some(index),
                    _ => None,
                },
                env.config,
                pal,
                &self.catalog,
                measurer,
            ));
        }
        if !popover.is_empty() {
            frame.set_layer(Layer::Popover, popover);
        }
        // O diálogo de pendências, na camada modal desta janela (ADR-0060 §4).
        if let (Some(dialog), Some(layout)) = (&self.dialog, self.dialog_layout(env, measurer)) {
            frame.set_layer(
                Layer::Modal,
                overlay::paint_dialog(
                    &layout,
                    dialog,
                    env.config,
                    pal,
                    self.logical_width,
                    self.logical_height,
                    None,
                    measurer,
                ),
            );
        }
        // ADR-0110: the mask of the screen blocked by the profile editor,
        // over everything and under the border.
        if let Some(mask) =
            self.modal_mask
                .paint(self.logical_width, self.logical_height, pal.dialog_overlay)
        {
            frame.push(Layer::Modal, mask);
        }
        for primitive in border {
            frame.push(Layer::Modal, primitive);
        }
        frame
    }

    /// Submete o quadro. O fundo de limpeza é o do painel, que é o que
    /// ocupa a maior parte da janela.
    pub(crate) fn render(&mut self, gpu: &mut GpuContext, pal: &ResolvedPalette, frame: &Frame) {
        let window = &self.window;
        self.surface
            .render(gpu, pal.settings_panel_background, frame, 1.0, || {
                window.pre_present_notify();
            });
        if self.settle_frames > 0 {
            self.settle_frames -= 1;
            self.window.request_redraw();
        }
    }
}

fn quad(rect: Rect, color: porecatu_render::Color) -> Primitive {
    Primitive::Quad(Quad { rect, color })
}

/// O campo sob o botão direito: um campo de texto de uma linha (o índice do
/// bloco e qual parte da linha), ou o campo mascarado do token do relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldTarget {
    Edit(usize, EditPart),
    Token(usize),
}

/// O campo de texto que `part` de um controle `control` edita, se ela é um:
/// o campo da linha, o número do Git ligado, o campo de um item de lista.
/// A única tabela disto -- o clique esquerdo e o direito leem daqui.
fn edit_part_at(control: &ControlView, part: ControlPart) -> Option<EditPart> {
    match (control, part) {
        (ControlView::Field { .. }, _) => Some(EditPart::Field),
        (ControlView::GitPoll { on: true, .. }, ControlPart::GitNumber) => {
            Some(EditPart::GitSeconds)
        }
        (ControlView::List { .. }, ControlPart::ListField { item, second }) => Some(if second {
            EditPart::ListSecond(item)
        } else {
            EditPart::ListFirst(item)
        }),
        _ => None,
    }
}

/// A posição, em bytes de `text`, que o ponteiro em `point_x` aponta num campo
/// em edição que ocupa `rect`. Converte o x com o **mesmo** `editing_text_x`
/// que a pintura usa -- os dois nunca discordam --, para o texto da edição e
/// para os pontos do campo mascarado.
fn text_index_in_field(
    m: &Metrics,
    measurer: &mut TextMeasurer,
    rect: Rect,
    text: &str,
    font: porecatu_render::FontFace,
    point_x: f32,
) -> usize {
    let width = measurer.measure_width(text, font, m.field_font_size);
    let text_x = paint::editing_text_x(m, rect, width);
    measurer.index_at_offset(text, font, m.field_font_size, point_x - text_x)
}

/// Altura do cabeçalho: a da barra de abas fora do macOS (ADR-0060 §1), zero
/// onde a decoração é nativa. A tela e o editor de perfil a leem daqui.
pub(super) fn header_height(style: &TabBarStyle) -> f32 {
    if is_macos() { 0.0 } else { bar_height(style) }
}

/// Ícone e título à esquerda do cabeçalho (ADR-0060 §1): no `trilha_padding`
/// mais o `padding_left` da aba, o ícone na em de ícone do chrome × `0.8` -- o
/// multiplicador do botão de configurações da barra --, e o título 15px/500
/// depois de um `gap: 8`. A tela leva o ícone `SETTINGS`; o editor de perfil
/// não tem ícone decidido (ADR-0080 §3), e o título começa onde ele começaria.
pub(super) fn paint_header_title(
    header: Rect,
    style: &TabBarStyle,
    pal: &ResolvedPalette,
    glyph: Option<icon::Icon>,
    title: &str,
    out: &mut Vec<Primitive>,
) {
    let icon_size = style.icon_em_size * 0.8;
    let icon_x = style.trilha_padding + style.padding_left;
    let title_x = match glyph {
        Some(glyph) => {
            let icon_width = glyph.ink_width(icon_size);
            out.push(chrome::centered_glyph(
                glyph,
                Rect {
                    x: icon_x,
                    y: header.y,
                    width: icon_width,
                    height: header.height,
                },
                icon_size,
                pal.chrome_icon,
            ));
            icon_x + icon_width + HEADER_GAP_PX
        }
        None => icon_x,
    };
    out.push(Primitive::Text(TextRun {
        origin: (title_x, header.y + (header.height - TITLE_SIZE_PX) / 2.0),
        text: title.to_owned(),
        font: content::TITLE_FONT,
        size_px: TITLE_SIZE_PX,
        color: pal.dialog_title_text,
    }));
}

/// Clique na drag region: duplo clique maximiza/restaura (se `maximizable`), e o
/// resto arrasta a janela. Resolvido no *press*, antes de `drag_window` -- ela
/// entrega o gesto ao loop modal do SO, sem garantia de ver o `Released` de
/// volta (mesma razão de `WindowState::resolve_titlebar_drag`).
pub(super) fn titlebar_drag(window: &Window, last_click: &mut Option<Instant>, maximizable: bool) {
    let now = Instant::now();
    let is_double_click =
        last_click.is_some_and(|at| now.duration_since(at) <= DOUBLE_CLICK_THRESHOLD);
    *last_click = if is_double_click { None } else { Some(now) };
    if !is_double_click {
        let _ = window.drag_window();
    } else if maximizable {
        window.set_maximized(!window.is_maximized());
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::ListItemView;
    use super::*;

    fn field() -> ControlView {
        ControlView::Field {
            text: String::new(),
            width: 0.0,
            right_aligned: false,
            text_width: 0.0,
            placeholder: String::new(),
        }
    }

    #[test]
    fn a_text_field_edits_its_whole_control() {
        assert_eq!(
            edit_part_at(&field(), ControlPart::Whole),
            Some(EditPart::Field)
        );
    }

    #[test]
    fn the_git_number_is_a_field_only_while_the_poll_is_on() {
        let poll = |on| ControlView::GitPoll {
            on,
            seconds: "60".to_owned(),
            text_width: 0.0,
        };
        assert_eq!(
            edit_part_at(&poll(true), ControlPart::GitNumber),
            Some(EditPart::GitSeconds)
        );
        assert_eq!(edit_part_at(&poll(false), ControlPart::GitNumber), None);
        assert_eq!(edit_part_at(&poll(true), ControlPart::GitToggle), None);
    }

    #[test]
    fn a_list_field_is_the_name_or_the_value_of_its_item() {
        let list = ControlView::List {
            items: Vec::<ListItemView>::new(),
            two_fields: true,
            add_label: String::new(),
        };
        assert_eq!(
            edit_part_at(
                &list,
                ControlPart::ListField {
                    item: 2,
                    second: false
                }
            ),
            Some(EditPart::ListFirst(2))
        );
        assert_eq!(
            edit_part_at(
                &list,
                ControlPart::ListField {
                    item: 2,
                    second: true
                }
            ),
            Some(EditPart::ListSecond(2))
        );
        // The buttons of a list are not fields.
        assert_eq!(edit_part_at(&list, ControlPart::ListAdd), None);
        assert_eq!(edit_part_at(&list, ControlPart::ListRemove(0)), None);
    }

    #[test]
    fn the_other_controls_are_not_fields() {
        let toggle = ControlView::Toggle { on: true };
        assert_eq!(edit_part_at(&toggle, ControlPart::Whole), None);
        let choice = ControlView::Choice {
            text: String::new(),
        };
        assert_eq!(edit_part_at(&choice, ControlPart::Whole), None);
    }
}
