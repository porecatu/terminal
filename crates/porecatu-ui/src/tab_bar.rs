// SPDX-License-Identifier: GPL-3.0-or-later

//! Layout e hit-testing da barra de abas -- função pura, sem `wgpu` e sem
//! janela (docs/arquitetura.md seção 7): `(Workspace, TabBarStyle,
//! TextMeasurer) -> TabBarLayout`. Cobre a geometria de trilha da espec.
//! visual §2.2, §2.3, §2.5, §2.6, a rolagem do §2.18 (`overflow_state`) e a
//! geometria de arraste do §2.19 (`drag_target`). Desde a F3 etapa 3,
//! também a geometria da pílula de grupo (§2.4). Desde a F3 etapa 4, grupo
//! colapsado não gera `TabRect` nenhum (§2.4: "suas abas somem da barra")
//! e a pílula ganha um ponto por aba, com a cor do indicador (RF-2.16), e um alvo de hit-test
//! próprio (`TabBarHit::Pill`). Desde a F3 etapa 6, `drag_target` cruza
//! fronteira de grupo (ADR-0021 §4) e `group_drag_target_index`/
//! `pill_rect` cobrem o arraste do rótulo do grupo inteiro (espec.
//! §2.19.1). Pintura (`chrome.rs`) e wiring de clique/rename/arraste
//! (`lib.rs`) ficam do outro lado da fronteira -- este módulo não sabe de
//! `wgpu` nem de `winit`.
//!
//! **`fit_width` não encolhe mais rótulo nem nome de pílula** (mudança de
//! performance pós-F3, fora da espec. §2.18 -- ver o comentário da função):
//! ela é hoje um sinônimo de [`layout`]. Rótulo e nome de pílula ficam
//! sempre no teto; a trilha rola inteira (`overflow_state`) quando não
//! cabe.
//!
//! `porecatu-config` ainda não existe: os valores de [`TabBarStyle`] são
//! constantes com a chave TOML de origem no comentário, no mesmo padrão de
//! `palette.rs` (F1). Valor sem chave é geometria fixa da espec. visual,
//! citada por seção.

use std::collections::{HashMap, HashSet};

use porecatu_core::{GroupId, InsertAt, TabId, UnpinTarget, Workspace};
use porecatu_render::{FontFace, Rect, SansWeight, TextMeasurer, icon};

/// Tamanho da fonte de interface do sistema, em pixels lógicos, lido do
/// sistema (ADR-0123, que revê o ADR-0119): rótulo da aba, nome do grupo e
/// campo de renomear; não segue `[terminal.font] size` nem o zoom de sessão.
/// Nos testes, `SYSTEM_UI_FONT_FALLBACK_PX`, para a geometria não depender
/// da máquina.
pub fn system_ui_font_size() -> f32 {
    #[cfg(test)]
    {
        porecatu_render::SYSTEM_UI_FONT_FALLBACK_PX
    }
    #[cfg(not(test))]
    {
        porecatu_render::system_ui_font_size()
    }
}

/// Fonte de rótulo de aba (espec. §1.1: "12.5px, rótulo da aba").
const LABEL_FONT: FontFace = FontFace::System {
    weight: SansWeight::Regular,
};

/// Fonte do sistema, mais pesada que o rótulo da aba, por pedido do usuário.
/// `SemiBold` porque a Segoe UI não tem 500 (cairia no 400). O tamanho
/// continua igual ao da aba -- ver `TabBarStyle::pill_font_size`.
pub(crate) const PILL_NAME_FONT: FontFace = FontFace::System {
    weight: SansWeight::SemiBold,
};
/// Contador de abas de cada linha do popover "mover para grupo" (a pílula do
/// grupo não tem mais contador). Fonte do sistema como o resto do popover
/// (experimento visual), não mais o mono da espec. §2.4. Sem chave própria de
/// fonte no TOML.
pub(crate) const PILL_COUNT_FONT: FontFace = FontFace::System {
    weight: SansWeight::Regular,
};
pub(crate) const PILL_COUNT_FONT_SIZE: f32 = 10.0;
/// Pedido do usuário (experimento visual): espaço horizontal entre o nome do
/// grupo e o primeiro botão de aba da pílula colapsada. À direita do último
/// botão a folga é só `tab_gap / 2` (ADR-0129).
const COLLAPSED_ICONS_GAP: f32 = 8.0;

/// Qual dos dois indicadores da aba (espec. §2.17, RF-1.20/RF-1.21) mostrar.
/// Espec. §2.17: "ponto circular 6×6" (`style.indicator_dot_size`, chave
/// `[appearance.groups] collapsed_indicator_size`). Consome largura do
/// rótulo (mais o `internal_gap` reaproveitado como o `gap: 8` da mesma
/// seção) -- não é chrome extra somado ao teto de 180px, é orçamento
/// tirado dele.
/// Só um por vez -- campainha vence atividade quando os dois são
/// verdadeiros (a regra "um ponto só" da espec.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indicator {
    Activity,
    Bell,
}

/// O ícone de uma aba escondida na pílula de um grupo colapsado: um monitor,
/// `monitor-dot` quando a aba tem atividade ou campainha pendente (na cor do
/// indicador) e `monitor-smartphone` quando algum celular a está vendo. O
/// celular vence o indicador (ADR-0112).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollapsedTabIcon {
    /// `monitor`, na cor do rótulo da pílula.
    Plain,
    /// `monitor-dot`, na cor do indicador.
    Unread(Indicator),
    /// `monitor-smartphone`, na cor do rótulo da pílula.
    Remote,
}

/// Em dos ícones de aba da pílula colapsada: a mesma do indicador de "vista
/// no celular" da aba expandida (`viewer_indicator_rect`).
pub(crate) fn collapsed_icon_em(style: &TabBarStyle) -> f32 {
    style.icon_em_size * crate::chrome::ZONE_ICON_SCALE
}

/// Lado do botão de cada aba da pílula colapsada (ADR-0129): o quadrado do
/// "+" do grupo, `right_zone_button_size`. É maior que o maior dos três
/// desenhos (`icon::WIDEST_COLLAPSED_TAB_INK_EM`), então a pílula continua sem
/// mudar de largura quando uma aba troca de `monitor` para `monitor-dot` ou
/// `monitor-smartphone`.
pub(crate) fn collapsed_icon_slot(style: &TabBarStyle) -> f32 {
    style.right_zone_button_size
}

/// O botão da `index`-ésima aba da pílula, em coordenadas de conteúdo: um
/// **quadrado** de `collapsed_icon_slot`, encostados um no outro (sem gap), centrado na
/// vertical da pílula (como o "+" do grupo na aba). É o alvo do clique, o
/// fundo de hover/pressionado e a caixa onde o ícone é centrado.
pub(crate) fn collapsed_icon_box(pill: &GroupPillRect, index: usize, style: &TabBarStyle) -> Rect {
    let side = collapsed_icon_slot(style);
    Rect {
        x: pill.icons_origin_x + index as f32 * side,
        y: pill.rect.y + (pill.rect.height - side) / 2.0,
        width: side,
        height: side,
    }
}

/// Whether some phone is viewing tab `id` (ADR-0112): an entry with an empty
/// list of device names is nobody.
pub(crate) fn is_viewed(viewers: &HashMap<TabId, Vec<String>>, id: TabId) -> bool {
    viewers.get(&id).is_some_and(|names| !names.is_empty())
}

/// The tabs a phone is viewing (ADR-0112): what [`layout_viewed`] takes. Empty
/// (and so without allocation) when no phone is viewing anything.
pub(crate) fn viewed_tabs(viewers: &HashMap<TabId, Vec<String>>) -> HashSet<TabId> {
    viewers
        .keys()
        .copied()
        .filter(|&id| is_viewed(viewers, id))
        .collect()
}

/// The box of the "viewed on a phone" indicator of a track tab (ADR-0112 §2),
/// from the tab's `close_button` rectangle and `style.show_close_button` -- the
/// **one** formula for it, never a computation of its own at the call site:
///
/// - `Always` and `Hover`: a box the width of the **glyph's ink** (the
///   `smartphone` at the em of the fixed zone's buttons), at the **left** of
///   the "x" rectangle, `internal_gap / 2` (4) away, the same height. What the
///   eye measures is the distance between the two **drawings**, not between
///   boxes: the "x" rectangle (25 wide) has ~6.6 px of air on each side of its
///   11.8 px "x", so with the first 25-wide box and `gap: 8` the drawings were
///   ~21 px apart; with this one ~10.6 px (half). Touching the rectangle (6.6)
///   looked glued to the "x". In `Hover` the place of the "x" is reserved (the
///   layout computes its rectangle in every mode), so the box does not depend
///   on the hover.
/// - `Never`: the box **is** the "x" rectangle (the "x" is not there).
pub fn viewer_indicator_rect(close_button: Rect, style: &TabBarStyle) -> Rect {
    match style.show_close_button {
        porecatu_config::CloseButtonVisibility::Never => close_button,
        porecatu_config::CloseButtonVisibility::Always
        | porecatu_config::CloseButtonVisibility::Hover => {
            let width = porecatu_render::icon::SMARTPHONE
                .ink_width(style.icon_em_size * crate::chrome::ZONE_ICON_SCALE);
            Rect {
                x: close_button.x - style.internal_gap / 2.0 - width,
                width,
                ..close_button
            }
        }
    }
}

/// Valores geométricos da barra, hoje fixos no código (ver módulo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabBarStyle {
    /// `[appearance.tabs] tab_height`
    pub tab_height: f32,
    /// `[appearance.tabs] max_width` -- teto do conjunto padding+rótulo+
    /// botão de fechar; na prática nunca é atingido em F2 porque o
    /// rótulo já trunca em `label_max_width` antes disso.
    pub max_width: f32,
    /// Espec. §2.5: "Rótulo 12.5px, max-width: 180px". Sem chave própria
    /// no TOML -- é um comentário sobre `max_width`, não uma chave.
    pub label_max_width: f32,
    /// `[appearance.tabs] padding_left`
    pub padding_left: f32,
    /// `[appearance.tabs] padding_right`
    pub padding_right: f32,
    /// `[appearance.tabs] gap` -- entre abas do mesmo grupo.
    pub tab_gap: f32,
    /// Espec. §2.5: "Aba ... gap: 8" entre o rótulo e o botão de fechar.
    /// Sem chave própria no TOML.
    pub internal_gap: f32,
    /// Espec. §1.7: "Botão de fechar da aba 17×17". Sem chave própria.
    pub close_button_size: f32,
    /// Espec. §2.2: "hit-testing dá 2px de folga em volta do botão de
    /// fechar". Sem chave própria.
    pub close_button_hit_slop: f32,
    /// Respiro horizontal **dentro** de cada botão de ícone -- fechar da
    /// aba, "+" (do grupo e o de aba solta), caret da pílula e o botão da
    /// zona fixa à direita. Some de cada lado, deixando o botão mais
    /// largo que alto; a altura não muda.
    ///
    /// Sem origem na espec., que desenha esses botões quadrados: pedido
    /// do usuário. Valor de trabalho, no mesmo espírito de
    /// `RENAME_FIELD_HEIGHT` -- ajustar se ficar visualmente errado.
    pub icon_button_padding_x: f32,
    /// `[appearance.groups] wrapper_padding`
    pub wrapper_padding: f32,
    /// `[appearance.groups] gap` -- entre grupos, e também o gap da
    /// trilha antes do botão de nova aba (espec. §2.2: "Trilha ...
    /// gap: 6" é o mesmo valor, aplicado aos mesmos filhos diretos).
    pub trilha_gap: f32,
    /// Respiro entre o conteúdo da trilha e as bordas da barra, nos
    /// quatro lados. A espec. §2.2 não dá padding à trilha: o primeiro
    /// wrapper encosta na esquerda e todos encostam no topo e na base da
    /// barra. Pedido do usuário ("deixe-os um pouco afastados das
    /// bordas"). Entra na altura da barra ([`bar_height`]) e desloca todo
    /// o conteúdo do layout -- inclusive o hit-testing, que trabalha nas
    /// mesmas coordenadas.
    ///
    /// O valor é o **da própria espec. §2.5**, que descreve a barra como
    /// "aba h30 + padding 6px da barra": os 6px que ela dá à barra e a
    /// implementação nunca teve. Uma tentativa com 4px pareceu não ter
    /// respiro nenhum embaixo, mas o valor não era a causa -- o recorte da
    /// trilha em `chrome::paint` vinha de uma cópia velha da altura da
    /// barra e cortava as abas antes do respiro. Uma tentativa de reduzir
    /// só o horizontal em 2px (campo à parte do vertical) não ficou bem em
    /// tela -- revertida, os dois eixos voltam a compartilhar este valor.
    pub trilha_padding: f32,
    /// Lado do "+" de **dentro de um grupo explícito** (o de um run solto é
    /// do tamanho do botão de menu do app). Herda o "30×30" que a espec.
    /// §2.6 dava ao botão de nova aba global. Desde o ADR-0082 os botões da
    /// zona fixa (sessões, configurações) e o "+" avulso têm o lado do botão
    /// de menu do app ([`app_menu_button_size`]); este é só o que cabe na
    /// aba de um grupo. Sem chave própria no TOML.
    pub right_zone_button_size: f32,
    /// `[appearance.tabs] show_new_tab_button` -- governa o "+" de cada
    /// grupo, que desde a remoção do botão global é o único botão de nova
    /// aba da barra.
    pub show_new_tab_button: bool,
    /// `[appearance.tabs] show_app_menu_button` -- `false` oculta o botão de
    /// menu do app e a trilha recua até [`left_inset`] (ADR-0079).
    pub show_app_menu_button: bool,
    /// `[appearance.tabs] show_profile_badge` -- `false` esconde o badge de
    /// perfil em todas as abas (RF-7.14).
    pub show_profile_badge: bool,
    /// `[appearance.tabs] show_close_button` -- `Never` tira o `X` do hit
    /// test; `Hover` só o desenha com o cursor na aba (`chrome::paint`).
    pub show_close_button: porecatu_config::CloseButtonVisibility,
    /// Tamanho da fonte de interface do sistema ([`system_ui_font_size`],
    /// ADR-0123); não segue `[terminal.font] size`. Em `DEFAULT`, o
    /// fallback fixo da plataforma.
    pub font_size: f32,
    /// `[appearance.groups] label_padding_left` -- pílula (espec. §2.4).
    /// 10px, 2px a mais que o `label_padding_left` da espec (8) -- pedido
    /// do usuário.
    pub pill_padding_left: f32,
    /// `[appearance.groups] label_padding_right`
    pub pill_padding_right: f32,
    /// Espec. §2.4: "gap: 7" entre nome/contador/caret da pílula (o swatch
    /// que a espec também intercala saiu -- ver [`GroupPillRect`]). Sem
    /// chave própria no TOML (mesmo padrão de `internal_gap`).
    pub pill_gap: f32,
    /// Tamanho do nome da pílula, o mesmo do rótulo da aba
    /// ([`system_ui_font_size`], ADR-0123): meio pixel de diferença lado a
    /// lado só faz o nome parecer de outra fonte. O **peso**, no entanto,
    /// diverge da aba -- ver [`PILL_NAME_FONT`].
    pub pill_font_size: f32,
    /// `[appearance.groups] label_max_width` -- teto do nome (RF-2.12): o
    /// da aba (180) menos os 41px de cromo da §2.18, valor citado direto da
    /// espec, não recalculado (a nota do TOML já registra a derivação).
    pub pill_name_max_width: f32,
    /// Largura reservada ao caret no flex da pílula. **Não** é o tamanho
    /// de fonte com que ele é desenhado: a face de ícones avança 1 em e
    /// desenha menos que isso, então quem pinta usa uma em maior (ver
    /// `chrome::PILL_CARET_ICON_SIZE`) e este valor cobre só o desenho.
    /// Vem do caret mais largo dos dois, para a pílula não mudar de
    /// largura ao colapsar. Espec. §2.4, item 4: "▶ 8px" -- o desenho de
    /// hoje é maior, junto com o resto dos ícones. Sem chave no TOML.
    pub pill_caret_size: f32,
    /// `[appearance.tabs.overflow] scroll_step` -- passo da roda do mouse.
    pub overflow_scroll_step: f32,
    /// `[appearance.window_controls] button_width` -- ADR-0027.
    pub window_button_width: f32,
    /// Só o botão de fechar fica na barra: o gerenciador de janelas é de
    /// mosaico (i3, sway...) e minimizar e maximizar não têm o que fazer ali.
    /// Sem chave no TOML -- vem da sessão (`tiling_wm`, ADR-0126).
    pub window_buttons_close_only: bool,
    /// `[appearance.window_controls] gap` -- entre o botão de configurações
    /// e a zona de botões de janela, e também entre os botões de sessões e
    /// configurações (ADR-0083).
    pub window_controls_gap: f32,
    /// `[appearance.window_controls] macos_traffic_light_inset`.
    pub macos_traffic_light_inset: f32,
    /// `[appearance.tabs] icon_em_size` -- em dos ícones do chrome
    /// (`chrome::ICON_EM_SIZE`); a barra só precisa dele para reservar a
    /// zona fixa (o `icon_button_width` do botão de configurações), a
    /// pintura em si mora em `chrome.rs`.
    pub icon_em_size: f32,
    /// `[appearance.tabs] corner_radius` -- também usado por `chrome.rs`
    /// para o botão de nova aba e o de configurações (mesmo token de 6px
    /// da espec. §1.7, RF-4.4).
    pub tab_corner_radius: f32,
    /// `[appearance.tabs.colors] hover_brightness` -- `filter: brightness`
    /// resolvido em CPU (F4 etapa 6, ADR-0032 §2): multiplica os canais
    /// da cor de fundo e clampa, sem primitiva nova em `porecatu-render`.
    pub tab_hover_brightness: f64,
    /// `[appearance.tabs.colors] active_border_width`.
    pub active_border_width: f32,
    /// `[appearance.tabs.colors] inactive_border_width`.
    pub inactive_border_width: f32,
    /// `[appearance.tabs.colors] selected_border_width`.
    pub selected_border_width: f32,
    /// `[appearance.groups] wrapper_corner_radius`.
    pub wrapper_corner_radius: f32,
    /// `[appearance.groups] capsule_alpha`.
    pub capsule_alpha: f64,
    /// `[appearance.groups] glass_border_width` -- rim de 1px da cápsula
    /// **e** da pílula (mesma chave, `[appearance.groups]`).
    pub glass_border_width: f32,
    /// `[appearance.groups] label_corner_radius` -- raio da pílula.
    pub pill_corner_radius: f32,
    /// `[appearance.groups] label_alpha`.
    pub pill_glass_alpha: f64,
    /// `[appearance.groups] shadow` -- liga/desliga a sombra em camadas da
    /// cápsula e da aba solta.
    pub group_shadow_enabled: bool,
    /// `[appearance.groups] badge_tint_strength` -- realce de fronteira do
    /// arraste (espec. §2.19; a prosa da espec. cita .16, o TOML é a fonte
    /// numérica, ver `chrome.rs`).
    pub drag_highlight_tint_strength: f64,
    /// Ponto de status (espec. §2.17): indicador de atividade/campainha da
    /// aba. Sem chave própria em `[appearance.tabs]` -- reaproveita
    /// `[appearance.groups] collapsed_indicator_size`, o mesmo token de 6px
    /// de "ponto de status" da espec. (§1.7), já declarado para os pontos
    /// do grupo colapsado.
    pub indicator_dot_size: f32,
    /// `[appearance.tabs.rename] height`.
    pub rename_field_height: f32,
    /// `[appearance.tabs.rename] width`.
    pub rename_field_width: f32,
    /// O tamanho do rótulo da aba ([`system_ui_font_size`], ADR-0123).
    pub rename_font_size: f32,
    /// `[appearance.tabs.rename] padding_x`.
    pub rename_padding_x: f32,
    /// `[appearance.terminal_frame] margin` -- respiro entre a borda da
    /// janela e o quadro do terminal, nos três lados que não encostam na
    /// barra (`paint::terminal_box_rect`).
    pub terminal_frame_margin: f32,
    /// `[appearance.terminal_frame] padding` -- entre a borda do quadro e a
    /// grade, nos quatro lados.
    pub terminal_frame_padding: f32,
    /// `[appearance.terminal_frame] corner_radius`.
    pub terminal_frame_corner_radius: f32,
    /// `[appearance.terminal_frame] shadow`.
    pub terminal_frame_shadow_enabled: bool,
    /// `[appearance.status_bar] enabled` -- RF-9.1. Desligada, a barra não
    /// desenha **nem ocupa altura**: `status_bar::height` devolve `0.0` e a
    /// grade volta ao tamanho que teria sem ela.
    pub status_bar_enabled: bool,
    /// `[appearance.status_bar] height` -- espec. §2.8. Use
    /// `status_bar::height(style)`, nunca este campo direto: é ele que
    /// aplica o `enabled` acima, e fórmula de geometria copiada em dois
    /// lugares é a armadilha registrada em `chrome::bar_height`.
    pub status_bar_height: f32,
    /// `[appearance.status_bar] padding_x`.
    pub status_bar_padding_x: f32,
    /// `[appearance.status_bar] gap` -- entre segmentos, dentro de cada zona.
    pub status_bar_gap: f32,
    /// `[appearance.status_bar] font_size`.
    pub status_bar_font_size: f32,
}

impl TabBarStyle {
    pub const DEFAULT: Self = Self {
        tab_height: 34.0,
        max_width: 260.0,
        label_max_width: 160.0, // experimento visual: era 180 (aba 229 -> 209)
        padding_left: 10.0,
        padding_right: 6.0,
        tab_gap: 4.0,
        internal_gap: 8.0,
        close_button_size: 17.0,
        close_button_hit_slop: 2.0,
        icon_button_padding_x: 4.0,
        wrapper_padding: 3.0,
        trilha_gap: 6.0,
        trilha_padding: 6.0,
        right_zone_button_size: 30.0,
        show_new_tab_button: true,
        show_app_menu_button: true,
        show_profile_badge: true,
        show_close_button: porecatu_config::CloseButtonVisibility::Always,
        font_size: porecatu_render::SYSTEM_UI_FONT_FALLBACK_PX,
        pill_padding_left: 10.0,
        pill_padding_right: 9.0,
        pill_gap: 7.0,
        pill_font_size: porecatu_render::SYSTEM_UI_FONT_FALLBACK_PX,
        pill_name_max_width: 140.0,
        // `icon::WIDEST_CARET_INK_EM * chrome::PILL_CARET_ICON_SIZE`,
        // fixado aqui porque `TabBarStyle::DEFAULT` é `const` e o
        // tamanho vive do outro lado, em `chrome.rs`; o teste
        // `pill_caret_slot_fits_the_widest_caret` amarra os dois.
        pill_caret_size: 11.8,
        overflow_scroll_step: 90.0,
        window_button_width: 46.0,
        window_buttons_close_only: false,
        window_controls_gap: 3.0,
        macos_traffic_light_inset: 78.0,
        icon_em_size: 20.0,
        tab_corner_radius: 6.0,
        tab_hover_brightness: 1.18,
        active_border_width: 1.0,
        inactive_border_width: 1.0,
        selected_border_width: 1.0,
        wrapper_corner_radius: 8.0,
        capsule_alpha: 0.85,
        glass_border_width: 1.0,
        pill_corner_radius: 6.0,
        pill_glass_alpha: 0.92,
        group_shadow_enabled: true,
        drag_highlight_tint_strength: 0.14,
        indicator_dot_size: 6.0,
        rename_field_height: 20.0,
        rename_field_width: 120.0,
        rename_font_size: porecatu_render::SYSTEM_UI_FONT_FALLBACK_PX,
        rename_padding_x: 5.0,
        terminal_frame_margin: 6.0,
        terminal_frame_padding: 6.0,
        terminal_frame_corner_radius: 6.0,
        terminal_frame_shadow_enabled: true,
        status_bar_enabled: true,
        status_bar_height: 26.0,
        status_bar_padding_x: 12.0,
        status_bar_gap: 16.0,
        status_bar_font_size: 10.5,
    };

    /// Constrói o estilo a partir da config carregada (F4 etapa 2) --
    /// `TabBarStyle::DEFAULT` continua existindo para os testes de layout
    /// puro desta unidade, que não precisam montar um `Config` inteiro.
    /// `TabBarStyle::from_config(&Config::default())` é, campo a campo, o
    /// mesmo valor de `TabBarStyle::DEFAULT` -- amarrado por teste abaixo --,
    /// exceto os tamanhos de fonte, que fora dos testes são os do sistema.
    pub fn from_config(config: &porecatu_config::Config) -> Self {
        let tabs = &config.appearance.tabs;
        let groups = &config.appearance.groups;
        let window_controls = &config.appearance.window_controls;
        let terminal_frame = &config.appearance.terminal_frame;
        let status_bar = &config.appearance.status_bar;
        Self {
            tab_height: tabs.tab_height as f32,
            max_width: tabs.max_width as f32,
            label_max_width: Self::DEFAULT.label_max_width,
            padding_left: tabs.padding_left as f32,
            padding_right: tabs.padding_right as f32,
            tab_gap: tabs.gap as f32,
            internal_gap: Self::DEFAULT.internal_gap,
            close_button_size: Self::DEFAULT.close_button_size,
            close_button_hit_slop: Self::DEFAULT.close_button_hit_slop,
            icon_button_padding_x: tabs.icon_button_padding_x as f32,
            wrapper_padding: groups.wrapper_padding as f32,
            trilha_gap: groups.gap as f32,
            trilha_padding: tabs.trilha_padding as f32,
            right_zone_button_size: Self::DEFAULT.right_zone_button_size,
            show_new_tab_button: tabs.show_new_tab_button,
            show_app_menu_button: tabs.show_app_menu_button,
            show_profile_badge: tabs.show_profile_badge,
            show_close_button: tabs.show_close_button,
            font_size: system_ui_font_size(),
            pill_padding_left: groups.label_padding_left as f32,
            pill_padding_right: groups.label_padding_right as f32,
            pill_gap: Self::DEFAULT.pill_gap,
            pill_font_size: system_ui_font_size(),
            pill_name_max_width: groups.label_max_width as f32,
            pill_caret_size: Self::DEFAULT.pill_caret_size,
            overflow_scroll_step: tabs.overflow.scroll_step as f32,
            window_button_width: window_controls.button_width as f32,
            window_buttons_close_only: crate::tiling_wm::is_tiling(),
            window_controls_gap: window_controls.gap as f32,
            macos_traffic_light_inset: window_controls.macos_traffic_light_inset as f32,
            icon_em_size: tabs.icon_em_size as f32,
            tab_corner_radius: tabs.corner_radius as f32,
            tab_hover_brightness: tabs.colors.hover_brightness,
            active_border_width: tabs.colors.active_border_width as f32,
            inactive_border_width: tabs.colors.inactive_border_width as f32,
            selected_border_width: tabs.colors.selected_border_width as f32,
            wrapper_corner_radius: groups.wrapper_corner_radius as f32,
            capsule_alpha: groups.capsule_alpha,
            glass_border_width: groups.glass_border_width as f32,
            pill_corner_radius: groups.label_corner_radius as f32,
            pill_glass_alpha: groups.label_alpha,
            group_shadow_enabled: groups.shadow,
            drag_highlight_tint_strength: groups.badge_tint_strength,
            indicator_dot_size: groups.collapsed_indicator_size as f32,
            rename_field_height: tabs.rename.height as f32,
            rename_field_width: tabs.rename.width as f32,
            rename_font_size: system_ui_font_size(),
            rename_padding_x: tabs.rename.padding_x as f32,
            terminal_frame_margin: terminal_frame.margin as f32,
            terminal_frame_padding: terminal_frame.padding as f32,
            terminal_frame_corner_radius: terminal_frame.corner_radius as f32,
            terminal_frame_shadow_enabled: terminal_frame.shadow,
            status_bar_enabled: status_bar.enabled,
            status_bar_height: status_bar.height as f32,
            status_bar_padding_x: status_bar.padding_x as f32,
            status_bar_gap: status_bar.gap as f32,
            status_bar_font_size: status_bar.font_size as f32,
        }
    }
}

impl TabBarStyle {
    /// Lado do quadrado de hover/pressed do botão de fechar da aba:
    /// semelhante ao do "+" (`right_zone_button_size`), mas menor pelo
    /// respiro do wrapper (`wrapper_padding` de cada lado), para caber com
    /// folga dentro de uma aba de grupo. Derivado de tokens existentes.
    pub fn close_hover_size(&self) -> f32 {
        self.right_zone_button_size - self.wrapper_padding * 2.0
    }

    /// Largura de um botão de ícone de lado `size`: o desenho continua
    /// centrado num quadrado desse lado, e o respiro entra só na largura.
    pub fn icon_button_width(&self, size: f32) -> f32 {
        size + self.icon_button_padding_x * 2.0
    }

    /// Largura **fixa** de toda aba (pedido do usuário, fora da espec.):
    /// o teto de rótulo mais o cromo que sempre o acompanha, saturado em
    /// `max_width`. Não depende do título, do indicador nem de quantas
    /// abas existem -- aba não muda de largura por nada.
    ///
    /// Antes disso a largura era `conteúdo.min(max_width)`, então cada
    /// aba tinha a largura do próprio título; trocar de aba, renomear ou
    /// abrir um programa que muda o título refluía a trilha inteira. Com
    /// largura fixa, o rótulo trunca dentro de uma caixa que já estava no
    /// teto -- é o mesmo teto de 180px da espec. §2.5, só que agora ele
    /// também é o piso.
    pub fn tab_width(&self) -> f32 {
        (self.padding_left
            + self.label_max_width
            + self.internal_gap
            + self.icon_button_width(self.close_button_size)
            + self.padding_right)
            .min(self.max_width)
    }

    /// Quanto de `tab_width` sobra para o rótulo depois do cromo fixo da
    /// aba e de `dot_reserve` (espec. §2.17: o indicador consome largura
    /// do rótulo, não soma largura à aba -- invariante que a largura fixa
    /// agora garante sozinha).
    fn label_cap(&self, dot_reserve: f32) -> f32 {
        (self.tab_width()
            - self.padding_left
            - dot_reserve
            - self.internal_gap
            - self.icon_button_width(self.close_button_size)
            - self.padding_right)
            .max(0.0)
    }
}

impl Default for TabBarStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// O badge de perfil de uma aba: texto e largura (com o padding do badge).
#[derive(Debug, Clone, PartialEq)]
pub struct TabBadge {
    pub text: String,
    pub width: f32,
}

impl TabRect {
    /// Largura que o badge tira do rótulo: ele mais o `gap: 8` da aba.
    pub fn badge_reserve(&self, style: &TabBarStyle) -> f32 {
        self.badge
            .as_ref()
            .map_or(0.0, |badge| badge.width + style.internal_gap)
    }

    /// Largura que o ponto de indicador tira do rótulo (espec. §2.17).
    pub fn dot_reserve(&self, style: &TabBarStyle) -> f32 {
        if self.indicator.is_some() {
            style.indicator_dot_size + style.internal_gap
        } else {
            0.0
        }
    }

    /// Distância da borda esquerda da aba até o rótulo, na ordem **badge,
    /// ponto, rótulo** (ADR-0070 §7), com o `gap` da aba entre os três.
    pub fn label_offset(&self, style: &TabBarStyle) -> f32 {
        style.padding_left + self.badge_reserve(style) + self.dot_reserve(style)
    }

    /// Distância da borda esquerda da aba até o ponto de indicador.
    pub fn dot_offset(&self, style: &TabBarStyle) -> f32 {
        style.padding_left + self.badge_reserve(style)
    }

    /// The box of the viewed-on-a-phone indicator, `None` on a tab no phone
    /// is viewing (ADR-0112 §2). Content coordinates, like `rect`.
    pub fn viewer_box(&self, style: &TabBarStyle) -> Option<Rect> {
        self.viewed
            .then(|| viewer_indicator_rect(self.close_button, style))
    }
}

/// Geometria de uma aba dentro da trilha, em coordenadas relativas ao
/// topo-esquerda da trilha (a posição da barra na janela, e o padding `6px
/// 10px` dela, são responsabilidade de quem pinta -- não deste layout).
#[derive(Debug, Clone, PartialEq)]
pub struct TabRect {
    pub id: TabId,
    /// Retângulo visual (fundo, borda).
    pub rect: Rect,
    /// Retângulo do botão de fechar, sem a folga de acerto.
    pub close_button: Rect,
    /// Some phone is viewing this tab (ADR-0112): the indicator is drawn in
    /// [`TabRect::viewer_box`] and the label lost the box and the `gap` to
    /// it (in `Always`/`Hover`). Always `false` from [`layout`]/[`fit_width`],
    /// which know nothing of the phones.
    pub viewed: bool,
    /// Rótulo já truncado (RF-1.10), com reticências se `label_truncated`.
    pub label: String,
    /// Decide o tooltip do ADR-0019 -- calculado aqui porque o
    /// `TextMeasurer` já está em mãos, consumido só a partir da etapa que
    /// desenha o tooltip.
    pub label_truncated: bool,
    /// Indicador de atividade/campainha (espec. §2.17), já resolvido a
    /// partir do estado da aba -- `None` para aba `Exited` ou sem nenhum
    /// dos dois fatos pendentes.
    pub indicator: Option<Indicator>,
    /// Badge de perfil (ADR-0070 §7), com a largura já medida: só numa aba
    /// cujo painel focado não roda o perfil padrão, e nunca com
    /// `show_profile_badge = false`.
    pub badge: Option<TabBadge>,
    /// Área de hit-test do corpo da aba: o retângulo visual estendido até
    /// a metade do `gap` para a aba vizinha do mesmo grupo (espec. §2.2:
    /// "a fronteira entre abas vizinhas parte o gap ao meio"). Não se
    /// estende para além dos limites do wrapper -- o padding do wrapper e
    /// o gap entre grupos não têm essa regra.
    hit_rect: Rect,
    /// Retângulo de hit-test do botão de fechar, já com a folga de
    /// acerto de 2px.
    close_hit_rect: Rect,
}

/// Abas de um grupo, com o retângulo do wrapper que as envolve (espec.
/// §2.3). `pill` é `None` para o grupo implícito -- "abas sem grupo usam um
/// wrapper sem pílula" (espec. §2.3) -- e `Some` para grupo explícito.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupWrapperRect {
    pub id: GroupId,
    pub rect: Rect,
    pub pill: Option<GroupPillRect>,
    pub tabs: Vec<TabRect>,
    /// Botão "+" ao final do grupo (`group.new_tab`) -- pedido do usuário,
    /// fora da espec.: nenhum grupo (implícito ou explícito) fica sem um,
    /// sempre logo depois do último elemento do wrapper (pílula sozinha
    /// se colapsado, última aba se não).
    /// `None` quando `show_new_tab_button` está desligado. Desde a
    /// remoção do botão global, é este o botão que a chave governa -- e a
    /// largura dele sai do wrapper junto, senão sobraria um vão.
    /// Quadrado de `right_zone_button_size` num grupo explícito; num run
    /// solto (sem cápsula) é o do tamanho do botão de menu do app (ADR-0082).
    pub new_tab_button: Option<Rect>,
}

/// Geometria da pílula de grupo (espec. §2.4, divergente): nome (já
/// truncado) e, colapsado, os pontos de aba. A cor resolvida (tingimento do
/// wrapper) não mora aqui -- só geometria; `chrome.rs`
/// resolve `GroupColor` via `palette::group_color` no momento de pintar, no
/// mesmo padrão de `TabRect` (que também não carrega cor). Sem swatch --
/// removido a pedido do usuário: a pílula inteira é pintada com a cor do
/// grupo (ver `paint_group_pill` em `chrome.rs`), então um quadrado à parte
/// pra mostrar a mesma cor virou redundante.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupPillRect {
    pub rect: Rect,
    /// Origem do texto do nome (já truncado com reticências, RF-2.12) --
    /// sem retângulo próprio, mesmo padrão do rótulo da aba.
    pub name_origin: (f32, f32),
    pub name: String,
    /// Decide o tooltip do ADR-0019 (nome completo), mesmo padrão de
    /// `TabRect::label_truncated`.
    pub name_truncated: bool,
    /// X do primeiro ícone de aba colapsada -- só significativo quando
    /// `icons` não é vazio. Os botões seguem à direita, `collapsed_icon_slot`
    /// de largura e sem gap entre eles (ver [`collapsed_icon_box`]).
    pub icons_origin_x: f32,
    /// Um ícone por aba do grupo, na ordem das abas, **só colapsado** (vazio
    /// expandido). O de uma aba com atividade/campainha pendente leva a cor
    /// do indicador, mesma regra da aba expandida (`tab_indicator`); o de uma
    /// aba vista por celular vence o indicador.
    pub icons: Vec<CollapsedTabIcon>,
    /// A aba de cada ícone, na mesma ordem (`len() == icons.len()`): é o que o
    /// tooltip do ícone (o título da aba) precisa para saber de quem é.
    pub icon_tabs: Vec<TabId>,
    /// O botão de cada ícone (ADR-0129), na mesma ordem: o alvo do clique
    /// ([`hit_test`], que não conhece o estilo) e o fundo de hover.
    pub icon_rects: Vec<Rect>,
}

/// O layout inteiro da trilha: um por redraw da barra, construído por
/// [`layout`]. Sem o botão de nova aba global -- ele mora numa zona fixa
/// à direita da barra, fora do componente que rola (`settings_button_rect`),
/// pedido do usuário; só o botão **por grupo** (`GroupWrapperRect::
/// new_tab_button`) faz parte da trilha.
#[derive(Debug, Clone, PartialEq)]
pub struct TabBarLayout {
    /// Grupos vazios não aparecem aqui -- um wrapper sem aba nenhuma não
    /// é desenhável (ver `layout`).
    pub groups: Vec<GroupWrapperRect>,
    /// Largura total ocupada pela trilha, sem clamping à largura
    /// disponível da janela -- overflow (encolher, rolar) é a Etapa 5.
    pub content_width: f32,
    /// "+" ao fim da trilha, que cria uma aba **fora de todo grupo**.
    ///
    /// Só existe quando o último grupo da barra é **explícito**. Se a
    /// barra termina num run de abas soltas, o "+" daquele run já cria
    /// exatamente isso, no mesmo lugar -- dois botões idênticos lado a
    /// lado foi o que condenou o antigo botão global.
    ///
    /// É ele que cobre o caso em que **toda** aba está em grupo: sem
    /// isso, um workspace com um único grupo (colapsado, ainda por cima)
    /// não tem nenhum gesto que crie uma aba solta.
    pub ungrouped_new_tab_button: Option<Rect>,
}

/// O que um ponto da trilha atinge, em prioridade: botão de fechar antes
/// do corpo da aba (eles se sobrepõem), corpo da aba, botão de aba da pílula
/// colapsada, pílula, botão de nova aba do grupo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabBarHit {
    Tab(TabId),
    CloseButton(TabId),
    /// Espec. §2.4: "clique alterna colapso; duplo clique abre o editor" --
    /// o alvo é a pílula inteira, sem sub-região própria pro caret
    /// (RF-2.13, `docs/reference/acoes.md`: "o alvo é a pílula clicada").
    Pill(GroupId),
    /// O botão de uma aba na pílula de um grupo **colapsado** (ADR-0129): um
    /// botão quadrado, como o "+", que ao soltar ativa a aba (e com isso
    /// expande o grupo). Tem prioridade sobre a pílula, que o contém.
    CollapsedTab(TabId),
    /// Botão "+" ao final de um grupo -- `group.new_tab` nesse grupo
    /// específico.
    GroupNewTab(GroupId),
    /// "+" ao fim da trilha -- cria aba fora de todo grupo. Ver
    /// [`TabBarLayout::ungrouped_new_tab_button`].
    UngroupedNewTab,
}

/// Constrói a geometria da trilha: um wrapper por grupo não-vazio, abas
/// dentro dele, e o botão de nova aba do próprio grupo ao final de cada
/// um. Não sabe qual aba está ativa, em hover ou sendo renomeada -- isso é
/// estado de `porecatu-ui` que colore o resultado deste layout, não
/// entrada dele.
///
/// As coordenadas são **de conteúdo**: a origem é o início da trilha, que
/// começa depois do botão de menu do app (ver [`track_shift`]) -- o inset do
/// semáforo do macOS e o próprio botão moram na zona fixa à esquerda, não
/// aqui.
pub fn layout(
    workspace: &Workspace,
    style: &TabBarStyle,
    measurer: &mut TextMeasurer,
) -> TabBarLayout {
    layout_viewed(workspace, style, measurer, &HashSet::new())
}

/// [`layout`] for a window some phone is viewing tabs of (ADR-0112 §2): the
/// tabs in `viewed` carry `TabRect::viewed` and, in `Always`/`Hover`, a label
/// shortened by the box of the indicator plus the `gap: 8` to it -- the same
/// way the activity dot (§2.17) takes width from the label, so the tab keeps
/// its width. Everything else is [`layout`]'s, to the pixel.
pub fn layout_viewed(
    workspace: &Workspace,
    style: &TabBarStyle,
    measurer: &mut TextMeasurer,
    viewed: &HashSet<TabId>,
) -> TabBarLayout {
    let mut groups = Vec::new();
    // Sem nenhuma caixa na zona da esquerda (sem o botão de menu do app e
    // sem fixadas), o conteúdo da trilha nasce deslocado pelo respiro das
    // bordas (`trilha_padding`) -- não em (0, 0). Com alguma, esse respiro já
    // está em `track_shift` (entre a última caixa e o recorte), e repeti-lo
    // aqui o dobraria.
    let mut x = if left_row_len(style, workspace.pinned().len()) > 0 {
        0.0
    } else {
        style.trilha_padding
    };
    let track_top = style.trilha_padding;

    for group in workspace.groups() {
        if group.tabs().is_empty() {
            continue;
        }
        if !groups.is_empty() {
            x += style.trilha_gap;
        }
        let group_start_x = x;
        let collapsed = group.is_collapsed();

        // Pílula (espec. §2.3/§2.4): só grupo explícito -- "abas sem grupo
        // usam um wrapper sem pílula". Fica antes das abas no flex do
        // wrapper, com o mesmo `gap` que separa as abas entre si (§2.3:
        // "gap: 4" é o único gap do wrapper, aplicado a todo filho direto).
        // Aba solta ocupa a **caixa inteira** do wrapper, e não a altura
        // de aba com o respiro do wrapper sobrando em volta (pedido do
        // usuário). Dentro de um grupo a aba é menor de propósito: o que
        // a encolhe é o bloco do grupo em volta dela. Sem grupo não há
        // bloco, então não há o que ceder -- e as duas ficam com o mesmo
        // topo e a mesma base na barra, que é o alinhamento que se quer.
        // `pill.is_none()` é o mesmo teste de "run implícito" que decide
        // a cápsula em `chrome.rs`.
        let loose = !group.is_explicit();
        // `wrapper_padding` só existe pra dar respiro entre a cápsula
        // colorida e a aba dentro dela -- sem cápsula (run implícito) não
        // há nada a afastar, e reservar o respiro mesmo assim abria um
        // vão sem cor entre grupos e abas soltas (relato do usuário: o
        // gap à esquerda de uma aba solta, ou entre o último grupo e a
        // primeira aba solta, parecia maior que o gap entre grupos).
        let mut inner_x = if loose {
            group_start_x
        } else {
            group_start_x + style.wrapper_padding
        };
        let tab_top = if loose {
            track_top
        } else {
            track_top + style.wrapper_padding
        };
        let tab_h = if loose {
            style.tab_height + style.wrapper_padding * 2.0
        } else {
            style.tab_height
        };

        let pill = if group.is_explicit() {
            let pill_y = track_top + style.wrapper_padding;
            let pill_height = style.tab_height;
            let mut px = inner_x + style.pill_padding_left;

            let (name, name_truncated) = measurer.truncate(
                group.name().unwrap_or_default(),
                PILL_NAME_FONT,
                style.pill_font_size,
                style.pill_name_max_width,
            );
            let name_width = measurer.measure_width(&name, PILL_NAME_FONT, style.pill_font_size);
            let name_origin = (px, pill_y + (pill_height - style.pill_font_size) / 2.0);
            px += name_width;

            // Colapsado: um ícone por aba escondida, à direita do nome, onde
            // ficava o caret (que saiu). Expandido não reserva nada.
            // A atividade/campainha e a visita de um celular a uma aba
            // escondida aparecem no ícone dela (não há indicador agregado).
            let icons: Vec<CollapsedTabIcon> = if collapsed {
                group
                    .tabs()
                    .iter()
                    .map(|&id| {
                        if viewed.contains(&id) {
                            CollapsedTabIcon::Remote
                        } else {
                            match workspace.tab(id).and_then(tab_indicator) {
                                Some(indicator) => CollapsedTabIcon::Unread(indicator),
                                None => CollapsedTabIcon::Plain,
                            }
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let icons_origin_x = px + COLLAPSED_ICONS_GAP;
            let icon_count = icons.len();
            if icon_count > 0 {
                // 8px entre o nome e o primeiro botão; os botões são
                // contíguos e a folga até a borda da pílula é `tab_gap / 2`,
                // bem menor que o padding direito de antes (ADR-0129).
                px += COLLAPSED_ICONS_GAP
                    + icon_count as f32 * collapsed_icon_slot(style)
                    + style.tab_gap / 2.0;
            } else {
                px += style.pill_padding_right;
            }

            let pill_rect = Rect {
                x: inner_x,
                y: pill_y,
                width: px - inner_x,
                height: pill_height,
            };
            inner_x = px;
            let mut pill = GroupPillRect {
                rect: pill_rect,
                name_origin,
                name,
                name_truncated,
                icons_origin_x,
                icon_tabs: if collapsed {
                    group.tabs().to_vec()
                } else {
                    Vec::new()
                },
                icons,
                icon_rects: Vec::new(),
            };
            pill.icon_rects = (0..pill.icons.len())
                .map(|i| collapsed_icon_box(&pill, i, style))
                .collect();
            Some(pill)
        } else {
            None
        };
        // Espec. §2.4: "grupo colapsado... suas abas somem da barra" -- o
        // `tab_gap` que normalmente separa a pílula da primeira aba não
        // entra sem nenhuma aba pra separar (RF-2.13).
        if pill.is_some() && !collapsed {
            inner_x += style.tab_gap;
        }

        let mut tabs = Vec::with_capacity(if collapsed { 0 } else { group.tabs().len() });

        for (index, &tab_id) in group.tabs().iter().enumerate() {
            if collapsed {
                continue;
            }
            let Some(tab) = workspace.tab(tab_id) else {
                continue;
            };
            if index > 0 {
                inner_x += style.tab_gap;
            }

            // Espec. §2.17: aba `Exited` não mostra indicador nenhum;
            // campainha vence atividade quando as duas são verdadeiras.
            let indicator = tab_indicator(tab);
            // O ponto consome largura do rótulo, não soma chrome novo
            // (§2.17: "a aba não muda de largura por causa do
            // indicador") -- o teto de rótulo encolhe pelo tamanho do
            // ponto mais o mesmo `gap: 8` que já separa rótulo e botão de
            // fechar.
            let dot_reserve = if indicator.is_some() {
                style.indicator_dot_size + style.internal_gap
            } else {
                0.0
            };
            // O badge também consome largura do rótulo (ADR-0070 §7): a
            // aba segue com a largura fixa, e o título trunca antes.
            let badge = tab
                .profile_badge()
                .filter(|_| style.show_profile_badge)
                .map(|profile| TabBadge {
                    text: profile.badge.clone(),
                    width: crate::chrome::badge_size(&profile.badge, measurer).0,
                });
            let badge_reserve = badge.as_ref().map_or(0.0, |b| b.width + style.internal_gap);
            // Largura fixa: o título já não entra na conta (ver
            // `TabBarStyle::tab_width`). O `label` acima só decide o que
            // cabe *dentro* dela.
            let tab_width = style.tab_width();

            let rect = Rect {
                x: inner_x,
                y: tab_top,
                width: tab_width,
                height: tab_h,
            };
            let close_width = style.icon_button_width(style.close_button_size);
            // A altura é a do quadrado de hover/pressed (`close_hover_size`),
            // não a do desenho (`close_button_size`): o fundo revelado é esse
            // quadrado, e o retângulo de acerto tem de cobri-lo.
            let close_side = style.close_hover_size();
            // A margem direita do quadrado de hover é a mesma de cima e de
            // baixo (`(tab_h - close_side) / 2`): 8 na aba solta (a caixa
            // do wrapper), 5 na aba de grupo. O quadrado fica centrado no
            // retângulo do botão (`paint_zone_icon_button`), então a borda
            // direita dele é `x + (close_width + close_side) / 2`.
            let close_margin = (tab_h - close_side) / 2.0;
            let close_button = Rect {
                x: inner_x + tab_width - close_margin - (close_width + close_side) / 2.0,
                y: tab_top + (tab_h - close_side) / 2.0,
                width: close_width,
                height: close_side,
            };
            let close_hit_rect =
                if style.show_close_button == porecatu_config::CloseButtonVisibility::Never {
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 0.0,
                        height: 0.0,
                    }
                } else {
                    expand(close_button, style.close_button_hit_slop)
                };

            // ADR-0112 §2: the indicator of a tab a phone is viewing takes its
            // box and the `gap` to it from the label (`Always`/`Hover`); in
            // `Never` the box is the "x" rectangle and takes nothing. Taken
            // from the same function that places the box, so the two never
            // disagree.
            let is_viewed = viewed.contains(&tab_id);
            let viewer_reserve = if is_viewed {
                close_button.x - viewer_indicator_rect(close_button, style).x
            } else {
                0.0
            };
            let label_cap = style.label_cap(dot_reserve + badge_reserve + viewer_reserve);
            let (label, label_truncated) =
                measurer.truncate(tab.title(), LABEL_FONT, style.font_size, label_cap);

            let hit_left = if index == 0 {
                rect.x
            } else {
                rect.x - style.tab_gap / 2.0
            };
            let is_last = index + 1 == group.tabs().len();
            let hit_right = if is_last {
                rect.x + rect.width
            } else {
                rect.x + rect.width + style.tab_gap / 2.0
            };
            let hit_rect = Rect {
                x: hit_left,
                y: rect.y,
                width: hit_right - hit_left,
                height: rect.height,
            };

            tabs.push(TabRect {
                id: tab_id,
                rect,
                close_button,
                viewed: is_viewed,
                label,
                label_truncated,
                indicator,
                badge,
                hit_rect,
                close_hit_rect,
            });
            inner_x += tab_width;
        }

        // Botão "+" do próprio grupo (pedido do usuário, fora da espec.):
        // logo depois da última aba, separado pelo mesmo `tab_gap` que já
        // separa abas entre si. Centrado na mesma caixa que as abas do
        // grupo: a do wrapper quando o run é solto, a da aba quando há
        // bloco.
        //
        // **Grupo colapsado não tem botão** (pedido do usuário): o
        // wrapper colapsado é a pílula e mais nada (§2.4: "suas abas
        // somem da barra"), e um "+" ao lado dela criaria aba num grupo
        // cujas abas não estão à vista -- sem contar que o wrapper
        // encolhe para caber só a pílula, que é o que faz o colapso
        // parecer colapso.
        let new_tab_button = if style.show_new_tab_button && !collapsed {
            if pill.is_some() || !tabs.is_empty() {
                inner_x += style.tab_gap;
            }
            // Num run solto (sem cápsula) o "+" é o avulso: tem a caixa do
            // botão de menu do app, que é a do wrapper (ADR-0082). Dentro de
            // um grupo é o quadrado de `right_zone_button_size`, que é o que
            // cabe na aba.
            let side = if loose {
                app_menu_button_size(style)
            } else {
                style.right_zone_button_size
            };
            let rect = Rect {
                x: inner_x,
                y: tab_top + (tab_h - side) / 2.0,
                width: side,
                height: side,
            };
            inner_x += rect.width;
            Some(rect)
        } else {
            None
        };

        if !loose {
            // Um pouco mais de margem à direita do "+" que o resto do
            // wrapper: o quadrado hover encostava na borda da cápsula.
            if new_tab_button.is_some() {
                inner_x += style.icon_button_padding_x / 2.0;
            }
            inner_x += style.wrapper_padding;
        }
        let wrapper_rect = Rect {
            x: group_start_x,
            y: track_top,
            width: inner_x - group_start_x,
            height: style.tab_height + style.wrapper_padding * 2.0,
        };
        groups.push(GroupWrapperRect {
            id: group.id(),
            rect: wrapper_rect,
            pill,
            tabs,
            new_tab_button,
        });
        x = inner_x;
    }

    // "+" de aba solta, ao fim da trilha. Só quando o último grupo é
    // explícito: se a barra já termina num run de abas soltas, o "+"
    // daquele run cria a mesma coisa, no mesmo lugar. Fica **fora** de
    // qualquer wrapper, sobre o fundo da barra -- é o que o distingue,
    // à vista, do "+" que cria dentro de um grupo.
    //
    // Track with no tab at all but pinned tabs in the zone (ADR-0086 §1):
    // there is no run whose "+" could create a tab, so this button is the
    // only way to open one with the mouse -- it shows up too.
    let last_group = workspace.groups().iter().rfind(|g| !g.tabs().is_empty());
    let wants_ungrouped_button = match last_group {
        Some(group) => group.is_explicit(),
        None => !workspace.pinned().is_empty(),
    };
    let ungrouped_new_tab_button = if style.show_new_tab_button && wants_ungrouped_button {
        // Alone in the track it is the first item: no gap before it, like
        // the first group.
        if !groups.is_empty() {
            x += style.trilha_gap;
        }
        // Mesma caixa do botão de menu do app (ADR-0082), que é a do
        // wrapper: topo e base alinhados com ele e com as abas soltas.
        let size = app_menu_button_size(style);
        let rect = Rect {
            x,
            y: track_top,
            width: size,
            height: size,
        };
        x += rect.width;
        Some(rect)
    } else {
        None
    };

    // O respiro também fecha a trilha à direita, senão o último wrapper
    // encostaria na zona fixa ao rolar até o fim. Barra sem grupo nenhum
    // não tem conteúdo a padear: largura zero, senão o `overflow_state`
    // passaria a ver conteúdo onde não há.
    let content_width = if groups.is_empty() && ungrouped_new_tab_button.is_none() {
        0.0
    } else {
        x + style.trilha_padding
    };

    TabBarLayout {
        groups,
        content_width,
        ungrouped_new_tab_button,
    }
}

/// Indicador de uma aba (espec. §2.17): aba `Exited` não mostra nenhum (o
/// motivo de ela ficar aberta já está escrito no grid, não num indicador);
/// campainha vence atividade quando as duas são verdadeiras. Serve ao ponto
/// da aba expandida e ao ponto dela no grupo colapsado.
pub(crate) fn tab_indicator(tab: &porecatu_core::Tab) -> Option<Indicator> {
    if tab.is_exited() {
        None
    } else if tab.bell() {
        Some(Indicator::Bell)
    } else if tab.activity() {
        Some(Indicator::Activity)
    } else {
        None
    }
}

/// Layout da trilha pra uma largura disponível. **Não encolhe mais nada**
/// (mudança de performance, fora da espec. §2.18 -- ver nota abaixo): rótulo
/// de aba e nome de pílula ficam sempre no teto (`label_max_width`/
/// `pill_name_max_width`), e a trilha inteira rola como um componente só
/// quando não cabe -- é [`overflow_state`], chamado à parte por quem pinta,
/// que decide isso a partir do `content_width` que este `layout` já dá.
///
/// A espec. §2.18 descreve uma "ordem de cedência" (encolhe rótulo, depois
/// nome da pílula, só então rola) que este projeto implementou até aqui via
/// busca binária sobre [`layout`] -- até 24 recálculos completos da trilha
/// **por frame**, cada um remedindo texto de toda aba com `cosmic-text`
/// (`TextMeasurer::measure_width`/`truncate`, sem cache). Com a barra em
/// overflow (o caso comum de "muitas abas", que é justamente quando isto
/// roda), o custo cresce com o número de abas e virou perceptível o
/// suficiente pro app parecer travado ao trocar de aba ou mexer na janela.
/// Descartado por pedido direto do usuário: divergência da espec.
/// registrada aqui, não nela -- a barra ainda cabe tudo, só que rolando em
/// vez de encolhendo. `available_width` continua no parâmetro pra não mudar
/// a assinatura que todo chamador já tem em mãos, mesmo sem uso aqui dentro.
///
/// `is_macos` não muda mais o layout: o inset do semáforo nativo (ADR-0027,
/// [`left_inset`]) desloca o botão de menu do app e a origem da trilha
/// ([`track_shift`]), não o conteúdo.
pub fn fit_width(
    workspace: &Workspace,
    style: &TabBarStyle,
    _available_width: f32,
    measurer: &mut TextMeasurer,
    _is_macos: bool,
) -> TabBarLayout {
    // O inset do semáforo do macOS saiu daqui: ele agora desloca o botão de
    // menu do app, na zona fixa à esquerda (`track_shift`), e a trilha toda
    // junto -- o layout é o mesmo em toda plataforma.
    layout(workspace, style, measurer)
}

/// [`fit_width`] with the tabs a phone is viewing (ADR-0112): [`layout_viewed`].
/// The callers that only hit-test or anchor keep [`fit_width`] -- the geometry
/// is the same; this one is for what shows the label or the indicator (the
/// painting and the tooltip).
pub fn fit_width_viewed(
    workspace: &Workspace,
    style: &TabBarStyle,
    measurer: &mut TextMeasurer,
    viewed: &HashSet<TabId>,
) -> TabBarLayout {
    layout_viewed(workspace, style, measurer, viewed)
}

/// Padding horizontal de cada lado do chevron dos botões de rolagem (ADR-0118):
/// o que impede o desenho de encostar nas bordas do botão. Sem chave no TOML --
/// geometria fixa, como `COLLAPSED_ICONS_GAP`.
const SCROLL_BUTTON_PADDING_X: f32 = 6.0;

/// Largura de cada botão de rolagem da trilha cheia (espec. §2.18, ADR-0118):
/// a tinta do chevron, no tamanho dos demais ícones do chrome
/// (`icon_em_size`), mais [`SCROLL_BUTTON_PADDING_X`] dos dois lados,
/// arredondada para cima para o botão cair no pixel. Estreito de propósito --
/// bem menos largo que alto (a altura é a da barra inteira).
pub fn scroll_button_width(style: &TabBarStyle) -> f32 {
    (icon::CHEVRON_LEFT.ink_width(style.icon_em_size) + SCROLL_BUTTON_PADDING_X * 2.0).ceil()
}

/// Direção de um botão de rolagem da trilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollDir {
    Left,
    Right,
}

impl ScrollDir {
    /// O alvo de hover/clique que este botão é.
    pub fn hit(self) -> ZoneButtonHit {
        match self {
            ScrollDir::Left => ZoneButtonHit::ScrollLeft,
            ScrollDir::Right => ZoneButtonHit::ScrollRight,
        }
    }
}

/// Estado de rolagem da trilha (espec. §2.18, ADR-0118).
///
/// A trilha **estoura** quando `content_width` passa da largura disponível;
/// só então os dois botões de rolagem existem, e cada um toma `inset` px de
/// uma ponta da janela da trilha. A conversão tela-conteúdo continua
/// `tela = conteúdo + track_shift - scroll_offset`: para o conteúdo não
/// ficar por baixo dos botões, o deslocamento passa a variar em
/// `[-inset, content_width - available_width + inset]` -- no mínimo a
/// primeira aba começa logo depois do botão da esquerda, no máximo a última
/// termina logo antes do da direita. Sem estourar, `inset` é 0 e o
/// deslocamento é sempre 0.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Overflow {
    pub scroll_offset: f32,
    /// Largura de cada botão de rolagem; 0 quando a trilha não estoura.
    pub inset: f32,
    pub can_scroll_left: bool,
    pub can_scroll_right: bool,
}

impl Overflow {
    /// Há botões de rolagem na barra.
    pub fn scrollable(&self) -> bool {
        self.inset > 0.0
    }

    /// O botão de `dir` tem para onde rolar; sem isso ele fica apagado e
    /// não reage.
    pub fn can_scroll(&self, dir: ScrollDir) -> bool {
        match dir {
            ScrollDir::Left => self.can_scroll_left,
            ScrollDir::Right => self.can_scroll_right,
        }
    }
}

/// `was_scrollable`: a trilha já estourava no estado anterior. Na passagem
/// de "cabe" para "estoura" o deslocamento 0 deixaria o começo da primeira
/// aba por baixo do botão da esquerda, então ele recua `inset` -- o novo
/// "começo". A decisão de estourar usa a largura **inteira** da trilha, não
/// a que sobra depois dos botões, para a barra não oscilar entre os dois
/// estados.
pub fn overflow_state(
    style: &TabBarStyle,
    layout: &TabBarLayout,
    available_width: f32,
    scroll_offset: f32,
    was_scrollable: bool,
) -> Overflow {
    if layout.content_width <= available_width {
        return Overflow::default();
    }
    let inset = scroll_button_width(style);
    let min = -inset;
    let max = (layout.content_width - available_width + inset).max(min);
    let wanted = if was_scrollable {
        scroll_offset
    } else {
        scroll_offset - inset
    };
    let scroll_offset = wanted.clamp(min, max);
    Overflow {
        scroll_offset,
        inset,
        can_scroll_left: scroll_offset > min,
        can_scroll_right: scroll_offset < max,
    }
}

/// Largura combinada dos botões de ícone da zona fixa (sessões +
/// configurações, mais o de aparelhos conectados quando `devices` --
/// ADR-0108 §4) e dos respiros em volta: `trilha_gap` antes do primeiro
/// botão (o que separa a trilha dele, o mesmo respiro que separa grupos),
/// `window_controls_gap` entre sessões e configurações e
/// `window_controls_gap` entre a engrenagem e os botões de janela
/// (ADR-0083). No macOS não há botões de janela, e depois da engrenagem fica
/// o `trilha_gap` da borda da barra. O botão de aparelhos soma o seu lado e
/// mais um `trilha_gap` (o separa de sessões).
/// Com os tamanhos do ADR-0082: 6 + 40 + 3 + 40 + 3 = 92px antes dos botões
/// de janela fora do macOS; 6 + 40 + 3 + 40 + 6 = 95px no macOS; com o botão
/// de aparelhos, 6 + 40 mais.
fn icon_buttons_zone_width(style: &TabBarStyle, is_macos: bool, devices: bool) -> f32 {
    let after_settings = if is_macos {
        style.trilha_gap
    } else {
        style.window_controls_gap
    };
    let devices_extra = if devices {
        app_menu_button_size(style) + style.trilha_gap
    } else {
        0.0
    };
    style.trilha_gap
        + app_menu_button_size(style) * 2.0
        + style.window_controls_gap
        + after_settings
        + devices_extra
}

/// Largura da zona fixa à direita da barra (pedido do usuário, fora da
/// espec.): só o suficiente pra sempre caber os dois botões de ícone
/// (sessões, ADR-0055; configurações). Não depende de config: a zona
/// existe sempre. Nasceu para o botão de nova aba global (que saía de
/// vista com a trilha rolando), e sobreviveu a ele -- é o bloco reservado
/// para o que a barra ganhar à direita daqui em diante.
///
/// Desde o ADR-0027, soma a zona dos 3 botões de janela quando
/// `is_macos` é falso -- no macOS eles não existem aqui (semáforo nativo,
/// ver [`left_inset`]).
///
/// `devices`: há ao menos um aparelho conectado, então a zona carrega o
/// botão de aparelhos (ADR-0108 §4); sem ele a zona é a de sempre.
pub fn right_zone_width(style: &TabBarStyle, is_macos: bool, devices: bool) -> f32 {
    let buttons_zone = icon_buttons_zone_width(style, is_macos, devices);
    if is_macos {
        buttons_zone
    } else {
        buttons_zone + window_controls_width(style, is_macos)
    }
}

/// Lado do botão de menu do app: a caixa inteira de uma aba solta
/// (`tab_height` mais o respiro do wrapper dos dois lados, o mesmo que
/// [`layout`] dá à aba sem grupo) -- quadrado, sem número próprio. É também o
/// lado dos botões de sessões e configurações e do "+" de aba avulsa
/// (ADR-0082): só o "+" de dentro de um grupo fica menor
/// (`right_zone_button_size`).
pub fn app_menu_button_size(style: &TabBarStyle) -> f32 {
    style.tab_height + style.wrapper_padding * 2.0
}

/// Number of boxes in the fixed left row: the app menu button (when shown)
/// plus the pinned tabs of the window (ADR-0087 §1).
fn left_row_len(style: &TabBarStyle, pinned: usize) -> usize {
    usize::from(style.show_app_menu_button) + pinned
}

/// Box `index` (0 = the first of the row) of the fixed left row, in screen
/// coordinates: the app menu button when shown, then the pinned tabs. One
/// formula for every box -- `trilha_padding` before the first one and above
/// all, `trilha_gap` between neighbours, side [`app_menu_button_size`]
/// (ADR-0087 §1) -- so the button, the pinned tabs and [`track_shift`] can
/// never diverge.
fn left_row_box(style: &TabBarStyle, is_macos: bool, index: usize) -> Rect {
    let size = app_menu_button_size(style);
    Rect {
        x: left_inset(style, is_macos)
            + style.trilha_padding
            + index as f32 * (size + style.trilha_gap),
        y: style.trilha_padding,
        width: size,
        height: size,
    }
}

/// Onde a trilha rolável começa na tela: o inset do semáforo do macOS
/// ([`left_inset`]), a fileira de `k` caixas -- o botão de menu do app (se
/// visível) e as `pinned` abas fixadas da janela (ADR-0087 §1) -- e mais um
/// respiro (`trilha_padding`) depois da última, a mesma margem que ela tem
/// nos outros cantos, para a aba rolada não ser cortada rente a ela. Sem
/// nenhuma caixa (`k = 0`) é só o inset. É a origem do conteúdo de [`layout`]
/// -- `tela = conteúdo + track_shift - scroll_offset` -- e a borda esquerda do
/// recorte da trilha; **toda** conversão tela-conteúdo passa por aqui, e a
/// contagem de fixadas chega por parâmetro, nunca por uma segunda fórmula.
pub fn track_shift(style: &TabBarStyle, is_macos: bool, pinned: usize) -> f32 {
    let k = left_row_len(style, pinned);
    if k == 0 {
        return left_inset(style, is_macos);
    }
    let last = left_row_box(style, is_macos, k - 1);
    last.x + last.width + style.trilha_padding
}

/// Retângulo do botão de menu do app, em coordenadas de tela da barra (zona
/// fixa à esquerda, não rola). Mesmo topo e mesma caixa de uma aba solta
/// ([`layout`]): `trilha_padding` do topo, lado de [`app_menu_button_size`].
/// É sempre a primeira caixa da fileira.
pub fn app_menu_button_rect(style: &TabBarStyle, is_macos: bool) -> Rect {
    left_row_box(style, is_macos, 0)
}

/// Botão oculto (`show_app_menu_button = false`) nunca é atingido: sem este
/// guarda, o retângulo ainda existiria e cobriria a primeira aba.
pub fn point_in_app_menu_button(style: &TabBarStyle, is_macos: bool, point: (f32, f32)) -> bool {
    style.show_app_menu_button && rect_contains(app_menu_button_rect(style, is_macos), point)
}

/// Caixa da aba fixada de índice `i` (0 = a primeira da zona), em coordenadas
/// de tela: depois do botão de menu do app, se visível (ADR-0087 §1). A zona
/// não rola, então não há `scroll_offset`.
pub fn pinned_rect(style: &TabBarStyle, is_macos: bool, i: usize) -> Rect {
    left_row_box(style, is_macos, usize::from(style.show_app_menu_button) + i)
}

/// Qual aba fixada (índice na zona) `point` atinge -- coordenadas de tela, sem
/// `scroll_offset` (ADR-0087 §4). As margens e os vãos entre as caixas não
/// são alvo: são drag region.
pub fn point_in_pinned(
    style: &TabBarStyle,
    is_macos: bool,
    pinned: usize,
    point: (f32, f32),
) -> Option<usize> {
    (0..pinned).find(|&i| rect_contains(pinned_rect(style, is_macos, i), point))
}

/// Largura da trilha rolável: a barra inteira menos as zonas fixas -- a do
/// botão de menu e as `pinned` fixadas à esquerda ([`track_shift`]) e a da
/// direita -- é o `available_width` que [`overflow_state`] e o cálculo de
/// arraste na borda devem usar, não a largura total da janela.
pub fn trilha_width(
    style: &TabBarStyle,
    bar_width: f32,
    is_macos: bool,
    pinned: usize,
    devices: bool,
) -> f32 {
    (bar_width - track_shift(style, is_macos, pinned) - right_zone_width(style, is_macos, devices))
        .max(0.0)
}

/// `x` (tela, lógico) está dentro da janela visível da trilha -- o recorte
/// de [`trilha_width`]. Fora dela (as zonas fixas das pontas) não há aba:
/// uma aba rolada para fora de vista continua no layout e o `hit_test`
/// a acharia por baixo dos botões, então quem testa clique/hover da trilha
/// confere isto antes.
pub fn point_in_track(
    style: &TabBarStyle,
    bar_width: f32,
    is_macos: bool,
    pinned: usize,
    devices: bool,
    x: f32,
) -> bool {
    let left = track_shift(style, is_macos, pinned);
    x >= left && x < left + trilha_width(style, bar_width, is_macos, pinned, devices)
}

/// Retângulo de um botão de rolagem (ADR-0118), em coordenadas de tela:
/// nas duas pontas da janela da trilha, de cima a baixo da barra
/// (`bar_height`, a de `chrome::bar_height`), sem raio e sem borda. Existe
/// sempre como geometria; só é pintado e só é alvo com a trilha estourada
/// ([`point_in_scroll_button`]).
pub fn scroll_button_rect(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
    pinned: usize,
    devices: bool,
    dir: ScrollDir,
) -> Rect {
    let left = track_shift(style, is_macos, pinned);
    let width = scroll_button_width(style);
    let x = match dir {
        ScrollDir::Left => left,
        ScrollDir::Right => {
            left + trilha_width(style, bar_width, is_macos, pinned, devices) - width
        }
    };
    Rect {
        x,
        y: 0.0,
        width,
        height: bar_height,
    }
}

/// Qual botão de rolagem `point` atinge, **mesmo apagado**: o botão sem
/// para onde rolar continua sendo dono do pixel (não cai na trilha nem na
/// drag region), só não reage. Sem a trilha estourada, `None`.
#[allow(clippy::too_many_arguments)]
pub fn point_in_scroll_button(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
    pinned: usize,
    devices: bool,
    overflow: Overflow,
    point: (f32, f32),
) -> Option<ScrollDir> {
    if !overflow.scrollable() {
        return None;
    }
    [ScrollDir::Left, ScrollDir::Right]
        .into_iter()
        .find(|&dir| {
            rect_contains(
                scroll_button_rect(style, bar_width, bar_height, is_macos, pinned, devices, dir),
                point,
            )
        })
}

/// Retângulo do botão de configurações, em coordenadas de tela da barra
/// (zona fixa à direita -- não rola com a trilha, ao contrário do botão
/// por grupo dentro de [`GroupWrapperRect::new_tab_button`]). Colado nos
/// botões de janela (ADR-0055 §1: "a engrenagem continua colada nos
/// botões de janela") -- por isso ancorado pela direita, a partir da zona
/// de botões de janela, e não por `right_zone_width`, que cresceria com o
/// botão de sessões e empurraria a engrenagem junto.
pub fn settings_button_rect(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
) -> Rect {
    // À direita da engrenagem: os botões de janela e `window_controls_gap`
    // entre eles; no macOS, o `trilha_gap` da borda da barra.
    let right_margin = if is_macos {
        style.trilha_gap
    } else {
        style.window_controls_gap + window_controls_width(style, is_macos)
    };
    let size = app_menu_button_size(style);
    Rect {
        x: bar_width - right_margin - size,
        y: (bar_height - size) / 2.0,
        width: size,
        height: size,
    }
}

pub fn point_in_settings_button(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
    point: (f32, f32),
) -> bool {
    rect_contains(
        settings_button_rect(style, bar_width, bar_height, is_macos),
        point,
    )
}

/// Retângulo do botão de sessões nomeadas (ADR-0054, ADR-0055 §1),
/// imediatamente à esquerda da engrenagem, separado dela por
/// `window_controls_gap` (o mesmo respiro que a separa dos botões de janela,
/// ADR-0083) -- mesma anatomia, ancorado a partir dela em vez de um cálculo
/// independente, para os dois nunca poderem divergir.
pub fn sessions_button_rect(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
) -> Rect {
    let settings = settings_button_rect(style, bar_width, bar_height, is_macos);
    Rect {
        x: settings.x - style.window_controls_gap - settings.width,
        y: settings.y,
        width: settings.width,
        height: settings.height,
    }
}

pub fn point_in_sessions_button(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
    point: (f32, f32),
) -> bool {
    rect_contains(
        sessions_button_rect(style, bar_width, bar_height, is_macos),
        point,
    )
}

/// Retângulo do botão de aparelhos conectados (PRD-025 RF-25.12, ADR-0108
/// §4), imediatamente à esquerda do de sessões, separado dele por
/// `trilha_gap` -- o respiro entre a trilha e a zona, e não o
/// `window_controls_gap` de sessões e configurações. Ancorado em
/// [`sessions_button_rect`], como este o é na engrenagem, para os três nunca
/// divergirem. O retângulo existe sempre; só é alvo e só é pintado quando há
/// aparelho conectado (`devices` em [`point_in_zone_button`]).
pub fn devices_button_rect(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
) -> Rect {
    let sessions = sessions_button_rect(style, bar_width, bar_height, is_macos);
    Rect {
        x: sessions.x - style.trilha_gap - sessions.width,
        y: sessions.y,
        width: sessions.width,
        height: sessions.height,
    }
}

/// Qual botão fixo da barra (menu do app, aparelhos, sessões,
/// configurações ou rolagem da trilha) um ponto atinge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneButtonHit {
    /// Botão de menu do app, à esquerda da trilha.
    AppMenu,
    /// Aparelhos conectados (PRD-025); só existe com ao menos um conectado.
    Devices,
    Sessions,
    Settings,
    /// Botões de rolagem da trilha cheia (ADR-0118). Não saem de
    /// [`point_in_zone_button`], que não sabe se a trilha estoura: saem de
    /// [`point_in_scroll_button`], e só chegam aqui quando têm para onde
    /// rolar.
    ScrollLeft,
    ScrollRight,
}

/// Testa um ponto contra os botões fixos. Mesma geometria de
/// `app_menu_button_rect`/`devices_button_rect`/`sessions_button_rect`/
/// `settings_button_rect`, nunca recalculada. `devices`: o botão de
/// aparelhos existe agora; sem ele o ponto onde estaria é a trilha.
pub fn point_in_zone_button(
    style: &TabBarStyle,
    bar_width: f32,
    bar_height: f32,
    is_macos: bool,
    devices: bool,
    point: (f32, f32),
) -> Option<ZoneButtonHit> {
    if point_in_app_menu_button(style, is_macos, point) {
        Some(ZoneButtonHit::AppMenu)
    } else if devices
        && rect_contains(
            devices_button_rect(style, bar_width, bar_height, is_macos),
            point,
        )
    {
        Some(ZoneButtonHit::Devices)
    } else if point_in_sessions_button(style, bar_width, bar_height, is_macos, point) {
        Some(ZoneButtonHit::Sessions)
    } else if point_in_settings_button(style, bar_width, bar_height, is_macos, point) {
        Some(ZoneButtonHit::Settings)
    } else {
        None
    }
}

/// Decide, ao soltar o botão esquerdo, se um botão da zona fixa dispara:
/// só se o release cai sobre o **mesmo** botão armado pelo press, como em
/// [`window_button_release`].
pub fn zone_button_release(
    armed: Option<ZoneButtonHit>,
    released_over: Option<ZoneButtonHit>,
) -> Option<ZoneButtonHit> {
    armed.filter(|hit| released_over == Some(*hit))
}

/// Qual botão de janela um clique atingiu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowButtonHit {
    Minimize,
    MaximizeRestore,
    Close,
}

/// Largura total da zona de botões de janela -- zero no macOS (semáforo
/// nativo, sem botão nosso). `[appearance.window_controls] button_width`.
/// Num gerenciador de mosaico só o de fechar ocupa lugar (ADR-0126): a zona
/// encolhe e os botões de sessões e de configurações chegam mais perto dele.
pub fn window_controls_width(style: &TabBarStyle, is_macos: bool) -> f32 {
    if is_macos {
        0.0
    } else {
        style.window_button_width * window_buttons_on_bar(style) as f32
    }
}

/// Quantos botões de janela a barra desenha: os três, ou só o de fechar.
fn window_buttons_on_bar(style: &TabBarStyle) -> usize {
    WINDOW_BUTTONS
        .iter()
        .filter(|hit| window_button_is_shown(style, **hit))
        .count()
}

/// O estilo desenha este botão de janela? (ADR-0126: num gerenciador de
/// mosaico, só o de fechar.)
pub fn window_button_is_shown(style: &TabBarStyle, hit: WindowButtonHit) -> bool {
    !style.window_buttons_close_only || hit == WindowButtonHit::Close
}

/// Retângulo de um dos 3 botões de janela, em coordenadas de tela da
/// barra. `index` 0 = minimizar, 1 = maximizar/restaurar, 2 = fechar --
/// fechar fica colado na borda direita da janela, a convenção universal.
/// Altura cheia da barra, sem padding vertical (diferente do botão de
/// configurações).
pub fn window_button_rect(style: &TabBarStyle, index: u8, bar_width: f32, bar_height: f32) -> Rect {
    let from_right = (3 - index) as f32 * style.window_button_width;
    Rect {
        x: bar_width - from_right,
        y: 0.0,
        width: style.window_button_width,
        height: bar_height,
    }
}

/// Testa um ponto contra os 3 botões de janela. Sempre `None` no macOS --
/// lá o clique nunca chega ao nosso código, a `NSWindow` intercepta antes
/// (semáforo nativo).
pub fn point_in_window_button(
    style: &TabBarStyle,
    is_macos: bool,
    bar_width: f32,
    bar_height: f32,
    point: (f32, f32),
) -> Option<WindowButtonHit> {
    point_in_window_button_of(
        style,
        is_macos,
        bar_width,
        bar_height,
        point,
        &WINDOW_BUTTONS,
    )
}

/// Os três botões de janela, na ordem em que a geometria os numera.
pub const WINDOW_BUTTONS: [WindowButtonHit; 3] = [
    WindowButtonHit::Minimize,
    WindowButtonHit::MaximizeRestore,
    WindowButtonHit::Close,
];

/// [`point_in_window_button`] só entre os botões de `shown`: uma janela que
/// mostra apenas alguns (o editor de perfil só tem o de fechar, ADR-0080 §3)
/// não responde ao clique no lugar dos outros. A geometria é a mesma -- o
/// de fechar continua colado na borda direita.
pub fn point_in_window_button_of(
    style: &TabBarStyle,
    is_macos: bool,
    bar_width: f32,
    bar_height: f32,
    point: (f32, f32),
    shown: &[WindowButtonHit],
) -> Option<WindowButtonHit> {
    if is_macos {
        return None;
    }
    for (i, hit) in WINDOW_BUTTONS.into_iter().enumerate() {
        if !shown.contains(&hit) || !window_button_is_shown(style, hit) {
            continue;
        }
        if rect_contains(
            window_button_rect(style, i as u8, bar_width, bar_height),
            point,
        ) {
            return Some(hit);
        }
    }
    None
}

/// Decide, ao soltar o botão esquerdo, se um botão de janela dispara. O
/// press só arma (`armed`); disparar no press deixava o release cair na
/// janela de trás -- de outro app, inclusive -- quando esta fechava ou
/// minimizava. Dispara só se o release cai sobre o **mesmo** botão do press,
/// como os botões nativos de janela.
pub fn window_button_release(
    armed: Option<WindowButtonHit>,
    released_over: Option<WindowButtonHit>,
) -> Option<WindowButtonHit> {
    armed.filter(|hit| released_over == Some(*hit))
}

/// Inset à esquerda do início da trilha (`x` inicial de [`layout`]) --
/// espaço do semáforo nativo no macOS (`[appearance.window_controls]
/// macos_traffic_light_inset`), zero nas outras plataformas.
pub fn left_inset(style: &TabBarStyle, is_macos: bool) -> f32 {
    if is_macos {
        style.macos_traffic_light_inset
    } else {
        0.0
    }
}

/// Acha o retângulo (coordenadas de conteúdo, sem rolagem) de uma aba pelo
/// `id` -- usado por `lib.rs` para calcular o deslocamento de tela no início
/// do arraste (espec. §2.19) e a largura do fantasma.
pub fn tab_rect(layout: &TabBarLayout, id: TabId) -> Option<Rect> {
    layout
        .groups
        .iter()
        .flat_map(|g| &g.tabs)
        .find(|t| t.id == id)
        .map(|t| t.rect)
}

/// Acha o retângulo da pílula de um grupo pelo `id` -- mesmo papel de
/// [`tab_rect`], usado pelo arraste do rótulo do grupo (espec. §2.19.1,
/// F3 etapa 6). `None` para grupo implícito (sem pílula).
pub fn pill_rect(layout: &TabBarLayout, id: GroupId) -> Option<Rect> {
    layout
        .groups
        .iter()
        .find(|g| g.id == id)
        .and_then(|g| g.pill.as_ref())
        .map(|p| p.rect)
}

/// Alvo de um arraste de aba (ADR-0021 §4, F3 etapa 6): dentro de um grupo
/// já existente, numa posição entre as abas restantes dele -- mesma
/// convenção de índice que [`Group::move_within`]/`Workspace::move_tab`
/// esperam --, ou fora de qualquer wrapper, criando um run implícito novo
/// na posição dada da lista de grupos -- ou, desde o ADR-0087 §5 (que revê o
/// ADR-0021 §4), na zona de fixadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragDrop {
    IntoGroup {
        group: GroupId,
        pos: usize,
    },
    NewRun {
        group_index: usize,
    },
    /// Soltar na zona fixa (ADR-0087 §5). `pos` é a posição na zona **sem a
    /// aba arrastada** -- a mesma convenção de [`Workspace::pin_tab`] e de
    /// [`Workspace::move_pinned`], e a de `IntoGroup`.
    Pinned {
        pos: usize,
    },
}

/// What dropping a dragged tab does (ADR-0087 §5, the table of the decision):
/// the one translation of (origin, target) into an operation, for the paint
/// of the preview and for the drop alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropOp {
    /// A track tab dropped on the zone: pins it at `pos`.
    Pin { pos: usize },
    /// A pinned tab dropped on the zone: reorders it to `pos`.
    ReorderPinned { pos: usize },
    /// A pinned tab dropped on the track: unpins it into `target`.
    Unpin(UnpinTarget),
    /// A track tab dropped into an existing group (the usual move).
    IntoGroup { group: GroupId, pos: usize },
    /// A track tab dropped outside every wrapper (the usual move).
    NewRun { group_index: usize },
}

/// Translates (`from_zone`: the dragged tab is pinned, `target`) into the
/// operation of the table in ADR-0087 §5.
pub fn drop_op(from_zone: bool, target: DragDrop) -> DropOp {
    match (from_zone, target) {
        (false, DragDrop::Pinned { pos }) => DropOp::Pin { pos },
        (true, DragDrop::Pinned { pos }) => DropOp::ReorderPinned { pos },
        (true, DragDrop::IntoGroup { group, pos }) => {
            DropOp::Unpin(UnpinTarget::IntoGroup { group, pos })
        }
        (true, DragDrop::NewRun { group_index }) => {
            DropOp::Unpin(UnpinTarget::NewRun { group_index })
        }
        (false, DragDrop::IntoGroup { group, pos }) => DropOp::IntoGroup { group, pos },
        (false, DragDrop::NewRun { group_index }) => DropOp::NewRun { group_index },
    }
}

/// The `Workspace::move_tabs` destination of a drop of a **block** of track
/// tabs (the selection, ADR-0091 §6): the same three destinations `drop_op`
/// gives a lone track tab, in the convention of `move_tabs` (positions read
/// after the block left). `None` for the operations only a pinned box can
/// produce (`ReorderPinned`, `Unpin`) -- a block never comes from the zone.
pub fn block_insert_at(op: DropOp) -> Option<InsertAt> {
    match op {
        DropOp::IntoGroup { group, pos } => Some(InsertAt::IntoGroup { group, pos }),
        DropOp::NewRun { group_index } => Some(InsertAt::NewRun { group_index }),
        DropOp::Pin { pos } => Some(InsertAt::Pinned { pos }),
        DropOp::ReorderPinned { .. } | DropOp::Unpin(_) => None,
    }
}

/// The `Workspace::insert_detached_tabs` destination of a tab -- or a pinned
/// tab -- that arrives from **another window** (ADR-0091 §3, RF-22.7): total,
/// unlike [`block_insert_at`], because here the origin of the tab is the other
/// window and every operation `drop_op` knows has a landing. A pinned tab
/// dropped on the zone arrives pinned (`ReorderPinned`), dropped on the track
/// it arrives loose, in the group or run the target names (`Unpin`); a track
/// tab dropped on the zone arrives pinned (`Pin`). Positions are read against
/// the destination as it is, which has none of the arrivals -- the convention
/// of [`DragDrop`] with the dragged tab absent.
pub fn incoming_insert_at(op: DropOp) -> InsertAt {
    match op {
        DropOp::IntoGroup { group, pos } | DropOp::Unpin(UnpinTarget::IntoGroup { group, pos }) => {
            InsertAt::IntoGroup { group, pos }
        }
        DropOp::NewRun { group_index } | DropOp::Unpin(UnpinTarget::NewRun { group_index }) => {
            InsertAt::NewRun { group_index }
        }
        // The menu's target (RF-21.10), never a drag's: a new run at the front.
        DropOp::Unpin(UnpinTarget::TrackStart) => InsertAt::NewRun { group_index: 0 },
        DropOp::Pin { pos } | DropOp::ReorderPinned { pos } => InsertAt::Pinned { pos },
    }
}

/// Where a drop on the pinned zone lands (ADR-0087 §5): `pos` among the pinned
/// boxes **other than `dragged`**, by comparing `ghost_center_x` (screen
/// coordinates) against the center of each of those boxes at its real place --
/// the same rule [`drag_target`] applies to the tabs of a group, and as stable
/// during the drag, because the boxes it compares against never move. Over the
/// app menu button, or before the first box, it is `0`; past the last, the end.
pub fn pinned_drop_pos(
    style: &TabBarStyle,
    is_macos: bool,
    pinned: &[TabId],
    dragged: TabId,
    ghost_center_x: f32,
) -> usize {
    let mut others = 0;
    for (slot, &id) in pinned.iter().enumerate() {
        if id == dragged {
            continue;
        }
        let rect = pinned_rect(style, is_macos, slot);
        if ghost_center_x < rect.x + rect.width / 2.0 {
            return others;
        }
        others += 1;
    }
    others
}

/// Right edge of the drop zone of a tab drag, in screen coordinates: where
/// [`track_shift`] sits, except for a row with no box at all (no app button
/// and nothing pinned), which has a **virtual slot** -- the box the button
/// would occupy -- so the first tab can still be pinned by dragging (the
/// slot exists only for the drag: at rest the track keeps `track_shift`
/// and the space stays reclaimed). Built from [`left_row_box`], never from a
/// second formula.
pub fn drop_zone_edge(style: &TabBarStyle, is_macos: bool, pinned: usize) -> f32 {
    if left_row_len(style, pinned) > 0 {
        return track_shift(style, is_macos, pinned);
    }
    let slot = left_row_box(style, is_macos, 0);
    slot.x + slot.width + style.trilha_padding
}

/// The target of a tab drag, whatever the origin (ADR-0087 §5): with the
/// ghost center (screen coordinates) **left of [`drop_zone_edge`]** -- over
/// the row, the app menu button included, or over the virtual slot of an
/// empty row -- the zone ([`DragDrop::Pinned`]); right of it,
/// [`drag_target`] on the content coordinates, whose origin is the real
/// [`track_shift`].
pub fn tab_drag_target(
    layout: &TabBarLayout,
    style: &TabBarStyle,
    is_macos: bool,
    pinned: &[TabId],
    dragged: TabId,
    ghost_center_x: f32,
    scroll_offset: f32,
) -> DragDrop {
    let track_left = track_shift(style, is_macos, pinned.len());
    if ghost_center_x < drop_zone_edge(style, is_macos, pinned.len()) {
        return DragDrop::Pinned {
            pos: pinned_drop_pos(style, is_macos, pinned, dragged, ghost_center_x),
        };
    }
    drag_target(layout, dragged, ghost_center_x - track_left + scroll_offset)
}

/// The boxes of the zone as the drag previews them, in slot order, `dragged`
/// included wherever it has a slot (ADR-0087 §5): with a [`DragDrop::Pinned`]
/// target it sits at `pos` -- the gap where it will land, and the hole when
/// the box comes from the zone -- and with any other target the zone is the
/// real one (a pinned `dragged` keeps its slot as a hole; the zone closes
/// only on the drop). The painter skips `dragged`.
///
/// The one-tab case of [`pinned_preview_order_block`], which the paint of both
/// the local and the incoming drag call through `app_cross_drag::preview_zone`;
/// kept for the tests that pin the contract.
#[cfg(test)]
pub fn pinned_preview_order(pinned: &[TabId], dragged: TabId, target: DragDrop) -> Vec<TabId> {
    pinned_preview_order_block(pinned, &[dragged], target)
}

/// [`pinned_preview_order`] for a block of dragged tabs (the selection,
/// ADR-0091 §6): with a [`DragDrop::Pinned`] target the whole `dragged` run
/// sits contiguously from `pos`, in the order given -- one slot for each, so
/// the gap has a box per tab. `pos` is read among the pinned boxes **other
/// than `dragged`**, like the lone case, which is this function with one id.
pub fn pinned_preview_order_block(
    pinned: &[TabId],
    dragged: &[TabId],
    target: DragDrop,
) -> Vec<TabId> {
    let mut order = pinned.to_vec();
    if let DragDrop::Pinned { pos } = target {
        order.retain(|id| !dragged.contains(id));
        let at = pos.min(order.len());
        order.splice(at..at, dragged.iter().copied());
    }
    order
}

/// The rectangle the zone highlight covers while the target is the zone
/// (ADR-0087 §5): from the first to the last of `slots` boxes of the row,
/// gaps included -- `slots` is the length of [`pinned_preview_order`], so the
/// gap that opens for the incoming tab is inside it.
pub fn pinned_zone_rect(style: &TabBarStyle, is_macos: bool, slots: usize) -> Rect {
    let first = pinned_rect(style, is_macos, 0);
    let last = pinned_rect(style, is_macos, slots.saturating_sub(1));
    Rect {
        x: first.x,
        y: first.y,
        width: last.x + last.width - first.x,
        height: first.height,
    }
}

/// Resolve onde `ghost_center_x` cairia (ADR-0021 §4): dentro do wrapper
/// que ele sobrepõe -- sobre a pílula ou no meio das abas, comparando
/// contra o centro de cada uma, igual ao arraste dentro do próprio grupo
/// já fazia --, ou no `gap` entre dois wrappers, que **pertence ao grupo
/// da esquerda** (soltar ali entra no fim daquele grupo -- os 6px do gap
/// são estreitos demais pra mirar como zona própria). Só fora de **todos**
/// os wrappers -- antes do primeiro ou depois do último -- é que cria um
/// run implícito novo. Espec. §2.19: "o buraco é o marcador" -- isto só
/// resolve o alvo; mover de verdade é decisão de `lib.rs` ao soltar.
pub fn drag_target(layout: &TabBarLayout, dragged: TabId, ghost_center_x: f32) -> DragDrop {
    for (index, group) in layout.groups.iter().enumerate() {
        let start = group.rect.x;
        let end = group.rect.x + group.rect.width;
        if ghost_center_x < start {
            return if index == 0 {
                DragDrop::NewRun { group_index: 0 }
            } else {
                into_group_end(&layout.groups[index - 1], dragged)
            };
        }
        if ghost_center_x < end {
            return resolve_within_group(group, dragged, ghost_center_x);
        }
    }
    DragDrop::NewRun {
        group_index: layout.groups.len(),
    }
}

fn into_group_end(group: &GroupWrapperRect, dragged: TabId) -> DragDrop {
    let count = group.tabs.iter().filter(|t| t.id != dragged).count();
    DragDrop::IntoGroup {
        group: group.id,
        pos: count,
    }
}

fn resolve_within_group(group: &GroupWrapperRect, dragged: TabId, ghost_center_x: f32) -> DragDrop {
    // ADR-0021 §4: "soltar sobre a pílula entra no início do grupo" --
    // também cobre grupo colapsado, cujo wrapper é só a pílula (sem abas
    // na trilha), então qualquer ponto dentro dele já cai aqui.
    if let Some(pill) = &group.pill
        && ghost_center_x < pill.rect.x + pill.rect.width
    {
        return DragDrop::IntoGroup {
            group: group.id,
            pos: 0,
        };
    }
    let others: Vec<&TabRect> = group.tabs.iter().filter(|t| t.id != dragged).collect();
    for (index, tab) in others.iter().enumerate() {
        let center = tab.rect.x + tab.rect.width / 2.0;
        if ghost_center_x < center {
            return DragDrop::IntoGroup {
                group: group.id,
                pos: index,
            };
        }
    }
    DragDrop::IntoGroup {
        group: group.id,
        pos: others.len(),
    }
}

/// Retângulo a realçar durante o arraste de aba (espec. §2.19: "o wrapper
/// que receberia a aba" -- ou só a pílula, se o grupo estiver colapsado,
/// já que não há trilha pra realçar ali). `None` quando o alvo é um run
/// implícito novo fora de qualquer wrapper existente (`DragDrop::NewRun`
/// nas pontas da trilha) -- não há retângulo pra desenhar.
pub fn drag_highlight_rect(layout: &TabBarLayout, target: DragDrop) -> Option<(GroupId, Rect)> {
    let DragDrop::IntoGroup { group, .. } = target else {
        return None;
    };
    let wrapper = layout.groups.iter().find(|g| g.id == group)?;
    let rect = match &wrapper.pill {
        Some(pill) if wrapper.tabs.is_empty() => pill.rect,
        _ => wrapper.rect,
    };
    Some((group, rect))
}

/// Índice de inserção (mesma convenção de [`drag_target`]/`Workspace::
/// move_group`: posição entre os grupos **restantes**, já sem o
/// arrastado) para onde o fantasma da pílula (espec. §2.19.1) cairia,
/// comparando `ghost_center_x` contra o centro de cada wrapper que não é
/// o arrastado. Grupos não aninham (ADR-0006): o alvo é sempre uma
/// fronteira entre grupos, nunca o interior de outro -- por isso não há
/// equivalente de "soltar sobre a pílula" aqui.
pub fn group_drag_target_index(
    layout: &TabBarLayout,
    dragged: GroupId,
    ghost_center_x: f32,
) -> usize {
    let others: Vec<&GroupWrapperRect> = layout.groups.iter().filter(|g| g.id != dragged).collect();
    for (index, group) in others.iter().enumerate() {
        let center = group.rect.x + group.rect.width / 2.0;
        if ghost_center_x < center {
            return index;
        }
    }
    others.len()
}

/// Resolve o que `point` (coordenadas relativas ao topo-esquerda da
/// trilha, as mesmas de [`layout`]) atinge. Botão de fechar tem
/// prioridade sobre o corpo da aba onde os dois se sobrepõem.
pub fn hit_test(layout: &TabBarLayout, point: (f32, f32)) -> Option<TabBarHit> {
    for group in &layout.groups {
        for tab in &group.tabs {
            if rect_contains(tab.close_hit_rect, point) {
                return Some(TabBarHit::CloseButton(tab.id));
            }
        }
    }
    for group in &layout.groups {
        for tab in &group.tabs {
            if rect_contains(tab.hit_rect, point) {
                return Some(TabBarHit::Tab(tab.id));
            }
        }
    }
    for group in &layout.groups {
        if let Some(pill) = &group.pill
            && rect_contains(pill.rect, point)
        {
            // ADR-0129: os botões das abas escondidas moram dentro da
            // pílula e vencem o clique dela.
            let button = pill
                .icon_rects
                .iter()
                .zip(&pill.icon_tabs)
                .find(|&(&rect, _)| rect_contains(rect, point));
            return Some(match button {
                Some((_, &tab)) => TabBarHit::CollapsedTab(tab),
                None => TabBarHit::Pill(group.id),
            });
        }
    }
    for group in &layout.groups {
        if group
            .new_tab_button
            .is_some_and(|rect| rect_contains(rect, point))
        {
            return Some(TabBarHit::GroupNewTab(group.id));
        }
    }
    if layout
        .ungrouped_new_tab_button
        .is_some_and(|rect| rect_contains(rect, point))
    {
        return Some(TabBarHit::UngroupedNewTab);
    }
    None
}

fn expand(rect: Rect, amount: f32) -> Rect {
    Rect {
        x: rect.x - amount,
        y: rect.y - amount,
        width: rect.width + amount * 2.0,
        height: rect.height + amount * 2.0,
    }
}

pub(crate) fn rect_contains(rect: Rect, point: (f32, f32)) -> bool {
    let (x, y) = point;
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

/// Origem X do texto dentro de um campo de uma linha só, deslocada pra
/// esquerda quando o texto não cabe -- mantém o fim (e o cursor, quando
/// está no fim) visível em vez de cortar por trás. Usada tanto por quem
/// pinta (`chrome::paint_rename_field`, `overlay::paint_group_editor`)
/// quanto por quem faz hit-test de clique/arraste sobre esse mesmo texto
/// (ADR-0035) -- a mesma fórmula nos dois lugares, nunca duas cópias (a
/// armadilha registrada no CLAUDE.md: "Fórmula de geometria copiada em
/// dois lugares só diverge quando alguém mexe nela").
pub(crate) fn scrolled_text_x(
    field_x: f32,
    padding_x: f32,
    text_width: f32,
    available_width: f32,
) -> f32 {
    if text_width > available_width {
        field_x + padding_x - (text_width - available_width)
    } else {
        field_x + padding_x
    }
}

/// Byte index in `buffer` under the screen x `point_x`, for a one-line field
/// whose box starts at `field_x` and is `field_width` wide, with `padding_x`
/// inside on each side. The text is drawn from [`scrolled_text_x`], so the
/// click lands on the character the user sees even when the text is scrolled.
///
/// The one place that turns "a point over a field" into "a position in its
/// text": the left click, the drag and the right click (the field menu,
/// ADR-0115 §7) of every field of the main window call it instead of each
/// carrying a copy of the formula.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_index_at(
    measurer: &mut TextMeasurer,
    buffer: &str,
    font: FontFace,
    size_px: f32,
    field_x: f32,
    field_width: f32,
    padding_x: f32,
    point_x: f32,
) -> usize {
    let available_width = (field_width - padding_x * 2.0).max(0.0);
    let text_width = measurer.measure_width(buffer, font, size_px);
    let text_x = scrolled_text_x(field_x, padding_x, text_width, available_width);
    measurer.index_at_offset(buffer, font, size_px, point_x - text_x)
}

#[cfg(test)]
mod tests {
    use porecatu_core::GroupColor;

    use super::*;

    fn measurer() -> TextMeasurer {
        TextMeasurer::new()
    }

    /// F4 etapa 2: a config padrão tem de reproduzir exatamente o estilo
    /// que o binário já desenhava com `TabBarStyle::DEFAULT` (ADR-0028) --
    /// campo a campo, não só na composição.
    #[test]
    fn from_config_matches_default_style() {
        let style = TabBarStyle::from_config(&porecatu_config::Config::default());
        assert_eq!(style, TabBarStyle::DEFAULT);
    }

    /// O botão de janela dispara no release sobre o mesmo botão do press,
    /// nunca no press nem com o cursor arrastado para fora.
    #[test]
    fn window_button_fires_only_on_release_over_the_pressed_button() {
        use WindowButtonHit::{Close, Minimize};
        assert_eq!(window_button_release(Some(Close), Some(Close)), Some(Close));
        assert_eq!(window_button_release(Some(Close), None), None);
        assert_eq!(window_button_release(Some(Close), Some(Minimize)), None);
        assert_eq!(window_button_release(None, Some(Close)), None);
    }

    /// ADR-0119/ADR-0123: abas, pílula e rename têm o tamanho da fonte do sistema e
    /// não seguem `[terminal.font] size`.
    #[test]
    fn chrome_font_size_ignores_the_terminal_font() {
        let mut config = porecatu_config::Config::default();
        config.terminal.font.size = 18.0;
        let style = TabBarStyle::from_config(&config);
        assert_eq!(style.font_size, system_ui_font_size());
        assert_eq!(style.pill_font_size, system_ui_font_size());
        assert_eq!(style.rename_font_size, system_ui_font_size());
    }

    #[test]
    fn empty_workspace_has_no_wrapper() {
        let ws = Workspace::new();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.groups.is_empty());
        assert_eq!(layout.content_width, 0.0);
    }

    /// Pedido do usuário: a trilha não encosta nas bordas da barra. Vale
    /// nos quatro lados -- o wrapper é o que o usuário vê tocando o topo e
    /// a base, não a aba dentro dele.
    #[test]
    fn track_content_never_touches_the_bar_edges() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "servidor", GroupColor::Cyan).unwrap();
        ws.append_ungrouped_tab("bash", None);

        let style = TabBarStyle::DEFAULT;
        let pad = style.trilha_padding;
        assert!(pad > 0.0);
        let bar = crate::chrome::bar_height(&style);
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);

        // Com o botão de menu, o respiro da esquerda mora em `track_shift`
        // (entre o botão e o recorte), não no conteúdo.
        assert_eq!(layout.groups[0].rect.x, 0.0, "respiro dobrado à esquerda");
        let button = app_menu_button_rect(&style, false);
        assert_eq!(
            track_shift(&style, false, 0) - (button.x + button.width),
            pad,
            "recorte da trilha colado no botão"
        );
        // Sem o botão, o respiro volta para o conteúdo, junto da borda da barra.
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..style
        };
        let hidden_layout = super::layout(&ws, &hidden, &mut m);
        assert_eq!(
            hidden_layout.groups[0].rect.x, pad,
            "primeiro wrapper na borda"
        );
        assert_eq!(hidden_layout.content_width, layout.content_width + pad);
        for group in &layout.groups {
            assert_eq!(group.rect.y, pad, "wrapper encostando no topo");
            assert_eq!(
                group.rect.y + group.rect.height,
                bar - pad,
                "wrapper encostando na base"
            );
        }
        let last = layout.groups.last().unwrap();
        assert_eq!(
            layout.content_width,
            last.rect.x + last.rect.width + pad,
            "trilha sem respiro à direita"
        );
    }

    /// Pedido do usuário: aba solta ocupa a caixa inteira do wrapper, a
    /// mesma que a cápsula de um grupo ocuparia; aba dentro de um grupo
    /// fica menor, porque o bloco do grupo é que a encolhe. As duas
    /// alinham topo e base na barra.
    #[test]
    fn loose_tab_is_as_tall_as_a_group_block() {
        let mut ws = Workspace::new();
        let grouped = ws.append_tab("zsh", None);
        ws.group_tabs(&[grouped], "servidor", GroupColor::Blue)
            .unwrap();
        let loose = ws.append_ungrouped_tab("bash", None);

        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);

        let find = |id| {
            layout
                .groups
                .iter()
                .flat_map(|g| &g.tabs)
                .find(|t| t.id == id)
                .unwrap()
                .rect
        };
        let inside = find(grouped);
        let outside = find(loose);

        assert_eq!(inside.height, style.tab_height);
        assert_eq!(
            outside.height,
            style.tab_height + style.wrapper_padding * 2.0,
            "aba solta deveria ocupar a caixa do wrapper"
        );
        // O wrapper de cada uma é a mesma caixa -- é isso que faz as duas
        // lerem como "um bloco" na barra.
        for group in &layout.groups {
            assert_eq!(group.rect.y, style.trilha_padding);
            assert_eq!(
                group.rect.height,
                style.tab_height + style.wrapper_padding * 2.0
            );
        }
        assert_eq!(outside.y, layout.groups[1].rect.y);
        assert_eq!(
            outside.y + outside.height,
            layout.groups[1].rect.y + layout.groups[1].rect.height
        );
        // A aba agrupada fica centrada dentro do bloco dela.
        assert_eq!(inside.y, layout.groups[0].rect.y + style.wrapper_padding);
    }

    /// O botão "+" do grupo acompanha a caixa das abas dele -- senão ele
    /// ficaria descentrado justo no run solto, que é o mais alto.
    #[test]
    fn group_new_tab_button_is_centered_on_the_same_box_as_its_tabs() {
        let mut ws = Workspace::new();
        ws.append_ungrouped_tab("bash", None);
        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);

        let group = &layout.groups[0];
        let tab = &group.tabs[0];
        let button = group.new_tab_button.expect("botão ligado no default");
        let button_mid = button.y + button.height / 2.0;
        assert_eq!(button_mid, tab.rect.y + tab.rect.height / 2.0);
    }

    /// ADR-0082: num run solto (sem nenhum grupo explícito) o "+" é o avulso,
    /// com a caixa do botão de menu do app -- e não o quadrado menor do "+"
    /// de dentro de um grupo --, alinhado ao topo e à base da aba solta.
    #[test]
    fn loose_run_new_tab_button_has_the_size_of_the_app_menu_button() {
        let mut ws = Workspace::new();
        ws.append_ungrouped_tab("bash", None);
        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);

        let group = &layout.groups[0];
        let tab = group.tabs[0].rect;
        let button = group.new_tab_button.expect("botão ligado no default");
        let app = app_menu_button_rect(&style, false);
        assert_eq!((button.width, button.height), (app.width, app.height));
        assert_eq!(button.y, tab.y, "mesmo topo da aba solta");
        assert_eq!(button.y, app.y, "mesmo topo do botão de menu do app");
        assert_eq!(button.y + button.height, tab.y + tab.height);
    }

    /// A altura da barra tem de acompanhar os dois respiros, senão o
    /// conteúdo deslocado vaza por baixo dela -- e é `bar_height` que
    /// `lib.rs` usa para deslocar a grade e converter clique.
    #[test]
    fn bar_height_accounts_for_both_paddings() {
        let style = TabBarStyle::DEFAULT;
        assert_eq!(
            crate::chrome::bar_height(&style),
            style.tab_height + style.wrapper_padding * 2.0 + style.trilha_padding * 2.0
        );
    }

    /// Desde a remoção do botão global, `show_new_tab_button` governa o
    /// "+" **de cada grupo** -- e a largura dele sai do wrapper junto,
    /// senão a chave deixaria um vão no lugar do botão.
    #[test]
    fn show_new_tab_button_disables_the_per_group_button() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();

        let ligado = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let desligado = layout(
            &ws,
            &TabBarStyle {
                show_new_tab_button: false,
                ..TabBarStyle::DEFAULT
            },
            &mut m,
        );
        assert!(ligado.groups[0].new_tab_button.is_some());
        assert!(desligado.groups[0].new_tab_button.is_none());
        assert!(
            desligado.groups[0].rect.width < ligado.groups[0].rect.width,
            "wrapper deveria encolher sem o botão"
        );
    }

    /// A zona fixa da direita **não** depende de config: ela é do botão de
    /// configurações, que existe sempre. Nasceu para o botão de nova aba
    /// global e sobreviveu a ele.
    #[test]
    fn in_a_tiling_session_only_the_close_button_stays_and_the_zone_buttons_come_closer() {
        let normal = TabBarStyle::DEFAULT;
        let tiling = TabBarStyle {
            window_buttons_close_only: true,
            ..TabBarStyle::DEFAULT
        };
        let bar_width = 600.0;
        let bar_height = crate::chrome::bar_height(&normal);

        assert_eq!(
            window_controls_width(&tiling, false),
            tiling.window_button_width,
            "a zona de botões de janela é só o botão de fechar (ADR-0126)"
        );
        assert_eq!(
            window_controls_width(&tiling, true),
            0.0,
            "macOS segue nativo"
        );
        assert_eq!(
            window_controls_width(&normal, false),
            normal.window_button_width * 3.0
        );
        // O de fechar continua colado na borda direita, no mesmo lugar.
        assert_eq!(
            window_button_rect(&tiling, 2, bar_width, bar_height),
            window_button_rect(&normal, 2, bar_width, bar_height)
        );
        // Os botões de configurações e de sessões andam para a direita pelo
        // que os dois botões sumidos ocupavam.
        let saved = normal.window_button_width * 2.0;
        assert_eq!(
            settings_button_rect(&tiling, bar_width, bar_height, false).x,
            settings_button_rect(&normal, bar_width, bar_height, false).x + saved
        );
        assert_eq!(
            right_zone_width(&tiling, false, false),
            right_zone_width(&normal, false, false) - saved,
            "a trilha de abas ganha o espaço"
        );
    }

    #[test]
    fn in_a_tiling_session_the_hidden_window_buttons_do_not_answer_to_the_pointer() {
        let tiling = TabBarStyle {
            window_buttons_close_only: true,
            ..TabBarStyle::DEFAULT
        };
        let bar_width = 600.0;
        let bar_height = crate::chrome::bar_height(&tiling);
        let at = |index: u8| {
            let rect = window_button_rect(&tiling, index, bar_width, bar_height);
            point_in_window_button(
                &tiling,
                false,
                bar_width,
                bar_height,
                (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
            )
        };
        assert_eq!(at(0), None, "minimizar");
        assert_eq!(at(1), None, "maximizar");
        assert_eq!(at(2), Some(WindowButtonHit::Close));
    }

    #[test]
    fn settings_button_sits_in_the_fixed_right_zone() {
        let style = TabBarStyle::DEFAULT;
        let bar_width = 400.0;
        let bar_height = crate::chrome::bar_height(&style);
        let button = settings_button_rect(&style, bar_width, bar_height, false);
        let width = app_menu_button_size(&style);
        let window_controls = style.window_controls_gap + window_controls_width(&style, false);
        assert_eq!(
            button.x,
            bar_width - width - window_controls,
            "a zona de botões de janela (ADR-0027) empurra o botão de configurações, \
             com `window_controls_gap` entre eles (ADR-0083)"
        );
        assert_eq!(button.width, width);
        assert_eq!(
            button.height, width,
            "quadrado, do tamanho do botão de menu do app (ADR-0082)"
        );
        assert_eq!(
            trilha_width(&style, bar_width, false, 0, false),
            bar_width - track_shift(&style, false, 0) - right_zone_width(&style, false, false),
            "a trilha é o que sobra entre a zona do botão de menu e a da direita"
        );

        let sem_botao_de_aba = TabBarStyle {
            show_new_tab_button: false,
            ..style
        };
        assert_eq!(
            right_zone_width(&sem_botao_de_aba, false, false),
            right_zone_width(&style, false, false),
            "a zona da direita não é do botão de nova aba"
        );

        // macOS: sem botões de janela na zona direita (semáforo nativo,
        // ADR-0027) -- o botão de configurações volta a colar na borda.
        let mac_button = settings_button_rect(&style, bar_width, bar_height, true);
        assert_eq!(mac_button.x, bar_width - style.trilha_gap - width);
    }

    /// ADR-0055 §1: o botão de sessões fica à esquerda da engrenagem,
    /// separado dela por `window_controls_gap` (ADR-0083), sem sobrepor nem
    /// vazar da zona fixa -- e a trilha perde exatamente o que os dois
    /// elementos novos (botão + respiro) custam.
    #[test]
    fn sessions_button_sits_left_of_settings_with_the_zone_gap_between() {
        let style = TabBarStyle::DEFAULT;
        let bar_width = 400.0;
        let bar_height = crate::chrome::bar_height(&style);

        for is_macos in [false, true] {
            let sessions = sessions_button_rect(&style, bar_width, bar_height, is_macos);
            let settings = settings_button_rect(&style, bar_width, bar_height, is_macos);

            assert_eq!(sessions.width, settings.width, "mesma anatomia");
            assert_eq!(sessions.height, settings.height, "mesma anatomia");
            assert_eq!(sessions.y, settings.y, "mesma anatomia");
            assert_eq!(
                settings.x - (sessions.x + sessions.width),
                style.window_controls_gap,
                "distância entre os dois botões é window_controls_gap, nem mais nem menos"
            );
            assert!(
                sessions.x >= bar_width - right_zone_width(&style, is_macos, false),
                "botão de sessões não vaza pra fora da zona fixa"
            );
            assert!(
                sessions.x + sessions.width <= settings.x,
                "os dois retângulos não se sobrepõem"
            );
        }

        // Fora do macOS a zona fixa é o `trilha_gap` antes do botão de
        // sessões, dois botões do tamanho do botão de menu do app
        // (ADR-0082) e dois `window_controls_gap` (entre os botões e entre a
        // engrenagem e os de janela, ADR-0083): 6 + 40 + 3 + 40 + 3 = 92px,
        // mais os botões de janela. No macOS, o `trilha_gap` da borda no
        // lugar do segundo respiro: 6 + 40 + 3 + 40 + 6 = 95px.
        let side = app_menu_button_size(&style);
        assert_eq!(side, 40.0, "ADR-0082: o tamanho do botão de menu do app");
        assert_eq!(style.window_controls_gap, 3.0, "ADR-0083");
        assert_eq!(
            right_zone_width(&style, false, false),
            92.0 + window_controls_width(&style, false),
            "ADR-0083: 6 + 40 + 3 + 40 + 3, mais os botões de janela"
        );
        assert_eq!(
            right_zone_width(&style, true, false),
            95.0,
            "macOS: 6 + 40 + 3 + 40 + 6"
        );
        // Com um botão só (antes do ADR-0055) seriam o respiro da trilha, um
        // botão e o da borda; o de sessões custa um botão e um respiro.
        assert_eq!(
            trilha_width(&style, bar_width, false, 0, false) + style.window_controls_gap + side,
            bar_width
                - track_shift(&style, false, 0)
                - (style.trilha_gap
                    + side
                    + style.window_controls_gap
                    + window_controls_width(&style, false)),
            "a trilha de hoje, menos um botão e um respiro, é a trilha nova"
        );
    }

    /// ADR-0079: the app menu button is the box of a loose tab, fixed at the
    /// left; the track (and its content origin) starts right after it.
    #[test]
    fn app_menu_button_has_the_box_of_a_loose_tab_at_the_left_edge() {
        let style = TabBarStyle::DEFAULT;
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        let tab = layout.groups[0].tabs[0].rect;

        let button = app_menu_button_rect(&style, false);
        assert_eq!(button.width, button.height, "quadrado");
        assert_eq!(button.height, tab.height, "mesma altura da aba solta");
        assert_eq!(button.y, tab.y, "mesmo topo da aba solta");
        assert_eq!(button.x, style.trilha_padding);
        assert_eq!(
            button.x + button.width + style.trilha_padding,
            track_shift(&style, false, 0),
            "a trilha abre um respiro depois do botão"
        );

        // macOS: the traffic lights' inset goes before the button, and the
        // whole track moves with it.
        let mac = app_menu_button_rect(&style, true);
        assert_eq!(
            mac.x,
            style.macos_traffic_light_inset + style.trilha_padding
        );
        assert_eq!(
            track_shift(&style, true, 0) - track_shift(&style, false, 0),
            style.macos_traffic_light_inset
        );
    }

    /// ADR-0082: sessions, settings and the loose "+" have the same width and
    /// height as the app menu button, and share its top.
    #[test]
    fn bar_buttons_share_the_size_of_the_app_menu_button() {
        let style = TabBarStyle::DEFAULT;
        let bar_width = 800.0;
        let bar_height = crate::chrome::bar_height(&style);
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "servidor", GroupColor::Green).unwrap();
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);

        let app = app_menu_button_rect(&style, false);
        for (nome, rect) in [
            (
                "sessões",
                sessions_button_rect(&style, bar_width, bar_height, false),
            ),
            (
                "configurações",
                settings_button_rect(&style, bar_width, bar_height, false),
            ),
            ("+ avulso", layout.ungrouped_new_tab_button.unwrap()),
        ] {
            assert_eq!(
                (rect.width, rect.height),
                (app.width, app.height),
                "{nome}: mesmo tamanho do botão de menu do app"
            );
            assert_eq!(rect.y, app.y, "{nome}: mesmo topo do botão de menu do app");
        }
    }

    #[test]
    fn the_layout_no_longer_depends_on_the_platform() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let plain = fit_width(&ws, &style, 800.0, &mut m, false);
        let mac = fit_width(&ws, &style, 800.0, &mut m, true);
        assert_eq!(plain.groups[0].tabs[0].rect, mac.groups[0].tabs[0].rect);
        assert_eq!(plain.content_width, mac.content_width);
    }

    #[test]
    fn app_menu_button_is_hit_in_screen_coordinates_before_anything_else() {
        let style = TabBarStyle::DEFAULT;
        let bar_height = crate::chrome::bar_height(&style);
        let button = app_menu_button_rect(&style, false);
        let center = (
            button.x + button.width / 2.0,
            button.y + button.height / 2.0,
        );
        assert_eq!(
            point_in_zone_button(&style, 800.0, bar_height, false, false, center),
            Some(ZoneButtonHit::AppMenu)
        );
        // Just past the button: the track, not the button.
        let past = (button.x + button.width + 1.0, center.1);
        assert_eq!(
            point_in_zone_button(&style, 800.0, bar_height, false, false, past),
            None
        );
        // Press and release on the same button fires; elsewhere does not.
        assert_eq!(
            zone_button_release(Some(ZoneButtonHit::AppMenu), Some(ZoneButtonHit::AppMenu)),
            Some(ZoneButtonHit::AppMenu)
        );
        assert_eq!(
            zone_button_release(Some(ZoneButtonHit::AppMenu), None),
            None
        );
    }

    /// `show_app_menu_button = false`: a trilha recua até o inset da
    /// plataforma e o ponto onde o botão estava deixa de ser um botão.
    #[test]
    fn hidden_app_menu_button_gives_its_room_back_to_the_track() {
        let shown = TabBarStyle::DEFAULT;
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..TabBarStyle::DEFAULT
        };
        let bar_height = crate::chrome::bar_height(&hidden);

        assert_eq!(track_shift(&hidden, false, 0), 0.0);
        assert_eq!(
            track_shift(&hidden, true, 0),
            hidden.macos_traffic_light_inset,
            "no macOS o semáforo continua reservado"
        );
        assert_eq!(
            trilha_width(&hidden, 800.0, false, 0, false)
                - trilha_width(&shown, 800.0, false, 0, false),
            track_shift(&shown, false, 0),
        );

        let was_button = app_menu_button_rect(&shown, false);
        let center = (
            was_button.x + was_button.width / 2.0,
            was_button.y + was_button.height / 2.0,
        );
        assert!(!point_in_app_menu_button(&hidden, false, center));
        assert_eq!(
            point_in_zone_button(&hidden, 800.0, bar_height, false, false, center),
            None
        );
    }

    /// A workspace with `pinned` pinned tabs (in order) and one track tab.
    fn workspace_with_pinned(pinned: usize) -> (Workspace, Vec<TabId>, TabId) {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..pinned)
            .map(|i| ws.append_tab(format!("p{i}"), None))
            .collect();
        let track = ws.append_tab("track", None);
        for (pos, &id) in ids.iter().enumerate() {
            assert!(ws.pin_tab(id, pos));
        }
        (ws, ids, track)
    }

    /// ADR-0087 §1: `k` = app button + pinned boxes; each pinned tab costs
    /// `size + trilha_gap` (46 px at the defaults), `k = 1` is the 52 px of
    /// before and `k = 0` is only the platform inset.
    #[test]
    fn track_shift_counts_the_pinned_boxes() {
        let shown = TabBarStyle::DEFAULT;
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..shown
        };
        let step = app_menu_button_size(&shown) + shown.trilha_gap;
        assert_eq!(step, 46.0, "cada fixada custa 46 px de trilha");

        assert_eq!(track_shift(&shown, false, 0), 52.0);
        assert_eq!(track_shift(&shown, false, 1), 52.0 + step);
        assert_eq!(track_shift(&shown, false, 3), 52.0 + 3.0 * step);
        // Without the button the first pinned box takes its place: one box
        // is 12 + 40, three are 12 + 3 * 40 + 2 * 6.
        assert_eq!(track_shift(&hidden, false, 0), 0.0);
        assert_eq!(track_shift(&hidden, false, 1), 52.0);
        assert_eq!(track_shift(&hidden, false, 3), 144.0);
        // The macOS inset comes first, with or without boxes.
        let inset = shown.macos_traffic_light_inset;
        assert_eq!(track_shift(&hidden, true, 0), inset);
        assert_eq!(track_shift(&shown, true, 3), inset + 52.0 + 3.0 * step);
        // The track narrows by the same amount.
        assert_eq!(
            trilha_width(&shown, 800.0, false, 0, false)
                - trilha_width(&shown, 800.0, false, 3, false),
            3.0 * step
        );
        // Never negative, however many are pinned.
        assert_eq!(trilha_width(&shown, 800.0, false, 40, false), 0.0);
    }

    /// The pinned boxes continue the row of the app button: the same top, the
    /// same side, `trilha_gap` between neighbours; `track_shift` is a
    /// `trilha_padding` past the last one.
    #[test]
    fn pinned_rects_continue_the_row_of_the_app_menu_button() {
        let style = TabBarStyle::DEFAULT;
        let app = app_menu_button_rect(&style, false);
        let size = app_menu_button_size(&style);
        for i in 0..3 {
            let rect = pinned_rect(&style, false, i);
            assert_eq!(rect.y, app.y);
            assert_eq!((rect.width, rect.height), (size, size));
            assert_eq!(
                rect.x,
                app.x + (i + 1) as f32 * (size + style.trilha_gap),
                "pinned {i}"
            );
        }
        let last = pinned_rect(&style, false, 2);
        assert_eq!(
            track_shift(&style, false, 3),
            last.x + last.width + style.trilha_padding
        );
        // Without the button the first pinned box takes the button's place.
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..style
        };
        assert_eq!(pinned_rect(&hidden, false, 0), app);
        // macOS: after the traffic-light inset, like the button.
        assert_eq!(
            pinned_rect(&style, true, 0).x - pinned_rect(&style, false, 0).x,
            style.macos_traffic_light_inset
        );
    }

    #[test]
    fn point_in_pinned_hits_the_boxes_and_not_the_gaps_or_margins() {
        let style = TabBarStyle::DEFAULT;
        let count = 3;
        for i in 0..count {
            let rect = pinned_rect(&style, false, i);
            let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
            assert_eq!(point_in_pinned(&style, false, count, center), Some(i));
            // The edges: inside at the top-left corner, out one pixel past.
            assert_eq!(
                point_in_pinned(&style, false, count, (rect.x, rect.y)),
                Some(i)
            );
            assert_eq!(
                point_in_pinned(&style, false, count, (rect.x + rect.width, center.1)),
                None
            );
            assert_eq!(
                point_in_pinned(&style, false, count, (center.0, rect.y - 1.0)),
                None,
                "margem de cima"
            );
            assert_eq!(
                point_in_pinned(&style, false, count, (center.0, rect.y + rect.height)),
                None
            );
        }
        // The gap between two boxes is drag region, and so is the margin
        // after the last.
        let first = pinned_rect(&style, false, 0);
        let second = pinned_rect(&style, false, 1);
        let gap = (
            first.x + first.width + style.trilha_gap / 2.0,
            first.y + 5.0,
        );
        assert!(gap.0 < second.x);
        assert_eq!(point_in_pinned(&style, false, count, gap), None);
        let last = pinned_rect(&style, false, count - 1);
        let after = (
            last.x + last.width + style.trilha_padding / 2.0,
            last.y + 5.0,
        );
        assert_eq!(point_in_pinned(&style, false, count, after), None);
        // The app button is not a pinned box.
        let app = app_menu_button_rect(&style, false);
        let on_app = (app.x + 5.0, app.y + 5.0);
        assert_eq!(point_in_pinned(&style, false, count, on_app), None);
        assert!(point_in_app_menu_button(&style, false, on_app));
        // A box that does not exist (index past the count) is never hit.
        let phantom = pinned_rect(&style, false, count);
        assert_eq!(
            point_in_pinned(&style, false, count, (phantom.x + 5.0, phantom.y + 5.0)),
            None
        );
        // Without the button the first box is at the edge.
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..style
        };
        let box0 = pinned_rect(&hidden, false, 0);
        assert_eq!(
            point_in_pinned(&hidden, false, 1, (box0.x + 5.0, box0.y + 5.0)),
            Some(0)
        );
    }

    /// `layout` starts the content at `x = 0` whenever the left zone has a
    /// box -- the button **or** a pinned tab; with neither, the content keeps
    /// its own `trilha_padding`. The pinned tabs are not in the track.
    #[test]
    fn layout_origin_follows_the_left_zone_with_pinned_tabs() {
        let (ws, ids, track) = workspace_with_pinned(2);
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..TabBarStyle::DEFAULT
        };
        let mut m = measurer();

        let with_button = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(with_button.groups[0].rect.x, 0.0);
        let only_pinned = layout(&ws, &hidden, &mut m);
        assert_eq!(
            only_pinned.groups[0].rect.x, 0.0,
            "fixadas ocupam a zona: o respiro já está em track_shift"
        );
        for id in &ids {
            assert_eq!(tab_rect(&with_button, *id), None, "fixada fora da trilha");
        }
        assert!(tab_rect(&with_button, track).is_some());

        let mut plain = Workspace::new();
        plain.append_tab("only", None);
        let none = layout(&plain, &hidden, &mut m);
        assert_eq!(none.groups[0].rect.x, hidden.trilha_padding);
    }

    /// ADR-0087 §4: a pinned box answers before the track, and the track
    /// answers only inside its clip -- a tab scrolled under the zone never
    /// takes the click.
    #[test]
    fn the_pinned_zone_wins_over_a_track_scrolled_underneath() {
        let (ws, _ids, track) = workspace_with_pinned(2);
        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let bar_width = 800.0;
        let layout = layout(&ws, &style, &mut m);
        let tab = tab_rect(&layout, track).unwrap();

        // Scroll the track so its tab sits right under the first pinned box.
        let box0 = pinned_rect(&style, false, 0);
        let screen = (box0.x + 5.0, box0.y + 5.0);
        let shift = track_shift(&style, false, 2);
        let scroll = tab.x + shift - screen.0;
        let content = (screen.0 - shift + scroll, screen.1);
        assert_eq!(
            hit_test(&layout, content),
            Some(TabBarHit::Tab(track)),
            "por baixo, a aba da trilha seria atingida"
        );
        assert_eq!(point_in_pinned(&style, false, 2, screen), Some(0));
        assert!(
            !point_in_track(&style, bar_width, false, 2, false, screen.0),
            "e a trilha só atende dentro do recorte"
        );
        assert!(point_in_track(&style, bar_width, false, 2, false, shift));
        assert!(!point_in_track(
            &style,
            bar_width,
            false,
            2,
            false,
            shift - 0.5
        ));
    }

    #[test]
    fn single_tab_lays_out_left_to_right() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);

        assert_eq!(layout.groups.len(), 1);
        let group = &layout.groups[0];
        assert_eq!(group.tabs.len(), 1);
        let tab = &group.tabs[0];
        assert_eq!(tab.label, "zsh");
        assert!(!tab.label_truncated);
        // Aba solta (run implícito): sem cápsula, sem `wrapper_padding` --
        // encosta direto na origem da trilha (o respiro da esquerda é do
        // `track_shift`, por causa do botão de menu).
        assert_eq!(tab.rect.x, 0.0);

        // botão de nova aba do grupo vem depois da aba, com o tab_gap
        assert_eq!(
            group.new_tab_button.unwrap().x,
            tab.rect.x + tab.rect.width + TabBarStyle::DEFAULT.tab_gap
        );
        assert_eq!(
            layout.content_width,
            group.rect.x + group.rect.width + TabBarStyle::DEFAULT.trilha_padding
        );
    }

    #[test]
    fn long_title_is_truncated_with_ellipsis() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        ws.tab_mut(id)
            .unwrap()
            .set_custom_title(Some("um titulo bem comprido que estoura o maximo de 180px de largura reservado ao rotulo da aba".to_string()));
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let tab = &layout.groups[0].tabs[0];
        assert!(tab.label_truncated);
        assert!(tab.label.ends_with('…'));
        let width = m.measure_width(&tab.label, LABEL_FONT, TabBarStyle::DEFAULT.font_size);
        assert!(width <= TabBarStyle::DEFAULT.label_max_width);
    }

    /// Pedido do usuário: aba tem largura fixa. Título curto, título
    /// longo truncado e aba com indicador (que rouba orçamento do
    /// rótulo, espec. §2.17) precisam todos dar a mesma largura.
    #[test]
    fn every_tab_has_the_same_fixed_width() {
        let mut ws = Workspace::new();
        let short = ws.append_tab("a", None);
        let long = ws.append_tab("zsh", None);
        ws.tab_mut(long).unwrap().set_custom_title(Some(
            "um titulo bem comprido que estoura o teto do rotulo".to_string(),
        ));
        let with_dot = ws.append_tab("bash", None);
        ws.tab_mut(with_dot).unwrap().mark_activity();

        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        for tab in &layout.groups[0].tabs {
            assert_eq!(
                tab.rect.width,
                style.tab_width(),
                "aba {:?} fugiu da largura fixa",
                tab.id
            );
        }
        assert_eq!(layout.groups[0].tabs[0].id, short);
    }

    /// A largura fixa sai dos tokens da espec. (§2.5: rótulo 180px,
    /// padding 10/6, gap 8, botão de fechar 17 mais o respiro horizontal
    /// dele), nunca de um número inventado -- e continua saturada em
    /// `max_width`.
    #[test]
    fn fixed_tab_width_is_derived_from_the_spec_tokens() {
        let style = TabBarStyle::DEFAULT;
        assert_eq!(
            style.tab_width(),
            10.0 + 160.0 + 8.0 + style.icon_button_width(17.0) + 6.0
        );
        let tight = TabBarStyle {
            max_width: 100.0,
            ..style
        };
        assert_eq!(tight.tab_width(), 100.0);
    }

    /// O slot do caret na pílula tem de caber o **desenho** do caret mais
    /// largo dos dois, na em com que `chrome.rs` o pinta. Os dois valores
    /// vivem em módulos diferentes (`const` de `TabBarStyle` não alcança
    /// `chrome`), e é este teste que os mantém casados: se a em dos ícones
    /// mudar, ele reprova em vez de o caret vazar por cima do contador.
    #[test]
    fn pill_caret_slot_fits_the_widest_caret() {
        let needed = porecatu_render::icon::WIDEST_CARET_INK_EM * TabBarStyle::DEFAULT.icon_em_size;
        let slot = TabBarStyle::DEFAULT.pill_caret_size;
        assert!(
            slot >= needed - 0.05,
            "slot do caret ({slot}) menor que o desenho ({needed})"
        );
        // E não folgado a ponto de virar buraco na pílula.
        assert!(
            slot <= needed + 1.0,
            "slot do caret ({slot}) folgado demais para o desenho ({needed})"
        );
    }

    /// Pedido do usuário: os botões de ícone ganham respiro **só na
    /// largura**. A altura continua a do quadrado da espec., senão o
    /// botão de fechar deixaria de caber na aba.
    #[test]
    fn icon_buttons_are_wider_than_tall() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "servidor", GroupColor::Green).unwrap();

        let style = TabBarStyle::DEFAULT;
        assert!(style.icon_button_padding_x > 0.0);
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        let group = &layout.groups[0];

        let close = group.tabs[0].close_button;
        assert!(
            close.width > close.height,
            "fechar deveria ter respiro horizontal: {close:?}"
        );

        // O "+" é quadrado, sem respiro lateral: o de dentro do grupo cabe na
        // aba (`right_zone_button_size`); o avulso tem a caixa do botão de
        // menu do app (ADR-0082).
        let in_group = group.new_tab_button.unwrap();
        assert_eq!(
            (in_group.width, in_group.height),
            (style.right_zone_button_size, style.right_zone_button_size)
        );
        let loose = layout.ungrouped_new_tab_button.unwrap();
        let side = app_menu_button_size(&style);
        assert_eq!((loose.width, loose.height), (side, side));
        assert_eq!(
            group.tabs[0].close_button.height,
            style.close_hover_size(),
            "a altura do botão de fechar é a do quadrado de hover"
        );
        assert!(
            style.close_hover_size() < style.right_zone_button_size,
            "menor que o \"+\" para caber na aba de grupo"
        );
    }

    /// A margem direita do quadrado de hover do "x" é a de cima e a de
    /// baixo, na aba solta (8px) e na de grupo (5px).
    #[test]
    fn close_button_right_margin_equals_the_vertical_margin() {
        let mut ws = Workspace::new();
        let loose = ws.append_tab("zsh", None);
        let grouped = ws.append_tab("bash", None);
        ws.group_tabs(&[grouped], "g", GroupColor::Green).unwrap();

        let style = TabBarStyle::DEFAULT;
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        for tab in layout.groups.iter().flat_map(|g| &g.tabs) {
            let close = tab.close_button;
            let square_right = close.x + (close.width + close.height) / 2.0;
            let right_margin = tab.rect.x + tab.rect.width - square_right;
            let top_margin = close.y - tab.rect.y;
            let bottom_margin = tab.rect.y + tab.rect.height - (close.y + close.height);
            assert!((right_margin - top_margin).abs() < 1e-3, "{:?}", tab.id);
            assert!((top_margin - bottom_margin).abs() < 1e-3, "{:?}", tab.id);
        }
        let margin = |id: TabId| {
            let tab = layout
                .groups
                .iter()
                .flat_map(|g| &g.tabs)
                .find(|t| t.id == id)
                .unwrap();
            close_margin_of(tab)
        };
        assert_eq!(margin(loose), 8.0);
        assert_eq!(margin(grouped), 5.0);
    }

    fn close_margin_of(tab: &TabRect) -> f32 {
        tab.close_button.y - tab.rect.y
    }

    /// Espec. §2.17: "a aba não muda de largura por causa do indicador" --
    /// o ponto sai do orçamento do rótulo.
    #[test]
    fn indicator_shrinks_the_label_cap_not_the_tab() {
        let style = TabBarStyle::DEFAULT;
        assert_eq!(style.label_cap(0.0), style.label_max_width);
        assert_eq!(
            style.label_cap(style.indicator_dot_size + style.internal_gap),
            style.label_max_width - style.indicator_dot_size - style.internal_gap
        );
    }

    fn badged_tab(ws: &mut Workspace, title: &str, badge: Option<&str>) -> TabId {
        let id = ws.append_tab(title, None);
        let tab = ws.tab_mut(id).unwrap();
        for pane in tab.panes_mut().panes_mut() {
            pane.set_profile_badge(badge.map(|b| porecatu_core::ProfileBadge {
                badge: b.to_owned(),
                name: "Profile".to_owned(),
            }));
        }
        id
    }

    /// ADR-0070 §7: the badge takes width from the label, and the tab keeps its
    /// fixed width (RF-7.14).
    #[test]
    fn badge_shrinks_the_label_and_keeps_the_tab_width() {
        let long = "a title long enough to be truncated in any case at all";
        let mut ws = Workspace::new();
        badged_tab(&mut ws, long, None);
        badged_tab(&mut ws, long, Some("WSL"));
        let mut m = measurer();
        let style = TabBarStyle::DEFAULT;
        let layout = layout(&ws, &style, &mut m);
        let tabs = &layout.groups[0].tabs;
        assert_eq!(tabs[0].rect.width, tabs[1].rect.width);
        assert!(tabs[0].badge.is_none());
        let badge = tabs[1].badge.as_ref().expect("badge present");
        assert_eq!(badge.text, "WSL");
        let plain = m.measure_width(&tabs[0].label, LABEL_FONT, style.font_size);
        let with_badge = m.measure_width(&tabs[1].label, LABEL_FONT, style.font_size);
        assert!(with_badge < plain, "{with_badge} < {plain}");
        assert!(with_badge <= style.label_cap(badge.width + style.internal_gap) + 0.5);
    }

    /// Order **badge, dot, label**, with the tab's `gap` between the three.
    #[test]
    fn badge_comes_before_the_dot_and_the_label() {
        let style = TabBarStyle::DEFAULT;
        let mut ws = Workspace::new();
        let id = badged_tab(&mut ws, "zsh", Some("PS"));
        ws.tab_mut(id).unwrap().mark_activity();
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        let tab = &layout.groups[0].tabs[0];
        let badge = tab.badge.as_ref().unwrap();
        assert_eq!(
            tab.dot_offset(&style),
            style.padding_left + badge.width + style.internal_gap
        );
        assert_eq!(
            tab.label_offset(&style),
            tab.dot_offset(&style) + style.indicator_dot_size + style.internal_gap
        );
    }

    /// `show_profile_badge = false` hides it everywhere and gives the width
    /// back to the label.
    #[test]
    fn show_profile_badge_false_hides_the_badge() {
        let mut ws = Workspace::new();
        badged_tab(&mut ws, "zsh", Some("PS"));
        let mut m = measurer();
        let style = TabBarStyle {
            show_profile_badge: false,
            ..TabBarStyle::DEFAULT
        };
        let layout = layout(&ws, &style, &mut m);
        let tab = &layout.groups[0].tabs[0];
        assert!(tab.badge.is_none());
        assert_eq!(tab.label_offset(&style), style.padding_left);
    }

    #[test]
    fn two_tabs_same_group_are_gapped() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        ws.append_tab("bash", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let tabs = &layout.groups[0].tabs;
        assert_eq!(tabs.len(), 2);
        assert_eq!(
            tabs[1].rect.x,
            tabs[0].rect.x + tabs[0].rect.width + TabBarStyle::DEFAULT.tab_gap
        );
    }

    #[test]
    fn empty_group_produces_no_wrapper() {
        // Grupo implícito sem abas: `Workspace::new()` já cobre isso --
        // reforça que nenhum wrapper vazio aparece no layout.
        let ws = Workspace::new();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.groups.is_empty());
    }

    #[test]
    fn hit_test_close_button_wins_over_tab_body() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let close = layout.groups[0].tabs[0].close_button;
        let center = (close.x + close.width / 2.0, close.y + close.height / 2.0);
        assert_eq!(hit_test(&layout, center), Some(TabBarHit::CloseButton(id)));
    }

    #[test]
    fn hit_test_never_visibility_makes_close_area_a_tab_hit() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        let mut m = measurer();
        let style = TabBarStyle {
            show_close_button: porecatu_config::CloseButtonVisibility::Never,
            ..TabBarStyle::DEFAULT
        };
        let layout = layout(&ws, &style, &mut m);
        let close = layout.groups[0].tabs[0].close_button;
        let center = (close.x + close.width / 2.0, close.y + close.height / 2.0);
        assert_eq!(hit_test(&layout, center), Some(TabBarHit::Tab(id)));
    }

    #[test]
    fn hit_test_close_button_slop_extends_hit_area() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let close = layout.groups[0].tabs[0].close_button;
        // 1px fora do botão visual, mas dentro da folga de 2px.
        let just_outside = (close.x - 1.0, close.y + close.height / 2.0);
        assert_eq!(
            hit_test(&layout, just_outside),
            Some(TabBarHit::CloseButton(id))
        );
    }

    /// ADR-0112 section 2: the box of the viewed-on-a-phone indicator derives
    /// from the `close_button` of the tab in every mode: `Always` and `Hover`
    /// put it at the left of the x, the `gap` of the tab away, the size of the
    /// x rectangle (and `Hover` does not move it: the layout knows no hover);
    /// `Never` makes the box the x rectangle itself.
    #[test]
    fn the_viewer_box_derives_from_the_close_button_in_the_three_modes() {
        use porecatu_config::CloseButtonVisibility::{Always, Hover, Never};
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let mut m = measurer();
        let viewed = HashSet::from([a]);
        let mut box_in = |visibility| {
            let style = TabBarStyle {
                show_close_button: visibility,
                ..TabBarStyle::DEFAULT
            };
            let layout = layout_viewed(&ws, &style, &mut m, &viewed);
            let tab = &layout.groups[0].tabs[0];
            assert_eq!(tab.id, a);
            assert!(layout.groups[0].tabs[1].viewer_box(&style).is_none());
            assert!(!layout.groups[0].tabs[1].viewed);
            (tab.viewer_box(&style).unwrap(), tab.close_button, style)
        };

        let (always, close, style) = box_in(Always);
        // The box is the width of the glyph ink, touching the "x" rectangle:
        // the drawings end up ~6.6 px apart, not the ~21 of the first version.
        let ink = porecatu_render::icon::SMARTPHONE
            .ink_width(style.icon_em_size * crate::chrome::ZONE_ICON_SCALE);
        assert_eq!((always.width, always.height), (ink, close.height));
        assert_eq!(always.y, close.y);
        assert_eq!(always.x + always.width + style.internal_gap / 2.0, close.x);

        let (hover, hover_close, _) = box_in(Hover);
        assert_eq!(hover_close, close, "the place of the x is reserved");
        assert_eq!(hover, always, "the same box, hovered or not");

        let (never, never_close, _) = box_in(Never);
        assert_eq!(never, never_close, "the box is the x rectangle");
        assert_eq!(
            never_close, close,
            "the x rectangle is the same in every mode"
        );

        // The free function is the one formula the layout uses.
        assert_eq!(viewer_indicator_rect(close, &style), always);
        let _ = b;
    }

    /// ADR-0112 section 2: in `Always`/`Hover` the viewed tab's label loses the
    /// box and the `gap` (the title is cut earlier) and the tab keeps its
    /// width; in `Never` the label loses nothing; a tab nobody views is the
    /// layout of before, to the pixel.
    #[test]
    fn the_label_of_a_viewed_tab_is_shorter_only_in_always_and_hover() {
        use porecatu_config::CloseButtonVisibility::{Always, Hover, Never};
        let title = "a-very-long-title-that-fills-the-whole-label-of-the-tab-and-more";
        let mut ws = Workspace::new();
        let a = ws.append_tab(title, None);
        let b = ws.append_tab(title, None);
        let mut m = measurer();
        for visibility in [Always, Hover, Never] {
            let style = TabBarStyle {
                show_close_button: visibility,
                ..TabBarStyle::DEFAULT
            };
            let plain = layout(&ws, &style, &mut m);
            let viewed = layout_viewed(&ws, &style, &mut m, &HashSet::from([a]));
            let (plain_a, viewed_a) = (&plain.groups[0].tabs[0], &viewed.groups[0].tabs[0]);
            assert_eq!(viewed_a.rect, plain_a.rect, "the tab keeps its width");
            assert_eq!(viewed.groups[0].tabs[1], plain.groups[0].tabs[1]);
            assert_eq!(viewed.groups[0].rect, plain.groups[0].rect);
            let reserve = if visibility == Never {
                0.0
            } else {
                viewed_a.close_button.x - viewer_indicator_rect(viewed_a.close_button, &style).x
            };
            if visibility == Never {
                assert_eq!(viewed_a.label, plain_a.label, "{visibility:?}");
            } else {
                let ink = porecatu_render::icon::SMARTPHONE
                    .ink_width(style.icon_em_size * crate::chrome::ZONE_ICON_SCALE);
                let expected = ink + style.internal_gap / 2.0;
                assert!((reserve - expected).abs() < 1e-3, "{reserve} vs {expected}");
                assert!(viewed_a.label.len() < plain_a.label.len(), "{visibility:?}");
                let width = m.measure_width(&viewed_a.label, LABEL_FONT, style.font_size);
                assert!(width <= style.label_cap(reserve), "{visibility:?}");
            }
            assert!(viewed_a.label_truncated && plain_a.label_truncated);
            let _ = b;
        }
    }

    /// The indicator is not a button (ADR-0112 section 2): the click on its box
    /// is the tab's, and with nobody viewing `layout_viewed` is `layout`.
    #[test]
    fn the_viewer_box_is_not_a_hit_target_and_no_viewers_is_the_plain_layout() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let mut m = measurer();
        let style = TabBarStyle::DEFAULT;
        let viewed = layout_viewed(&ws, &style, &mut m, &HashSet::from([a]));
        let tab = &viewed.groups[0].tabs[0];
        let b = tab.viewer_box(&style).unwrap();
        let center = (b.x + b.width / 2.0, b.y + b.height / 2.0);
        assert_eq!(hit_test(&viewed, center), Some(TabBarHit::Tab(a)));
        assert_eq!(
            layout_viewed(&ws, &style, &mut m, &HashSet::new()),
            layout(&ws, &style, &mut m)
        );
        let viewers = HashMap::from([(a, vec!["Pixel".to_owned()]), (TabId::new(99), Vec::new())]);
        assert_eq!(viewed_tabs(&viewers), HashSet::from([a]), "empty is nobody");
        assert!(is_viewed(&viewers, a) && !is_viewed(&viewers, TabId::new(99)));
    }

    #[test]
    fn hit_test_tab_body_away_from_close_button() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let tab = &layout.groups[0].tabs[0];
        let point = (tab.rect.x + 2.0, tab.rect.y + 2.0);
        assert_eq!(hit_test(&layout, point), Some(TabBarHit::Tab(id)));
    }

    #[test]
    fn hit_test_gap_boundary_splits_at_midpoint() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let first = &layout.groups[0].tabs[0];
        let gap_start = first.rect.x + first.rect.width;
        let midpoint = gap_start + TabBarStyle::DEFAULT.tab_gap / 2.0;

        // Um pouco antes do meio do gap: ainda pertence à primeira aba.
        let just_before = (midpoint - 0.5, first.rect.y + 1.0);
        assert_eq!(hit_test(&layout, just_before), Some(TabBarHit::Tab(a)));

        // Um pouco depois: já pertence à segunda.
        let just_after = (midpoint + 0.5, first.rect.y + 1.0);
        assert_eq!(hit_test(&layout, just_after), Some(TabBarHit::Tab(b)));
    }

    #[test]
    fn hit_test_group_new_tab_button() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let group = &layout.groups[0];
        let button = group.new_tab_button.expect("botão ligado no default");
        let center = (
            button.x + button.width / 2.0,
            button.y + button.height / 2.0,
        );
        assert_eq!(
            hit_test(&layout, center),
            Some(TabBarHit::GroupNewTab(group.id))
        );
    }

    #[test]
    fn activity_indicator_shows_when_backgrounded_activity() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        ws.tab_mut(id).unwrap().mark_activity();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(
            layout.groups[0].tabs[0].indicator,
            Some(Indicator::Activity)
        );
    }

    #[test]
    fn bell_wins_over_activity() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        ws.tab_mut(id).unwrap().mark_activity();
        ws.tab_mut(id).unwrap().mark_bell();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(layout.groups[0].tabs[0].indicator, Some(Indicator::Bell));
    }

    #[test]
    fn exited_tab_never_shows_indicator() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", None);
        ws.tab_mut(id).unwrap().mark_activity();
        ws.tab_mut(id).unwrap().mark_exited(1);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(layout.groups[0].tabs[0].indicator, None);
    }

    #[test]
    fn indicator_does_not_widen_a_truncated_tab() {
        // Espec. §2.17: "a aba não muda de largura por causa do
        // indicador" -- vale para o caso truncado, onde o teto reduzido
        // compensa o espaço do ponto. Tolerância: o truncamento decide por
        // caractere inteiro (medido, não interpolado), então os dois tetos
        // (180 e 166) podem cada um sobrar uma fração de glyph diferente
        // abaixo do próprio teto -- a garantia é "não estoura", não
        // igualdade exata ao pixel.
        let long_title = "um titulo bem comprido que estoura o maximo de 180px de largura reservado ao rotulo da aba";
        let mut ws = Workspace::new();
        let plain = ws.append_tab("zsh", None);
        ws.tab_mut(plain)
            .unwrap()
            .set_custom_title(Some(long_title.to_string()));
        let with_indicator = ws.append_tab("zsh", None);
        ws.tab_mut(with_indicator)
            .unwrap()
            .set_custom_title(Some(long_title.to_string()));
        ws.tab_mut(with_indicator).unwrap().mark_activity();

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let plain_width = layout.groups[0].tabs[0].rect.width;
        let indicator_width = layout.groups[0].tabs[1].rect.width;
        assert!(
            (plain_width - indicator_width).abs() <= 10.0,
            "plain={plain_width}, com indicador={indicator_width}"
        );
    }

    #[test]
    fn fit_width_matches_layout_when_it_already_fits() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let unfit = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let fit = fit_width(&ws, &TabBarStyle::DEFAULT, 2000.0, &mut m, false);
        assert_eq!(unfit, fit);
    }

    // Cenário de aceite (mudança de performance pedida pelo usuário, F3
    // pós-fase: "dolorosamente lento" com a barra em overflow -- a busca
    // binária de até 24 recálculos de `layout` por frame, cada um
    // remedindo texto de toda aba, virou perceptível com muitas abas).
    // `fit_width` não encolhe mais rótulo nem nome de pílula -- ela é
    // exatamente `layout`, `available_width` não influencia o resultado
    // nenhum; rolar a trilha inteira (`overflow_state`, chamado à parte)
    // é o único jeito de "caber" agora.
    #[test]
    fn fit_width_never_shrinks_labels_regardless_of_available_width() {
        let mut ws = Workspace::new();
        for _ in 0..50 {
            let id = ws.append_tab("zsh", None);
            ws.tab_mut(id)
                .unwrap()
                .set_custom_title(Some("um titulo razoavelmente longo".to_string()));
        }
        let mut m = measurer();
        let full = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let fitted = fit_width(&ws, &TabBarStyle::DEFAULT, 300.0, &mut m, false);
        assert_eq!(full, fitted, "available_width não deve mudar o resultado");
        for tab in &fitted.groups[0].tabs {
            let width = m.measure_width(&tab.label, LABEL_FONT, TabBarStyle::DEFAULT.font_size);
            // Rótulo continua no teto (180px), nunca encolhido pro piso
            // antigo de 49px -- é exatamente o comportamento que sumiu.
            assert!(width > 60.0, "rótulo não deveria ter encolhido: {width}");
        }
    }

    #[test]
    fn overflow_state_clamps_scroll() {
        let mut ws = Workspace::new();
        for _ in 0..10 {
            ws.append_tab("zsh", None);
        }
        let mut m = measurer();
        let fitted = fit_width(&ws, &TabBarStyle::DEFAULT, 300.0, &mut m, false);
        assert!(fitted.content_width > 300.0);

        // ADR-0118: estourada, a rolagem varia de -inset (a primeira aba logo
        // depois do botão da esquerda) a max + inset (a última logo antes do
        // da direita).
        let style = TabBarStyle::DEFAULT;
        let inset = scroll_button_width(&style);
        assert!(inset > 0.0);
        let min = overflow_state(&style, &fitted, 300.0, -500.0, true);
        assert_eq!(min.scroll_offset, -inset);
        assert!(!min.can_scroll_left && min.can_scroll_right);

        let max_scroll = fitted.content_width - 300.0 + inset;
        let max = overflow_state(&style, &fitted, 300.0, max_scroll + 500.0, true);
        assert_eq!(max.scroll_offset, max_scroll);
        assert!(max.can_scroll_left && !max.can_scroll_right);
        assert_eq!(max.inset, inset);

        let middle = overflow_state(&style, &fitted, 300.0, 10.0, true);
        assert_eq!(middle.scroll_offset, 10.0);
        assert!(middle.can_scroll_left && middle.can_scroll_right);
    }

    /// ADR-0118: a transição "cabe" -> "estoura" recua o deslocamento para o
    /// começo (-inset), uma vez só; e uma trilha que cabe não tem botões nem
    /// deslocamento.
    #[test]
    fn overflow_state_starts_at_the_beginning_when_the_track_begins_to_overflow() {
        let style = TabBarStyle::DEFAULT;
        let mut ws = Workspace::new();
        for _ in 0..10 {
            ws.append_tab("zsh", None);
        }
        let mut m = measurer();
        let fitted = fit_width(&ws, &style, 300.0, &mut m, false);
        let inset = scroll_button_width(&style);

        let first = overflow_state(&style, &fitted, 300.0, 0.0, false);
        assert_eq!(first.scroll_offset, -inset);
        // Já estourada: o mesmo 0 é 0, não recua de novo.
        let again = overflow_state(&style, &fitted, 300.0, 0.0, true);
        assert_eq!(again.scroll_offset, 0.0);

        let fits = overflow_state(&style, &fitted, fitted.content_width, 40.0, true);
        assert_eq!(fits, Overflow::default());
        assert!(!fits.scrollable());
    }

    /// ADR-0118: botões retangulares estreitos, de cima a baixo da barra, nas
    /// duas pontas da janela da trilha; só alvo com a trilha estourada, e o
    /// apagado continua dono do pixel.
    #[test]
    fn scroll_buttons_are_narrow_full_height_and_sit_at_both_ends_of_the_track() {
        let style = TabBarStyle::DEFAULT;
        let (bar_width, bar_height) = (800.0, 52.0);
        let width = scroll_button_width(&style);
        assert!(width < bar_height, "estreito, não quadrado");
        assert!(
            width
                >= icon::CHEVRON_LEFT.ink_width(style.icon_em_size) + SCROLL_BUTTON_PADDING_X * 2.0,
            "o chevron não encosta nas bordas"
        );
        let rect = |dir| scroll_button_rect(&style, bar_width, bar_height, false, 0, false, dir);
        let (left, right) = (rect(ScrollDir::Left), rect(ScrollDir::Right));
        assert_eq!(left.x, track_shift(&style, false, 0));
        assert_eq!(
            right.x + right.width,
            track_shift(&style, false, 0) + trilha_width(&style, bar_width, false, 0, false)
        );
        for r in [left, right] {
            assert_eq!((r.y, r.height, r.width), (0.0, bar_height, width));
        }

        let at = |overflow, point| {
            point_in_scroll_button(
                &style, bar_width, bar_height, false, 0, false, overflow, point,
            )
        };
        let scrollable = Overflow {
            scroll_offset: 0.0,
            inset: width,
            can_scroll_left: false,
            can_scroll_right: true,
        };
        let inside_left = (left.x + 1.0, 1.0);
        let inside_right = (right.x + right.width - 1.0, bar_height - 1.0);
        assert_eq!(at(scrollable, inside_left), Some(ScrollDir::Left));
        assert_eq!(at(scrollable, inside_right), Some(ScrollDir::Right));
        assert_eq!(at(scrollable, (left.x + left.width + 1.0, 10.0)), None);
        assert_eq!(at(Overflow::default(), inside_left), None);
    }

    #[test]
    fn drag_target_within_own_group_finds_insertion_point_by_ghost_center() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_of_tab(a).unwrap();
        ws.append_tab("bash", None);
        ws.append_tab("fish", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        // Dentro do wrapper, depois da última aba -- diferente de "depois
        // de tudo", que agora é `NewRun` (ADR-0021 §4: só o gap **entre**
        // wrappers, ou fora de qualquer um, tem essa regra especial; a
        // ponta livre do único wrapper existente ainda é o próprio grupo).
        let wrapper = &layout.groups[0];
        let ghost_center_at_wrapper_end = wrapper.rect.x + wrapper.rect.width - 1.0;
        assert_eq!(
            drag_target(&layout, a, ghost_center_at_wrapper_end),
            // duas abas restantes (b, c) depois de tirar a
            DragDrop::IntoGroup { group, pos: 2 }
        );

        let first_after_removal_center =
            layout.groups[0].tabs[1].rect.x + layout.groups[0].tabs[1].rect.width / 2.0 - 1.0;
        assert_eq!(
            drag_target(&layout, a, first_after_removal_center),
            DragDrop::IntoGroup { group, pos: 0 }
        );
    }

    #[test]
    fn drag_target_over_pill_of_other_group_enters_at_its_start() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let dest = ws.group_tabs(&[b], "dest", GroupColor::Blue).unwrap();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill = layout.groups[1].pill.as_ref().unwrap();
        let over_pill = pill.rect.x + pill.rect.width / 2.0;
        assert_eq!(
            drag_target(&layout, a, over_pill),
            DragDrop::IntoGroup {
                group: dest,
                pos: 0
            }
        );
    }

    #[test]
    fn drag_target_in_gap_between_wrappers_enters_end_of_left_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let dest = ws.group_tabs(&[b], "dest", GroupColor::Blue).unwrap();
        // "a" fica sozinha num run implícito novo depois do split acima --
        // o id dela mudou, então pega de novo em vez de reusar o de antes.
        let group_a = ws.group_of_tab(a).unwrap();
        // arrasta uma terceira aba, de fora dos dois grupos envolvidos.
        let c = ws.new_tab(None, "fish", None, 0);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        // meio do `trilha_gap` entre os dois primeiros wrappers.
        let gap_center = layout.groups[0].rect.x
            + layout.groups[0].rect.width
            + TabBarStyle::DEFAULT.trilha_gap / 2.0;
        assert_eq!(
            drag_target(&layout, c, gap_center),
            DragDrop::IntoGroup {
                group: group_a,
                pos: 1
            }
        );
        assert!(dest != group_a);
    }

    #[test]
    fn drag_target_before_first_group_creates_new_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(
            drag_target(&layout, a, -100.0),
            DragDrop::NewRun { group_index: 0 }
        );
    }

    #[test]
    fn drag_target_after_last_group_creates_new_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let far_right = layout.content_width + 1000.0;
        assert_eq!(
            drag_target(&layout, a, far_right),
            DragDrop::NewRun { group_index: 1 }
        );
    }

    #[test]
    fn drag_target_over_collapsed_group_enters_it() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let dest = ws.group_tabs(&[b], "dest", GroupColor::Blue).unwrap();
        ws.collapse_group(dest, true);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let wrapper = &layout.groups[1];
        assert!(wrapper.tabs.is_empty());
        let over = wrapper.rect.x + wrapper.rect.width / 2.0;
        assert_eq!(
            drag_target(&layout, a, over),
            DragDrop::IntoGroup {
                group: dest,
                pos: 0
            }
        );
    }

    #[test]
    fn drag_highlight_rect_is_none_for_new_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(
            drag_highlight_rect(&layout, DragDrop::NewRun { group_index: 0 }),
            None
        );
        let _ = a;
    }

    #[test]
    fn drag_highlight_rect_uses_pill_when_collapsed() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "g", GroupColor::Blue).unwrap();
        ws.collapse_group(group, true);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill_rect = layout.groups[0].pill.as_ref().unwrap().rect;
        let (highlighted_group, rect) =
            drag_highlight_rect(&layout, DragDrop::IntoGroup { group, pos: 0 }).unwrap();
        assert_eq!(highlighted_group, group);
        assert_eq!(rect, pill_rect);
    }

    #[test]
    fn group_drag_target_index_finds_insertion_point_by_ghost_center() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let g1 = ws.group_tabs(&[a], "g1", GroupColor::Red).unwrap();
        let b = ws.new_tab(None, "bash", None, 0);
        let g2 = ws.group_tabs(&[b], "g2", GroupColor::Blue).unwrap();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let g2_rect = layout.groups[1].rect;
        let over_g2_center = g2_rect.x + g2_rect.width / 2.0;
        // arrastando g1 pra cima de g2: entra depois dele (índice 1, já
        // sem g1 na lista de "outros").
        assert_eq!(group_drag_target_index(&layout, g1, over_g2_center), 1);
        let far_left = -100.0;
        assert_eq!(group_drag_target_index(&layout, g2, far_left), 0);
    }

    /// Center (screen x) of the pinned box in slot `i`.
    fn slot_center(style: &TabBarStyle, i: usize) -> f32 {
        let rect = pinned_rect(style, false, i);
        rect.x + rect.width / 2.0
    }

    #[test]
    fn pinned_drop_pos_compares_against_the_center_of_each_box() {
        let style = TabBarStyle::DEFAULT;
        let (ws, ids, _) = workspace_with_pinned(3);
        let pinned = ws.pinned();
        // A tab coming from the track: nobody is ignored.
        let outsider = TabId::new(999);
        assert_eq!(pinned, ids.as_slice());
        // Before the first box, and over the app menu button: the front.
        assert_eq!(pinned_drop_pos(&style, false, pinned, outsider, 0.0), 0);
        let button = app_menu_button_rect(&style, false);
        let over_button = button.x + button.width / 2.0;
        assert_eq!(
            pinned_drop_pos(&style, false, pinned, outsider, over_button),
            0
        );
        // Just before / just after the center of box 0 and box 1.
        let c0 = slot_center(&style, 0);
        let c1 = slot_center(&style, 1);
        assert_eq!(
            pinned_drop_pos(&style, false, pinned, outsider, c0 - 1.0),
            0
        );
        assert_eq!(
            pinned_drop_pos(&style, false, pinned, outsider, c0 + 1.0),
            1
        );
        assert_eq!(
            pinned_drop_pos(&style, false, pinned, outsider, c1 + 1.0),
            2
        );
        // Past the last box: the end.
        let c2 = slot_center(&style, 2);
        assert_eq!(
            pinned_drop_pos(&style, false, pinned, outsider, c2 + 1.0),
            3
        );
        assert_eq!(pinned_drop_pos(&style, false, pinned, outsider, 1.0e4), 3);
        // An empty zone: always the front.
        assert_eq!(pinned_drop_pos(&style, false, &[], outsider, 100.0), 0);
    }

    /// The dragged box ignores its own slot, as `resolve_within_group` ignores
    /// the dragged tab: `pos` counts the others, and the result is what
    /// `Workspace::move_pinned` takes.
    #[test]
    fn pinned_drop_pos_ignores_the_dragged_box_and_matches_move_pinned() {
        let style = TabBarStyle::DEFAULT;
        let (mut ws, ids, _) = workspace_with_pinned(3);
        let dragged = ids[1];
        let (c0, c1, c2) = (
            slot_center(&style, 0),
            slot_center(&style, 1),
            slot_center(&style, 2),
        );
        let pos = |x: f32| pinned_drop_pos(&style, false, ws.pinned(), dragged, x);
        assert_eq!(pos(c0 - 1.0), 0);
        // Over its own slot the next box's center is the one to beat: between
        // box 0 and box 2 the answer is "stay".
        assert_eq!(pos(c1), 1);
        assert_eq!(pos(c0 + 1.0), 1);
        assert_eq!(pos(c2 - 1.0), 1);
        assert_eq!(pos(c2 + 1.0), 2);

        // The resulting orders, fixed one by one.
        let order_after = |ws: &Workspace| ws.pinned().to_vec();
        let mut front = ws.clone();
        assert!(front.move_pinned(dragged, pos(c0 - 1.0)));
        assert_eq!(order_after(&front), [dragged, ids[0], ids[2]]);
        let mut stay = ws.clone();
        assert!(stay.move_pinned(dragged, pos(c1)));
        assert_eq!(order_after(&stay), [ids[0], dragged, ids[2]]);
        let end = pos(c2 + 1.0);
        assert!(ws.move_pinned(dragged, end));
        assert_eq!(order_after(&ws), [ids[0], ids[2], dragged]);
    }

    /// ADR-0087 §5: left of `track_shift` is the zone, right of it the usual
    /// track target in content coordinates.
    #[test]
    fn tab_drag_target_splits_at_track_shift() {
        let style = TabBarStyle::DEFAULT;
        let (ws, ids, track) = workspace_with_pinned(2);
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        let shift = track_shift(&style, false, 2);

        // Just left of the track: the zone, after the last box.
        assert_eq!(
            tab_drag_target(&layout, &style, false, ws.pinned(), track, shift - 1.0, 0.0),
            DragDrop::Pinned { pos: 2 }
        );
        // Over the first box's left half: the front of the zone.
        assert_eq!(
            tab_drag_target(&layout, &style, false, ws.pinned(), track, 20.0, 0.0),
            DragDrop::Pinned { pos: 0 }
        );
        // Right of it: the track, exactly what `drag_target` says for the
        // matching content x.
        let group = ws.group_of_tab(track).unwrap();
        let wrapper = &layout.groups[0];
        let content_x = wrapper.rect.x + wrapper.rect.width - 1.0;
        assert_eq!(
            tab_drag_target(
                &layout,
                &style,
                false,
                ws.pinned(),
                ids[0],
                shift + content_x,
                0.0
            ),
            DragDrop::IntoGroup { group, pos: 1 }
        );
        // Scrolled: the same screen x is a different content x.
        assert_eq!(
            tab_drag_target(
                &layout,
                &style,
                false,
                ws.pinned(),
                ids[0],
                shift + content_x - 50.0,
                50.0
            ),
            DragDrop::IntoGroup { group, pos: 1 }
        );
    }

    /// With no pinned tab, the app button is the whole zone: dropping on it
    /// pins at 0 (ADR-0087 §5).
    #[test]
    fn dropping_on_the_app_button_with_nothing_pinned_pins_at_the_front() {
        let style = TabBarStyle::DEFAULT;
        let (ws, _, track) = workspace_with_pinned(0);
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        let button = app_menu_button_rect(&style, false);
        let target = tab_drag_target(
            &layout,
            &style,
            false,
            ws.pinned(),
            track,
            button.x + button.width / 2.0,
            0.0,
        );
        assert_eq!(target, DragDrop::Pinned { pos: 0 });
        assert_eq!(drop_op(false, target), DropOp::Pin { pos: 0 });
    }

    /// No box in the row at all (button hidden, nothing pinned): the drag
    /// still has a virtual slot at the left edge, so the first tab can be
    /// pinned; right of the slot the track decides as usual.
    #[test]
    fn a_row_without_boxes_still_has_a_virtual_drop_slot() {
        let style = TabBarStyle {
            show_app_menu_button: false,
            ..TabBarStyle::DEFAULT
        };
        for is_macos in [false, true] {
            let (ws, _, track) = workspace_with_pinned(0);
            let mut m = measurer();
            let layout = layout(&ws, &style, &mut m);
            let edge = drop_zone_edge(&style, is_macos, 0);
            // The slot sits past the inset and is exactly one box wide plus
            // the paddings -- what `track_shift` would be with the button.
            assert_eq!(
                edge,
                left_inset(&style, is_macos)
                    + style.trilha_padding * 2.0
                    + app_menu_button_size(&style)
            );
            let target =
                |x: f32| tab_drag_target(&layout, &style, is_macos, ws.pinned(), track, x, 0.0);

            let inside = target(edge - 1.0);
            assert_eq!(inside, DragDrop::Pinned { pos: 0 });
            assert_eq!(drop_op(false, inside), DropOp::Pin { pos: 0 });

            // Right of the slot: the track, with the real `track_shift`.
            let shift = track_shift(&style, is_macos, 0);
            assert_eq!(
                target(edge + 1.0),
                drag_target(&layout, track, edge + 1.0 - shift)
            );
            assert!(!matches!(target(edge + 1.0), DragDrop::Pinned { .. }));
        }
    }

    /// `drop_zone_edge` is `track_shift` whenever the row has a box, so the
    /// two cannot diverge (button shown, or hidden with something pinned).
    #[test]
    fn drop_zone_edge_is_track_shift_when_the_row_has_boxes() {
        let hidden = TabBarStyle {
            show_app_menu_button: false,
            ..TabBarStyle::DEFAULT
        };
        for is_macos in [false, true] {
            for pinned in 0..4 {
                assert_eq!(
                    drop_zone_edge(&TabBarStyle::DEFAULT, is_macos, pinned),
                    track_shift(&TabBarStyle::DEFAULT, is_macos, pinned)
                );
            }
            for pinned in 1..4 {
                assert_eq!(
                    drop_zone_edge(&hidden, is_macos, pinned),
                    track_shift(&hidden, is_macos, pinned)
                );
            }
        }
    }

    /// The whole table of ADR-0087 §5.
    #[test]
    fn drop_op_is_the_table_of_the_adr() {
        let group = {
            let mut ws = Workspace::new();
            let a = ws.append_tab("zsh", None);
            ws.group_of_tab(a).unwrap()
        };
        let into = DragDrop::IntoGroup { group, pos: 3 };
        let run = DragDrop::NewRun { group_index: 2 };
        let zone = DragDrop::Pinned { pos: 1 };

        // From the track.
        assert_eq!(drop_op(false, zone), DropOp::Pin { pos: 1 });
        assert_eq!(drop_op(false, into), DropOp::IntoGroup { group, pos: 3 });
        assert_eq!(drop_op(false, run), DropOp::NewRun { group_index: 2 });
        // From the zone.
        assert_eq!(drop_op(true, zone), DropOp::ReorderPinned { pos: 1 });
        assert_eq!(
            drop_op(true, into),
            DropOp::Unpin(UnpinTarget::IntoGroup { group, pos: 3 })
        );
        assert_eq!(
            drop_op(true, run),
            DropOp::Unpin(UnpinTarget::NewRun { group_index: 2 })
        );
    }

    /// The drop operations, applied to a real workspace, fix the resulting
    /// order (not just invariants).
    #[test]
    fn the_drop_operations_give_the_expected_orders() {
        let (mut ws, ids, track) = workspace_with_pinned(2);
        // Pin the track tab between the two boxes.
        let DropOp::Pin { pos } = drop_op(false, DragDrop::Pinned { pos: 1 }) else {
            panic!("a track tab on the zone pins");
        };
        assert!(ws.pin_tab(track, pos));
        assert_eq!(ws.pinned(), [ids[0], track, ids[1]]);
        assert_eq!(ws.track_order().count(), 0);

        // Reorder the last box to the front.
        let DropOp::ReorderPinned { pos } = drop_op(true, DragDrop::Pinned { pos: 0 }) else {
            panic!("a pinned tab on the zone reorders");
        };
        assert!(ws.move_pinned(ids[1], pos));
        assert_eq!(ws.pinned(), [ids[1], ids[0], track]);

        // Unpin into a new run at the start of the track.
        let DropOp::Unpin(target) = drop_op(true, DragDrop::NewRun { group_index: 0 }) else {
            panic!("a pinned tab on the track unpins");
        };
        assert!(ws.unpin_tab(ids[0], target));
        assert_eq!(ws.pinned(), [ids[1], track]);
        assert_eq!(ws.track_order().collect::<Vec<_>>(), [ids[0]]);
    }

    /// The preview of the zone: the incoming tab opens a gap at `pos`; a box
    /// that leaves keeps its slot as a hole; any other target is the real zone.
    #[test]
    fn pinned_preview_order_opens_the_gap_and_keeps_the_hole() {
        let (ws, ids, track) = workspace_with_pinned(3);
        let zone = ws.pinned();
        let gap = |dragged, pos| pinned_preview_order(zone, dragged, DragDrop::Pinned { pos });
        // From the track: inserted at `pos`.
        assert_eq!(gap(track, 0), [track, ids[0], ids[1], ids[2]]);
        assert_eq!(gap(track, 2), [ids[0], ids[1], track, ids[2]]);
        assert_eq!(gap(track, 3), [ids[0], ids[1], ids[2], track]);
        // From the zone: the dragged box moves to `pos`, same length.
        assert_eq!(gap(ids[0], 2), [ids[1], ids[2], ids[0]]);
        assert_eq!(gap(ids[2], 0), [ids[2], ids[0], ids[1]]);
        // Another target: the real zone, hole included.
        let run = DragDrop::NewRun { group_index: 0 };
        assert_eq!(pinned_preview_order(zone, ids[1], run), zone);
        assert_eq!(pinned_preview_order(zone, track, run), zone);
    }

    /// ADR-0091 §6: the gap of a dragged selection has one slot per tab, from
    /// `pos` among the boxes that stay, in the order given; any other target is
    /// the real zone, and one id is exactly `pinned_preview_order`.
    #[test]
    fn pinned_preview_order_block_opens_one_slot_per_tab() {
        let (ws, ids, track) = workspace_with_pinned(3);
        let zone = ws.pinned();
        let (x, y) = (TabId::new(900), TabId::new(901));
        let block = [track, x, y];
        let gap = |pos| pinned_preview_order_block(zone, &block, DragDrop::Pinned { pos });
        assert_eq!(gap(0), [track, x, y, ids[0], ids[1], ids[2]]);
        assert_eq!(gap(2), [ids[0], ids[1], track, x, y, ids[2]]);
        assert_eq!(gap(3), [ids[0], ids[1], ids[2], track, x, y]);
        // Past the end saturates.
        assert_eq!(gap(9), [ids[0], ids[1], ids[2], track, x, y]);
        // Another target: the real zone.
        let run = DragDrop::NewRun { group_index: 0 };
        assert_eq!(pinned_preview_order_block(zone, &block, run), zone);
        // One id is the lone case, target by target.
        for target in [DragDrop::Pinned { pos: 1 }, run] {
            for dragged in [track, ids[1]] {
                assert_eq!(
                    pinned_preview_order_block(zone, &[dragged], target),
                    pinned_preview_order(zone, dragged, target)
                );
            }
        }
    }

    /// The translation of the drop of a block (ADR-0091 §6) into the
    /// destination of `move_tabs`: the three destinations of a track tab, and
    /// nothing for what only a pinned box produces.
    #[test]
    fn block_insert_at_translates_the_drop_of_a_track_tab() {
        let group = GroupId::new(7);
        assert_eq!(
            block_insert_at(drop_op(false, DragDrop::IntoGroup { group, pos: 2 })),
            Some(InsertAt::IntoGroup { group, pos: 2 })
        );
        assert_eq!(
            block_insert_at(drop_op(false, DragDrop::NewRun { group_index: 1 })),
            Some(InsertAt::NewRun { group_index: 1 })
        );
        assert_eq!(
            block_insert_at(drop_op(false, DragDrop::Pinned { pos: 3 })),
            Some(InsertAt::Pinned { pos: 3 })
        );
        assert_eq!(block_insert_at(DropOp::ReorderPinned { pos: 0 }), None);
        assert_eq!(
            block_insert_at(DropOp::Unpin(UnpinTarget::NewRun { group_index: 0 })),
            None
        );
    }

    /// ADR-0091 §3: what arrives from another window lands somewhere for
    /// every operation `drop_op` can give -- the pinned tab included
    /// (`block_insert_at` has nothing for it).
    #[test]
    fn incoming_insert_at_translates_every_drop_of_a_tab_from_another_window() {
        let group = GroupId::new(7);
        for from_zone in [false, true] {
            assert_eq!(
                incoming_insert_at(drop_op(from_zone, DragDrop::IntoGroup { group, pos: 2 })),
                InsertAt::IntoGroup { group, pos: 2 },
                "into a group, pinned or not (from_zone = {from_zone})"
            );
            assert_eq!(
                incoming_insert_at(drop_op(from_zone, DragDrop::NewRun { group_index: 1 })),
                InsertAt::NewRun { group_index: 1 },
                "a new run, pinned or not (from_zone = {from_zone})"
            );
            assert_eq!(
                incoming_insert_at(drop_op(from_zone, DragDrop::Pinned { pos: 3 })),
                InsertAt::Pinned { pos: 3 },
                "on the zone: `Pin` or `ReorderPinned` (from_zone = {from_zone})"
            );
        }
        // And the operations by name.
        assert_eq!(
            incoming_insert_at(DropOp::ReorderPinned { pos: 0 }),
            InsertAt::Pinned { pos: 0 }
        );
        assert_eq!(
            incoming_insert_at(DropOp::Unpin(UnpinTarget::IntoGroup { group, pos: 4 })),
            InsertAt::IntoGroup { group, pos: 4 }
        );
        assert_eq!(
            incoming_insert_at(DropOp::Unpin(UnpinTarget::NewRun { group_index: 5 })),
            InsertAt::NewRun { group_index: 5 }
        );
        assert_eq!(
            incoming_insert_at(DropOp::Unpin(UnpinTarget::TrackStart)),
            InsertAt::NewRun { group_index: 0 }
        );
        // For a track tab it is exactly what the block translation gives.
        for target in [
            DragDrop::IntoGroup { group, pos: 0 },
            DragDrop::NewRun { group_index: 2 },
            DragDrop::Pinned { pos: 1 },
        ] {
            let op = drop_op(false, target);
            assert_eq!(Some(incoming_insert_at(op)), block_insert_at(op));
        }
    }

    /// ADR-0091 §6, the order that results: three groups of two tabs, three
    /// scattered tabs selected, the target read against the layout of the
    /// workspace **without** the block (the convention of `move_tabs`) and
    /// applied by `move_tabs`. Also: the target functions work with the
    /// grabbed tab absent from the layout, and agree with the lone case.
    #[test]
    fn a_dragged_selection_lands_contiguous_where_the_target_says() {
        let style = TabBarStyle::DEFAULT;
        let mut ws = Workspace::new();
        let t: Vec<TabId> = (0..6)
            .map(|_| ws.append_ungrouped_tab("zsh", None))
            .collect();
        let a = ws.group_tabs(&t[0..2], "a", GroupColor::Cyan).unwrap();
        let b = ws.group_tabs(&t[2..4], "b", GroupColor::Green).unwrap();
        let c = ws.group_tabs(&t[4..6], "c", GroupColor::Red).unwrap();
        assert_eq!(ws.track_order().collect::<Vec<_>>(), t);
        let tabs_of = |ws: &Workspace, g: GroupId| ws.group(g).unwrap().tabs().to_vec();

        // The selection: one tab of each group; the grabbed one is `t[3]`.
        let (grabbed, block) = (t[3], [t[5], t[0]]);
        let all = [t[5], t[3], t[0]];
        let mut without = ws.clone();
        without.take_tabs(&all);
        let mut m = measurer();
        let layout = layout(&without, &style, &mut m);
        assert_eq!(layout.groups.len(), 3);
        let shift = track_shift(&style, false, 0);

        // Over the left half of the only tab left in `b` (`t[2]`): the front
        // of `b`. The absent grabbed tab changes nothing in the count.
        let t2 = layout.groups[1].tabs[0].rect;
        let target = tab_drag_target(
            &layout,
            &style,
            false,
            &[],
            grabbed,
            shift + t2.x + 1.0,
            0.0,
        );
        assert_eq!(target, DragDrop::IntoGroup { group: b, pos: 0 });
        assert_eq!(
            target,
            tab_drag_target(&layout, &style, false, &[], t[1], shift + t2.x + 1.0, 0.0),
            "any id absent from the layout reads the same target"
        );
        let mut front = ws.clone();
        let at = block_insert_at(drop_op(false, target)).unwrap();
        assert!(front.move_tabs(&[grabbed, block[0], block[1]], at));
        // The block in its visual order, in front of `t[2]`; `a` and `c` keep
        // what stayed.
        assert_eq!(
            front.track_order().collect::<Vec<_>>(),
            [t[1], t[0], t[3], t[5], t[2], t[4]]
        );
        assert_eq!(tabs_of(&front, a), [t[1]]);
        assert_eq!(tabs_of(&front, b), [t[0], t[3], t[5], t[2]]);
        assert_eq!(tabs_of(&front, c), [t[4]]);

        // Right half of `t[2]`: after it.
        let target = tab_drag_target(
            &layout,
            &style,
            false,
            &[],
            grabbed,
            shift + t2.x + t2.width - 1.0,
            0.0,
        );
        assert_eq!(target, DragDrop::IntoGroup { group: b, pos: 1 });
        let mut back = ws.clone();
        assert!(back.move_tabs(&all, block_insert_at(drop_op(false, target)).unwrap()));
        assert_eq!(tabs_of(&back, b), [t[2], t[0], t[3], t[5]]);

        // Past the last group: a new run at the end, the block in order.
        let end = layout
            .groups
            .last()
            .map_or(0.0, |g| g.rect.x + g.rect.width);
        let target = tab_drag_target(
            &layout,
            &style,
            false,
            &[],
            grabbed,
            shift + end + 50.0,
            0.0,
        );
        assert_eq!(target, DragDrop::NewRun { group_index: 3 });
        let mut run = ws.clone();
        assert!(run.move_tabs(&all, block_insert_at(drop_op(false, target)).unwrap()));
        assert_eq!(
            run.track_order().collect::<Vec<_>>(),
            [t[1], t[2], t[4], t[0], t[3], t[5]]
        );
        assert_eq!(run.groups().len(), 4);
    }

    #[test]
    fn the_zone_highlight_covers_the_slots_gaps_included() {
        let style = TabBarStyle::DEFAULT;
        let first = pinned_rect(&style, false, 0);
        let last = pinned_rect(&style, false, 2);
        let rect = pinned_zone_rect(&style, false, 3);
        assert_eq!(
            (rect.x, rect.y, rect.height),
            (first.x, first.y, first.height)
        );
        assert_eq!(rect.x + rect.width, last.x + last.width);
        // One slot is just that box.
        assert_eq!(pinned_zone_rect(&style, false, 1), first);
    }

    #[test]
    fn drag_highlight_rect_is_none_for_the_zone_target() {
        let (ws, _, _) = workspace_with_pinned(1);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(
            drag_highlight_rect(&layout, DragDrop::Pinned { pos: 0 }),
            None
        );
    }

    #[test]
    fn tab_rect_finds_by_id() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(tab_rect(&layout, a), Some(layout.groups[0].tabs[0].rect));
        assert_eq!(tab_rect(&layout, TabId::new(999)), None);
    }

    #[test]
    fn hit_test_outside_everything_is_none() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(hit_test(&layout, (-100.0, -100.0)), None);
        assert_eq!(hit_test(&layout, (100_000.0, 100_000.0)), None);
    }

    #[test]
    fn implicit_group_wrapper_has_no_pill() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.groups[0].pill.is_none());
    }

    #[test]
    fn explicit_group_wrapper_has_pill_before_first_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        ws.group_tabs(&[a, b], "trabalho", GroupColor::Blue);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let wrapper = &layout.groups[0];
        let pill = wrapper.pill.as_ref().expect("grupo explícito tem pílula");
        assert_eq!(pill.name, "trabalho");
        assert!(!pill.name_truncated);
        assert_eq!(
            pill.rect.x,
            wrapper.rect.x + TabBarStyle::DEFAULT.wrapper_padding
        );
        // primeira aba começa depois da pílula + o mesmo gap das abas entre
        // si (espec. §2.3: "gap: 4" é o único gap do wrapper).
        let first_tab = &wrapper.tabs[0];
        assert_eq!(
            first_tab.rect.x,
            pill.rect.x + pill.rect.width + TabBarStyle::DEFAULT.tab_gap
        );
    }

    #[test]
    fn pill_elements_are_ordered_left_to_right_within_bounds() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "x", GroupColor::Red);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill = layout.groups[0].pill.as_ref().unwrap();
        assert!(pill.name_origin.0 >= pill.rect.x);
        assert!(pill.name_origin.0 < pill.rect.x + pill.rect.width);
        assert!(pill.icons.is_empty(), "expandido não tem ícones");
    }

    /// Colapsado: um botão por aba à direita do nome, com 8px até o nome, sem
    /// gap entre os botões e `tab_gap / 2` até a borda da pílula. Expandido não
    /// reserva nada além do padding direito.
    #[test]
    fn collapsed_group_icons_sit_right_of_the_name_with_8px_gaps() {
        let style = TabBarStyle::DEFAULT;
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..3).map(|_| ws.append_tab("zsh", None)).collect();
        let group = ws.group_tabs(&ids, "srv", GroupColor::Red).unwrap();
        let mut m = measurer();

        let expanded = layout(&ws, &style, &mut m);
        let expanded_pill = expanded.groups[0].pill.as_ref().unwrap();
        assert!(expanded_pill.icons.is_empty());
        let name_width = m.measure_width(&expanded_pill.name, PILL_NAME_FONT, style.pill_font_size);
        assert!(
            (expanded_pill.rect.width
                - (style.pill_padding_left + name_width + style.pill_padding_right))
                .abs()
                < 0.01,
            "sem caret nem folga reservada"
        );

        ws.collapse_group(group, true);
        let collapsed = layout(&ws, &style, &mut m);
        let pill = collapsed.groups[0].pill.as_ref().unwrap();
        assert_eq!(pill.icons.len(), 3);
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(
            pill.icons_origin_x,
            pill.name_origin.0 + name_width + COLLAPSED_ICONS_GAP
        ));
        let slot = collapsed_icon_slot(&style);
        let icons_width = 3.0 * slot;
        assert!(near(
            pill.rect.x + pill.rect.width,
            pill.icons_origin_x + icons_width + style.tab_gap / 2.0,
        ));
        assert_eq!(COLLAPSED_ICONS_GAP, 8.0);
        // Cada botão é um quadrado de `slot` (ADR-0129), centrado na vertical da
        // pílula, e começa `slot` depois do anterior (sem gap).
        let first = collapsed_icon_box(pill, 0, &style);
        let third = collapsed_icon_box(pill, 2, &style);
        assert!(near(first.x, pill.icons_origin_x));
        assert!(near(third.x - first.x, 2.0 * slot));
        assert_eq!((first.width, first.height), (slot, slot));
        assert_eq!(slot, style.right_zone_button_size);
        assert!(near(
            first.y - pill.rect.y,
            pill.rect.y + pill.rect.height - (first.y + first.height)
        ));
    }

    /// ADR-0129: over the button of a hidden tab the hit is that tab, not the
    /// pill; over the name or the pill's edge it is still the pill.
    #[test]
    fn hit_test_collapsed_tab_button_wins_over_the_pill() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("a", None);
        let b = ws.append_tab("b", None);
        let group = ws.group_tabs(&[a, b], "col", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);
        let style = TabBarStyle::DEFAULT;
        let mut m = porecatu_render::TextMeasurer::new();
        let layout = layout(&ws, &style, &mut m);
        let pill = layout.groups[0].pill.as_ref().unwrap();
        for (i, tab) in [a, b].into_iter().enumerate() {
            let button = collapsed_icon_box(pill, i, &style);
            assert_eq!(
                layout.groups[0].pill.as_ref().unwrap().icon_rects[i],
                button
            );
            let center = (
                button.x + button.width / 2.0,
                button.y + button.height / 2.0,
            );
            assert_eq!(
                hit_test(&layout, center),
                Some(TabBarHit::CollapsedTab(tab))
            );
        }
        let name = (
            pill.name_origin.0 + 1.0,
            pill.rect.y + pill.rect.height / 2.0,
        );
        assert_eq!(hit_test(&layout, name), Some(TabBarHit::Pill(group)));
        // No gap between buttons, and `tab_gap / 2` between the last one and the
        // pill's right edge: the strip above/below a button (the pill is
        // taller), that margin and the 8px before the first one are the
        // pill's.
        let first = collapsed_icon_box(pill, 0, &style);
        let last = collapsed_icon_box(pill, 1, &style);
        assert_eq!(first.x + first.width, last.x);
        assert_eq!(
            last.x + last.width + style.tab_gap / 2.0,
            pill.rect.x + pill.rect.width
        );
        let margin = (last.x + last.width + 1.0, last.y + 5.0);
        assert_eq!(hit_test(&layout, margin), Some(TabBarHit::Pill(group)));
        let above = (first.x + 5.0, pill.rect.y + 0.5);
        assert!(above.1 < first.y);
        assert_eq!(hit_test(&layout, above), Some(TabBarHit::Pill(group)));
        let before = (first.x - 1.0, first.y + 5.0);
        assert_eq!(hit_test(&layout, before), Some(TabBarHit::Pill(group)));
    }

    /// A caixa de cada ícone é a do **maior** dos três desenhos: nenhum deles
    /// pode transbordar a própria caixa nem a pílula.
    #[test]
    fn collapsed_icon_slot_fits_the_widest_of_the_three_icons() {
        use porecatu_render::icon;
        let style = TabBarStyle::DEFAULT;
        let em = collapsed_icon_em(&style);
        for icon in [icon::MONITOR, icon::MONITOR_DOT, icon::MONITOR_SMARTPHONE] {
            assert!(icon.ink_width(em) <= collapsed_icon_slot(&style) + 0.001);
            assert!(icon.ink_height_em * em <= style.tab_height);
        }
    }

    /// Só a janela visível da trilha conta como trilha: as zonas fixas das
    /// pontas (menu do app à esquerda; sessões, engrenagem e botões de janela
    /// à direita) não, mesmo que uma aba rolada para fora de vista esteja ali
    /// por baixo.
    #[test]
    fn point_in_track_covers_only_the_visible_window_of_the_track() {
        let style = TabBarStyle::DEFAULT;
        let bar_width = 800.0;
        let left = track_shift(&style, false, 0);
        let width = trilha_width(&style, bar_width, false, 0, false);
        assert!(width > 0.0);

        assert!(point_in_track(&style, bar_width, false, 0, false, left));
        assert!(point_in_track(
            &style,
            bar_width,
            false,
            0,
            false,
            left + width - 0.5
        ));
        assert!(!point_in_track(
            &style,
            bar_width,
            false,
            0,
            false,
            left - 0.5
        ));
        assert!(!point_in_track(
            &style,
            bar_width,
            false,
            0,
            false,
            left + width
        ));
        // Sobre os botões da direita.
        let settings = settings_button_rect(&style, bar_width, 52.0, false);
        assert!(!point_in_track(
            &style,
            bar_width,
            false,
            0,
            false,
            settings.x + settings.width / 2.0
        ));
    }

    /// ADR-0108 §4: com aparelho conectado a zona fixa ganha um terceiro
    /// botão, à esquerda de sessões e separado dele por `trilha_gap`; a
    /// trilha encolhe exatamente a largura de um botão mais esse respiro, e
    /// o ponto sobre o botão novo deixa de ser trilha.
    #[test]
    fn devices_button_sits_left_of_sessions_and_the_track_shrinks_by_one_button() {
        let style = TabBarStyle::DEFAULT;
        let bar_width = 800.0;
        let bar_height = crate::chrome::bar_height(&style);
        let side = app_menu_button_size(&style);

        for is_macos in [false, true] {
            let devices = devices_button_rect(&style, bar_width, bar_height, is_macos);
            let sessions = sessions_button_rect(&style, bar_width, bar_height, is_macos);
            assert_eq!(
                (devices.width, devices.height, devices.y),
                (sessions.width, sessions.height, sessions.y),
                "mesma anatomia dos outros botões da zona"
            );
            assert_eq!(
                sessions.x - (devices.x + devices.width),
                style.trilha_gap,
                "separado de sessões por `trilha_gap`"
            );
            assert!(
                devices.x >= bar_width - right_zone_width(&style, is_macos, true),
                "o botão novo cabe na zona fixa de 3 botões"
            );
            assert!(
                devices.x < bar_width - right_zone_width(&style, is_macos, false),
                "e vaza da zona de 2 botões: é a zona que cresce"
            );
            // A zona cresce exatamente um botão e um respiro; a trilha
            // encolhe o mesmo.
            assert_eq!(
                right_zone_width(&style, is_macos, true)
                    - right_zone_width(&style, is_macos, false),
                side + style.trilha_gap
            );
            assert_eq!(
                trilha_width(&style, bar_width, is_macos, 0, false)
                    - trilha_width(&style, bar_width, is_macos, 0, true),
                side + style.trilha_gap
            );
            // A borda esquerda da zona é o `trilha_gap` antes do botão novo.
            assert_eq!(
                bar_width - right_zone_width(&style, is_macos, true) + style.trilha_gap,
                devices.x
            );
        }
    }

    /// O botão de aparelhos só é alvo enquanto existe, e o hit de sessões e
    /// configurações não muda com ele.
    #[test]
    fn devices_button_is_a_zone_target_only_while_it_exists() {
        let style = TabBarStyle::DEFAULT;
        let bar_width = 800.0;
        let bar_height = crate::chrome::bar_height(&style);
        let center = |r: Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
        let devices = center(devices_button_rect(&style, bar_width, bar_height, false));
        let sessions = center(sessions_button_rect(&style, bar_width, bar_height, false));
        let settings = center(settings_button_rect(&style, bar_width, bar_height, false));

        assert_eq!(
            point_in_zone_button(&style, bar_width, bar_height, false, true, devices),
            Some(ZoneButtonHit::Devices)
        );
        assert_eq!(
            point_in_zone_button(&style, bar_width, bar_height, false, false, devices),
            None,
            "sem aparelho ali é a trilha"
        );
        for devices_present in [false, true] {
            assert_eq!(
                point_in_zone_button(
                    &style,
                    bar_width,
                    bar_height,
                    false,
                    devices_present,
                    sessions
                ),
                Some(ZoneButtonHit::Sessions)
            );
            assert_eq!(
                point_in_zone_button(
                    &style,
                    bar_width,
                    bar_height,
                    false,
                    devices_present,
                    settings
                ),
                Some(ZoneButtonHit::Settings)
            );
        }
        // O respiro entre aparelhos e sessões não é botão.
        let gap = (
            sessions_button_rect(&style, bar_width, bar_height, false).x - style.trilha_gap / 2.0,
            devices.1,
        );
        assert_eq!(
            point_in_zone_button(&style, bar_width, bar_height, false, true, gap),
            None
        );
        // O recorte da trilha acompanha: o botão novo não é trilha.
        assert!(point_in_track(
            &style, bar_width, false, 0, false, devices.0
        ));
        assert!(!point_in_track(
            &style, bar_width, false, 0, true, devices.0
        ));
    }

    /// O quadrado de hover do "x" é menor que o do "+" -- cabe com folga numa
    /// aba de grupo -- e a área de acerto o cobre por inteiro.
    #[test]
    fn close_button_hover_square_fits_inside_a_group_tab() {
        let style = TabBarStyle::DEFAULT;
        assert!(style.close_hover_size() < style.right_zone_button_size);
        assert!(style.close_hover_size() < style.tab_height);

        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "srv", GroupColor::Red).unwrap();
        let mut m = measurer();
        let layout = layout(&ws, &style, &mut m);
        let tab = &layout.groups[0].tabs[0];
        assert!(tab.close_button.y > tab.rect.y);
        assert!(
            tab.close_button.y + tab.close_button.height < tab.rect.y + tab.rect.height,
            "o quadrado não encosta nas bordas da aba"
        );
        let top_edge = (
            tab.close_button.x + tab.close_button.width / 2.0,
            tab.close_button.y,
        );
        assert_eq!(hit_test(&layout, top_edge), Some(TabBarHit::CloseButton(a)));
    }

    #[test]
    fn long_group_name_is_truncated_with_ellipsis() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(
            &[a],
            "um nome de grupo bem comprido que estoura o teto de 140px da pilula",
            GroupColor::Green,
        );
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill = layout.groups[0].pill.as_ref().unwrap();
        assert!(pill.name_truncated);
        assert!(pill.name.ends_with('…'));
        let width = m.measure_width(
            &pill.name,
            PILL_NAME_FONT,
            TabBarStyle::DEFAULT.pill_font_size,
        );
        assert!(width <= TabBarStyle::DEFAULT.pill_name_max_width);
    }

    #[test]
    fn pill_group_and_implicit_group_coexist_with_trilha_gap_between() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "g1", GroupColor::Red);
        ws.new_tab(None, "bash", None, 0); // força um segundo run implícito

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(layout.groups.len(), 2);
        assert!(layout.groups[0].pill.is_some());
        assert!(layout.groups[1].pill.is_none());
        let g0_end = layout.groups[0].rect.x + layout.groups[0].rect.width;
        assert_eq!(
            layout.groups[1].rect.x,
            g0_end + TabBarStyle::DEFAULT.trilha_gap
        );
    }

    // Cenário de aceite (mesma mudança de performance): nome de pílula
    // também não encolhe mais, nem sob overflow severo.
    #[test]
    fn fit_width_never_shrinks_pill_name_regardless_of_available_width() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(
            &[a],
            "um nome de grupo razoavelmente longo",
            GroupColor::Purple,
        );
        let mut m = measurer();

        let full = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let fitted = fit_width(&ws, &TabBarStyle::DEFAULT, 1.0, &mut m, false);
        assert_eq!(full, fitted);
        let pill = fitted.groups[0].pill.as_ref().unwrap();
        let name_width = m.measure_width(
            &pill.name,
            PILL_NAME_FONT,
            TabBarStyle::DEFAULT.pill_font_size,
        );
        // Continua no teto (140px), nunca encolhido pro piso antigo (60px).
        assert!(
            name_width > 60.0,
            "nome não deveria ter encolhido: {name_width}"
        );
    }

    #[test]
    fn collapsed_group_produces_no_tab_rects() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let group = ws.group_tabs(&[a, b], "col", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.groups[0].tabs.is_empty());
        assert!(layout.groups[0].pill.is_some());
    }

    #[test]
    fn collapsed_group_wrapper_hugs_the_pill_alone() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "col", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let wrapper = &layout.groups[0];
        let pill = wrapper.pill.as_ref().unwrap();
        let style = TabBarStyle::DEFAULT;
        // Pedido do usuário: colapsado não tem "+", então o wrapper é a
        // pílula e o respiro dele, e nada mais.
        assert!(wrapper.new_tab_button.is_none());
        assert_eq!(
            wrapper.rect.width,
            pill.rect.width + style.wrapper_padding * 2.0
        );
    }

    /// O caso do relato: um único grupo, colapsado, sem aba solta
    /// nenhuma. Sem este botão não sobra gesto nenhum que crie uma aba
    /// fora do grupo -- o "+" do grupo está escondido pelo colapso, e o
    /// atalho `tab.new` cria dentro do grupo da aba ativa.
    #[test]
    fn lone_collapsed_group_still_offers_an_ungrouped_new_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "col", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.groups[0].new_tab_button.is_none(), "grupo colapsado");
        let button = layout
            .ungrouped_new_tab_button
            .expect("sem este botão não há como criar aba solta");
        assert!(
            button.x > layout.groups[0].rect.x + layout.groups[0].rect.width,
            "deveria ficar depois do wrapper, fora dele"
        );
        assert_eq!(
            hit_test(&layout, (button.x + 1.0, button.y + 1.0)),
            Some(TabBarHit::UngroupedNewTab)
        );
    }

    /// E ele não aparece quando a barra já termina num run de abas
    /// soltas: o "+" daquele run cria exatamente a mesma coisa, no mesmo
    /// lugar. Dois botões idênticos lado a lado foi o que condenou o
    /// antigo botão global.
    #[test]
    fn no_ungrouped_button_when_the_bar_already_ends_in_loose_tabs() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "servidor", GroupColor::Red).unwrap();
        ws.append_ungrouped_tab("bash", None);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.ungrouped_new_tab_button.is_none());
        // O run solto, esse, tem o dele.
        assert!(layout.groups[1].new_tab_button.is_some());
    }

    /// Only pinned tabs (ADR-0086 §1): the track has no run whose "+" could
    /// open a tab, so the loose "+" is the only one -- it must show, as the
    /// first item of the track (no gap before it), and give the track a
    /// width so it can be painted and hit.
    #[test]
    fn ungrouped_button_shows_when_only_pinned_tabs_exist() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        assert!(ws.pin_tab(a, 0));
        assert!(ws.groups().iter().all(|g| g.tabs().is_empty()));

        let mut m = measurer();
        let style = TabBarStyle::DEFAULT;
        let layout = layout(&ws, &style, &mut m);
        let button = layout
            .ungrouped_new_tab_button
            .expect("só fixadas: o \"+\" solto é o único jeito de abrir aba");
        assert!(layout.groups.is_empty());
        assert_eq!(button.x, 0.0, "primeiro item da trilha, sem vão antes");
        assert_eq!(layout.content_width, button.width + style.trilha_padding);
        assert_eq!(
            hit_test(&layout, (button.x + 1.0, button.y + 1.0)),
            Some(TabBarHit::UngroupedNewTab)
        );
    }

    /// No tab at all, pinned or not: the empty bar stays as before -- no
    /// button, no content.
    #[test]
    fn no_ungrouped_button_on_an_empty_workspace() {
        let ws = Workspace::new();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.ungrouped_new_tab_button.is_none());
        assert_eq!(layout.content_width, 0.0);
    }

    /// Barra sem grupo explícito nenhum também não precisa dele.
    #[test]
    fn no_ungrouped_button_on_a_bar_without_explicit_groups() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert!(layout.ungrouped_new_tab_button.is_none());
    }

    /// `show_new_tab_button` desliga os dois botões, não só o do grupo.
    #[test]
    fn show_new_tab_button_also_disables_the_ungrouped_button() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "servidor", GroupColor::Red).unwrap();
        let mut m = measurer();
        let layout = layout(
            &ws,
            &TabBarStyle {
                show_new_tab_button: false,
                ..TabBarStyle::DEFAULT
            },
            &mut m,
        );
        assert!(layout.ungrouped_new_tab_button.is_none());
        assert!(layout.groups[0].new_tab_button.is_none());
    }

    /// Expandir devolve o botão -- o colapso esconde, não desliga.
    #[test]
    fn expanding_brings_the_group_new_tab_button_back() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "col", GroupColor::Cyan).unwrap();
        let mut m = measurer();

        ws.collapse_group(group, true);
        assert!(
            layout(&ws, &TabBarStyle::DEFAULT, &mut m).groups[0]
                .new_tab_button
                .is_none()
        );

        ws.collapse_group(group, false);
        assert!(
            layout(&ws, &TabBarStyle::DEFAULT, &mut m).groups[0]
                .new_tab_button
                .is_some()
        );
    }

    #[test]
    fn expanded_group_has_no_dot_indicators() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.tab_mut(a).unwrap().mark_activity();
        ws.group_tabs(&[a], "g", GroupColor::Cyan).unwrap();

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill = layout.groups[0].pill.as_ref().unwrap();
        assert!(pill.icons.is_empty());
    }

    /// Só o ícone da aba com atividade vira `monitor-dot` (com a cor do
    /// indicador), na ordem das abas; os outros ficam `monitor`.
    #[test]
    fn collapsed_group_activity_marks_only_its_tab_icon() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let c = ws.append_tab("fish", None);
        ws.tab_mut(b).unwrap().mark_activity();
        let group = ws.group_tabs(&[a, b, c], "g", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill = layout.groups[0].pill.as_ref().unwrap();
        assert_eq!(
            pill.icons,
            vec![
                CollapsedTabIcon::Plain,
                CollapsedTabIcon::Unread(Indicator::Activity),
                CollapsedTabIcon::Plain,
            ]
        );
    }

    #[test]
    fn collapsed_group_bell_wins_over_activity_in_the_same_tab_icon() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        ws.tab_mut(a).unwrap().mark_activity();
        ws.tab_mut(a).unwrap().mark_bell();
        ws.tab_mut(b).unwrap().mark_activity();
        let group = ws.group_tabs(&[a, b], "g", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(
            layout.groups[0].pill.as_ref().unwrap().icons,
            vec![
                CollapsedTabIcon::Unread(Indicator::Bell),
                CollapsedTabIcon::Unread(Indicator::Activity),
            ]
        );
    }

    #[test]
    fn collapsed_group_exited_tab_icon_has_no_indicator() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.tab_mut(a).unwrap().mark_activity();
        ws.tab_mut(a).unwrap().mark_exited(0);
        let group = ws.group_tabs(&[a], "g", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        assert_eq!(
            layout.groups[0].pill.as_ref().unwrap().icons,
            vec![CollapsedTabIcon::Plain]
        );
    }

    /// Uma aba vista por celular vira `monitor-smartphone`, e o celular vence
    /// a atividade e a campainha da mesma aba (ADR-0112); a outra aba, sem
    /// celular, segue o indicador de sempre.
    #[test]
    fn collapsed_group_viewed_tab_shows_the_remote_icon_over_activity() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let c = ws.append_tab("fish", None);
        ws.tab_mut(a).unwrap().mark_activity();
        ws.tab_mut(a).unwrap().mark_bell();
        ws.tab_mut(b).unwrap().mark_activity();
        let group = ws.group_tabs(&[a, b, c], "g", GroupColor::Cyan).unwrap();
        ws.collapse_group(group, true);

        let mut m = measurer();
        let viewed = HashSet::from([a, c]);
        let layout = layout_viewed(&ws, &TabBarStyle::DEFAULT, &mut m, &viewed);
        assert_eq!(
            layout.groups[0].pill.as_ref().unwrap().icons,
            vec![
                CollapsedTabIcon::Remote,
                CollapsedTabIcon::Unread(Indicator::Activity),
                CollapsedTabIcon::Remote,
            ]
        );
    }

    /// Quem vê a aba só aparece no grupo colapsado: expandido, a aba tem o
    /// próprio indicador e a pílula não tem ícones.
    #[test]
    fn expanded_group_with_a_viewed_tab_has_no_pill_icons() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "g", GroupColor::Cyan).unwrap();
        let mut m = measurer();
        let layout = layout_viewed(&ws, &TabBarStyle::DEFAULT, &mut m, &HashSet::from([a]));
        assert!(layout.groups[0].pill.as_ref().unwrap().icons.is_empty());
    }

    /// O ícone não reserva largura própria: a pílula colapsada tem a mesma
    /// largura com e sem atividade e com e sem celular vendo a aba.
    #[test]
    fn collapsed_group_activity_does_not_change_the_pill_width() {
        let build = |active: bool, remote: bool| {
            let mut ws = Workspace::new();
            let a = ws.append_tab("zsh", None);
            if active {
                ws.tab_mut(a).unwrap().mark_activity();
            }
            let group = ws.group_tabs(&[a], "g", GroupColor::Cyan).unwrap();
            ws.collapse_group(group, true);
            let viewed = if remote {
                HashSet::from([a])
            } else {
                HashSet::new()
            };
            let mut m = measurer();
            layout_viewed(&ws, &TabBarStyle::DEFAULT, &mut m, &viewed).groups[0]
                .pill
                .as_ref()
                .unwrap()
                .rect
                .width
        };
        let plain = build(false, false);
        assert_eq!(build(true, false), plain);
        assert_eq!(build(false, true), plain);
        assert_eq!(build(true, true), plain);
    }

    #[test]
    fn hit_test_pill_returns_group_id() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "g", GroupColor::Cyan).unwrap();
        let mut m = measurer();
        let layout = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let pill = layout.groups[0].pill.as_ref().unwrap();
        let center = (
            pill.rect.x + pill.rect.width / 2.0,
            pill.rect.y + pill.rect.height / 2.0,
        );
        assert_eq!(hit_test(&layout, center), Some(TabBarHit::Pill(group)));
    }

    // Cenário de aceite: muitos grupos com nome longo -- o caso que antes
    // acionava os dois estágios de encolhimento -- continuam todos no
    // teto, e `fit_width` não faz mais nenhuma busca (não recalcula
    // `layout` de novo por trás das cenas pra descobrir isso).
    #[test]
    fn fit_width_with_many_long_named_groups_keeps_every_pill_name_at_ceiling() {
        let mut ws = Workspace::new();
        for i in 0..8 {
            let a = ws.append_tab("zsh", None);
            ws.group_tabs(
                &[a],
                format!("grupo numero {i} com nome bem longo"),
                GroupColor::Yellow,
            );
        }
        let mut m = measurer();
        let full = layout(&ws, &TabBarStyle::DEFAULT, &mut m);
        let fitted = fit_width(&ws, &TabBarStyle::DEFAULT, 300.0, &mut m, false);
        assert_eq!(full, fitted);
        for group in &fitted.groups {
            let pill = group.pill.as_ref().unwrap();
            let width = m.measure_width(
                &pill.name,
                PILL_NAME_FONT,
                TabBarStyle::DEFAULT.pill_font_size,
            );
            assert!(width > 60.0, "nome não deveria ter encolhido: {width}");
        }
    }
}
