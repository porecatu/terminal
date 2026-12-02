// SPDX-License-Identifier: GPL-3.0-or-later

//! A janela de configurações (PRD-016, ADR-0059, ADR-0060): a primeira janela
//! do app que **não** é um workspace de terminal. Vive em `App.settings`,
//! fora de `App.windows` (ADR-0059 §1) -- nenhum handler de janela de
//! terminal a conhece.
//!
//! Nesta etapa é só o esqueleto: janela, cabeçalho, guia e painel vazios, e o
//! ciclo de vida (singleton, centrada sobre a janela de origem, fechada sem
//! encerrar o app). Itens, opções, rodapé, acessibilidade e pendências entram
//! com as tarefas seguintes.

mod actions;
mod catalog;
mod choice_list;
pub(crate) mod closing;
mod content;
mod draft;
mod editor_modal;
mod field_edit;
mod file_state;
mod import_list;
mod interact;
mod layout;
mod paint;
mod phrases;
// Sem consumidor até a janela do editor de perfil (ADR-0080): estado puro,
// testado por inteiro em `profiles_draft`.
#[allow(dead_code)]
mod profile_editor;
mod profile_form;
mod profile_window;
// Sem consumidor até as camadas da tela (grupo, lista, formulário): o modelo é
// dado puro e é testado por inteiro aqui.
#[allow(dead_code)]
mod profiles_draft;
mod remote_access;
mod remote_pairing;
pub(crate) mod save;
mod shortcuts;
mod window;

use porecatu_config::Config;
use porecatu_render::Color;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::window::WindowAttributes;

pub(crate) use catalog::Group;
pub(crate) use content::{Accessory, BannerView, ControlView, RowView};
#[cfg(test)]
pub(crate) use content::{ChipTone, ChipView, ListItemView, StatusTone};
pub(crate) use file_state::Disk;
pub(crate) use layout::{FOOTER_BUTTONS, FooterButton, Layout};
pub(crate) use profile_editor::ProfileEditor;
#[cfg(test)]
pub(crate) use profile_form::rows_for_test as profile_editor_rows_for_test;
#[cfg(test)]
pub(crate) use profile_window::layout_for_test as profile_editor_layout_for_test;
pub(crate) use profile_window::{
    EDITOR_BUTTONS, EditorButton, EditorFocus, EditorPress, ProfileEditorWindow,
};
pub(crate) use remote_access::{TokenWrite, token_change_restarts_host};
pub(crate) use remote_pairing::platform_text;
pub(crate) use remote_pairing::{RemoteRequest, device_rows};
pub(crate) use window::{DialogAnswer, Env, Press, SettingsWindow};

use crate::palette;

/// Trilho da alternância ligada, `#3f8f80` (espec. §1.5, ADR-0060 §3), e o
/// fundo do botão Salvar -- "o par ligado da alternância" (ADR-0060 §4).
pub(crate) const TOGGLE_ON: Color = palette::hex(0x3f, 0x8f, 0x80);
/// Trilho da alternância desligada, `#2a3038` (espec. §1.5, ADR-0060 §3).
pub(crate) const TOGGLE_OFF: Color = palette::hex(0x2a, 0x30, 0x38);

/// Ícone do botão de restaurar padrão: `#727a86` (ADR-0060 §2, o do botão de
/// fechar da aba, espec. §1.7 e §2.14). `ResolvedPalette` o carrega com outro
/// nome (`tab_exited_text`); aqui o nome diz para que ele serve.
pub(crate) const RESTORE_ICON: Color = palette::hex(0x72, 0x7a, 0x86);
/// Fundo do botão de restaurar sob o cursor: `#39404b` (ADR-0060 §2, espec.
/// §1.7).
pub(crate) const RESTORE_HOVER_BACKGROUND: Color = palette::hex(0x39, 0x40, 0x4b);
/// Ícone do botão de restaurar sob o cursor: `#e4e8ee` (ADR-0060 §2).
pub(crate) const RESTORE_HOVER_ICON: Color = palette::hex(0xe4, 0xe8, 0xee);
/// Raio do botão de restaurar: 4px, o do botão de fechar da aba (espec. §1.7).
pub(crate) const RESTORE_RADIUS: f32 = 4.0;

/// Tamanho do título do cabeçalho: o token "título do painel de
/// configurações" `15px / 500` (espec. §1.1, ADR-0060 §1).
pub(crate) const TITLE_SIZE_PX: f32 = 15.0;

/// Espaço entre o ícone e o título do cabeçalho: o `gap: 8` do ADR-0060 §1.
pub(crate) const HEADER_GAP_PX: f32 = 8.0;

/// Posição física de uma janela de `size` centrada sobre a de origem
/// (`origin_position`/`origin_size`), recortada ao monitor dela quando ele é
/// conhecido -- a mesma garantia da cascata de `window.new`
/// (`cascade_position`), para a janela nunca abrir fora da tela. Pura, para
/// ser testável sem janela.
pub(crate) fn centered_position(
    origin_position: (i32, i32),
    origin_size: (u32, u32),
    size: (u32, u32),
    monitor: Option<((i32, i32), (u32, u32))>,
) -> (i32, i32) {
    let mut x = origin_position.0 + (origin_size.0 as i32 - size.0 as i32) / 2;
    let mut y = origin_position.1 + (origin_size.1 as i32 - size.1 as i32) / 2;
    if let Some((mon_pos, mon_size)) = monitor {
        let max_x = mon_pos.0 + mon_size.0 as i32 - size.0 as i32;
        let max_y = mon_pos.1 + mon_size.1 as i32 - size.1 as i32;
        x = x.clamp(mon_pos.0, max_x.max(mon_pos.0));
        y = y.clamp(mon_pos.1, max_y.max(mon_pos.1));
    }
    (x, y)
}

/// Onde uma janela de `size` físico fica centrada sobre `origin`, no monitor
/// dela -- a conta de `centered_position` com a geometria lida da janela do SO.
/// `None` se o SO não diz onde `origin` está.
pub(crate) fn centered_over_window(
    origin: &winit::window::Window,
    size: (u32, u32),
) -> Option<(i32, i32)> {
    let origin_position = origin.outer_position().ok()?;
    let origin_size = origin.outer_size();
    let monitor = origin.current_monitor().map(|m| {
        let position = m.position();
        let size = m.size();
        ((position.x, position.y), (size.width, size.height))
    });
    Some(centered_position(
        (origin_position.x, origin_position.y),
        (origin_size.width, origin_size.height),
        size,
        monitor,
    ))
}

/// Para qual das janelas que não são de terminal um evento vai (ADR-0080 §1):
/// o editor de perfil primeiro, depois a tela de configurações, e o resto é do
/// caminho das janelas de terminal, intocado. Pura, para testar o roteamento
/// com as três janelas sem criá-las.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    ProfileEditor,
    Settings,
    Terminal,
}

pub(crate) fn route<Id: PartialEq>(id: Id, editor: Option<Id>, settings: Option<Id>) -> Route {
    if editor.is_some_and(|editor| editor == id) {
        Route::ProfileEditor
    } else if settings.is_some_and(|settings| settings == id) {
        Route::Settings
    } else {
        Route::Terminal
    }
}

/// Atributos da janela de configurações: os comuns a toda janela do app
/// (`base_window_attributes`: sem decoração nativa fora do macOS, ADR-0027)
/// mais título, tamanho e mínimo, lidos de `[appearance.settings]` (classe C:
/// valem na próxima abertura). `position` já vem centrada sobre a origem
/// (`centered_position`); `None` deixa o sistema escolher.
pub(crate) fn window_attributes(
    title: &str,
    position: Option<(i32, i32)>,
    config: &Config,
    owner: Option<&winit::window::Window>,
) -> WindowAttributes {
    let settings = &config.appearance.settings;
    child_window_attributes(
        title,
        (settings.window_width, settings.window_height),
        (settings.min_width, settings.min_height),
        position,
        owner,
        // ADR-0064: sem minimizar a possuída (ver abaixo); maximizar vale.
        winit::window::WindowButtons::CLOSE | winit::window::WindowButtons::MAXIMIZE,
        winit::window::WindowButtons::all(),
    )
}

/// Atributos da janela do editor de perfil (ADR-0080 §1 a §3): os da tela de
/// configurações -- mesma decoração, mesma dona no Windows, mesmo tipo de
/// diálogo no X11 --, com o tamanho de `[appearance.settings] profile_*` e
/// **só o botão de fechar**: minimizar só ela deixaria a tela desabilitada e
/// sem nada à vista. `owner` é a tela de configurações.
pub(crate) fn profile_editor_window_attributes(
    title: &str,
    position: Option<(i32, i32)>,
    config: &Config,
    owner: &winit::window::Window,
) -> WindowAttributes {
    let settings = &config.appearance.settings;
    child_window_attributes(
        title,
        (
            settings.profile_window_width,
            settings.profile_window_height,
        ),
        (settings.profile_min_width, settings.profile_min_height),
        position,
        Some(owner),
        winit::window::WindowButtons::CLOSE,
        winit::window::WindowButtons::CLOSE,
    )
}

/// ADR-0125: `child` (the settings screen, or the profile editor over it) is
/// declared a modal dialog of `parent` -- `xdg_toplevel.set_parent` plus
/// `xdg_dialog_v1.set_modal` on Wayland, `WM_TRANSIENT_FOR` plus
/// `_NET_WM_STATE_MODAL` on X11, by the patched `winit`. A compositor that
/// honors it (Mutter) gives the focus to the dialog whenever the parent would
/// get it -- a click, alt-tab --, which the `winit` alone cannot do on Wayland
/// (ADR-0124 §4). Called before the window is first shown. Windows has its
/// owner window (ADR-0064), macOS nothing.
pub(crate) fn set_modal_parent(child: &winit::window::Window, parent: &winit::window::Window) {
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        use winit::platform::modal::WindowExtModal;
        child.set_modal_parent(parent);
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    let _ = (child, parent);
}

/// O que a tela e o editor têm em comum. `owned_buttons` são os botões que a
/// janela possuída mantém no Windows, e no macOS (onde a decoração é nativa).
fn child_window_attributes(
    title: &str,
    size: (i32, i32),
    min_size: (i32, i32),
    position: Option<(i32, i32)>,
    owner: Option<&winit::window::Window>,
    owned_buttons: winit::window::WindowButtons,
    mac_buttons: winit::window::WindowButtons,
) -> WindowAttributes {
    #[allow(unused_mut)]
    let mut attributes = crate::base_window_attributes(false)
        .with_title(title)
        .with_inner_size(LogicalSize::new(size.0 as f32, size.1 as f32))
        .with_min_inner_size(LogicalSize::new(min_size.0 as f32, min_size.1 as f32));
    // macOS: decoração nativa **com** título (ADR-0059 §2) -- diferente da
    // janela de terminal, que esconde o título e estende o conteúdo por
    // baixo da barra para pôr as abas ali. Esta não tem barra nossa.
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::WindowAttributesExtMacOS;
        attributes = attributes
            .with_title_hidden(false)
            .with_titlebar_transparent(false)
            .with_fullsize_content_view(false)
            .with_enabled_buttons(mac_buttons);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = mac_buttons;
    // ADR-0064: no Windows, a janela de origem é a **dona** desta. Janela
    // possuída não ganha botão próprio na barra de tarefas (não parecem dois
    // Porecatus abertos), fica sempre na frente da dona e minimiza com ela.
    // Sem minimizar pelo menu do sistema: com as janelas de terminal
    // desabilitadas enquanto esta está aberta (modal), minimizá-la sozinha a
    // esconderia sem ter onde clicar para trazê-la de volta. O botão do
    // cabeçalho minimiza as de terminal (`Press::Minimize`).
    #[cfg(windows)]
    if let Some(owner) = owner {
        use winit::platform::windows::WindowAttributesExtWindows;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = owner.window_handle()
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            attributes = attributes
                .with_owner_window(win32.hwnd.get())
                .with_enabled_buttons(owned_buttons);
        }
    }
    #[cfg(not(windows))]
    let _ = (owner, owned_buttons);
    // No X11, a janela de configurações se declara diálogo
    // (`_NET_WM_WINDOW_TYPE_DIALOG`): gerenciador tiling (i3, bspwm...) a
    // deixa flutuar sobre a de terminal em vez de dividir a tela com ela.
    // Em Wayland o atributo é ignorado; a janela pai e a modalidade vêm de
    // `set_modal_parent` (ADR-0125), nos dois.
    // Os mesmos sistemas em que o winit tem o módulo `platform::x11`.
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        use winit::platform::x11::{WindowAttributesExtX11, WindowType};
        attributes = attributes.with_x11_window_type(vec![WindowType::Dialog]);
    }
    if let Some((x, y)) = position {
        attributes = attributes.with_position(PhysicalPosition::new(x, y));
    }
    attributes
}

/// As linhas de opção de `group`, montadas sobre o `Config` padrão e o
/// catálogo pt_BR, para os testes da árvore de acessibilidade.
#[cfg(test)]
pub(crate) fn rows_for_test(group: Group) -> Vec<RowView> {
    use porecatu_render::TextMeasurer;

    let config = porecatu_config::Config::default();
    let metrics = layout::Metrics::from_config(&config, 52.0);
    let key = content::ContentKey {
        group,
        panel_width_bits: (config.appearance.settings.window_width as f32 - metrics.sidebar_width)
            .to_bits(),
        generation: 0,
    };
    content::build(
        key,
        &draft::Draft::new(&config),
        &content::ViewExtras::default(),
        &crate::messages::test_support::pt_br(),
        &metrics,
        &mut TextMeasurer::new(),
    )
    .blocks
    .into_iter()
    .filter_map(|block| match block {
        content::Block::Row(row) => Some(*row),
        content::Block::Section(_)
        | content::Block::Note { .. }
        | content::Block::Filter { .. } => None,
    })
    .collect()
}

/// As linhas do grupo "Perfis" -- os botões e uma por perfil da fixture --,
/// montadas sobre o `Config` padrão e o catálogo pt_BR, para os testes da árvore
/// de acessibilidade. O segundo perfil (`prod-web-01`) é o escolhido.
#[cfg(test)]
pub(crate) fn profile_list_rows_for_test() -> Vec<RowView> {
    use porecatu_render::TextMeasurer;

    let config = porecatu_config::Config::default();
    let metrics = layout::Metrics::from_config(&config, 52.0);
    let mut draft = profile_form::fixture_draft();
    draft.select(1);
    let key = content::ContentKey {
        group: Group::Profiles,
        panel_width_bits: (config.appearance.settings.window_width as f32 - metrics.sidebar_width)
            .to_bits(),
        generation: 0,
    };
    content::build(
        key,
        &draft::Draft::new(&config),
        &content::ViewExtras {
            profiles: Some(&draft),
            ..content::ViewExtras::default()
        },
        &crate::messages::test_support::pt_br(),
        &metrics,
        &mut TextMeasurer::new(),
    )
    .blocks
    .into_iter()
    .filter_map(|block| match block {
        content::Block::Row(row) => Some(*row),
        content::Block::Section(_)
        | content::Block::Note { .. }
        | content::Block::Filter { .. } => None,
    })
    .collect()
}

/// As linhas do grupo "Acesso remoto" com o relay conectado, o QR à vista e dois
/// aparelhos pareados -- o primeiro conectado agora --, no catálogo pt_BR, para os
/// testes da árvore de acessibilidade.
#[cfg(test)]
pub(crate) fn remote_pairing_rows_for_test() -> Vec<RowView> {
    use porecatu_render::TextMeasurer;

    let config = porecatu_config::Config::default();
    let metrics = layout::Metrics::from_config(&config, 52.0);
    let key = content::ContentKey {
        group: Group::RemoteAccess,
        panel_width_bits: (config.appearance.settings.window_width as f32 - metrics.sidebar_width)
            .to_bits(),
        generation: 0,
    };
    let matrix = crate::remote::qr::qr_matrix("porecatu://pair?v=0").expect("fits");
    let devices: Vec<remote_pairing::DeviceRow> = [("Pixel", true), ("iPad", false)]
        .into_iter()
        .map(|(name, connected)| remote_pairing::DeviceRow {
            key: [name.len() as u8; 32],
            name: name.to_owned(),
            platform: porecatu_remote::DevicePlatform::Android,
            paired_at: "2026-11-15T14:03:00Z".to_owned(),
            last_seen: None,
            connected,
        })
        .collect();
    let mut token = remote_access::RemoteToken::new();
    token.set_presence(Ok(true));
    let view = remote_access::RemoteAccessView {
        status: crate::remote::RemoteStatus::Connected,
        token: token.view(),
        qr: Some(remote_access::QrView {
            matrix: &matrix,
            secs: 272,
        }),
        devices: &devices,
    };
    content::build(
        key,
        &draft::Draft::new(&config),
        &content::ViewExtras {
            remote: Some(&view),
            ..content::ViewExtras::default()
        },
        &crate::messages::test_support::pt_br(),
        &metrics,
        &mut TextMeasurer::new(),
    )
    .blocks
    .into_iter()
    .filter_map(|block| match block {
        content::Block::Row(row) => Some(*row),
        _ => None,
    })
    .collect()
}

/// Um `Layout` de tamanho fixo para os testes da árvore de acessibilidade,
/// com ou sem o cabeçalho nosso (sem ele é o macOS).
#[cfg(test)]
pub(crate) fn layout_for_test(with_header: bool) -> Layout {
    let settings = porecatu_config::Config::default().appearance.settings;
    layout::layout(
        settings.window_width as f32,
        settings.window_height as f32,
        if with_header { 52.0 } else { 0.0 },
        settings.sidebar_width as f32,
        54.0,
    )
}

/// Uma faixa montada sobre o `Config` padrão e o catálogo pt_BR, para os testes
/// da árvore de acessibilidade: a de arquivo inválido (`invalid`) ou a de
/// conflito.
#[cfg(test)]
pub(crate) fn content_banner_for_test(invalid: bool) -> BannerView {
    use porecatu_render::TextMeasurer;

    let config = porecatu_config::Config::default();
    let metrics = layout::Metrics::from_config(&config, 52.0);
    let banner = if invalid {
        file_state::Banner::Invalid(
            porecatu_config::parse(
                "[terminal.font
",
            )
            .unwrap_err(),
        )
    } else {
        file_state::Banner::Conflict
    };
    let key = content::ContentKey {
        group: Group::General,
        panel_width_bits: 700.0_f32.to_bits(),
        generation: 0,
    };
    content::build(
        key,
        &draft::Draft::new(&config),
        &content::ViewExtras {
            banner: Some(&banner),
            ..content::ViewExtras::default()
        },
        &crate::messages::test_support::pt_br(),
        &metrics,
        &mut TextMeasurer::new(),
    )
    .banner
    .expect("a faixa")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_over_the_origin_window() {
        assert_eq!(
            centered_position((100, 100), (1000, 800), (900, 640), None),
            (150, 180)
        );
    }

    #[test]
    fn a_window_larger_than_the_origin_is_centered_outward() {
        assert_eq!(
            centered_position((100, 100), (400, 300), (900, 640), None),
            (-150, -70)
        );
    }

    #[test]
    fn is_clamped_to_the_monitor_of_the_origin() {
        // Origem colada ao canto inferior direito de um monitor 1920x1080: a
        // janela centrada vazaria; fica presa dentro dele.
        let monitor = Some(((0, 0), (1920, 1080)));
        assert_eq!(
            centered_position((1500, 900), (400, 300), (900, 640), monitor),
            (1020, 440)
        );
        // E no canto oposto, o recorte é pelo lado de lá.
        assert_eq!(
            centered_position((0, 0), (200, 200), (900, 640), monitor),
            (0, 0)
        );
    }

    #[test]
    fn respects_a_monitor_that_does_not_start_at_the_origin() {
        let monitor = Some(((-1920, 0), (1920, 1080)));
        let (x, y) = centered_position((-1900, 20), (300, 300), (900, 640), monitor);
        assert!(x >= -1920 && x + 900 <= 0);
        assert!(y >= 0 && y + 640 <= 1080);
    }

    #[test]
    fn an_event_goes_to_the_editor_first_then_the_settings_then_the_terminals() {
        let (terminal, settings, editor) = (1_u64, 2_u64, 3_u64);
        // As três abertas.
        assert_eq!(
            route(editor, Some(editor), Some(settings)),
            Route::ProfileEditor
        );
        assert_eq!(
            route(settings, Some(editor), Some(settings)),
            Route::Settings
        );
        assert_eq!(
            route(terminal, Some(editor), Some(settings)),
            Route::Terminal
        );
        // Sem o editor, o id dele não é de ninguém: cai no caminho de terminal.
        assert_eq!(route(editor, None, Some(settings)), Route::Terminal);
        assert_eq!(route(settings, None, Some(settings)), Route::Settings);
        // Sem nenhuma das duas, tudo é de terminal.
        assert_eq!(route(settings, None, None), Route::Terminal);
    }

    #[test]
    fn a_monitor_smaller_than_the_window_pins_to_its_corner() {
        let monitor = Some(((10, 20), (500, 400)));
        assert_eq!(
            centered_position((10, 20), (500, 400), (900, 640), monitor),
            (10, 20)
        );
    }
}
