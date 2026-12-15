// SPDX-License-Identifier: GPL-3.0-or-later

//! O que o painel mostra e as medidas que dependem do texto: o modelo de
//! visão de um grupo (seções, linhas, o que cada controle desenha), já com o
//! texto truncado e as larguras medidas. É montado **quando o layout muda**
//! -- troca de grupo, de largura, de idioma ou de config -- e guardado:
//! medir texto por frame é a armadilha de desempenho do CLAUDE.md, e a
//! pintura, o hit-test e a árvore de acessibilidade só leem o que está aqui.
//!
//! Os valores vêm do rascunho (`Draft`): o que o arquivo diz, com as pendências
//! por cima. Cada mudança no rascunho sobe a geração e refaz o conteúdo -- é
//! uma mudança de chave, não de quadro, então o custo de medir fica fora do
//! caminho de pintura.

use porecatu_config::EditValue;
use porecatu_core::Action;
use porecatu_locale::Catalog;
use porecatu_render::{Color, FontFace, Rect, SansWeight, TextMeasurer};
use porecatu_term::TermColor;

use super::actions::label as action_label;
use super::catalog::{Control, Group, OptionDef, ReloadScope, Section, options_in};
use super::draft::{Draft, ValueError};
use super::field_edit::{display_text, number_text};
use super::file_state::Banner;
use super::import_list::ImportList;
use super::layout::{self, BannerButton, BlockSpec, ControlPart, Metrics, PanelGeometry};
use super::profiles_draft::ProfilesDraft;
use super::remote_access::{RemoteAccessView, status_text, status_tone, token_error_text};
use super::remote_pairing::{countdown_text, device_detail, host_present, pairing_available};
use super::shortcuts::{Capturing, Shortcuts};
use crate::keymap::Chord;
use crate::messages::msg;
use crate::palette::ResolvedTermPalette;
use crate::remote::qr::QrMatrix;
use crate::tab_bar::rect_contains;

/// Quantos quadrados tem a amostra de um tema: fundo, texto e as oito ANSI
/// normais (RF-16.24).
pub(crate) const SWATCH_COUNT: usize = 10;
/// Vão entre os quadrados da amostra (ADR-0060 §3: `gap: 2`).
pub(crate) const SWATCH_GAP: f32 = 2.0;

/// Fontes das telas de configurações e de edição de perfil: a fonte do
/// sistema (experimento visual), não a Iosevka do terminal -- a mesma face de
/// `overlay::{BODY,TITLE}_FONT`, que os diálogos e tooltips dessas janelas
/// usam. `SemiBold` no título porque a Segoe UI não tem 500.
pub(crate) const BODY_FONT: FontFace = FontFace::System {
    weight: SansWeight::Regular,
};
pub(crate) const TITLE_FONT: FontFace = FontFace::System {
    weight: SansWeight::SemiBold,
};

/// A fonte do chip de atalho: mono, 400 (ADR-0060 §3).
pub(crate) const CHIP_FONT: FontFace = FontFace::Mono { bold: false };

/// Como um chip de atalho se desenha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChipTone {
    /// Uma combinação: o texto do chip.
    Normal,
    /// "Nenhum atalho", esmaecido.
    Muted,
    /// Em captura (RF-16.29): borda Acento e "pressione as teclas…".
    Capturing,
}

/// Um chip de atalho: o texto, a largura já medida e o tom.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChipView {
    pub text: String,
    pub width: f32,
    pub tone: ChipTone,
}

/// O que mais o conteúdo lê além do rascunho: o tema da sessão (RF-16.25), o
/// grupo Atalhos e a faixa de arquivo (ADR-0060 §2). Tudo opcional: sem nada
/// é o conteúdo de um grupo de opções com o arquivo em ordem.
#[derive(Default)]
pub(crate) struct ViewExtras<'a> {
    /// O tema que `theme.cycle` pôs na sessão, se pôs.
    pub session_theme: Option<&'a str>,
    pub shortcuts: Option<&'a ShortcutsView<'a>>,
    pub banner: Option<&'a Banner>,
    /// O arquivo de configuração em uso: a base de um caminho relativo da
    /// imagem de fundo (RF-17.3), para a nota de "não encontrado" (RF-17.21).
    pub config_path: Option<&'a std::path::Path>,
    /// O rascunho do grupo "Perfis" (a lista), no molde de `shortcuts`: estado
    /// próprio, fora do catálogo de opções.
    pub profiles: Option<&'a ProfilesDraft>,
    /// "Importar do ~/.ssh/config" está aberto: a lista de marcar vem abaixo
    /// da lista de perfis (ADR-0075 §7).
    pub import: Option<&'a ImportList>,
    /// O que o grupo "Acesso remoto" mostra além das opções: o estado do relay
    /// e o token (ADR-0108 §1). `None` fora dele.
    pub remote: Option<&'a RemoteAccessView<'a>>,
}

/// Um botão da faixa, com a largura já medida.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BannerButtonView {
    pub button: BannerButton,
    pub label: String,
    pub width: f32,
}

/// A faixa como a tela a desenha: o tom, o título, o corpo (o erro, na de
/// arquivo inválido) já cortados ao que cabe, e os botões.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BannerView {
    /// Erro (arquivo inválido) ou aviso (arquivo alterado fora).
    pub error: bool,
    pub title: String,
    pub body: Option<String>,
    pub buttons: Vec<BannerButtonView>,
}

/// O que o grupo Atalhos lê para montar o conteúdo: o estado da edição, o
/// filtro e a captura em curso.
pub(crate) struct ShortcutsView<'a> {
    pub state: &'a Shortcuts,
    pub filter: &'a str,
    pub capturing: Option<&'a Capturing>,
}

/// Um item de lista como a tela o mostra.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ListItemView {
    /// O texto, ou o nome da variável.
    pub first: String,
    /// O valor da variável; vazio numa lista de textos.
    pub second: String,
    /// Nome vazio ou repetido (RF-16.18): a borda do campo fica em Erro.
    pub invalid: bool,
}

/// O desenho do controle de uma linha, com o valor em vigor.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ControlView {
    Toggle {
        on: bool,
    },
    /// Campo de texto ou numérico (este alinhado à direita, ADR-0060 §3).
    Field {
        text: String,
        width: f32,
        right_aligned: bool,
        /// Largura do texto, medida uma vez quando o conteúdo é montado: o
        /// campo numérico alinha à direita e não pode medir por quadro.
        text_width: f32,
        /// Dica cinza de um campo vazio (o badge de um perfil SSH mostra o
        /// `SSH` que o parser lhe dá); vazia quando o campo não tem dica.
        placeholder: String,
    },
    /// Escolha de até três valores: botões colados.
    Segmented {
        labels: Vec<String>,
        widths: Vec<f32>,
        selected: usize,
    },
    /// Escolha com mais valores: botão com caret.
    Choice {
        text: String,
    },
    /// Lista de textos (`shell.args`, `trusted_paths`) ou de nome e valor
    /// (`shell.env`): um campo -- dois, na de nome e valor -- por item, com o
    /// `X` à direita, e o item "Adicionar" no fim.
    List {
        items: Vec<ListItemView>,
        /// Dois campos por item: nome e valor.
        two_fields: bool,
        add_label: String,
    },
    /// Amostra de um tema.
    Themes {
        /// O nome do tema como o arquivo o grava; vazio é "sem tema".
        name: String,
        colors: Box<[Color; SWATCH_COUNT]>,
        selected: bool,
    },
    /// `git.remote_poll_interval_secs`: alternância mais o número.
    GitPoll {
        on: bool,
        seconds: String,
        /// Largura do número, medida uma vez (o campo alinha à direita).
        text_width: f32,
    },
    /// Os atalhos de uma ação, lado a lado (RF-16.28).
    Chips {
        chips: Vec<ChipView>,
    },
    /// Um perfil da lista do grupo "Perfis" (ADR-0075 §6): o badge à esquerda
    /// do controle e o `X` de excluir à direita. A linha inteira escolhe o
    /// perfil, como a de um tema escolhe o tema.
    ProfileItem {
        badge: String,
        /// Largura do badge (anatomia do ADR-0070 §7), medida uma vez.
        badge_width: f32,
        selected: bool,
    },
    /// O campo mascarado do token do relay (ADR-0108 §1): um ponto por escalar
    /// digitado, **nunca o texto** -- o conteúdo mora num `MaskedFieldState`
    /// que a pintura e a árvore de acessibilidade não leem.
    Secret {
        filled: usize,
        width: f32,
        /// A dica cinza do campo vazio.
        placeholder: String,
    },
    /// O QR de pareamento (ADR-0108 §2): só a matriz -- o link, que carrega o
    /// token, não passa por aqui. O lado é `Metrics::qr_size`; a pintura o
    /// desenha com `Quad`s sobre a luz do tema (`qr_dark` sobre `qr_light`).
    Qr {
        matrix: QrMatrix,
    },
    /// Um aparelho pareado da lista (ADR-0108 §1): o `X` de revogar à direita e,
    /// antes dele, o ponto em Acento quando o aparelho está conectado agora.
    Device {
        connected: bool,
    },
    /// Um botão de tom destrutivo ("Recriar identidade"): o confirmar do
    /// diálogo destrutivo, em linha.
    Danger {
        label: String,
        width: f32,
    },
}

/// O tom do indicador de estado do relay (RF-25.4): as cores já existentes da
/// tela -- Acento para conectado, Aviso para conectando, Erro para falha, o
/// Terciário para desligado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusTone {
    Off,
    Connecting,
    Connected,
    Failed,
}

/// O que vem logo à direita do controle de uma linha, num quadrado de
/// `Metrics::restore_size` (o espaço é reservado pelo layout).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Accessory {
    /// O indicador do estado do relay, ao lado do endereço: um ponto colorido.
    /// `text` é a frase do estado, que o tooltip e a árvore de acessibilidade
    /// leem; o ponto não a desenha.
    Status { tone: StatusTone, text: String },
    /// O botão da lixeira ao lado do token: pede (ou desfaz o pedido de) apagar
    /// o guardado. `available` é falso sem token guardado -- o espaço continua
    /// reservado, para os campos das linhas vizinhas alinharem, mas nada se
    /// desenha nem se clica; `armed` é a exclusão pendente.
    TrashToken { available: bool, armed: bool },
}

/// A que o grupo "Acesso remoto" pertence uma linha que não é de opção.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteTarget {
    /// O campo mascarado do token (e, ao lado, a lixeira que apaga o guardado).
    Token,
    /// O botão "Mostrar QR code" (com o QR à vista, o "Cancelar").
    Pair,
    /// O QR à vista: o clique copia o link de pareamento.
    Qr,
    /// O aparelho `n` da lista de pareados.
    Device(usize),
    /// O botão "Recriar identidade".
    Recreate,
}

impl RemoteTarget {
    /// É um gesto **imediato** sobre o host (parear, copiar o link, revogar,
    /// recriar), e não uma edição do arquivo: ele vale com o arquivo inválido, que
    /// deixa a tela em somente leitura (RF-16.22) -- revogar um aparelho não pode
    /// esperar que o `porecatu.toml` volte a ser válido (RF-25.10).
    pub(crate) fn is_immediate(self) -> bool {
        matches!(
            self,
            RemoteTarget::Pair
                | RemoteTarget::Qr
                | RemoteTarget::Device(_)
                | RemoteTarget::Recreate
        )
    }
}

/// A que o grupo "Perfis" pertence uma linha que não é de opção.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileTarget {
    /// A linha dos três botões "+ Perfil local", "+ Perfil SSH" e "Importar".
    Actions,
    /// O perfil `n` da lista.
    Item(usize),
    /// Um campo de texto do formulário do perfil, na janela do editor (ADR-0080).
    Field(super::profiles_draft::Field),
    /// A escolha de autenticação do formulário (perfil SSH).
    Auth,
    /// A lista de argumentos ou de ambiente do formulário (perfil local).
    List(super::profiles_draft::ListKind),
    /// O candidato `n` da lista de importar do `~/.ssh/config`.
    Candidate(usize),
    /// Os botões "Importar marcados" e "Cancelar" da lista.
    ImportActions,
}

impl ControlView {
    /// O tamanho do controle, que o layout do painel precisa antes de saber
    /// onde pô-lo.
    pub(crate) fn size(&self, m: &Metrics) -> (f32, f32) {
        match self {
            ControlView::Toggle { .. } => (
                crate::toggle::TOGGLE_TRACK_WIDTH,
                crate::toggle::TOGGLE_TRACK_HEIGHT,
            ),
            ControlView::Field { width, .. } => (*width, m.field_height),
            ControlView::Segmented { widths, .. } => (widths.iter().sum(), m.button_height),
            ControlView::Choice { .. } => (m.text_field_width, m.field_height),
            ControlView::List { items, .. } => (
                m.text_field_width + m.list_gap + m.restore_width,
                items.len() as f32 * (m.field_height + m.list_gap) + m.sidebar_item_height,
            ),
            ControlView::Themes { .. } => (
                SWATCH_COUNT as f32 * m.swatch_size + (SWATCH_COUNT - 1) as f32 * SWATCH_GAP,
                m.swatch_size,
            ),
            ControlView::GitPoll { .. } => (
                crate::toggle::TOGGLE_TRACK_WIDTH + m.row_gap + m.number_field_width,
                m.field_height,
            ),
            ControlView::Chips { chips } => (
                chips.iter().map(|chip| chip.width).sum::<f32>()
                    + chips.len().saturating_sub(1) as f32 * m.list_gap,
                m.chip_height,
            ),
            // O lápis e o `X`; o badge não é do controle, abre a linha.
            ControlView::ProfileItem { .. } => (
                layout::profile_control_width(m),
                m.restore_size.max(m.chip_height),
            ),
            ControlView::Secret { width, .. } => (*width, m.field_height),
            ControlView::Qr { .. } => (m.qr_size, m.qr_size),
            ControlView::Device { .. } => (m.restore_size, m.restore_size),
            ControlView::Danger { width, .. } => (*width, m.button_height),
        }
    }

    /// A parte do controle sob `point`, com o controle em `rect` (coordenadas
    /// de janela). `None` fora dele, e no tema, que é a linha inteira.
    pub(crate) fn part_at(
        &self,
        rect: Rect,
        m: &Metrics,
        point: (f32, f32),
    ) -> Option<ControlPart> {
        if !rect_contains(rect, point) {
            return None;
        }
        match self {
            ControlView::Toggle { .. }
            | ControlView::Field { .. }
            | ControlView::Choice { .. }
            | ControlView::Secret { .. }
            | ControlView::Qr { .. }
            | ControlView::Danger { .. } => Some(ControlPart::Whole),
            ControlView::Segmented { widths, .. } => {
                let mut x = rect.x;
                for (index, width) in widths.iter().enumerate() {
                    if point.0 < x + width {
                        return Some(ControlPart::Segment(index));
                    }
                    x += width;
                }
                None
            }
            ControlView::GitPoll { .. } => {
                if point.0 < rect.x + crate::toggle::TOGGLE_TRACK_WIDTH {
                    Some(ControlPart::GitToggle)
                } else if point.0 >= rect.x + rect.width - m.number_field_width {
                    Some(ControlPart::GitNumber)
                } else {
                    None
                }
            }
            ControlView::List {
                items, two_fields, ..
            } => {
                let geometry = layout::list_geometry(rect, m, items.len(), *two_fields);
                if rect_contains(geometry.add, point) {
                    return Some(ControlPart::ListAdd);
                }
                geometry.items.iter().enumerate().find_map(|(item, rects)| {
                    if rect_contains(rects.remove, point) {
                        Some(ControlPart::ListRemove(item))
                    } else if rect_contains(rects.first, point) {
                        Some(ControlPart::ListField {
                            item,
                            second: false,
                        })
                    } else if rects
                        .second
                        .is_some_and(|second| rect_contains(second, point))
                    {
                        Some(ControlPart::ListField { item, second: true })
                    } else {
                        None
                    }
                })
            }
            ControlView::Themes { .. } => None,
            // O `X` de revogar é a única parte; o resto é a linha inteira.
            ControlView::Device { .. } => {
                rect_contains(layout::device_remove_button(rect, m), point)
                    .then_some(ControlPart::ListRemove(0))
            }
            // O lápis e o `X` são partes; o resto é a linha inteira.
            ControlView::ProfileItem { .. } => {
                let (edit, remove) = layout::profile_item_buttons(rect, m);
                if rect_contains(remove, point) {
                    Some(ControlPart::ListRemove(0))
                } else if rect_contains(edit, point) {
                    Some(ControlPart::EditProfile)
                } else {
                    None
                }
            }
            ControlView::Chips { chips } => {
                let mut x = rect.x;
                for (index, chip) in chips.iter().enumerate() {
                    if point.0 < x {
                        // No vão entre dois chips.
                        return None;
                    }
                    if point.0 < x + chip.width {
                        return Some(ControlPart::Chip(index));
                    }
                    x += chip.width + m.list_gap;
                }
                None
            }
        }
    }
}

/// Uma linha de opção, com o texto já cortado ao orçamento dela.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RowView {
    /// O identificador da opção (`font_size`); `None` na linha de um tema.
    pub option: Option<&'static str>,
    pub name: String,
    /// Descrição cortada com reticências; vazia numa linha de tema.
    pub description: String,
    /// A descrição inteira -- para o tooltip e para a árvore de
    /// acessibilidade --, e se o corte aconteceu.
    pub description_full: String,
    pub description_truncated: bool,
    /// O escopo de classe C ("vale em aba nova") e onde ele começa, em x
    /// relativo à origem do nome (RF-16.13, ADR-0060 §2).
    pub scope: Option<(String, f32)>,
    pub control: ControlView,
    /// O valor em vigor como texto, para a árvore de acessibilidade.
    pub value_text: String,
    /// A opção tem alteração pendente: o ponto 6×6 na linha (ADR-0060 §2).
    pub pending: bool,
    /// O valor digitado foi recusado: a razão, já cortada ao orçamento da
    /// linha, vai abaixo da descrição e a borda do controle fica em Erro
    /// (RF-16.18).
    pub invalid: Option<String>,
    /// "Restaurar padrão" está disponível: o valor em vista difere do padrão.
    pub can_reset: bool,
    /// A ação de uma linha do grupo Atalhos; `None` nas linhas de opção.
    pub action: Option<Action>,
    /// A linha do grupo "Perfis" que não é de opção: os botões de acrescentar
    /// ou um perfil da lista. `None` nas linhas de opção e de atalho.
    pub profile: Option<ProfileTarget>,
    /// A linha do grupo "Acesso remoto" que não é de opção: o token, o pareamento
    /// ou um aparelho. `None` nas outras.
    pub remote: Option<RemoteTarget>,
    /// O que vem logo à direita do controle (o indicador de estado do relay, a
    /// lixeira do token); o layout reserva o espaço. `None` na maioria das linhas.
    pub accessory: Option<Accessory>,
    /// Uma linha de aviso em 11px na cor de Aviso, abaixo do nome: o conflito
    /// de atalho (RF-16.30) e a combinação que o terminal perde (RF-16.29).
    /// Cortada ao orçamento da linha, como a razão de um valor recusado.
    pub notice: Option<String>,
    /// A linha está **indisponível por dependência** (ADR-0068 §10): a nota do
    /// que falta, cortada ao orçamento da linha, em 11px no tom Terciário
    /// abaixo da descrição. A linha se desenha como a somente leitura, sem
    /// edição e sem Restaurar padrão. `None` na linha disponível.
    pub unavailable: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Block {
    Section(String),
    Row(Box<RowView>),
    /// Texto solto entre as linhas, já quebrado nas linhas que cabem.
    Note {
        lines: Vec<String>,
        tone: NoteTone,
    },
    /// O campo de filtro do grupo Atalhos: o texto digitado e a frase que
    /// aparece enquanto ele está vazio.
    Filter {
        text: String,
        placeholder: String,
    },
}

/// De que cor é uma nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteTone {
    /// O aviso dos diretórios autorizados (RF-16.27): o tom de Aviso.
    Warning,
    /// A linha do tema da sessão (RF-16.25): o Terciário `#828a96`.
    Muted,
}

/// O que invalida o conteúdo guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ContentKey {
    pub group: Group,
    /// Largura do painel, em bits (comparar `f32` por igualdade exata é o
    /// que se quer: o mesmo número, a mesma medida).
    pub panel_width_bits: u32,
    /// Sobe a cada troca de catálogo (idioma) e a cada recarga de config.
    pub generation: u64,
}

pub(crate) struct Content {
    pub key: ContentKey,
    pub title: String,
    pub blocks: Vec<Block>,
    /// A faixa do topo do painel, se a há.
    pub banner: Option<BannerView>,
    pub geometry: PanelGeometry,
    /// A largura de cada botão do rodapé, na ordem de `FOOTER_BUTTONS`.
    pub footer_widths: [f32; 3],
}

impl Content {
    /// Os índices dos blocos que são linhas -- a ordem do `Tab`.
    pub(crate) fn row_indices(&self) -> Vec<usize> {
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block, Block::Row(_) | Block::Filter { .. }))
            .map(|(index, _)| index)
            .collect()
    }

    pub(crate) fn row(&self, block: usize) -> Option<&RowView> {
        match self.blocks.get(block)? {
            Block::Row(row) => Some(row),
            Block::Section(_) | Block::Note { .. } | Block::Filter { .. } => None,
        }
    }
}

/// Quebra `text` em linhas de no máximo `width` px, entre palavras. Uma
/// palavra mais larga que a linha fica sozinha, inteira: o corte seria pior
/// que o estouro de uma palavra.
fn wrap(text: &str, size: f32, width: f32, measurer: &mut TextMeasurer) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if current.is_empty() || measurer.measure_width(&candidate, BODY_FONT, size) <= width {
            current = candidate;
        } else {
            lines.push(std::mem::replace(&mut current, word.to_owned()));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Monta o conteúdo de `group`: mede o texto uma vez e guarda o resultado.
pub(crate) fn build(
    key: ContentKey,
    draft: &Draft,
    extras: &ViewExtras<'_>,
    catalog: &Catalog,
    m: &Metrics,
    measurer: &mut TextMeasurer,
) -> Content {
    let session_theme = extras.session_theme;
    let shortcuts = extras.shortcuts;
    let panel_width = f32::from_bits(key.panel_width_bits);
    let mut blocks = Vec::new();
    let mut current_section: Option<Section> = None;
    if let (Group::Shortcuts, Some(view)) = (key.group, shortcuts) {
        push_shortcut_blocks(&mut blocks, view, catalog, m, panel_width, measurer);
    }
    for option in options_in(key.group) {
        if current_section != Some(option.section) {
            blocks.push(Block::Section(option.section.label(catalog)));
            current_section = Some(option.section);
        }
        if option.id == "trusted_paths" {
            // RF-16.27: o aviso fica acima da lista, onde ela é editada.
            let width = (panel_width - m.panel_padding * 2.0).max(0.0);
            let text = msg::settings::option::trusted_paths_warning(catalog);
            blocks.push(Block::Note {
                lines: wrap(&text, m.description_size, width, measurer),
                tone: NoteTone::Warning,
            });
        }
        if option.control == Control::Theme {
            push_theme_rows(
                &mut blocks,
                option,
                draft,
                session_theme,
                catalog,
                m,
                panel_width,
                measurer,
            );
        } else {
            // O endereço do relay leva, ao lado, o indicador do estado da conexão.
            let accessory = (key.group == Group::RemoteAccess && option.id == "relay_url")
                .then(|| {
                    extras
                        .remote
                        .map(|remote| relay_status_accessory(remote, catalog))
                })
                .flatten();
            blocks.push(Block::Row(Box::new(option_row(
                option,
                draft,
                accessory,
                catalog,
                m,
                panel_width,
                measurer,
            ))));
        }
        // As duas opções de caminho (terminal e janela) levam a mesma nota, com a
        // frase de cada uma (RF-17.21, RF-18.24).
        let is_window_image = option.id == "window_background_image";
        if (is_window_image || option.id == "background_image")
            && let EditValue::String(raw) = draft.value(option)
            && let Some(missing) = crate::background_image::missing_file(extras.config_path, &raw)
        {
            // RF-17.21: abaixo do campo, no estilo e no lugar do aviso de
            // `trusted_paths` (nota de Aviso) -- e **não** na razão de um valor
            // recusado: ela não impede o Salvar. Só a falta do arquivo se sabe
            // sem decodificar; formato e corrupção só saem no aviso da recarga.
            let width = (panel_width - m.panel_padding * 2.0).max(0.0);
            let text = if is_window_image {
                msg::settings::option::window_background_image_not_found(catalog, missing.display())
            } else {
                msg::settings::option::background_image_not_found(catalog, missing.display())
            };
            blocks.push(Block::Note {
                lines: wrap(&text, m.description_size, width, measurer),
                tone: NoteTone::Warning,
            });
        }
    }

    if let (Group::RemoteAccess, Some(remote)) = (key.group, extras.remote) {
        push_remote_blocks(&mut blocks, remote, catalog, m, panel_width, measurer);
    }

    if let (Group::Profiles, Some(profiles)) = (key.group, extras.profiles) {
        push_profile_blocks(
            &mut blocks,
            profiles,
            extras.import,
            catalog,
            m,
            panel_width,
            measurer,
        );
    }

    let specs: Vec<BlockSpec> = blocks
        .iter()
        .map(|block| match block {
            Block::Section(_) => BlockSpec::Section,
            Block::Note { lines, .. } => BlockSpec::Note { lines: lines.len() },
            Block::Filter { .. } => BlockSpec::Filter,
            Block::Row(row) => BlockSpec::Row {
                control: row.control.size(m),
                two_lines: !row.description.is_empty(),
                reason: row.invalid.is_some() || row.notice.is_some() || row.unavailable.is_some(),
                profile_badge: match &row.control {
                    ControlView::ProfileItem { badge_width, .. } => Some(*badge_width),
                    // Um aparelho pareado tem a anatomia da linha de perfil: o
                    // ponto e o `X` à direita, sem restaurar padrão, e sem badge.
                    ControlView::Device { .. } => Some(0.0),
                    _ => None,
                },
                accessory: row.accessory.is_some(),
            },
        })
        .collect();
    let geometry = layout::panel_geometry(m, panel_width, &specs);

    let footer_widths = [
        msg::settings::button::open_file(catalog),
        msg::settings::button::discard(catalog),
        msg::settings::button::save(catalog),
    ]
    .map(|label| {
        measurer.measure_width(&label, BODY_FONT, m.button_font_size) + m.button_padding_x * 2.0
    });

    let banner = extras
        .banner
        .map(|banner| banner_view(banner, catalog, m, panel_width, measurer));

    Content {
        key,
        title: key.group.label(catalog),
        blocks,
        banner,
        geometry,
        footer_widths,
    }
}

/// A faixa de `banner`: título e corpo cortados ao que sobra entre a barra e o
/// primeiro botão, e os botões medidos como os do diálogo.
fn banner_view(
    banner: &Banner,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) -> BannerView {
    let (error, title, body, buttons) = match banner {
        Banner::Conflict => (
            false,
            msg::settings::banner::file_changed(catalog),
            None,
            vec![
                (BannerButton::Reload, msg::settings::banner::reload(catalog)),
                (
                    BannerButton::Keep,
                    msg::settings::banner::keep_mine(catalog),
                ),
            ],
        ),
        Banner::Invalid(error) => (
            true,
            msg::settings::banner::invalid_file(catalog),
            Some(crate::messages::config_error(catalog, error)),
            vec![(
                BannerButton::OpenFile,
                msg::settings::button::open_file(catalog),
            )],
        ),
    };
    let buttons: Vec<BannerButtonView> = buttons
        .into_iter()
        .map(|(button, label)| BannerButtonView {
            width: measurer.measure_width(&label, BODY_FONT, m.button_font_size)
                + m.button_padding_x * 2.0,
            button,
            label,
        })
        .collect();
    // O texto cabe entre a barra e o primeiro botão: a mesma conta de
    // `layout::banner_geometry`, sobre a largura que a faixa terá.
    let widths: Vec<f32> = buttons.iter().map(|button| button.width).collect();
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        width: (panel_width - m.panel_padding * 2.0).max(0.0),
        height: m.banner_height(body.is_some()),
    };
    let budget = layout::banner_geometry(m, rect, &widths, body.is_some()).text_width;
    let title = measurer.truncate(&title, BODY_FONT, m.name_size, budget).0;
    let body = body.map(|text| {
        measurer
            .truncate(&text, BODY_FONT, m.description_size, budget)
            .0
    });
    BannerView {
        error,
        title,
        body,
        buttons,
    }
}

/// O que o seletor de perfil padrão mostra para o `id` `id`: o `[shell]` para o
/// vazio, o nome do perfil quando ele existe, e o próprio `id` quando o arquivo
/// aponta para um que não existe mais.
pub(crate) fn profile_choice_label(
    catalog: &Catalog,
    list: &[porecatu_config::ProfileDef],
    id: &str,
) -> String {
    if id.is_empty() {
        return msg::settings::group::shell(catalog);
    }
    list.iter()
        .find(|profile| profile.id == id)
        .map_or_else(|| id.to_owned(), |profile| profile.name.clone())
}

#[cfg(test)]
mod profile_list_tests {
    use porecatu_config::{Config, ProfileKind};

    use super::*;
    use crate::messages::test_support;
    use crate::settings::layout::BlockGeometry;
    use crate::settings::profiles_draft::{Field, ProfilesDraft};

    const FILE: &str = r#"[[profiles.list]]
id = "wsl"
name = "WSL Ubuntu"
badge = "WSL"
program = "wsl.exe"

[[profiles.list]]
id = "prod"
name = "prod-web-01"
type = "ssh"
host = "10.4.1.20"
user = "deploy"
"#;

    fn metrics() -> Metrics {
        Metrics::from_config(&Config::default(), 52.0)
    }

    fn config() -> Config {
        porecatu_config::parse(FILE).unwrap().0
    }

    fn build_profiles(profiles: &ProfilesDraft, import: Option<&ImportList>) -> Content {
        build(
            ContentKey {
                group: Group::Profiles,
                panel_width_bits: 700.0_f32.to_bits(),
                generation: 0,
            },
            &Draft::new(&config()),
            &ViewExtras {
                profiles: Some(profiles),
                import,
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    /// Os botões e a lista de perfis.
    fn profile_rows(content: &Content) -> Vec<&RowView> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row)
                    if matches!(
                        row.profile,
                        Some(ProfileTarget::Actions | ProfileTarget::Item(_))
                    ) =>
                {
                    Some(&**row)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_form_click_edits_a_field_opens_the_choice_or_works_a_list() {
        use crate::settings::field_edit::EditPart;
        use crate::settings::profiles_draft::ListKind;
        use ProfileClick as C;
        let field = ProfileTarget::Field(Field::Name);
        assert_eq!(
            profile_click(field, ControlPart::Whole),
            C::Edit(EditPart::Field)
        );
        assert_eq!(
            profile_click(ProfileTarget::Auth, ControlPart::Whole),
            C::OpenAuth
        );
        let list = ProfileTarget::List(ListKind::Env);
        assert_eq!(
            profile_click(
                list,
                ControlPart::ListField {
                    item: 2,
                    second: true
                }
            ),
            C::Edit(EditPart::ListSecond(2))
        );
        assert_eq!(
            profile_click(list, ControlPart::ListRemove(1)),
            C::ListRemove(ListKind::Env, 1)
        );
        assert_eq!(
            profile_click(list, ControlPart::ListAdd),
            C::ListAdd(ListKind::Env)
        );
    }

    #[test]
    fn the_authentication_labels_are_translated() {
        for catalog in test_support::all_catalogs() {
            for preset in [Some(0), Some(1), Some(2), Some(3), Some(4), None] {
                assert!(!auth_label(&catalog, preset).is_empty());
            }
        }
        assert_eq!(auth_label(&test_support::pt_br(), Some(3)), "Só a senha");
    }

    #[test]
    fn the_group_has_the_two_options_then_the_buttons_then_one_row_per_profile_in_file_order() {
        let draft = ProfilesDraft::new(&config().profiles.list);
        let content = build_profiles(&draft, None);

        let options: Vec<_> = content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row) => row.option,
                _ => None,
            })
            .collect();
        assert_eq!(options, ["profiles_default", "profiles_detect"]);

        let rows = profile_rows(&content);
        let targets: Vec<_> = rows.iter().filter_map(|row| row.profile).collect();
        assert_eq!(
            targets,
            [
                ProfileTarget::Actions,
                ProfileTarget::Item(0),
                ProfileTarget::Item(1)
            ]
        );
        assert_eq!(rows[1].name, "WSL Ubuntu");
        assert_eq!(rows[2].name, "prod-web-01");
        // The second line says the program or the destination.
        assert_eq!(rows[1].description, "wsl.exe");
        assert_eq!(rows[2].description, "deploy@10.4.1.20:22");
    }

    #[test]
    fn the_three_buttons_are_a_segmented_control_with_nothing_chosen() {
        let draft = ProfilesDraft::new(&config().profiles.list);
        let content = build_profiles(&draft, None);
        let actions = &profile_rows(&content)[0];

        let ControlView::Segmented {
            labels, selected, ..
        } = &actions.control
        else {
            panic!("the buttons are a segmented control: {:?}", actions.control);
        };
        assert_eq!(
            labels,
            &[
                "+ Perfil local",
                "+ Perfil SSH",
                "Importar do ~/.ssh/config"
            ]
        );
        assert_eq!(*selected, usize::MAX, "no button is the chosen one");
    }

    #[test]
    fn the_chosen_profile_is_marked_and_the_badge_is_the_profile_s_or_ssh() {
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        draft.select(1);
        let content = build_profiles(&draft, None);
        let rows = profile_rows(&content);

        let ControlView::ProfileItem {
            badge, selected, ..
        } = &rows[1].control
        else {
            panic!("a profile row");
        };
        assert_eq!((badge.as_str(), *selected), ("WSL", false));
        let ControlView::ProfileItem {
            badge, selected, ..
        } = &rows[2].control
        else {
            panic!("a profile row");
        };
        // No badge written: the SSH default (RF-20.20).
        assert_eq!((badge.as_str(), *selected), ("SSH", true));
    }

    #[test]
    fn a_profile_with_a_pending_change_shows_the_pending_dot_and_a_new_one_appears() {
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        draft.set_text(0, Field::Name, "WSL Debian");
        let new = draft.add_ssh("Homolog");

        let content = build_profiles(&draft, None);
        let rows = profile_rows(&content);

        assert!(rows[1].pending, "edited");
        assert!(!rows[2].pending, "untouched");
        assert!(rows[1 + new].pending, "new");
        assert_eq!(rows[1].name, "WSL Debian");
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn an_empty_list_says_so_and_the_import_state_takes_its_note() {
        let draft = ProfilesDraft::new(&[]);
        let content = build_profiles(&draft, None);
        let notes: Vec<String> = content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Note { lines, .. } => Some(lines.join(" ")),
                _ => None,
            })
            .collect();
        assert_eq!(notes, ["Nenhum perfil declarado ainda."]);
        assert_eq!(profile_rows(&content).len(), 1, "only the buttons");

        let with_import = build_profiles(&draft, Some(&ImportList::Missing));
        let has_import_note = with_import.blocks.iter().any(|block| {
            matches!(block, Block::Note { lines, .. } if lines.join(" ") == "Não há ~/.ssh/config neste computador.")
        });
        assert!(has_import_note);
    }

    fn candidate(
        alias: &str,
        status: porecatu_config::SshImportStatus,
    ) -> porecatu_config::SshImportCandidate {
        porecatu_config::SshImportCandidate {
            alias: alias.to_owned(),
            host: format!("{alias}.example"),
            user: "deploy".to_owned(),
            port: 2222,
            identity_file: String::new(),
            status,
        }
    }

    fn import_rows(content: &Content) -> Vec<&RowView> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row)
                    if matches!(
                        row.profile,
                        Some(ProfileTarget::Candidate(_) | ProfileTarget::ImportActions)
                    ) =>
                {
                    Some(&**row)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_candidate_behind_an_undecided_match_is_disabled_with_its_reason() {
        use porecatu_config::{SshConfigImport, SshImportStatus as S, SshImportUnsupported as No};
        let draft = ProfilesDraft::new(&[]);
        let list = ImportList::from_result(Ok(SshConfigImport {
            file_found: true,
            candidates: vec![candidate("office", S::Unsupported(No::MatchCriterion))],
        }));
        let content = build_profiles(&draft, Some(&list));
        let rows = import_rows(&content);
        let reason = rows[0].unavailable.as_deref().unwrap();
        assert!(reason.contains("critério Match"), "{reason}");
        assert!(reason.contains("exec"), "{reason}");
    }

    #[test]
    fn a_refused_file_shows_the_catalog_sentence_with_the_line_and_no_buttons() {
        use porecatu_config::SshConfigImportErrorKind as Kind;
        let draft = ProfilesDraft::new(&[]);
        let list = ImportList::Refused {
            line: Some(7),
            kind: Kind::Match,
        };
        let content = build_profiles(&draft, Some(&list));
        let text: String = content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Note { lines, .. } => Some(lines.join(" ")),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|");
        assert!(text.contains("linha Match"), "{text}");
        assert!(text.contains("Linha 7."), "{text}");
        assert!(!text.contains("unknown field"), "{text}");
        assert!(import_rows(&content).is_empty());
    }

    #[test]
    fn the_import_clicks_are_decided_by_the_part() {
        assert_eq!(
            profile_click(ProfileTarget::Candidate(2), ControlPart::Whole),
            ProfileClick::ToggleCandidate(2)
        );
        assert_eq!(
            profile_click(ProfileTarget::ImportActions, ControlPart::Segment(0)),
            ProfileClick::ImportChecked
        );
        assert_eq!(
            profile_click(ProfileTarget::ImportActions, ControlPart::Segment(1)),
            ProfileClick::CancelImport
        );
    }

    #[test]
    fn the_list_is_not_built_for_any_other_group() {
        let draft = ProfilesDraft::new(&config().profiles.list);
        let content = build(
            ContentKey {
                group: Group::Shell,
                panel_width_bits: 700.0_f32.to_bits(),
                generation: 0,
            },
            &Draft::new(&config()),
            &ViewExtras {
                profiles: Some(&draft),
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        );
        assert!(profile_rows(&content).is_empty());
    }

    /// A linha do perfil `item` da lista, com a geometria que o painel lhe deu.
    fn profile_row(content: &Content, item: usize) -> (&RowView, layout::RowGeometry) {
        let (index, row) = content
            .blocks
            .iter()
            .enumerate()
            .find_map(|(index, block)| match block {
                Block::Row(row) if row.profile == Some(ProfileTarget::Item(item)) => {
                    Some((index, &**row))
                }
                _ => None,
            })
            .expect("the profile row");
        let BlockGeometry::Row(geometry) = content.geometry.blocks[index] else {
            panic!("a row");
        };
        (row, geometry)
    }

    #[test]
    fn the_panel_has_no_profile_form_whatever_the_selection() {
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        for selected in [0, 1] {
            draft.select(selected);
            let content = build_profiles(&draft, None);
            let has_form_row = content.blocks.iter().any(|block| {
                matches!(
                    block,
                    Block::Row(row) if matches!(
                        row.profile,
                        Some(
                            ProfileTarget::Field(_)
                                | ProfileTarget::Auth
                                | ProfileTarget::List(_)
                        )
                    )
                )
            });
            assert!(!has_form_row, "selection {selected}");
            let has_form_section = content
                .blocks
                .iter()
                .any(|block| matches!(block, Block::Section(title) if title.contains("ESCOLHIDO")));
            assert!(!has_form_section, "the \"chosen profile\" section is gone");
        }
    }

    #[test]
    fn choosing_a_profile_only_moves_the_highlight() {
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        draft.select(1);
        let content = build_profiles(&draft, None);
        let selected: Vec<bool> = [0, 1]
            .map(|item| {
                let ControlView::ProfileItem { selected, .. } =
                    profile_row(&content, item).0.control
                else {
                    panic!("a profile row");
                };
                selected
            })
            .to_vec();
        assert_eq!(selected, [false, true]);
        // Escolher não muda o perfil nem cria pendência: nada a gravar.
        assert!(!draft.is_dirty());
    }

    #[test]
    fn a_profile_row_is_badge_name_dot_pencil_and_x_in_that_order() {
        let m = metrics();
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        draft.set_text(0, Field::Name, "WSL Debian"); // pending: the dot
        let content = build_profiles(&draft, None);
        let (row, g) = profile_row(&content, 0);
        let ControlView::ProfileItem { badge_width, .. } = row.control else {
            panic!("a profile row");
        };
        assert!(badge_width > 0.0, "the profile has a badge");
        let (edit, remove) = layout::profile_item_buttons(g.control, &m);

        // O badge abre a linha, e o nome começa depois dele.
        assert_eq!(
            g.name_origin.0,
            g.rect.x + m.row_padding_x + badge_width + m.list_gap
        );
        // Depois do nome: o ponto, o lápis e o `X`, nessa ordem, até a borda.
        assert!(
            g.dot.x + g.dot.width < edit.x,
            "the dot comes before the pencil"
        );
        assert_eq!(g.control.x - m.row_gap, g.dot.x + g.dot.width);
        assert!(
            edit.x + edit.width <= remove.x,
            "the pencil comes before the x"
        );
        assert_eq!(
            remove.x + remove.width,
            g.rect.x + g.rect.width - m.row_padding_x,
            "the x is flush with the row's padding"
        );
        assert!(row.pending, "and the dot is for the pending profile");
    }

    #[test]
    fn an_ok_in_the_editor_shows_in_the_list_with_the_dot_and_discard_undoes_it() {
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        let pending = |draft: &ProfilesDraft| -> Vec<bool> {
            let content = build_profiles(draft, None);
            profile_rows(&content)
                .iter()
                .filter(|row| matches!(row.profile, Some(ProfileTarget::Item(_))))
                .map(|row| row.pending)
                .collect()
        };
        assert_eq!(pending(&draft), [false, false]);

        // OK num perfil existente: ele fica pendente, e só ele.
        let mut editor = draft.open_editor(1).unwrap();
        editor.set_text(&draft, Field::Port, "2222");
        assert_eq!(draft.apply_editor(&editor), Ok(1));
        assert_eq!(pending(&draft), [false, true]);
        assert_eq!(draft.pending_count(), 1, "the screen's footer count");

        // OK num perfil novo: entra no fim da lista, pendente, e o conta.
        let mut editor = draft.open_editor_new_local("Meu shell", "SH");
        editor.set_text(&draft, Field::Program, "zsh");
        assert_eq!(draft.apply_editor(&editor), Ok(2));
        assert_eq!(pending(&draft), [false, true, true]);
        assert_eq!(draft.pending_count(), 2);

        // Descartar na tela desfaz também o que o editor levou às pendências.
        draft.discard();
        assert_eq!(pending(&draft), [false, false]);
        assert_eq!(draft.pending_count(), 0);
    }

    #[test]
    fn a_new_profile_from_a_plus_button_creates_nothing_until_ok() {
        // O "+ Perfil" abre um editor: a lista não muda enquanto ele está aberto
        // nem se ele é cancelado.
        let draft = ProfilesDraft::new(&config().profiles.list);
        let before = pending_targets(&draft);
        let editor = draft.open_editor_new_ssh("Novo servidor SSH");
        assert!(editor.is_new());
        assert_eq!(pending_targets(&draft), before, "open: nothing entered");
        drop(editor); // Cancelar
        assert_eq!(
            pending_targets(&draft),
            before,
            "cancelled: nothing created"
        );
        assert!(!draft.is_dirty());

        fn pending_targets(draft: &ProfilesDraft) -> Vec<ProfileTarget> {
            let content = build_profiles(draft, None);
            profile_rows(&content)
                .iter()
                .filter_map(|row| row.profile)
                .collect()
        }
    }

    #[test]
    fn the_pencil_is_right_next_to_the_x_with_the_same_anatomy() {
        let m = metrics();
        let control = Rect {
            x: 100.0,
            y: 50.0,
            width: layout::profile_control_width(&m),
            height: m.restore_size.max(m.chip_height),
        };
        let (edit, remove) = layout::profile_item_buttons(control, &m);
        // O mesmo tamanho (o quadrado do restaurar padrão), na mesma
        // altura, e o vão que as listas põem entre o campo e o `X`.
        assert_eq!((edit.width, edit.height), (remove.width, remove.height));
        assert_eq!((edit.width, edit.height), (m.restore_size, m.restore_size));
        assert_eq!(edit.y, remove.y);
        assert_eq!(remove.x - (edit.x + edit.width), m.list_gap);
        // Os dois dentro do controle, que os cabe sem sobra.
        assert_eq!(edit.x, control.x);
        assert_eq!(remove.x + remove.width, control.x + control.width);
    }

    #[test]
    fn the_name_budget_is_the_room_the_geometry_leaves_it() {
        // A conta que decide o corte do nome e a que posiciona a linha são a
        // mesma: o orçamento é o que sobra entre o nome e o ponto.
        let m = metrics();
        let draft = ProfilesDraft::new(&config().profiles.list);
        let content = build_profiles(&draft, None);
        for item in [0, 1] {
            let (row, g) = profile_row(&content, item);
            let ControlView::ProfileItem { badge_width, .. } = row.control else {
                panic!("a profile row");
            };
            let budget = layout::profile_left_width(
                &m,
                700.0,
                badge_width,
                layout::profile_control_width(&m),
            );
            assert!(
                (g.left_width - budget).abs() < 0.001,
                "item {item}: geometry {} vs budget {budget}",
                g.left_width
            );
        }
    }

    #[test]
    fn the_pencil_and_the_x_are_parts_of_a_profile_row_and_the_rest_is_the_whole_row() {
        let m = metrics();
        let control = ControlView::ProfileItem {
            badge: "WSL".to_owned(),
            badge_width: 30.0,
            selected: false,
        };
        let (width, height) = control.size(&m);
        let rect = Rect {
            x: 100.0,
            y: 50.0,
            width,
            height,
        };
        let (edit, remove) = layout::profile_item_buttons(rect, &m);
        let center = |r: Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);

        assert_eq!(
            control.part_at(rect, &m, center(remove)),
            Some(ControlPart::ListRemove(0))
        );
        assert_eq!(
            control.part_at(rect, &m, center(edit)),
            Some(ControlPart::EditProfile)
        );
        // O vão entre os dois, e fora do controle, são a linha inteira.
        let gap = (
            edit.x + edit.width + m.list_gap / 2.0,
            rect.y + height / 2.0,
        );
        assert_eq!(control.part_at(rect, &m, gap), None);
        assert_eq!(control.part_at(rect, &m, (rect.x - 5.0, rect.y)), None);
    }

    #[test]
    fn the_import_list_comes_below_the_profile_list() {
        use porecatu_config::{SshConfigImport, SshImportStatus as S, SshImportUnsupported as No};
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        draft.select(0);
        let mut list = ImportList::from_result(Ok(SshConfigImport {
            file_found: true,
            candidates: vec![
                candidate("web", S::Importable),
                candidate("old", S::AlreadyImported),
                candidate("hop", S::Unsupported(No::ProxyJump)),
            ],
        }));
        list.toggle(0);
        let content = build_profiles(&draft, Some(&list));

        // A lista de perfis segue ali, e a de importar vem depois dela.
        let targets: Vec<ProfileTarget> = content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row) => row.profile,
                _ => None,
            })
            .collect();
        assert_eq!(
            targets,
            [
                ProfileTarget::Actions,
                ProfileTarget::Item(0),
                ProfileTarget::Item(1),
                ProfileTarget::Candidate(0),
                ProfileTarget::Candidate(1),
                ProfileTarget::Candidate(2),
                ProfileTarget::ImportActions,
            ]
        );
        let rows = import_rows(&content);
        assert_eq!(rows.len(), 4, "three candidates and the buttons");
        assert_eq!(rows[0].name, "web");
        assert_eq!(rows[0].description, "deploy@web.example:2222");
        assert!(matches!(rows[0].control, ControlView::Toggle { on: true }));
        assert!(rows[0].unavailable.is_none());
        assert_eq!(
            rows[1].unavailable.as_deref(),
            Some("Já existe um perfil com este destino.")
        );
        assert_eq!(
            rows[2].unavailable.as_deref(),
            Some("Usa ProxyJump, que o cliente embutido não suporta.")
        );
        assert!(matches!(rows[1].control, ControlView::Toggle { on: false }));
        assert_eq!(rows[3].profile, Some(ProfileTarget::ImportActions));
        // E geometricamente abaixo: cada bloco começa depois do anterior.
        let ys: Vec<f32> = content
            .geometry
            .blocks
            .iter()
            .filter_map(|geometry| match geometry {
                BlockGeometry::Row(row) => Some(row.rect.y),
                _ => None,
            })
            .collect();
        assert!(ys.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_click_is_decided_by_target_and_part() {
        use ProfileClick as C;
        let actions = ProfileTarget::Actions;
        assert_eq!(profile_click(actions, ControlPart::Segment(0)), C::AddLocal);
        assert_eq!(profile_click(actions, ControlPart::Segment(1)), C::AddSsh);
        assert_eq!(
            profile_click(actions, ControlPart::Segment(2)),
            C::OpenImport
        );
        assert_eq!(profile_click(actions, ControlPart::Segment(3)), C::Nothing);
        assert_eq!(profile_click(actions, ControlPart::Whole), C::Nothing);
        let item = ProfileTarget::Item(4);
        assert_eq!(
            profile_click(item, ControlPart::ListRemove(0)),
            C::Delete(4)
        );
        assert_eq!(profile_click(item, ControlPart::Whole), C::Select);
        assert_eq!(
            profile_click(item, ControlPart::EditProfile),
            C::EditProfile(4),
            "the pencil asks for the editor; the rest of the row only chooses"
        );
    }

    #[test]
    fn the_badge_of_a_profile_follows_the_adr() {
        let draft = ProfilesDraft::new(&config().profiles.list);
        assert_eq!(profile_badge(draft.form(0).unwrap()), "WSL");
        assert_eq!(profile_badge(draft.form(1).unwrap()), "SSH");
        assert_eq!(draft.form(1).unwrap().kind, ProfileKind::Ssh);
    }

    #[test]
    fn the_dirty_dot_row_and_the_list_use_the_same_pending_rule() {
        let mut draft = ProfilesDraft::new(&config().profiles.list);
        draft.delete(0, false);
        // A deletion is pending in the count, though no row stays to carry the dot.
        assert_eq!(draft.pending_count(), 1);
        let content = build_profiles(&draft, None);
        assert_eq!(
            profile_rows(&content).len(),
            2,
            "the buttons and one profile"
        );
    }
}

#[cfg(test)]
mod profile_choice_tests {
    use super::*;
    use crate::messages::test_support;

    fn list() -> Vec<porecatu_config::ProfileDef> {
        let text = "[[profiles.list]]\nid = \"wsl\"\nname = \"WSL Ubuntu\"\nbadge = \"WSL\"\nprogram = \"wsl.exe\"\n";
        porecatu_config::parse(text).unwrap().0.profiles.list
    }

    #[test]
    fn the_choice_shows_the_name_of_the_profile_and_the_shell_for_empty() {
        let pt = test_support::pt_br();
        assert_eq!(profile_choice_label(&pt, &list(), "wsl"), "WSL Ubuntu");
        assert_eq!(profile_choice_label(&pt, &list(), ""), "Shell");
    }

    #[test]
    fn a_default_that_points_nowhere_shows_its_own_id() {
        let pt = test_support::pt_br();
        assert_eq!(profile_choice_label(&pt, &list(), "gone"), "gone");
    }
}

fn option_row(
    option: &OptionDef,
    draft: &Draft,
    accessory: Option<Accessory>,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) -> RowView {
    let value = draft.value(option);
    let rows = match option.control {
        Control::StringList | Control::StringMap => draft.rows(option),
        _ => Vec::new(),
    };
    // O perfil padrão mostra o **nome** do perfil, não o `id` que o arquivo guarda.
    let shown =
        match (option.control, &value) {
            (Control::ProfileChoice, EditValue::String(id)) => EditValue::String(
                profile_choice_label(catalog, &draft.file_config().profiles.list, id),
            ),
            _ => value.clone(),
        };
    let control = control_view(
        option,
        &shown,
        draft.raw(option),
        &rows,
        catalog,
        m,
        measurer,
    );
    let accessory_space = if accessory.is_some() {
        layout::accessory_space(m)
    } else {
        0.0
    };
    let budget = layout::row_left_width(m, panel_width, control.size(m).0 + accessory_space);

    let scope_text = match option.reload_scope() {
        ReloadScope::Live => None,
        ReloadScope::NewTab => Some(msg::settings::scope::new_tab(catalog)),
        ReloadScope::NextWindow => Some(msg::settings::scope::next_window(catalog)),
        ReloadScope::Restart => Some(msg::settings::scope::restart(catalog)),
    };
    // O escopo vem logo depois do nome e come do orçamento dele; o nome
    // cede, o escopo não (RF-16.13: "diz o escopo antes de o usuário mudar").
    let scope_width = scope_text.as_deref().map_or(0.0, |text| {
        measurer.measure_width(text, BODY_FONT, m.description_size) + m.row_gap
    });
    let (name, _) = measurer.truncate(
        &(option.label)(catalog),
        BODY_FONT,
        m.name_size,
        (budget - scope_width).max(0.0),
    );
    let scope = scope_text.map(|text| {
        let name_width = measurer.measure_width(&name, BODY_FONT, m.name_size);
        (text, name_width + m.row_gap)
    });

    let description_full = (option.description)(catalog);
    let (description, description_truncated) =
        measurer.truncate(&description_full, BODY_FONT, m.description_size, budget);

    // A razão de um valor recusado: a do rascunho (o que o usuário digitou)
    // ou, se o valor do arquivo é que está fora da faixa, a marca do
    // RF-16.18 -- só marca, nunca corrige.
    let reason = match draft.invalid(option) {
        Some(error) => Some(error.clone()),
        None if !draft.is_pending(option) => draft.file_issue(option),
        None => None,
    };
    let invalid = reason.map(|error| {
        let text = validation_text(catalog, &error);
        measurer
            .truncate(&text, BODY_FONT, m.description_size, budget)
            .0
    });

    // ADR-0068 §10: a dependência avaliada sobre as pendências (RF-19.20). A
    // linha indisponível não tem Restaurar padrão (a pendência, se há, fica).
    let unavailable = draft.unavailable(option).map(|unavailable| {
        measurer
            .truncate(
                &(unavailable.note)(catalog),
                BODY_FONT,
                m.description_size,
                budget,
            )
            .0
    });

    RowView {
        remote: None,
        option: Some(option.id),
        name,
        description,
        description_full,
        description_truncated,
        scope,
        value_text: value_text(option, &value, catalog),
        control,
        pending: draft.is_pending(option),
        invalid,
        can_reset: draft.can_reset(option) && unavailable.is_none(),
        action: None,
        profile: None,
        notice: None,
        accessory,
        unavailable,
    }
}

/// A razão de uma recusa, composta do erro tipado pelo catálogo de textos
/// (ADR-0056 §2).
fn validation_text(catalog: &Catalog, error: &ValueError) -> String {
    use msg::settings::validation as v;
    match error {
        ValueError::NotANumber => v::not_a_number(catalog),
        ValueError::NotAnInteger => v::not_an_integer(catalog),
        ValueError::OutOfRange { min, max } => {
            v::out_of_range(catalog, plain_number(*min), plain_number(*max))
        }
        ValueError::NotAChoice | ValueError::WrongType => v::not_a_choice(catalog),
        ValueError::EmptyName => v::empty_name(catalog),
        ValueError::DuplicateName(name) => v::duplicate_name(catalog, name),
        ValueError::InvalidRelayUrl => v::invalid_relay_url(catalog),
    }
}

/// Um limite de faixa como a tela o escreve: sem parte decimal quando não há.
fn plain_number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// `raw` é o texto de um valor recusado: o campo continua mostrando o que o
/// usuário digitou, em vez do valor que está valendo. `rows` são as linhas de
/// uma lista, na ordem em que a tela as mostra (o rascunho as guarda).
fn control_view(
    option: &OptionDef,
    value: &EditValue,
    raw: Option<&str>,
    rows: &[(String, String)],
    catalog: &Catalog,
    m: &Metrics,
    measurer: &mut TextMeasurer,
) -> ControlView {
    match (option.control, value) {
        (Control::Toggle, EditValue::Bool(on)) => ControlView::Toggle { on: *on },
        (Control::Text | Control::Language | Control::ProfileChoice, EditValue::String(text)) => {
            if matches!(option.control, Control::Language | Control::ProfileChoice) {
                ControlView::Choice { text: text.clone() }
            } else {
                field(
                    display_text(option, raw.unwrap_or(text)),
                    m.text_field_width,
                    false,
                    m,
                    measurer,
                )
            }
        }
        (Control::Number { float, .. }, number) => field(
            raw.map_or_else(|| number_text(number, float), str::to_owned),
            m.number_field_width,
            true,
            m,
            measurer,
        ),
        (Control::Choice(choices), EditValue::String(current)) => {
            let labels: Vec<String> = choices
                .iter()
                .map(|choice| choice_label(catalog, choice))
                .collect();
            if choices.len() <= 3 {
                let widths = labels
                    .iter()
                    .map(|label| {
                        measurer.measure_width(label, BODY_FONT, m.button_font_size)
                            + m.button_padding_x * 2.0
                    })
                    .collect();
                ControlView::Segmented {
                    selected: choices
                        .iter()
                        .position(|choice| *choice == current)
                        .unwrap_or(0),
                    labels,
                    widths,
                }
            } else {
                let text = choices
                    .iter()
                    .position(|choice| *choice == current)
                    .map(|index| labels[index].clone())
                    .unwrap_or_else(|| current.clone());
                ControlView::Choice { text }
            }
        }
        (Control::StringList | Control::StringMap, _) => {
            let invalid = Draft::invalid_rows(option, rows);
            ControlView::List {
                items: rows
                    .iter()
                    .zip(invalid)
                    .map(|((first, second), invalid)| ListItemView {
                        first: first.clone(),
                        second: second.clone(),
                        invalid,
                    })
                    .collect(),
                two_fields: option.control == Control::StringMap,
                add_label: msg::settings::button::add_item(catalog),
            }
        }
        (Control::GitPoll, EditValue::Integer(seconds)) => {
            let text = match raw {
                Some(raw) => raw.to_owned(),
                None if *seconds > 0 => seconds.to_string(),
                None => String::new(),
            };
            ControlView::GitPoll {
                on: *seconds > 0,
                text_width: measurer.measure_width(&text, BODY_FONT, m.field_font_size),
                seconds: text,
            }
        }
        (control, value) => unreachable!("controle {control:?} sobre valor {value:?}"),
    }
}

fn field(
    text: String,
    width: f32,
    right_aligned: bool,
    m: &Metrics,
    measurer: &mut TextMeasurer,
) -> ControlView {
    let text_width = measurer.measure_width(&text, BODY_FONT, m.field_font_size);
    ControlView::Field {
        text,
        width,
        right_aligned,
        text_width,
        placeholder: String::new(),
    }
}

/// A frase de um valor nomeado de enum (`block`, `hover`, `top`, ...). Valor
/// sem frase volta como veio: o arquivo é quem o escreveu.
pub(crate) fn choice_label(catalog: &Catalog, choice: &str) -> String {
    use msg::settings::choice as c;
    match choice {
        "block" => c::block(catalog),
        "beam" => c::beam(catalog),
        "underline" => c::underline(catalog),
        "always" => c::always(catalog),
        "hover" => c::hover(catalog),
        "never" => c::never(catalog),
        "top" => c::top(catalog),
        "bottom" => c::bottom(catalog),
        "stretch" => c::stretch(catalog),
        "tile" => c::tile(catalog),
        "center" => c::center(catalog),
        other => other.to_owned(),
    }
}

/// O valor como texto, para a árvore de acessibilidade.
fn value_text(option: &OptionDef, value: &EditValue, catalog: &Catalog) -> String {
    match (option.control, value) {
        (Control::Choice(_), EditValue::String(choice)) => choice_label(catalog, choice),
        (_, EditValue::Bool(on)) => on.to_string(),
        (Control::Number { float, .. }, number) => number_text(number, float),
        (_, EditValue::Integer(number)) => number.to_string(),
        (_, EditValue::Float(number)) => number.to_string(),
        (_, EditValue::String(text)) => text.clone(),
        (_, EditValue::StringList(items)) => items.join(", "),
        (_, EditValue::StringMap(map)) => map
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Um chip de `text` com a largura já medida: o texto mais o `padding: 3px 7px`
/// e a borda de 1px (ADR-0060 §3).
fn chip(text: String, tone: ChipTone, m: &Metrics, measurer: &mut TextMeasurer) -> ChipView {
    let width =
        measurer.measure_width(&text, CHIP_FONT, m.chip_font_size) + m.chip_padding_x * 2.0 + 2.0;
    ChipView { text, width, tone }
}

/// RF-16.28 a RF-16.30: o filtro no topo e, por domínio, um cabeçalho e uma
/// linha por ação -- o nome legível e os atalhos efetivos como chips ou
/// "Nenhum atalho". A linha em captura mostra os atalhos de quando a captura
/// começou, com o chip em captura no lugar do substituído; com um conflito
/// pendente, a razão no tom de Aviso e Substituir/Cancelar no lugar dos chips.
fn push_shortcut_blocks(
    blocks: &mut Vec<Block>,
    view: &ShortcutsView<'_>,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    blocks.push(Block::Filter {
        text: view.filter.to_owned(),
        placeholder: msg::settings::shortcut::filter_placeholder(catalog),
    });
    let pending = view.state.pending_actions();
    for (domain, actions) in view.state.rows(catalog, view.filter) {
        blocks.push(Block::Section(domain.title(catalog)));
        for action in actions {
            let capturing = view
                .capturing
                .filter(|capturing| capturing.action == action);
            let chords = match capturing {
                Some(capturing) => capturing.frozen.clone(),
                None => view.state.chords(action),
            };
            let name_full = action_label(catalog, action).unwrap_or_else(|| action.to_string());
            let mut notice_text = None;
            let control = match capturing.and_then(|capturing| capturing.conflict) {
                Some(conflict) => {
                    let other = action_label(catalog, conflict.other)
                        .unwrap_or_else(|| conflict.other.to_string());
                    notice_text = Some(msg::settings::shortcut::conflict(catalog, &other));
                    let labels = vec![
                        msg::settings::shortcut::replace(catalog),
                        msg::settings::dialog::cancel(catalog),
                    ];
                    let widths = labels
                        .iter()
                        .map(|label| {
                            measurer.measure_width(label, BODY_FONT, m.button_font_size)
                                + m.button_padding_x * 2.0
                        })
                        .collect();
                    // Nenhum dos dois é "o escolhido": são botões, não uma
                    // escolha.
                    ControlView::Segmented {
                        labels,
                        widths,
                        selected: usize::MAX,
                    }
                }
                None => {
                    let mut chips: Vec<ChipView> = chords
                        .iter()
                        .map(|chord| {
                            let replaced = capturing
                                .is_some_and(|capturing| capturing.replacing == Some(*chord));
                            if replaced {
                                chip(
                                    msg::settings::shortcut::press_keys(catalog),
                                    ChipTone::Capturing,
                                    m,
                                    measurer,
                                )
                            } else {
                                chip(chord.label(), ChipTone::Normal, m, measurer)
                            }
                        })
                        .collect();
                    if let Some(capturing) = capturing
                        && capturing.replacing.is_none()
                    {
                        chips.push(chip(
                            msg::settings::shortcut::press_keys(catalog),
                            ChipTone::Capturing,
                            m,
                            measurer,
                        ));
                    }
                    if chips.is_empty() {
                        chips.push(chip(
                            msg::settings::shortcut::none(catalog),
                            ChipTone::Muted,
                            m,
                            measurer,
                        ));
                    }
                    ControlView::Chips { chips }
                }
            };
            // O terminal deixa de receber `Ctrl+<letra>` sozinho: aceito, com
            // a advertência (RF-16.29).
            if notice_text.is_none()
                && capturing.is_none()
                && let Some(reserved) = view.state.reserved_chords(action).first()
            {
                notice_text = Some(msg::settings::shortcut::reserved(catalog, reserved.label()));
            }
            let budget = layout::row_left_width(m, panel_width, control.size(m).0);
            let (name, _) = measurer.truncate(&name_full, BODY_FONT, m.name_size, budget);
            let notice = notice_text.map(|text| {
                measurer
                    .truncate(&text, BODY_FONT, m.description_size, budget)
                    .0
            });
            let value_text = if chords.is_empty() {
                msg::settings::shortcut::none(catalog)
            } else {
                chords
                    .iter()
                    .map(Chord::label)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            blocks.push(Block::Row(Box::new(RowView {
                remote: None,
                option: None,
                name,
                description: String::new(),
                description_full: String::new(),
                description_truncated: false,
                scope: None,
                control,
                value_text,
                pending: pending.contains(&action),
                invalid: None,
                can_reset: view.state.can_reset(action),
                action: Some(action),
                profile: None,
                notice,
                accessory: None,
                unavailable: None,
            })));
        }
    }
}

/// O que o clique numa linha do grupo Perfis pede.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileClick {
    AddLocal,
    AddSsh,
    OpenImport,
    /// O `X` do perfil `n`.
    Delete(usize),
    /// O lápis do perfil `n`: abre o editor (ADR-0080 §7).
    EditProfile(usize),
    /// O resto da linha de um perfil: escolhe-o.
    Select,
    /// Começa a editar este campo (de texto, ou de um item de lista).
    Edit(super::field_edit::EditPart),
    /// Abre a lista de escolha da autenticação.
    OpenAuth,
    /// Marca ou desmarca o candidato `n` da importação.
    ToggleCandidate(usize),
    /// "Importar marcados".
    ImportChecked,
    /// "Cancelar": fecha a lista de importar.
    CancelImport,
    /// O `X` do item `n` da lista de argumentos ou de ambiente.
    ListRemove(super::profiles_draft::ListKind, usize),
    /// "Adicionar" da lista.
    ListAdd(super::profiles_draft::ListKind),
    Nothing,
}

/// Decide o clique numa parte de uma linha do grupo Perfis. Pura: a janela só
/// executa o que ela diz.
pub(crate) fn profile_click(target: ProfileTarget, part: ControlPart) -> ProfileClick {
    use super::field_edit::EditPart;
    match (target, part) {
        (ProfileTarget::Actions, ControlPart::Segment(0)) => ProfileClick::AddLocal,
        (ProfileTarget::Actions, ControlPart::Segment(1)) => ProfileClick::AddSsh,
        (ProfileTarget::Actions, ControlPart::Segment(2)) => ProfileClick::OpenImport,
        (ProfileTarget::Actions, _) => ProfileClick::Nothing,
        (ProfileTarget::Item(item), ControlPart::ListRemove(_)) => ProfileClick::Delete(item),
        (ProfileTarget::Item(item), ControlPart::EditProfile) => ProfileClick::EditProfile(item),
        (ProfileTarget::Item(_), _) => ProfileClick::Select,
        (ProfileTarget::Field(_), ControlPart::Whole) => ProfileClick::Edit(EditPart::Field),
        (ProfileTarget::Field(_), _) => ProfileClick::Nothing,
        (ProfileTarget::Auth, ControlPart::Whole) => ProfileClick::OpenAuth,
        (ProfileTarget::Auth, _) => ProfileClick::Nothing,
        (ProfileTarget::Candidate(item), _) => ProfileClick::ToggleCandidate(item),
        (ProfileTarget::ImportActions, ControlPart::Segment(0)) => ProfileClick::ImportChecked,
        (ProfileTarget::ImportActions, ControlPart::Segment(1)) => ProfileClick::CancelImport,
        (ProfileTarget::ImportActions, _) => ProfileClick::Nothing,
        (ProfileTarget::List(_), ControlPart::ListField { item, second }) => {
            ProfileClick::Edit(if second {
                EditPart::ListSecond(item)
            } else {
                EditPart::ListFirst(item)
            })
        }
        (ProfileTarget::List(kind), ControlPart::ListRemove(item)) => {
            ProfileClick::ListRemove(kind, item)
        }
        (ProfileTarget::List(kind), ControlPart::ListAdd) => ProfileClick::ListAdd(kind),
        (ProfileTarget::List(_), _) => ProfileClick::Nothing,
    }
}

fn field_label(catalog: &Catalog, field: super::profiles_draft::Field) -> String {
    use super::profiles_draft::Field;
    use msg::settings::profiles as p;
    match field {
        Field::Name => p::field_name(catalog),
        Field::Id => p::field_id(catalog),
        Field::Badge => p::field_badge(catalog),
        Field::Program => p::field_program(catalog),
        Field::Cwd => p::field_cwd(catalog),
        Field::Host => p::field_host(catalog),
        Field::Port => p::field_port(catalog),
        Field::User => p::field_user(catalog),
        Field::IdentityFile => p::field_identity_file(catalog),
        Field::Auth => p::field_auth(catalog),
    }
}

/// O texto da escolha de autenticação: o conjunto de métodos, ou "ordem
/// personalizada" para uma lista do arquivo que nenhum dos conjuntos é.
pub(crate) fn auth_label(catalog: &Catalog, preset: Option<usize>) -> String {
    use msg::settings::profiles as p;
    match preset {
        Some(0) => p::auth_all(catalog),
        Some(1) => p::auth_agent(catalog),
        Some(2) => p::auth_key(catalog),
        Some(3) => p::auth_password(catalog),
        Some(4) => p::auth_key_password(catalog),
        _ => p::auth_custom(catalog),
    }
}

/// Os itens da lista de escolha da autenticação e o valor em vigor. O valor de
/// cada item é o índice do conjunto; "custom" é a ordem do arquivo, que só
/// aparece na lista quando o perfil a tem. Os rótulos saem cortados ao
/// orçamento da lista (uma medição por item, na abertura). A tela e o editor
/// de perfil abrem a mesma lista.
pub(crate) fn auth_choice(
    preset: Option<usize>,
    catalog: &Catalog,
    config: &porecatu_config::Config,
    anchor_width: f32,
    measurer: &mut TextMeasurer,
) -> (Vec<super::choice_list::ChoiceItem>, String) {
    let current = preset.map_or_else(|| "custom".to_owned(), |p| p.to_string());
    let mut values: Vec<(String, Option<usize>)> = (0..super::profiles_draft::AUTH_PRESETS.len())
        .map(|p| (p.to_string(), Some(p)))
        .collect();
    if preset.is_none() {
        values.push(("custom".to_owned(), None));
    }
    let items = values
        .into_iter()
        .map(|(value, preset)| super::choice_list::ChoiceItem {
            label: super::choice_list::fit_label(
                &auth_label(catalog, preset),
                config,
                anchor_width,
                measurer,
            ),
            value,
        })
        .collect();
    (items, current)
}

/// Uma linha do formulário: o nome, o controle, e a razão se o campo está
/// recusado. Sem descrição (o nome do campo basta) e sem restaurar padrão.
#[allow(clippy::too_many_arguments)]
fn form_row(
    name: String,
    control: ControlView,
    value_text: String,
    invalid: Option<String>,
    target: ProfileTarget,
    m: &Metrics,
    budget: f32,
    measurer: &mut TextMeasurer,
) -> Block {
    let (name, _) = measurer.truncate(&name, BODY_FONT, m.name_size, budget);
    let invalid = invalid.map(|reason| {
        measurer
            .truncate(&reason, BODY_FONT, m.description_size, budget)
            .0
    });
    Block::Row(Box::new(RowView {
        remote: None,
        option: None,
        name,
        description: String::new(),
        description_full: String::new(),
        description_truncated: false,
        scope: None,
        control,
        value_text,
        pending: false,
        invalid,
        can_reset: false,
        action: None,
        profile: Some(target),
        notice: None,
        accessory: None,
        unavailable: None,
    }))
}

/// As linhas do formulário de `form`, na ordem do ADR-0080 §4: os campos do
/// tipo, a autenticação entre o usuário e o arquivo da chave, "Esquecer" só num
/// perfil SSH com cofre, e as listas de argumentos e de ambiente num perfil
/// local. `problems` diz o que está recusado; o painel do grupo e a janela do
/// editor mostram **as mesmas** linhas.
pub(super) fn profile_form_blocks(
    form: &super::profiles_draft::Form,
    problems: &std::collections::BTreeMap<
        super::profiles_draft::Field,
        porecatu_config::ProfileProblemKind,
    >,
    catalog: &Catalog,
    m: &Metrics,
    width: f32,
    measurer: &mut TextMeasurer,
) -> Vec<Block> {
    // A largura útil da coluna: a do painel menos o `padding` dos dois lados. É
    // a do campo de texto e o orçamento do rótulo e da razão de um erro.
    let useful = (width - m.panel_padding * 2.0).max(0.0);
    use super::profiles_draft::{Field, ListKind};
    let mut blocks = Vec::new();

    for field in form.fields().iter().copied() {
        // Autenticação entre o usuário e o arquivo da chave (o desenho do ADR).
        if field == Field::IdentityFile {
            let preset = form.auth_preset();
            let label = auth_label(catalog, preset);
            blocks.push(form_row(
                field_label(catalog, Field::Auth),
                ControlView::Choice {
                    text: label.clone(),
                },
                label,
                problems
                    .get(&Field::Auth)
                    .map(|kind| crate::messages::profile_problem_reason(catalog, kind)),
                ProfileTarget::Auth,
                m,
                useful,
                measurer,
            ));
        }
        let text = form.text(field).to_owned();
        let right_aligned = field == Field::Port;
        let width = if right_aligned {
            m.number_field_width
        } else {
            useful
        };
        let mut control = self::field(text.clone(), width, right_aligned, m, measurer);
        if field == Field::Badge
            && text.is_empty()
            && form.kind == porecatu_config::ProfileKind::Ssh
            && let ControlView::Field { placeholder, .. } = &mut control
        {
            // The form blanks the parser's default badge; say what it stands for.
            *placeholder = super::profiles_draft::DEFAULT_SSH_BADGE.to_owned();
        }
        blocks.push(form_row(
            field_label(catalog, field),
            control,
            text,
            problems
                .get(&field)
                .map(|kind| crate::messages::profile_problem_reason(catalog, kind)),
            ProfileTarget::Field(field),
            m,
            useful,
            measurer,
        ));
    }

    if form.kind == porecatu_config::ProfileKind::Local {
        for (kind, label, two_fields) in [
            (
                ListKind::Args,
                msg::settings::profiles::field_args(catalog),
                false,
            ),
            (
                ListKind::Env,
                msg::settings::profiles::field_env(catalog),
                true,
            ),
        ] {
            let items = form
                .list_rows(kind)
                .into_iter()
                .enumerate()
                .map(|(item, (first, second))| ListItemView {
                    first,
                    second,
                    invalid: kind == ListKind::Env && form.env_item_invalid(item),
                })
                .collect();
            blocks.push(form_row(
                label,
                ControlView::List {
                    items,
                    two_fields,
                    add_label: msg::settings::button::add_item(catalog),
                },
                String::new(),
                None,
                ProfileTarget::List(kind),
                m,
                useful,
                measurer,
            ));
        }
    }
    blocks
}

/// O texto que o badge de um perfil mostra: o que o perfil escreve, e o `SSH`
/// de sempre num perfil SSH que não escreveu nenhum (RF-20.20).
pub(crate) fn profile_badge(form: &super::profiles_draft::Form) -> String {
    if !form.badge.is_empty() {
        form.badge.clone()
    } else if form.kind == porecatu_config::ProfileKind::Ssh {
        "SSH".to_owned()
    } else {
        String::new()
    }
}

/// A segunda linha de um perfil na lista: o programa, ou `usuário@host:porta`.
fn profile_summary(form: &super::profiles_draft::Form) -> String {
    match form.kind {
        porecatu_config::ProfileKind::Local => form.program.clone(),
        porecatu_config::ProfileKind::Ssh => {
            format!("{}@{}:{}", form.user, form.host, form.port)
        }
    }
}

/// O indicador do estado do relay, ao lado do endereço dele (RF-25.4, ADR-0108
/// §1): um ponto no tom do estado, cuja frase vai ao tooltip e à árvore de
/// acessibilidade.
fn relay_status_accessory(remote: &RemoteAccessView, catalog: &Catalog) -> Accessory {
    Accessory::Status {
        tone: status_tone(remote.status),
        text: status_text(catalog, remote.status),
    }
}

/// ADR-0108 §1: a linha que o grupo "Acesso remoto" tem além das duas opções --
/// o campo mascarado do token (que mora no cofre, não no arquivo), com a lixeira
/// que apaga o guardado ao lado --, na mesma seção CONEXÃO; o estado do relay é o
/// indicador ao lado do endereço ([`relay_status_accessory`]).
fn push_remote_blocks(
    blocks: &mut Vec<Block>,
    remote: &RemoteAccessView,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    use msg::settings::remote as r;
    let token = &remote.token;

    // O token.
    let control = ControlView::Secret {
        filled: token.filled,
        width: m.text_field_width,
        placeholder: r::token_placeholder(catalog),
    };
    // A lixeira ao lado do campo: o espaço é sempre reservado (o campo alinha
    // com o do endereço do relay); só se desenha com um token guardado.
    let budget = layout::row_left_width(
        m,
        panel_width,
        control.size(m).0 + layout::accessory_space(m),
    );
    let name = r::token_label(catalog);
    // Sem cofre a linha é esmaecida e o motivo vai na nota de indisponível,
    // não repetido na descrição.
    let note = token.note.text(catalog);
    let (description_full, unavailable) = if token.unavailable {
        (
            String::new(),
            Some(
                measurer
                    .truncate(&note, BODY_FONT, m.description_size, budget)
                    .0,
            ),
        )
    } else {
        (note, None)
    };
    let (description, description_truncated) =
        measurer.truncate(&description_full, BODY_FONT, m.description_size, budget);
    let invalid = token.error.map(|error| {
        measurer
            .truncate(
                &token_error_text(catalog, error),
                BODY_FONT,
                m.description_size,
                budget,
            )
            .0
    });
    blocks.push(Block::Row(Box::new(RowView {
        remote: Some(RemoteTarget::Token),
        option: None,
        name: name.clone(),
        description,
        description_full,
        description_truncated,
        scope: None,
        control,
        value_text: name,
        pending: token.pending,
        invalid,
        can_reset: false,
        action: None,
        profile: None,
        notice: None,
        accessory: Some(Accessory::TrashToken {
            available: token.can_delete,
            armed: token.deleting,
        }),
        unavailable,
    })));
    push_pairing_blocks(blocks, remote, catalog, m, panel_width, measurer);
}

/// A linha do grupo "Acesso remoto" que não é de opção, com o texto já cortado ao
/// orçamento do controle (`budget`): o nome, a descrição (que o tooltip e a
/// árvore leem inteira) e, se a linha está indisponível, a nota do motivo.
struct RemoteRow {
    target: RemoteTarget,
    name: String,
    description: String,
    control: ControlView,
    /// Por que a linha está indisponível (esmaecida, sem ação), se está.
    unavailable: Option<String>,
    /// Quanto sobra à esquerda para o nome e a descrição.
    budget: f32,
}

impl RemoteRow {
    fn into_block(self, m: &Metrics, measurer: &mut TextMeasurer) -> Block {
        let (description, description_truncated) = measurer.truncate(
            &self.description,
            BODY_FONT,
            m.description_size,
            self.budget,
        );
        let unavailable = self.unavailable.map(|note| {
            measurer
                .truncate(&note, BODY_FONT, m.description_size, self.budget)
                .0
        });
        Block::Row(Box::new(RowView {
            remote: Some(self.target),
            option: None,
            name: self.name.clone(),
            description,
            description_full: self.description,
            description_truncated,
            scope: None,
            control: self.control,
            value_text: self.name,
            pending: false,
            invalid: None,
            can_reset: false,
            action: None,
            profile: None,
            notice: None,
            accessory: None,
            unavailable,
        }))
    }
}

/// Um botão com a anatomia do botão do diálogo: um segmentado de um segmento em
/// que nada está escolhido, como os "+ Perfil local" e o "Apagar".
fn button_control(label: String, m: &Metrics, measurer: &mut TextMeasurer) -> ControlView {
    let width =
        measurer.measure_width(&label, BODY_FONT, m.button_font_size) + m.button_padding_x * 2.0;
    ControlView::Segmented {
        labels: vec![label],
        widths: vec![width],
        selected: usize::MAX,
    }
}

/// ADR-0108 §1: as seções PAREAR UM APARELHO e APARELHOS PAREADOS, abaixo da
/// CONEXÃO.
///
/// - **Parear**: o botão "Mostrar QR code" -- esmaecido, nunca ausente, e com a
///   razão, enquanto o relay não está conectado --, que com o QR à vista vira o
///   "Cancelar" e traz, na linha de baixo, o QR e a contagem regressiva.
/// - **Aparelhos**: uma linha por aparelho (nome; plataforma, datas), ou a nota de
///   lista vazia; com o acesso desligado não há host nem lista, e a nota diz
///   isso. Abaixo, "Recriar identidade", que precisa do host.
fn push_pairing_blocks(
    blocks: &mut Vec<Block>,
    remote: &RemoteAccessView<'_>,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    use msg::settings::remote as r;
    let width = (panel_width - m.panel_padding * 2.0).max(0.0);

    // PAREAR UM APARELHO.
    blocks.push(Block::Section(r::section_pair(catalog)));
    let showing = remote.qr.is_some();
    let control = button_control(
        if showing {
            r::pair_cancel(catalog)
        } else {
            r::pair_button(catalog)
        },
        m,
        measurer,
    );
    let budget = layout::row_left_width(m, panel_width, control.size(m).0);
    blocks.push(
        RemoteRow {
            target: RemoteTarget::Pair,
            name: r::pair_label(catalog),
            description: r::pair_description(catalog),
            control,
            // Com o QR à vista o botão é o "Cancelar", sempre disponível.
            unavailable: (!showing && !pairing_available(remote.status))
                .then(|| r::pair_unavailable(catalog)),
            budget,
        }
        .into_block(m, measurer),
    );
    if let Some(qr) = remote.qr {
        let control = ControlView::Qr {
            matrix: qr.matrix.clone(),
        };
        let budget = layout::row_left_width(m, panel_width, control.size(m).0);
        blocks.push(
            RemoteRow {
                target: RemoteTarget::Qr,
                name: r::qr_label(catalog),
                description: r::qr_expires(catalog, countdown_text(qr.secs)),
                control,
                unavailable: None,
                budget,
            }
            .into_block(m, measurer),
        );
    }

    // APARELHOS PAREADOS.
    blocks.push(Block::Section(r::section_devices(catalog)));
    let listing = host_present(remote.status);
    if !listing || remote.devices.is_empty() {
        let text = if listing {
            r::devices_empty(catalog)
        } else {
            r::devices_off(catalog)
        };
        blocks.push(Block::Note {
            lines: wrap(&text, m.description_size, width, measurer),
            tone: NoteTone::Muted,
        });
    } else {
        for (index, device) in remote.devices.iter().enumerate() {
            let control = ControlView::Device {
                connected: device.connected,
            };
            let budget = layout::profile_left_width(m, panel_width, 0.0, control.size(m).0);
            let (name, _) = measurer.truncate(&device.name, BODY_FONT, m.name_size, budget);
            let mut block = RemoteRow {
                target: RemoteTarget::Device(index),
                name,
                description: device_detail(catalog, device),
                control,
                unavailable: None,
                budget,
            }
            .into_block(m, measurer);
            // O nome inteiro, para a árvore de acessibilidade e o diálogo.
            if let Block::Row(row) = &mut block {
                row.value_text = device.name.clone();
            }
            blocks.push(block);
        }
    }

    // Recriar identidade: abaixo da lista.
    let label = r::recreate_button(catalog);
    let control = ControlView::Danger {
        width: measurer.measure_width(&label, BODY_FONT, m.button_font_size)
            + m.button_padding_x * 2.0,
        label,
    };
    let budget = layout::row_left_width(m, panel_width, control.size(m).0);
    blocks.push(
        RemoteRow {
            target: RemoteTarget::Recreate,
            name: r::recreate_label(catalog),
            description: r::recreate_description(catalog),
            control,
            unavailable: (!listing).then(|| r::recreate_unavailable(catalog)),
            budget,
        }
        .into_block(m, measurer),
    );
}

/// ADR-0075 §6: a lista de perfis e a linha dos botões, abaixo das duas opções
/// do topo -- blocos empilhados na mesma coluna, com os controles que a tela já
/// tem. O formulário do perfil não está aqui: abre na janela do editor
/// (ADR-0080 §7), e a lista de importar ocupa o espaço abaixo da lista.
fn push_profile_blocks(
    blocks: &mut Vec<Block>,
    profiles: &ProfilesDraft,
    import: Option<&ImportList>,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    use msg::settings::profiles as p;
    let width = (panel_width - m.panel_padding * 2.0).max(0.0);
    blocks.push(Block::Section(p::section_list(catalog)));

    // Os três botões: um segmentado em que nenhum está escolhido.
    let labels = vec![
        p::add_local(catalog),
        p::add_ssh(catalog),
        p::import(catalog),
    ];
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| {
            measurer.measure_width(label, BODY_FONT, m.button_font_size) + m.button_padding_x * 2.0
        })
        .collect();
    let control = ControlView::Segmented {
        labels,
        widths,
        selected: usize::MAX,
    };
    let budget = layout::row_left_width(m, panel_width, control.size(m).0);
    let name = p::actions_label(catalog);
    let description_full = p::actions_description(catalog);
    let (description, description_truncated) =
        measurer.truncate(&description_full, BODY_FONT, m.description_size, budget);
    blocks.push(Block::Row(Box::new(RowView {
        remote: None,
        option: None,
        name: name.clone(),
        description,
        description_full,
        description_truncated,
        scope: None,
        control,
        value_text: name,
        pending: false,
        invalid: None,
        can_reset: false,
        action: None,
        profile: Some(ProfileTarget::Actions),
        notice: None,
        accessory: None,
        unavailable: None,
    })));
    if profiles.len() == 0 {
        blocks.push(Block::Note {
            lines: wrap(&p::empty(catalog), m.description_size, width, measurer),
            tone: NoteTone::Muted,
        });
    }
    push_profile_items(blocks, profiles, catalog, m, panel_width, measurer);
    // ADR-0075 §7: a lista de marcar, abaixo da lista de perfis.
    if let Some(import) = import {
        push_import_blocks(blocks, import, catalog, m, panel_width, measurer);
    }
}

/// A frase do estado de uma lista que não tem o que marcar, ou do arquivo
/// recusado: sai do catálogo, nunca da mensagem em inglês do leitor.
fn import_note(catalog: &Catalog, import: &ImportList) -> Option<String> {
    use msg::settings::profiles as p;
    use porecatu_config::SshConfigImportErrorKind as Kind;
    match import {
        ImportList::Missing => Some(p::import_missing(catalog)),
        ImportList::Empty => Some(p::import_none(catalog)),
        ImportList::Refused { line, kind } => {
            let sentence = match kind {
                Kind::Unreadable => p::import_refused_unreadable(catalog),
                Kind::Match => p::import_refused_match(catalog),
                Kind::UnknownDirective { name } => p::import_refused_directive(catalog, name),
                Kind::InvalidValue => p::import_refused_value(catalog),
                Kind::Include => p::import_refused_include(catalog),
            };
            Some(match line {
                Some(line) => format!("{sentence} {}", p::import_line(catalog, line)),
                None => sentence,
            })
        }
        ImportList::Candidates { .. } => None,
    }
}

/// Por que um candidato está desabilitado, em texto do catálogo.
fn import_reason(catalog: &Catalog, status: &porecatu_config::SshImportStatus) -> Option<String> {
    use msg::settings::profiles as p;
    use porecatu_config::SshImportUnsupported as No;
    use porecatu_config::{SshImportInvalid as Bad, SshImportStatus as Status};
    Some(match status {
        Status::Importable => return None,
        Status::AlreadyImported => p::import_reason_already(catalog),
        Status::Unsupported(No::MatchCriterion) => p::import_reason_match_criterion(catalog),
        Status::Unsupported(No::ProxyJump) => p::import_reason_proxy_jump(catalog),
        Status::Unsupported(No::ProxyCommand) => p::import_reason_proxy_command(catalog),
        Status::Unsupported(No::LocalForward) => p::import_reason_local_forward(catalog),
        Status::Unsupported(No::RemoteForward) => p::import_reason_remote_forward(catalog),
        Status::Unsupported(No::DynamicForward) => p::import_reason_dynamic_forward(catalog),
        Status::Unsupported(No::CertificateFile) => p::import_reason_certificate_file(catalog),
        Status::Invalid(Bad::Host) => p::import_reason_invalid_host(catalog),
        Status::Invalid(Bad::User) => p::import_reason_invalid_user(catalog),
    })
}

/// A lista de importar: uma linha por candidato, com o interruptor que a tela
/// já tem (desabilitado e com o motivo, quando não dá para importar), e os
/// botões. Sem candidato, só a frase do estado.
fn push_import_blocks(
    blocks: &mut Vec<Block>,
    import: &ImportList,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    use msg::settings::profiles as p;
    let width = (panel_width - m.panel_padding * 2.0).max(0.0);
    blocks.push(Block::Section(p::import_section(catalog)));
    if let Some(text) = import_note(catalog, import) {
        blocks.push(Block::Note {
            lines: wrap(&text, m.description_size, width, measurer),
            tone: NoteTone::Muted,
        });
        return;
    }
    let ImportList::Candidates { items, .. } = import else {
        return;
    };
    for (index, item) in items.iter().enumerate() {
        let control = ControlView::Toggle {
            on: import.is_checked(index),
        };
        let budget = layout::row_left_width(m, panel_width, control.size(m).0);
        let (name, _) = measurer.truncate(&item.alias, BODY_FONT, m.name_size, budget);
        let summary = format!("{}@{}:{}", item.user, item.host, item.port);
        let (description, description_truncated) =
            measurer.truncate(&summary, BODY_FONT, m.description_size, budget);
        let unavailable = import_reason(catalog, &item.status).map(|reason| {
            measurer
                .truncate(&reason, BODY_FONT, m.description_size, budget)
                .0
        });
        blocks.push(Block::Row(Box::new(RowView {
            remote: None,
            option: None,
            name,
            description,
            description_full: summary,
            description_truncated,
            scope: None,
            control,
            value_text: item.alias.clone(),
            pending: false,
            invalid: None,
            can_reset: false,
            action: None,
            profile: Some(ProfileTarget::Candidate(index)),
            notice: None,
            accessory: None,
            unavailable,
        })));
    }
    let labels = vec![p::import_confirm(catalog), p::import_cancel(catalog)];
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| {
            measurer.measure_width(label, BODY_FONT, m.button_font_size) + m.button_padding_x * 2.0
        })
        .collect();
    let control = ControlView::Segmented {
        labels,
        widths,
        selected: usize::MAX,
    };
    let budget = layout::row_left_width(m, panel_width, control.size(m).0);
    let name = p::import(catalog);
    let (name_text, _) = measurer.truncate(&name, BODY_FONT, m.name_size, budget);
    blocks.push(Block::Row(Box::new(RowView {
        remote: None,
        option: None,
        name: name_text,
        description: String::new(),
        description_full: String::new(),
        description_truncated: false,
        scope: None,
        control,
        value_text: name,
        pending: false,
        invalid: None,
        can_reset: false,
        action: None,
        profile: Some(ProfileTarget::ImportActions),
        notice: None,
        accessory: None,
        unavailable: None,
    })));
}

/// Uma linha por perfil, na ordem do arquivo.
fn push_profile_items(
    blocks: &mut Vec<Block>,
    profiles: &ProfilesDraft,
    _catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    for index in 0..profiles.len() {
        let Some(form) = profiles.form(index) else {
            continue;
        };
        let badge = profile_badge(form);
        let badge_width = if badge.is_empty() {
            0.0
        } else {
            crate::chrome::badge_size(&badge, measurer).0
        };
        let control = ControlView::ProfileItem {
            badge,
            badge_width,
            selected: profiles.selected() == Some(index),
        };
        let budget = layout::profile_left_width(m, panel_width, badge_width, control.size(m).0);
        let (name, _) = measurer.truncate(&form.name, BODY_FONT, m.name_size, budget);
        let summary = profile_summary(form);
        let (description, description_truncated) =
            measurer.truncate(&summary, BODY_FONT, m.description_size, budget);
        blocks.push(Block::Row(Box::new(RowView {
            remote: None,
            option: None,
            name,
            description,
            description_full: summary,
            description_truncated,
            scope: None,
            control,
            value_text: form.name.clone(),
            pending: profiles.is_pending(index),
            invalid: None,
            can_reset: false,
            action: None,
            profile: Some(ProfileTarget::Item(index)),
            notice: None,
            accessory: None,
            unavailable: None,
        })));
    }
}

/// RF-16.24: uma linha por tema, na ordem do ciclo (`default`,
/// `default_light`, depois os `thm_*.toml` do usuário, ADR-0067) -- com a
/// amostra de dez quadrados. O escolhido é o do
/// rascunho (o do arquivo, até o usuário mexer). O tema de sessão
/// (`theme.cycle`) **não** é escolha nem pendência (RF-16.25): se difere do
/// arquivo, uma linha abaixo da lista diz qual está em uso.
#[allow(clippy::too_many_arguments)]
fn push_theme_rows(
    blocks: &mut Vec<Block>,
    option: &OptionDef,
    draft: &Draft,
    session_theme: Option<&str>,
    catalog: &Catalog,
    m: &Metrics,
    panel_width: f32,
    measurer: &mut TextMeasurer,
) {
    let config = draft.file_config();
    // Nome vazio ou sem arquivo desenha com o `default`: é ele que aparece
    // escolhido.
    let chosen = match draft.value(option) {
        EditValue::String(name) if config.themes.iter().any(|t| t.name == name) => name,
        _ => porecatu_config::DEFAULT_THEME.to_owned(),
    };
    let pending = draft.is_pending(option);
    for theme in &config.themes {
        let (label, name) = (theme.name.clone(), theme.name.as_str());
        let themed = porecatu_config::apply_theme(config, name);
        let palette = ResolvedTermPalette::from_config(&themed);
        let mut colors = [palette.background; SWATCH_COUNT];
        colors[1] = palette.foreground;
        for (index, slot) in colors.iter_mut().skip(2).enumerate() {
            *slot = palette.resolve(TermColor::Indexed(index as u8), true, false);
        }
        let selected = name == chosen;
        let control = ControlView::Themes {
            name: name.to_owned(),
            colors: Box::new(colors),
            selected,
        };
        let budget = layout::row_left_width(m, panel_width, control.size(m).0);
        let (name_text, _) = measurer.truncate(&label, BODY_FONT, m.name_size, budget);
        blocks.push(Block::Row(Box::new(RowView {
            remote: None,
            option: Some(option.id),
            name: name_text,
            description: String::new(),
            description_full: String::new(),
            description_truncated: false,
            scope: None,
            value_text: label,
            control,
            // O ponto de pendente fica na linha escolhida: é ela que vai ser
            // gravada.
            pending: pending && selected,
            invalid: None,
            // Sem botão de restaurar por linha (ADR-0060 §3).
            can_reset: false,
            action: None,
            profile: None,
            notice: None,
            accessory: None,
            unavailable: None,
        })));
    }
    if let Some(session) = session_theme
        && session != config.terminal.theme
    {
        let shown = session.to_owned();
        let width = (panel_width - m.panel_padding * 2.0).max(0.0);
        blocks.push(Block::Note {
            lines: wrap(
                &msg::settings::theme::session_using(catalog, &shown),
                m.description_size,
                width,
                measurer,
            ),
            tone: NoteTone::Muted,
        });
    }
}

#[cfg(test)]
mod tests {
    use porecatu_config::Config;

    use super::*;
    use crate::messages::test_support;
    use crate::palette;

    fn metrics() -> Metrics {
        Metrics::from_config(&Config::default(), 52.0)
    }

    fn key(group: Group) -> ContentKey {
        ContentKey {
            group,
            panel_width_bits: 700.0_f32.to_bits(),
            generation: 0,
        }
    }

    fn content(group: Group, config: &Config) -> Content {
        build(
            key(group),
            &Draft::new(config),
            &ViewExtras::default(),
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    fn rows(content: &Content) -> Vec<&RowView> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row) => Some(&**row),
                Block::Section(_) | Block::Note { .. } | Block::Filter { .. } => None,
            })
            .collect()
    }

    #[test]
    fn the_general_group_has_its_three_sections_and_four_options() {
        let c = content(Group::General, &Config::default());
        assert_eq!(c.title, "Geral");
        let sections: Vec<&str> = c
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Section(label) => Some(label.as_str()),
                Block::Row(_) | Block::Note { .. } | Block::Filter { .. } => None,
            })
            .collect();
        assert_eq!(sections, ["IDIOMA", "INÍCIO", "CONFIRMAÇÕES"]);
        assert_eq!(rows(&c).len(), 4);
    }

    #[test]
    fn every_group_builds_with_a_row_per_option() {
        for group in Group::ALL {
            let c = content(group, &Config::default());
            let expected = if group == Group::Appearance {
                // o tema vira uma linha por tema (ver o teste próprio).
                options_in(group).count() - 1 + Config::default().themes.len()
            } else {
                options_in(group).count()
            };
            assert_eq!(rows(&c).len(), expected, "{group:?}");
            assert_eq!(c.geometry.blocks.len(), c.blocks.len(), "{group:?}");
        }
    }

    #[test]
    fn the_shortcuts_group_has_only_its_title() {
        let c = content(Group::Shortcuts, &Config::default());
        assert!(c.blocks.is_empty());
        assert_eq!(c.title, "Atalhos");
    }

    #[test]
    fn controls_show_the_value_in_force() {
        let mut config = Config::default();
        config.terminal.font.size = 18.5;
        config.terminal.cursor.blink = true;
        config.terminal.cursor.shape = porecatu_config::CursorShape::Beam;
        let c = content(Group::Terminal, &config);
        let by_id = |id: &str| {
            rows(&c)
                .into_iter()
                .find(|row| row.option == Some(id))
                .unwrap_or_else(|| panic!("{id}"))
                .clone()
        };
        let ControlView::Field {
            text,
            width,
            right_aligned,
            text_width,
            ..
        } = by_id("font_size").control
        else {
            panic!("o tamanho da fonte é um campo numérico")
        };
        assert_eq!((text.as_str(), width, right_aligned), ("18.5", 88.0, true));
        assert!(text_width > 0.0);
        assert_eq!(
            by_id("cursor_blink").control,
            ControlView::Toggle { on: true }
        );
        let ControlView::Segmented {
            labels,
            selected,
            widths,
        } = by_id("cursor_shape").control
        else {
            panic!("a forma do cursor é um segmentado")
        };
        assert_eq!(labels, ["Bloco", "Barra", "Sublinhado"]);
        assert_eq!(selected, 1);
        assert!(widths.iter().all(|width| *width > 24.0));
    }

    #[test]
    fn control_characters_in_a_field_are_shown_written_out() {
        // Os separadores de palavra padrão têm tabulação e quebra de linha.
        let c = content(Group::Terminal, &Config::default());
        let separators = rows(&c)
            .into_iter()
            .find(|row| row.option == Some("word_separators"))
            .unwrap();
        let ControlView::Field { text, .. } = &separators.control else {
            panic!()
        };
        assert!(!text.contains('\t') && !text.contains('\n'));
        assert!(text.contains("\\t") && text.contains("\\n"));
        // A árvore de acessibilidade segue com o valor cru.
        assert!(separators.value_text.contains('\t'));
    }

    #[test]
    fn class_c_options_say_their_scope_after_the_name() {
        let c = content(Group::Shell, &Config::default());
        let program = rows(&c)
            .into_iter()
            .find(|row| row.option == Some("shell_program"))
            .unwrap();
        let (text, x) = program.scope.as_ref().expect("shell vale em aba nova");
        assert_eq!(text, "vale em aba nova");
        assert!(*x > 0.0);
        // Uma opção ao vivo não diz escopo nenhum.
        let t = content(Group::Terminal, &Config::default());
        let size = rows(&t)
            .into_iter()
            .find(|row| row.option == Some("font_size"))
            .unwrap();
        assert!(size.scope.is_none());
    }

    #[test]
    fn a_long_description_is_cut_with_an_ellipsis_and_keeps_the_full_text() {
        // Painel estreito: o orçamento da descrição é pequeno.
        let narrow = ContentKey {
            panel_width_bits: 520.0_f32.to_bits(),
            ..key(Group::Terminal)
        };
        let c = build(
            narrow,
            &Draft::new(&Config::default()),
            &ViewExtras::default(),
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        );
        let all = rows(&c);
        let truncated: Vec<&RowView> = all
            .into_iter()
            .filter(|row| row.description_truncated)
            .collect();
        assert!(
            !truncated.is_empty(),
            "alguma descrição deveria ser cortada"
        );
        for row in truncated {
            assert!(row.description.ends_with('…'));
            // Em bytes não dá: o "…" tem 3, e numa fonte proporcional o
            // corte pode tirar só um caractere. O que vale é o cortado ser
            // um prefixo do completo, e diferente dele.
            let kept = row.description.trim_end_matches('…').trim_end();
            assert!(row.description_full.starts_with(kept));
            assert_ne!(row.description, row.description_full);
        }
    }

    #[test]
    fn a_description_that_fits_is_untouched() {
        let c = content(Group::Terminal, &Config::default());
        for row in rows(&c) {
            if !row.description_truncated {
                assert_eq!(row.description, row.description_full);
            }
        }
    }

    #[test]
    fn the_theme_option_becomes_one_row_per_theme_with_ten_swatches() {
        let config = Config::default();
        let c = content(Group::Appearance, &config);
        let themes: Vec<&RowView> = rows(&c)
            .into_iter()
            .filter(|row| matches!(row.control, ControlView::Themes { .. }))
            .collect();
        assert_eq!(themes.len(), config.themes.len());
        assert_eq!(themes[0].name, "default");
        assert_eq!(themes[1].name, "default_light");
        // o padrão do arquivo é o `default`.
        let ControlView::Themes { selected, .. } = themes[0].control else {
            panic!()
        };
        assert!(selected);
        let ControlView::Themes { selected, .. } = themes[1].control else {
            panic!()
        };
        assert!(!selected);
        let size = themes[0].control.size(&metrics());
        assert_eq!(size, (10.0 * 12.0 + 9.0 * 2.0, 12.0));
    }

    #[test]
    fn the_chosen_theme_is_the_one_in_the_file() {
        let mut config = Config::default();
        let name = config
            .themes
            .first()
            .expect("há temas embutidos")
            .name
            .clone();
        config.terminal.theme = name.clone();
        let c = content(Group::Appearance, &config);
        let chosen: Vec<&str> = rows(&c)
            .into_iter()
            .filter(|row| matches!(row.control, ControlView::Themes { selected: true, .. }))
            .map(|row| row.name.as_str())
            .collect();
        assert_eq!(chosen, [name.as_str()]);
    }

    #[test]
    fn lists_show_their_items_and_an_add_entry() {
        let mut config = Config::default();
        config.shell.args = vec!["-l".to_owned(), "-i".to_owned()];
        config
            .shell
            .env
            .insert("EDITOR".to_owned(), "vim".to_owned());
        let c = content(Group::Shell, &config);
        let by_id = |id: &str| {
            rows(&c)
                .into_iter()
                .find(|row| row.option == Some(id))
                .unwrap()
                .control
                .clone()
        };
        let item = |first: &str, second: &str| ListItemView {
            first: first.to_owned(),
            second: second.to_owned(),
            invalid: false,
        };
        assert_eq!(
            by_id("shell_args"),
            ControlView::List {
                items: vec![item("-l", ""), item("-i", "")],
                two_fields: false,
                add_label: "Adicionar".to_owned()
            }
        );
        let ControlView::List {
            items, two_fields, ..
        } = by_id("shell_env")
        else {
            panic!()
        };
        assert!(two_fields, "a lista de variáveis tem nome e valor");
        assert_eq!(items, [item("EDITOR", "vim")]);
    }

    #[test]
    fn the_git_poll_shows_the_toggle_and_the_seconds() {
        let c = content(Group::Git, &Config::default());
        let row = rows(&c)[0].clone();
        let ControlView::GitPoll { on, seconds, .. } = row.control else {
            panic!()
        };
        assert!(on);
        assert_eq!(seconds, "300");
        let mut off = Config::default();
        off.git.remote_poll_interval_secs = 0;
        let c = content(Group::Git, &off);
        let ControlView::GitPoll { on, seconds, .. } = rows(&c)[0].control.clone() else {
            panic!()
        };
        assert!(!on);
        assert!(seconds.is_empty());
    }

    #[test]
    fn language_is_a_choice_with_the_locale_code() {
        let c = content(Group::General, &Config::default());
        let row = rows(&c)[0].clone();
        assert_eq!(
            row.control,
            ControlView::Choice {
                text: "en_US".to_owned()
            }
        );
    }

    #[test]
    fn the_footer_buttons_are_measured_with_their_padding() {
        let c = content(Group::General, &Config::default());
        // "Abrir arquivo no editor" é o mais largo; todos com padding de 12.
        assert!(c.footer_widths[0] > c.footer_widths[1]);
        assert!(c.footer_widths.iter().all(|width| *width > 24.0));
    }

    #[test]
    fn geometry_has_one_entry_per_block() {
        for group in Group::ALL {
            let c = content(group, &Config::default());
            assert_eq!(c.geometry.blocks.len(), c.blocks.len());
            assert!(c.geometry.content_height > 0.0);
        }
    }

    #[test]
    fn row_indices_point_at_rows_only() {
        let c = content(Group::Terminal, &Config::default());
        for index in c.row_indices() {
            assert!(c.row(index).is_some());
        }
        assert!(c.row(0).is_none(), "o primeiro bloco é um rótulo de seção");
    }

    // ---- rascunho: pendência, restaurar e recusa

    fn draft_content(group: Group, draft: &Draft) -> Content {
        build(
            key(group),
            draft,
            &ViewExtras::default(),
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    fn row_of<'a>(content: &'a Content, id: &str) -> &'a RowView {
        rows(content)
            .into_iter()
            .find(|row| row.option == Some(id))
            .unwrap_or_else(|| panic!("{id}"))
    }

    #[test]
    fn a_row_with_nothing_changed_has_no_dot_no_reason_and_nothing_to_restore() {
        let c = content(Group::Terminal, &Config::default());
        for row in rows(&c) {
            assert!(!row.pending && row.invalid.is_none() && !row.can_reset);
        }
    }

    #[test]
    fn a_pending_option_shows_the_new_value_the_dot_and_the_restore_button() {
        let mut draft = Draft::new(&Config::default());
        draft
            .set(
                super::super::catalog::option("font_size").unwrap(),
                EditValue::Float(18.0),
            )
            .unwrap();
        let c = draft_content(Group::Terminal, &draft);
        let size = row_of(&c, "font_size");
        let ControlView::Field { text, .. } = &size.control else {
            panic!()
        };
        assert_eq!(text, "18");
        assert!(size.pending && size.can_reset);
        // Só ela: as outras seguem limpas.
        assert!(!row_of(&c, "line_height").pending);
    }

    #[test]
    fn an_option_that_differs_from_the_default_in_the_file_can_be_restored_without_a_dot() {
        let file = porecatu_config::parse("[terminal.font]\nsize = 18.0\n")
            .unwrap()
            .0;
        let c = draft_content(Group::Terminal, &Draft::new(&file));
        let size = row_of(&c, "font_size");
        assert!(size.can_reset);
        assert!(!size.pending, "o arquivo já diz isso: não é pendência");
    }

    #[test]
    fn a_refused_value_keeps_the_typed_text_and_says_why() {
        let mut draft = Draft::new(&Config::default());
        let option = super::super::catalog::option("font_size").unwrap();
        draft.set_raw(option, "900").unwrap_err();
        let c = draft_content(Group::Terminal, &draft);
        let size = row_of(&c, "font_size");
        let ControlView::Field { text, .. } = &size.control else {
            panic!()
        };
        assert_eq!(text, "900", "o campo mostra o que foi digitado");
        let reason = size.invalid.as_deref().expect("a razão");
        assert!(reason.starts_with("Valor fora da faixa"), "{reason}");
        // E a razão entra na geometria: a linha ganha uma linha de texto.
        let clean = content(Group::Terminal, &Config::default());
        assert!(c.geometry.content_height > clean.geometry.content_height);
    }

    #[test]
    fn a_malformed_number_says_it_is_not_a_number() {
        let mut draft = Draft::new(&Config::default());
        let option = super::super::catalog::option("font_size").unwrap();
        draft.set_raw(option, "abc").unwrap_err();
        let c = draft_content(Group::Terminal, &draft);
        assert_eq!(
            row_of(&c, "font_size").invalid.as_deref(),
            Some("Número inválido.")
        );
    }

    #[test]
    fn a_value_in_the_file_outside_the_range_is_marked_but_is_not_pending() {
        let file = porecatu_config::parse("[terminal.font]\nsize = 900.0\n")
            .unwrap()
            .0;
        let c = draft_content(Group::Terminal, &Draft::new(&file));
        let size = row_of(&c, "font_size");
        assert!(size.invalid.is_some(), "RF-16.18: marcado");
        assert!(!size.pending, "e nunca corrigido sozinho");
        let ControlView::Field { text, .. } = &size.control else {
            panic!()
        };
        assert_eq!(text, "900");
    }

    #[test]
    fn a_windows_path_in_a_plain_field_is_shown_with_its_single_backslashes() {
        let file = porecatu_config::parse("[shell]\nprogram = 'C:\\Windows\\cmd.exe'\n")
            .unwrap()
            .0;
        let c = draft_content(Group::Shell, &Draft::new(&file));
        let ControlView::Field { text, .. } = &row_of(&c, "shell_program").control else {
            panic!()
        };
        assert_eq!(text, "C:\\Windows\\cmd.exe");
    }

    // ---- que parte do controle recebe o clique

    #[test]
    fn a_toggle_a_field_and_a_choice_are_clicked_as_a_whole() {
        let m = metrics();
        let rect = Rect {
            x: 100.0,
            y: 50.0,
            width: 88.0,
            height: 30.0,
        };
        let inside = (120.0, 60.0);
        for control in [
            ControlView::Toggle { on: false },
            ControlView::Choice {
                text: String::new(),
            },
        ] {
            assert_eq!(control.part_at(rect, &m, inside), Some(ControlPart::Whole));
            assert_eq!(control.part_at(rect, &m, (10.0, 60.0)), None);
        }
    }

    #[test]
    fn a_segmented_control_reports_the_segment_under_the_point() {
        let m = metrics();
        let control = ControlView::Segmented {
            labels: vec!["a".into(), "b".into(), "c".into()],
            widths: vec![50.0, 60.0, 70.0],
            selected: 0,
        };
        let rect = Rect {
            x: 100.0,
            y: 50.0,
            width: 180.0,
            height: 30.0,
        };
        assert_eq!(
            control.part_at(rect, &m, (101.0, 60.0)),
            Some(ControlPart::Segment(0))
        );
        assert_eq!(
            control.part_at(rect, &m, (150.0, 60.0)),
            Some(ControlPart::Segment(1))
        );
        assert_eq!(
            control.part_at(rect, &m, (279.0, 60.0)),
            Some(ControlPart::Segment(2))
        );
    }

    #[test]
    fn the_git_control_tells_the_switch_from_the_number() {
        let m = metrics();
        let control = ControlView::GitPoll {
            on: true,
            seconds: "300".into(),
            text_width: 20.0,
        };
        let (width, height) = control.size(&m);
        let rect = Rect {
            x: 100.0,
            y: 50.0,
            width,
            height,
        };
        assert_eq!(
            control.part_at(rect, &m, (105.0, 60.0)),
            Some(ControlPart::GitToggle)
        );
        assert_eq!(
            control.part_at(rect, &m, (rect.x + rect.width - 5.0, 60.0)),
            Some(ControlPart::GitNumber)
        );
    }

    fn list_of(count: usize, two_fields: bool) -> (ControlView, Rect) {
        let m = metrics();
        let item = ListItemView {
            first: "a".to_owned(),
            second: "b".to_owned(),
            invalid: false,
        };
        let list = ControlView::List {
            items: vec![item; count],
            two_fields,
            add_label: String::new(),
        };
        let (width, height) = list.size(&m);
        (
            list,
            Rect {
                x: 100.0,
                y: 50.0,
                width,
                height,
            },
        )
    }

    #[test]
    fn a_list_click_finds_the_field_the_remove_button_and_the_add_item() {
        let m = metrics();
        let (list, rect) = list_of(2, false);
        let at = |x: f32, y: f32| list.part_at(rect, &m, (x, y));
        // Primeiro item: campo e `X`.
        assert_eq!(
            at(110.0, 50.0 + m.field_height / 2.0),
            Some(ControlPart::ListField {
                item: 0,
                second: false
            })
        );
        let remove_x = rect.x + m.text_field_width + m.list_gap + m.restore_width / 2.0;
        assert_eq!(
            at(remove_x, 50.0 + m.field_height / 2.0),
            Some(ControlPart::ListRemove(0))
        );
        // Segundo item.
        let second_y = 50.0 + (m.field_height + m.list_gap) + m.field_height / 2.0;
        assert_eq!(
            at(110.0, second_y),
            Some(ControlPart::ListField {
                item: 1,
                second: false
            })
        );
        assert_eq!(at(remove_x, second_y), Some(ControlPart::ListRemove(1)));
        // O item "Adicionar" logo abaixo.
        let add_y = 50.0 + 2.0 * (m.field_height + m.list_gap) + m.sidebar_item_height / 2.0;
        assert_eq!(at(110.0, add_y), Some(ControlPart::ListAdd));
        // O vão entre o campo e o `X` não é nada.
        assert_eq!(
            at(
                rect.x + m.text_field_width + m.list_gap / 2.0,
                50.0 + m.field_height / 2.0
            ),
            None
        );
    }

    #[test]
    fn an_env_list_splits_the_field_into_name_and_value() {
        let m = metrics();
        let (list, rect) = list_of(1, true);
        let y = 50.0 + m.field_height / 2.0;
        assert_eq!(
            list.part_at(rect, &m, (rect.x + 4.0, y)),
            Some(ControlPart::ListField {
                item: 0,
                second: false
            })
        );
        assert_eq!(
            list.part_at(rect, &m, (rect.x + m.text_field_width - 4.0, y)),
            Some(ControlPart::ListField {
                item: 0,
                second: true
            })
        );
    }

    #[test]
    fn an_empty_list_still_has_the_add_item() {
        let m = metrics();
        let (list, rect) = list_of(0, false);
        assert_eq!(
            list.part_at(rect, &m, (rect.x + 10.0, rect.y + 5.0)),
            Some(ControlPart::ListAdd)
        );
    }

    #[test]
    fn a_theme_row_is_the_target_as_a_whole() {
        let m = metrics();
        let themes = ControlView::Themes {
            name: "nord".to_owned(),
            colors: Box::new([palette::TRANSPARENT; SWATCH_COUNT]),
            selected: false,
        };
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 12.0,
        };
        assert_eq!(themes.part_at(rect, &m, (10.0, 5.0)), None);
    }

    // ---- listas, temas e notas

    #[test]
    fn a_list_in_the_draft_shows_the_order_the_user_built_and_marks_refused_rows() {
        let mut draft = Draft::new(&Config::default());
        let env = super::super::catalog::option("shell_env").unwrap();
        let row = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let _ = draft.set_rows(env, &[row("B", "2"), row("", ""), row("A", "1")]);
        let c = draft_content(Group::Shell, &draft);
        let r = row_of(&c, "shell_env");
        let ControlView::List { items, .. } = &r.control else {
            panic!()
        };
        let names: Vec<&str> = items.iter().map(|item| item.first.as_str()).collect();
        assert_eq!(names, ["B", "", "A"]);
        let flags: Vec<bool> = items.iter().map(|item| item.invalid).collect();
        assert_eq!(flags, [false, true, false]);
        assert!(r.invalid.is_some(), "a razão aparece na linha");
        assert!(r.pending);
    }

    #[test]
    fn the_chosen_theme_follows_the_draft_and_carries_the_pending_dot() {
        let mut config = Config::default();
        let first = config.themes[0].name.clone();
        let second = config.themes[1].name.clone();
        config.terminal.theme = first.clone();
        let mut draft = Draft::new(&config);
        let theme = super::super::catalog::option("theme").unwrap();
        let c = draft_content(Group::Appearance, &draft);
        let chosen = |c: &Content| -> Vec<(String, bool)> {
            rows(c)
                .into_iter()
                .filter_map(|row| match &row.control {
                    ControlView::Themes { name, selected, .. } if *selected => {
                        Some((name.clone(), row.pending))
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(chosen(&c), [(first.clone(), false)]);
        draft.set(theme, EditValue::String(second.clone())).unwrap();
        let c = draft_content(Group::Appearance, &draft);
        assert_eq!(chosen(&c), [(second, true)], "o ponto fica na escolhida");
        // Uma linha de tema não tem botão de restaurar.
        assert!(
            rows(&c).iter().all(|row| {
                !matches!(row.control, ControlView::Themes { .. }) || !row.can_reset
            })
        );
    }

    #[test]
    fn the_session_theme_is_a_note_under_the_list_only_when_it_differs_from_the_file() {
        let config = Config::default();
        let theme_notes = |session: Option<&str>| -> Vec<(Vec<String>, NoteTone)> {
            let c = build(
                key(Group::Appearance),
                &Draft::new(&config),
                &ViewExtras {
                    session_theme: session,
                    ..ViewExtras::default()
                },
                &test_support::pt_br(),
                &metrics(),
                &mut TextMeasurer::new(),
            );
            c.blocks
                .iter()
                .filter_map(|block| match block {
                    Block::Note { lines, tone } => Some((lines.clone(), *tone)),
                    _ => None,
                })
                .collect()
        };
        assert!(theme_notes(None).is_empty());
        // Igual ao do arquivo: nada a dizer.
        assert!(theme_notes(Some("default")).is_empty());
        let notes = theme_notes(Some("default_light"));
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].1, NoteTone::Muted);
        assert_eq!(
            notes[0].0.join(" "),
            "Esta sessão está usando o tema default_light."
        );
    }

    #[test]
    fn the_session_theme_is_never_a_pending_change() {
        let config = Config::default();
        let draft = Draft::new(&config);
        let c = build(
            key(Group::Appearance),
            &draft,
            &ViewExtras {
                session_theme: Some("nord"),
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        );
        assert!(rows(&c).iter().all(|row| !row.pending));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn the_trusted_paths_warning_sits_above_the_list_in_the_project_group() {
        let c = content(Group::Project, &Config::default());
        let note = c
            .blocks
            .iter()
            .position(|block| matches!(block, Block::Note { .. }))
            .expect("o aviso do RF-16.27");
        let list = c
            .blocks
            .iter()
            .position(|block| match block {
                Block::Row(row) => row.option == Some("trusted_paths"),
                _ => false,
            })
            .unwrap();
        assert!(note < list, "acima da lista");
        let Block::Note { lines, tone } = &c.blocks[note] else {
            unreachable!()
        };
        assert_eq!(*tone, NoteTone::Warning);
        assert!(
            lines.len() > 1,
            "o aviso é longo e quebra em mais de uma linha"
        );
        let joined = lines.join(" ");
        assert!(joined.contains(".porecatu"));
    }

    // ---- imagem de fundo (RF-17.20, RF-17.21)

    fn image_group(path: &str, config_path: Option<&std::path::Path>) -> Content {
        let mut draft = Draft::new(&Config::default());
        draft
            .set(
                crate::settings::catalog::option("background_image").unwrap(),
                EditValue::String(path.to_owned()),
            )
            .unwrap();
        build(
            key(Group::Terminal),
            &draft,
            &ViewExtras {
                config_path,
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    fn notes(content: &Content) -> Vec<(String, NoteTone)> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Note { lines, tone } => Some((lines.join(" "), *tone)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_three_image_rows_come_after_the_background_opacity_row() {
        let c = content(Group::Terminal, &Config::default());
        let ids: Vec<_> = rows(&c).iter().filter_map(|row| row.option).collect();
        let at = ids
            .iter()
            .position(|id| *id == "background_opacity")
            .unwrap();
        assert_eq!(
            &ids[at..at + 4],
            [
                "background_opacity",
                "background_image",
                "background_image_mode",
                "background_image_opacity"
            ]
        );
        let mode = rows(&c)
            .into_iter()
            .find(|row| row.option == Some("background_image_mode"))
            .unwrap();
        // Três valores: botões colados, com os rótulos do catálogo.
        let ControlView::Segmented {
            labels, selected, ..
        } = &mode.control
        else {
            panic!("modo deveria ser segmentado: {:?}", mode.control);
        };
        assert_eq!(labels, &["Esticar", "Ladrilho", "Centralizar"]);
        assert_eq!(*selected, 0);
    }

    #[test]
    fn a_missing_file_shows_a_warning_note_right_under_the_path_field() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        let c = image_group("nao-existe.png", Some(&config));
        let path_row = c
            .blocks
            .iter()
            .position(
                |block| matches!(block, Block::Row(row) if row.option == Some("background_image")),
            )
            .unwrap();
        let Block::Note { lines, tone } = &c.blocks[path_row + 1] else {
            panic!(
                "a nota vem logo abaixo do campo: {:?}",
                c.blocks[path_row + 1]
            );
        };
        // No estilo e no lugar do aviso de `trusted_paths`, não na razão de
        // recusa: tom de Aviso, e a linha do campo não ganha `invalid`.
        assert_eq!(*tone, NoteTone::Warning);
        let text = lines.join(" ");
        assert!(text.contains("não foi encontrado"), "{text}");
        // O caminho resolvido contra a pasta do config, não o texto cru.
        let resolved = dir.path().join("nao-existe.png");
        assert!(text.contains(&resolved.display().to_string()), "{text}");
        let Block::Row(row) = &c.blocks[path_row] else {
            unreachable!()
        };
        assert!(row.invalid.is_none(), "a nota não é uma recusa");
    }

    #[test]
    fn the_note_never_blocks_saving() {
        let mut draft = Draft::new(&Config::default());
        let option = crate::settings::catalog::option("background_image").unwrap();
        draft
            .set(
                option,
                EditValue::String("/nao/existe/fundo.png".to_owned()),
            )
            .unwrap();
        // Pendência válida (vira edição), sem recusa.
        assert!(!draft.has_invalid());
        assert_eq!(draft.edits().len(), 1);
    }

    #[test]
    fn an_existing_file_or_an_empty_path_shows_no_note() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        std::fs::write(dir.path().join("fundo.png"), b"x").unwrap();
        assert!(notes(&image_group("fundo.png", Some(&config))).is_empty());
        assert!(notes(&image_group("", Some(&config))).is_empty());
        assert!(notes(&image_group("   ", Some(&config))).is_empty());
    }

    #[test]
    fn the_note_follows_the_draft_on_every_edit() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        std::fs::write(dir.path().join("existe.png"), b"x").unwrap();
        assert_eq!(notes(&image_group("falta.png", Some(&config))).len(), 1);
        assert!(notes(&image_group("existe.png", Some(&config))).is_empty());
        assert_eq!(notes(&image_group("falta.png", Some(&config))).len(), 1);
    }

    #[test]
    fn the_note_is_composed_by_the_catalog_in_every_language() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        for locale in ["en_US", "pt_BR", "es_ES", "fr_FR", "de_DE"] {
            let mut draft = Draft::new(&Config::default());
            draft
                .set(
                    crate::settings::catalog::option("background_image").unwrap(),
                    EditValue::String("x.png".to_owned()),
                )
                .unwrap();
            let c = build(
                key(Group::Terminal),
                &draft,
                &ViewExtras {
                    config_path: Some(&config),
                    ..ViewExtras::default()
                },
                &test_support::catalog(locale),
                &metrics(),
                &mut TextMeasurer::new(),
            );
            let text = notes(&c).into_iter().next().expect(locale).0;
            assert!(!text.contains("settings.option"), "{locale}: {text}");
            assert!(text.contains("x.png"), "{locale}: {text}");
        }
    }

    // ---- imagem de fundo da janela (RF-18.23, RF-18.24)

    fn window_image_appearance(path: &str, config_path: Option<&std::path::Path>) -> Content {
        let mut draft = Draft::new(&Config::default());
        draft
            .set(
                crate::settings::catalog::option("window_background_image").unwrap(),
                EditValue::String(path.to_owned()),
            )
            .unwrap();
        build(
            key(Group::Appearance),
            &draft,
            &ViewExtras {
                config_path,
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    #[test]
    fn the_three_window_image_rows_come_after_the_window_opacity_row() {
        let c = content(Group::Appearance, &Config::default());
        let ids: Vec<_> = rows(&c).iter().filter_map(|row| row.option).collect();
        let at = ids.iter().position(|id| *id == "window_opacity").unwrap();
        assert_eq!(
            &ids[at..at + 4],
            [
                "window_opacity",
                "window_background_image",
                "window_background_image_mode",
                "window_background_image_opacity"
            ]
        );
        let mode = rows(&c)
            .into_iter()
            .find(|row| row.option == Some("window_background_image_mode"))
            .unwrap();
        let ControlView::Segmented { labels, .. } = &mode.control else {
            panic!("modo deveria ser segmentado: {:?}", mode.control);
        };
        assert_eq!(labels, &["Esticar", "Ladrilho", "Centralizar"]);
    }

    // ---- acrílico: linha indisponível por dependência (ADR-0068 §10) --------

    fn appearance_of(draft: &Draft) -> Content {
        draft_content(Group::Appearance, draft)
    }

    fn acrylic_file(opacity: f64, image: &str) -> Config {
        let mut config = Config::default();
        config.appearance.window.opacity = opacity;
        config.appearance.window.background_image.path = image.to_owned();
        config
    }

    #[test]
    fn the_acrylic_rows_come_after_the_three_window_image_rows() {
        let c = appearance_of(&Draft::new(&Config::default()));
        let ids: Vec<_> = rows(&c).iter().filter_map(|row| row.option).collect();
        let at = ids
            .iter()
            .position(|id| *id == "window_background_image_opacity")
            .unwrap();
        assert_eq!(
            &ids[at..at + 3],
            [
                "window_background_image_opacity",
                "acrylic_enabled",
                "acrylic_blur"
            ]
        );
        let toggle = row_of(&c, "acrylic_enabled");
        assert_eq!(toggle.name, "Efeito acrílico");
        assert!(matches!(toggle.control, ControlView::Toggle { on: false }));
        let blur = row_of(&c, "acrylic_blur");
        let ControlView::Field {
            text,
            right_aligned,
            ..
        } = &blur.control
        else {
            panic!("o desfoque é um campo numérico: {:?}", blur.control);
        };
        assert_eq!(text, "24");
        assert!(right_aligned);
    }

    /// RF-19.19: as duas linhas, com a nota do motivo; a opacidade vence.
    #[test]
    fn without_the_conditions_both_acrylic_rows_carry_the_reason_note() {
        for (opacity, image, note) in [
            (0.9, "fundo.png", "Exige a opacidade da janela em 100%"),
            (1.0, "", "Exige uma imagem de fundo da janela"),
            (0.9, "", "Exige a opacidade da janela em 100%"),
        ] {
            let c = appearance_of(&Draft::new(&acrylic_file(opacity, image)));
            for id in ["acrylic_enabled", "acrylic_blur"] {
                let row = row_of(&c, id);
                assert_eq!(row.unavailable.as_deref(), Some(note), "{id}");
                assert!(!row.can_reset, "{id} sem Restaurar padrão");
            }
        }
    }

    #[test]
    fn with_both_conditions_the_acrylic_rows_are_available() {
        let c = appearance_of(&Draft::new(&acrylic_file(1.0, "fundo.png")));
        for id in ["acrylic_enabled", "acrylic_blur"] {
            assert!(row_of(&c, id).unavailable.is_none(), "{id}");
        }
        // E nenhuma outra linha do grupo ganha nota.
        assert!(
            rows(&c)
                .iter()
                .filter(|row| !matches!(row.option, Some("acrylic_enabled" | "acrylic_blur")))
                .all(|row| row.unavailable.is_none())
        );
    }

    /// RF-19.20: a nota segue a opacidade **pendente**, sem salvar.
    #[test]
    fn the_note_follows_the_pending_window_opacity() {
        let opacity = super::super::catalog::option("window_opacity").unwrap();
        let mut draft = Draft::new(&acrylic_file(1.0, "fundo.png"));
        assert!(
            row_of(&appearance_of(&draft), "acrylic_blur")
                .unavailable
                .is_none()
        );
        draft.set(opacity, EditValue::Float(0.9)).unwrap();
        let c = appearance_of(&draft);
        assert!(row_of(&c, "acrylic_enabled").unavailable.is_some());
        assert!(row_of(&c, "acrylic_blur").unavailable.is_some());
        draft.set(opacity, EditValue::Float(1.0)).unwrap();
        let c = appearance_of(&draft);
        assert!(row_of(&c, "acrylic_enabled").unavailable.is_none());
        assert!(row_of(&c, "acrylic_blur").unavailable.is_none());
    }

    /// A nota abre uma linha de razão na geometria: a linha fica mais alta que
    /// a mesma linha disponível, sem que o resto do painel se sobreponha.
    #[test]
    fn the_note_takes_the_reason_line_of_the_row_geometry() {
        let height_of = |config: &Config| {
            let c = appearance_of(&Draft::new(config));
            let index = c
                .blocks
                .iter()
                .position(
                    |block| matches!(block, Block::Row(row) if row.option == Some("acrylic_blur")),
                )
                .unwrap();
            let super::layout::BlockGeometry::Row(geometry) = &c.geometry.blocks[index] else {
                panic!("sem geometria de linha");
            };
            geometry.rect.height
        };
        assert!(
            height_of(&acrylic_file(0.9, "fundo.png")) > height_of(&acrylic_file(1.0, "fundo.png"))
        );
    }

    /// RF-19.21: uma pendência já feita sobrevive a a linha esmaecer -- a linha
    /// segue com o ponto de pendente e o valor editado, só sem Restaurar.
    #[test]
    fn a_pending_edit_stays_visible_on_a_row_that_became_unavailable() {
        let catalog = super::super::catalog::option;
        let mut draft = Draft::new(&acrylic_file(1.0, "fundo.png"));
        draft
            .set(catalog("acrylic_blur").unwrap(), EditValue::Integer(8))
            .unwrap();
        draft
            .set(catalog("window_opacity").unwrap(), EditValue::Float(0.9))
            .unwrap();
        let c = appearance_of(&draft);
        let blur = row_of(&c, "acrylic_blur");
        assert!(blur.unavailable.is_some());
        assert!(blur.pending, "o ponto de pendente continua");
        assert!(!blur.can_reset);
        let ControlView::Field { text, .. } = &blur.control else {
            panic!()
        };
        assert_eq!(text, "8");
    }

    #[test]
    fn the_note_is_cut_to_the_row_budget_like_the_description() {
        let mut narrow = metrics();
        narrow.panel_padding = 8.0;
        let c = build(
            ContentKey {
                group: Group::Appearance,
                panel_width_bits: 360.0_f32.to_bits(),
                generation: 0,
            },
            &Draft::new(&acrylic_file(0.9, "fundo.png")),
            &ViewExtras::default(),
            &test_support::pt_br(),
            &narrow,
            &mut TextMeasurer::new(),
        );
        let note = row_of(&c, "acrylic_blur").unavailable.clone().unwrap();
        assert!(!note.is_empty());
    }

    #[test]
    fn a_missing_window_image_shows_the_window_note_under_its_own_field_only() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        let c = window_image_appearance("nao-existe.png", Some(&config));
        let path_row = c
            .blocks
            .iter()
            .position(|block| {
                matches!(block, Block::Row(row) if row.option == Some("window_background_image"))
            })
            .unwrap();
        let Block::Note { lines, tone } = &c.blocks[path_row + 1] else {
            panic!(
                "a nota vem logo abaixo do campo: {:?}",
                c.blocks[path_row + 1]
            );
        };
        assert_eq!(*tone, NoteTone::Warning);
        let text = lines.join(" ");
        // A frase é a da janela, não a do terminal.
        assert!(text.contains("a janela fica sem imagem"), "{text}");
        assert!(text.contains(&dir.path().join("nao-existe.png").display().to_string()));
        assert_eq!(notes(&c).len(), 1);
        // O campo do terminal não ganha nota por causa do da janela.
        assert!(notes(&image_group("", Some(&config))).is_empty());
    }

    #[test]
    fn an_existing_or_empty_window_image_shows_no_note() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        std::fs::write(dir.path().join("fundo.png"), b"x").unwrap();
        assert!(notes(&window_image_appearance("fundo.png", Some(&config))).is_empty());
        assert!(notes(&window_image_appearance("", Some(&config))).is_empty());
    }

    #[test]
    fn the_window_note_is_composed_by_the_catalog_in_every_language() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("porecatu.toml");
        for locale in ["en_US", "pt_BR", "es_ES", "fr_FR", "de_DE"] {
            let mut draft = Draft::new(&Config::default());
            draft
                .set(
                    crate::settings::catalog::option("window_background_image").unwrap(),
                    EditValue::String("x.png".to_owned()),
                )
                .unwrap();
            let c = build(
                key(Group::Appearance),
                &draft,
                &ViewExtras {
                    config_path: Some(&config),
                    ..ViewExtras::default()
                },
                &test_support::catalog(locale),
                &metrics(),
                &mut TextMeasurer::new(),
            );
            let text = notes(&c).into_iter().next().expect(locale).0;
            assert!(!text.contains("settings.option"), "{locale}: {text}");
            assert!(text.contains("x.png"), "{locale}: {text}");
        }
    }

    #[test]
    fn wrapping_breaks_between_words_and_never_loses_one() {
        let mut measurer = TextMeasurer::new();
        let text = "um dois tres quatro cinco seis sete oito nove dez";
        let lines = wrap(text, 11.0, 90.0, &mut measurer);
        assert!(lines.len() > 1);
        assert_eq!(lines.join(" "), text);
        for line in &lines {
            let words = line.split(' ').count();
            assert!(
                words == 1 || measurer.measure_width(line, BODY_FONT, 11.0) <= 90.0,
                "{line}"
            );
        }
        // Uma palavra mais larga que a linha fica inteira, sozinha.
        let lines = wrap("pneumoultramicroscopico fim", 11.0, 20.0, &mut measurer);
        assert_eq!(lines[0], "pneumoultramicroscopico");
        // Texto vazio não gera linha.
        assert!(wrap("", 11.0, 90.0, &mut measurer).is_empty());
    }

    // ---- grupo Atalhos

    use crate::keymap::Platform;
    use crate::settings::shortcuts::{Capturing, Conflict};

    fn shortcut_content(state: &Shortcuts, filter: &str, capturing: Option<&Capturing>) -> Content {
        build(
            key(Group::Shortcuts),
            &Draft::new(&Config::default()),
            &ViewExtras {
                shortcuts: Some(&ShortcutsView {
                    state,
                    filter,
                    capturing,
                }),
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    fn windows() -> Shortcuts {
        Shortcuts::new(&Config::default(), Platform::Windows)
    }

    fn row_for(content: &Content, action: Action) -> &RowView {
        rows(content)
            .into_iter()
            .find(|row| row.action == Some(action))
            .unwrap_or_else(|| panic!("{action}"))
    }

    fn chip_texts(row: &RowView) -> Vec<(String, ChipTone)> {
        let ControlView::Chips { chips } = &row.control else {
            panic!("{:?}", row.control)
        };
        chips.iter().map(|c| (c.text.clone(), c.tone)).collect()
    }

    #[test]
    fn the_shortcuts_group_starts_with_the_filter_then_a_header_per_domain() {
        let c = shortcut_content(&windows(), "", None);
        assert!(matches!(&c.blocks[0], Block::Filter { text, .. } if text.is_empty()));
        let Block::Filter { placeholder, .. } = &c.blocks[0] else {
            unreachable!()
        };
        assert_eq!(placeholder, "Filtrar por nome ou tecla…");
        let headers: Vec<&str> = c
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Section(label) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(headers.len(), crate::settings::actions::Domain::ALL.len());
        assert_eq!(headers[0], "Abas");
        // O filtro e as linhas são paradas do `Tab`.
        let stops = c.row_indices();
        assert_eq!(stops[0], 0);
        assert_eq!(stops.len(), 1 + rows(&c).len());
    }

    #[test]
    fn a_row_shows_the_name_and_the_effective_chips_or_no_shortcut() {
        let c = shortcut_content(&windows(), "", None);
        let tab_new = row_for(&c, Action::TabNew);
        assert_eq!(tab_new.name, "Nova aba");
        assert_eq!(
            chip_texts(tab_new),
            [("Ctrl+Shift+T".to_owned(), ChipTone::Normal)]
        );
        let none = row_for(&c, Action::GroupNewTab);
        assert_eq!(
            chip_texts(none),
            [("Nenhum atalho".to_owned(), ChipTone::Muted)]
        );
        assert!(!tab_new.pending && !tab_new.can_reset);
        assert!(tab_new.notice.is_none() && tab_new.invalid.is_none());
    }

    #[test]
    fn the_filter_leaves_only_the_matching_rows_and_their_headers() {
        let c = shortcut_content(&windows(), "ir para a aba 3", None);
        let actions: Vec<Option<Action>> = rows(&c).iter().map(|r| r.action).collect();
        assert_eq!(actions, [Some(Action::TabGoto(3))]);
        let headers = c
            .blocks
            .iter()
            .filter(|block| matches!(block, Block::Section(_)))
            .count();
        assert_eq!(headers, 1);
        let Block::Filter { text, .. } = &c.blocks[0] else {
            panic!()
        };
        assert_eq!(text, "ir para a aba 3");
    }

    #[test]
    fn a_changed_row_is_pending_and_can_be_restored() {
        let mut state = windows();
        let chord = |t: &str| Chord::parse(t).unwrap();
        state.bind(
            Action::TabNew,
            Some(chord("ctrl+shift+t")),
            chord("ctrl+shift+j"),
        );
        let c = shortcut_content(&state, "", None);
        let row = row_for(&c, Action::TabNew);
        assert!(row.pending && row.can_reset);
        assert_eq!(
            chip_texts(row),
            [("Ctrl+Shift+J".to_owned(), ChipTone::Normal)]
        );
    }

    #[test]
    fn the_capturing_row_shows_the_capture_chip_in_place_of_the_replaced_one() {
        let state = windows();
        let chord = Chord::parse("ctrl+shift+t").unwrap();
        let capturing = Capturing {
            action: Action::TabNew,
            replacing: Some(chord),
            frozen: vec![chord],
            conflict: None,
        };
        let c = shortcut_content(&state, "", Some(&capturing));
        assert_eq!(
            chip_texts(row_for(&c, Action::TabNew)),
            [(
                "Pressione a combinação de teclas…".to_owned(),
                ChipTone::Capturing
            )]
        );
        // As outras linhas seguem como estavam.
        assert_eq!(
            chip_texts(row_for(&c, Action::TabClose))[0].1,
            ChipTone::Normal
        );
    }

    #[test]
    fn adding_a_shortcut_to_an_action_without_one_replaces_the_no_shortcut_chip() {
        let state = windows();
        let capturing = Capturing {
            action: Action::GroupNewTab,
            replacing: None,
            frozen: vec![],
            conflict: None,
        };
        let c = shortcut_content(&state, "", Some(&capturing));
        assert_eq!(
            chip_texts(row_for(&c, Action::GroupNewTab)),
            [(
                "Pressione a combinação de teclas…".to_owned(),
                ChipTone::Capturing
            )]
        );
        // Com um atalho já, o chip em captura vem depois dele.
        let chord = Chord::parse("ctrl+shift+t").unwrap();
        let capturing = Capturing {
            action: Action::TabNew,
            replacing: None,
            frozen: vec![chord],
            conflict: None,
        };
        let c = shortcut_content(&state, "", Some(&capturing));
        let chips = chip_texts(row_for(&c, Action::TabNew));
        assert_eq!(chips.len(), 2);
        assert_eq!(chips[1].1, ChipTone::Capturing);
    }

    #[test]
    fn a_conflict_names_the_other_action_and_offers_replace_and_cancel() {
        let state = windows();
        let chord = Chord::parse("ctrl+shift+r").unwrap();
        let capturing = Capturing {
            action: Action::SearchOpen,
            replacing: Some(Chord::parse("ctrl+shift+f").unwrap()),
            frozen: vec![Chord::parse("ctrl+shift+f").unwrap()],
            conflict: Some(Conflict {
                chord,
                other: Action::TabRename,
            }),
        };
        let c = shortcut_content(&state, "", Some(&capturing));
        let row = row_for(&c, Action::SearchOpen);
        assert_eq!(row.notice.as_deref(), Some("Já em uso por Renomear aba."));
        let ControlView::Segmented {
            labels, selected, ..
        } = &row.control
        else {
            panic!("{:?}", row.control)
        };
        assert_eq!(labels, &["Substituir", "Cancelar"]);
        assert_eq!(*selected, usize::MAX, "nenhum dos dois é o escolhido");
    }

    #[test]
    fn a_reserved_key_adds_the_terminal_notice_and_a_clean_row_has_none() {
        let mut state = windows();
        state.bind(
            Action::SearchOpen,
            Some(Chord::parse("ctrl+shift+f").unwrap()),
            Chord::parse("ctrl+r").unwrap(),
        );
        let c = shortcut_content(&state, "", None);
        assert_eq!(
            row_for(&c, Action::SearchOpen).notice.as_deref(),
            Some("O terminal deixa de receber Ctrl+R.")
        );
        assert!(row_for(&c, Action::TabNew).notice.is_none());
    }

    #[test]
    fn a_reload_during_the_capture_does_not_change_the_capturing_row() {
        let mut state = windows();
        let chord = Chord::parse("ctrl+shift+t").unwrap();
        let capturing = Capturing {
            action: Action::TabNew,
            replacing: Some(chord),
            frozen: vec![chord],
            conflict: None,
        };
        // O arquivo passa a dar outra tecla a `tab.new`.
        let reloaded = porecatu_config::parse(
            "[keybindings.windows]\n\"ctrl+shift+t\" = \"none\"\n\"ctrl+shift+j\" = \"tab.new\"\n",
        )
        .unwrap()
        .0;
        state.rebase(&reloaded);
        let c = shortcut_content(&state, "", Some(&capturing));
        // A linha em captura ainda tem o chip em captura no lugar de antes...
        assert_eq!(
            chip_texts(row_for(&c, Action::TabNew)),
            [(
                "Pressione a combinação de teclas…".to_owned(),
                ChipTone::Capturing
            )]
        );
        // ...e a de fora da captura já mostra o arquivo novo.
        let c = shortcut_content(&state, "", None);
        assert_eq!(
            chip_texts(row_for(&c, Action::TabNew)),
            [("Ctrl+Shift+J".to_owned(), ChipTone::Normal)]
        );
    }

    #[test]
    fn a_chip_click_finds_the_chip_under_the_point() {
        let m = metrics();
        let chips = ControlView::Chips {
            chips: vec![
                ChipView {
                    text: "Ctrl+A".to_owned(),
                    width: 50.0,
                    tone: ChipTone::Normal,
                },
                ChipView {
                    text: "Ctrl+B".to_owned(),
                    width: 50.0,
                    tone: ChipTone::Normal,
                },
            ],
        };
        let (width, height) = chips.size(&m);
        assert_eq!(width, 50.0 + m.list_gap + 50.0);
        let rect = Rect {
            x: 10.0,
            y: 10.0,
            width,
            height,
        };
        assert_eq!(
            chips.part_at(rect, &m, (20.0, 15.0)),
            Some(ControlPart::Chip(0))
        );
        assert_eq!(
            chips.part_at(rect, &m, (10.0 + 50.0 + m.list_gap + 5.0, 15.0)),
            Some(ControlPart::Chip(1))
        );
        assert_eq!(chips.part_at(rect, &m, (10.0 + 50.0 + 2.0, 15.0)), None);
    }

    #[test]
    fn the_shortcuts_group_without_a_view_is_empty_like_before() {
        let c = content(Group::Shortcuts, &Config::default());
        assert!(rows(&c).is_empty());
    }

    // ---- faixa

    fn banner_content(banner: &Banner) -> Content {
        build(
            key(Group::General),
            &Draft::new(&Config::default()),
            &ViewExtras {
                banner: Some(banner),
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        )
    }

    #[test]
    fn no_banner_means_no_banner_view() {
        assert!(content(Group::General, &Config::default()).banner.is_none());
    }

    #[test]
    fn the_conflict_banner_is_a_warning_with_reload_and_keep() {
        let c = banner_content(&Banner::Conflict);
        let banner = c.banner.expect("a faixa");
        assert!(!banner.error, "conflito é aviso, não erro");
        assert_eq!(banner.title, "O arquivo mudou fora daqui.");
        assert!(banner.body.is_none());
        let buttons: Vec<(BannerButton, &str)> = banner
            .buttons
            .iter()
            .map(|b| (b.button, b.label.as_str()))
            .collect();
        assert_eq!(
            buttons,
            [
                (BannerButton::Reload, "Recarregar"),
                (BannerButton::Keep, "Manter minhas alterações")
            ]
        );
        // Larguras medidas como as do diálogo: texto + `padding: 0 12`.
        assert!(banner.buttons.iter().all(|b| b.width > 24.0));
    }

    #[test]
    fn the_invalid_banner_is_an_error_with_the_position_and_the_open_file_button() {
        let error = porecatu_config::parse("[terminal.font\nsize = 14.0\n").unwrap_err();
        let c = banner_content(&Banner::Invalid(error));
        let banner = c.banner.expect("a faixa");
        assert!(banner.error);
        assert!(
            banner
                .title
                .starts_with("O arquivo de configuração é inválido")
        );
        let body = banner.body.expect("o erro");
        assert!(body.starts_with("linha 1, coluna"), "{body}");
        assert_eq!(banner.buttons.len(), 1);
        assert_eq!(banner.buttons[0].button, BannerButton::OpenFile);
        assert_eq!(banner.buttons[0].label, "Abrir arquivo no editor");
    }

    #[test]
    fn a_long_banner_text_is_cut_to_what_fits_before_the_buttons() {
        // Painel estreito: o texto não cabe inteiro e termina em reticências.
        let narrow = ContentKey {
            panel_width_bits: 560.0_f32.to_bits(),
            ..key(Group::General)
        };
        let error = porecatu_config::parse("[terminal.font\nsize = 14.0\n").unwrap_err();
        let c = build(
            narrow,
            &Draft::new(&Config::default()),
            &ViewExtras {
                banner: Some(&Banner::Invalid(error)),
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &metrics(),
            &mut TextMeasurer::new(),
        );
        let banner = c.banner.unwrap();
        assert!(banner.title.ends_with('…'), "{}", banner.title);
    }
}

/// ADR-0108 §1: o grupo "Acesso remoto" -- as duas opções da seção CONEXÃO, e
/// depois o token (campo mascarado), o botão de apagar o guardado e o estado.
#[cfg(test)]
mod remote_group_tests {
    use porecatu_config::Config;
    use porecatu_remote::RelayFailure;

    use super::*;
    use crate::messages::test_support;
    use crate::remote::RemoteStatus;
    use crate::settings::remote_access::{RemoteToken, TokenNote};

    fn build_remote(draft: &Draft, status: RemoteStatus, token: &RemoteToken) -> Content {
        build_remote_with(draft, status, token, None, &[])
    }

    fn build_remote_with(
        draft: &Draft,
        status: RemoteStatus,
        token: &RemoteToken,
        qr: Option<crate::settings::remote_access::QrView<'_>>,
        devices: &[crate::settings::remote_pairing::DeviceRow],
    ) -> Content {
        let view = RemoteAccessView {
            status,
            token: token.view(),
            qr,
            devices,
        };
        build(
            ContentKey {
                group: Group::RemoteAccess,
                panel_width_bits: 700.0_f32.to_bits(),
                generation: 0,
            },
            draft,
            &ViewExtras {
                remote: Some(&view),
                ..ViewExtras::default()
            },
            &test_support::pt_br(),
            &Metrics::from_config(&Config::default(), 52.0),
            &mut TextMeasurer::new(),
        )
    }

    fn rows_of(content: &Content) -> Vec<&RowView> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row) => Some(&**row),
                _ => None,
            })
            .collect()
    }

    fn token_with_vault(present: Result<bool, porecatu_remote::VaultError>) -> RemoteToken {
        let mut token = RemoteToken::new();
        token.set_presence(present);
        token
    }

    #[test]
    fn the_group_lists_the_two_options_then_the_token() {
        let content = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Off,
            &token_with_vault(Ok(false)),
        );
        // The title of the group, and CONEXÃO first (the sections that follow it
        // are PAREAR and APARELHOS, tested below).
        assert_eq!(content.title, "Acesso remoto");
        let sections: Vec<_> = content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Section(label) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(sections.first(), Some(&"CONEXÃO"));
        let rows = rows_of(&content);
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).take(3).collect();
        // No row of its own for the state or for deleting the token: they are
        // the indicator and the trash beside the address and the token.
        assert_eq!(
            names,
            ["Acesso remoto", "Endereço do relay", "Token do relay"]
        );
        assert_eq!(rows[0].option, Some("remote_enabled"));
        assert_eq!(rows[1].option, Some("relay_url"));
        assert_eq!(rows[2].remote, Some(RemoteTarget::Token));
        assert!(rows[3].remote != Some(RemoteTarget::Token));
        assert!(rows[0].accessory.is_none());
        assert!(matches!(rows[0].control, ControlView::Toggle { on: false }));
        assert!(matches!(rows[1].control, ControlView::Field { .. }));
        assert!(matches!(
            rows[2].control,
            ControlView::Secret { filled: 0, .. }
        ));
    }

    #[test]
    fn the_relay_address_carries_the_state_indicator_in_the_tone_of_the_state() {
        for (status, text, tone) in [
            (RemoteStatus::Off, "Desligado", StatusTone::Off),
            (
                RemoteStatus::Connecting,
                "Conectando",
                StatusTone::Connecting,
            ),
            (RemoteStatus::Connected, "Conectado", StatusTone::Connected),
            (
                RemoteStatus::Failed(RelayFailure::TokenRejected),
                "Falha: token recusado",
                StatusTone::Failed,
            ),
        ] {
            let content = build_remote(
                &Draft::new(&Config::default()),
                status,
                &token_with_vault(Ok(false)),
            );
            let rows = rows_of(&content);
            let address = rows[1];
            assert_eq!(address.option, Some("relay_url"));
            assert_eq!(
                address.accessory,
                Some(Accessory::Status {
                    tone,
                    text: text.to_owned()
                })
            );
            // The field is still the field of the address, with the dot beside it.
            assert!(matches!(address.control, ControlView::Field { .. }));
        }
        // Only the address has it.
        let content = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Connected,
            &token_with_vault(Ok(false)),
        );
        let with_status = rows_of(&content)
            .into_iter()
            .filter(|row| matches!(row.accessory, Some(Accessory::Status { .. })))
            .count();
        assert_eq!(with_status, 1);
    }

    #[test]
    fn the_token_row_shows_what_the_vault_keeps_and_its_dots_never_its_text() {
        let content = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Off,
            &token_with_vault(Ok(true)),
        );
        let rows = rows_of(&content);
        // A stored token: the note says so, and the trash beside the field is
        // there, not armed.
        assert_eq!(
            rows[2].description_full,
            TokenNote::Stored.text(&test_support::pt_br())
        );
        assert_eq!(
            rows[2].accessory,
            Some(Accessory::TrashToken {
                available: true,
                armed: false
            })
        );
        assert!(!rows[2].pending);

        // Typed (too short): dots, a reason, a pending dot, nothing of the text.
        let mut token = token_with_vault(Ok(true));
        token.paste("segredo-curto");
        let content = build_remote(&Draft::new(&Config::default()), RemoteStatus::Off, &token);
        let rows = rows_of(&content);
        assert!(matches!(
            rows[2].control,
            ControlView::Secret { filled: 13, .. }
        ));
        assert!(rows[2].pending);
        assert_eq!(
            rows[2].invalid.as_deref(),
            Some("O token tem de ter ao menos 32 caracteres.")
        );
        assert!(!format!("{:?}", rows[2]).contains("segredo-curto"));
    }

    #[test]
    fn asking_to_delete_arms_the_trash_and_pends_the_row() {
        let mut token = token_with_vault(Ok(true));
        assert!(token.toggle_delete());
        let content = build_remote(&Draft::new(&Config::default()), RemoteStatus::Off, &token);
        let rows = rows_of(&content);
        assert_eq!(
            rows[2].accessory,
            Some(Accessory::TrashToken {
                available: true,
                armed: true
            })
        );
        assert!(rows[2].pending);
        assert_eq!(
            rows[2].description_full,
            TokenNote::WillDelete.text(&test_support::pt_br())
        );
    }

    #[test]
    fn without_a_vault_the_token_row_is_dimmed_with_the_reason_and_has_no_delete() {
        let content = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Off,
            &token_with_vault(Err(porecatu_remote::VaultError::Unavailable)),
        );
        let rows = rows_of(&content);
        // No trash without a stored token -- but its place stays, so the field
        // lines up with the one of the address.
        assert_eq!(
            rows[2].accessory,
            Some(Accessory::TrashToken {
                available: false,
                armed: false
            })
        );
        assert_eq!(rows[2].remote, Some(RemoteTarget::Token));
        // The note is fitted to the width left beside the text field, and with
        // the system UI font (ADR-0084) that width depends on the platform: on
        // Linux it is cut. What matters is the note being the reason, whole or
        // as a prefix of it ending in "…".
        let full = "Cofre do sistema indisponível: o acesso remoto não liga sem ele.";
        let note = rows[2].unavailable.as_deref().expect("the reason note");
        if note != full {
            assert!(note.ends_with('…'), "{note:?}");
            let kept = note.trim_end_matches('…').trim_end();
            assert!(!kept.is_empty() && full.starts_with(kept), "{note:?}");
        }
        assert!(rows[2].description_full.is_empty());
    }

    #[test]
    fn a_relay_address_that_is_not_wss_is_refused_with_its_reason_and_empty_is_fine() {
        let mut draft = Draft::new(&Config::default());
        let option = crate::settings::catalog::option("relay_url").unwrap();
        let token = token_with_vault(Ok(false));

        assert!(draft.set_raw(option, "ws://relay.example.com").is_err());
        let content = build_remote(&draft, RemoteStatus::Off, &token);
        let rows = rows_of(&content);
        assert_eq!(
            rows[1].invalid.as_deref(),
            Some("Use um endereço wss:// (ws:// só em localhost).")
        );
        assert!(draft.has_invalid());

        draft.set_raw(option, "wss://relay.example.com").unwrap();
        assert!(!draft.has_invalid());
        assert!(draft.set_raw(option, "ws://localhost:8080").is_ok());
        // Empty is "not configured": valid, and it is the default.
        assert!(draft.set_raw(option, "").is_ok());
        assert!(!draft.has_invalid());
    }

    #[test]
    fn the_toggle_and_the_address_are_pending_options_written_by_the_save() {
        let mut draft = Draft::new(&Config::default());
        let enabled = crate::settings::catalog::option("remote_enabled").unwrap();
        let url = crate::settings::catalog::option("relay_url").unwrap();
        draft.set(enabled, EditValue::Bool(true)).unwrap();
        draft.set_raw(url, "wss://relay.example.com").unwrap();
        assert_eq!(draft.pending_in_group(Group::RemoteAccess), 2);
        let edits = draft.edits();
        assert_eq!(edits.len(), 2);
        let content = build_remote(&draft, RemoteStatus::Off, &token_with_vault(Ok(false)));
        let rows = rows_of(&content);
        assert!(rows[0].pending && rows[1].pending);
        assert!(matches!(rows[0].control, ControlView::Toggle { on: true }));
    }

    // ---- PAREAR UM APARELHO e APARELHOS PAREADOS (ADR-0108 §1, §2)

    use crate::settings::layout::BlockGeometry;
    use crate::settings::remote_access::QrView;
    use crate::settings::remote_pairing::DeviceRow;

    fn device(name: &str, connected: bool) -> DeviceRow {
        DeviceRow {
            key: [name.len() as u8; 32],
            name: name.to_owned(),
            platform: porecatu_remote::DevicePlatform::Android,
            paired_at: "2026-11-15T14:03:00Z".to_owned(),
            last_seen: None,
            connected,
        }
    }

    fn sections(content: &Content) -> Vec<&str> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Section(label) => Some(label.as_str()),
                _ => None,
            })
            .collect()
    }

    fn row_with(content: &Content, target: RemoteTarget) -> Option<&RowView> {
        rows_of(content)
            .into_iter()
            .find(|row| row.remote == Some(target))
    }

    fn notes(content: &Content) -> Vec<String> {
        content
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Note { lines, .. } => Some(lines.join(" ")),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_group_has_the_three_sections_in_order() {
        let content = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Off,
            &token_with_vault(Ok(false)),
        );
        assert_eq!(
            sections(&content),
            ["CONEXÃO", "PAREAR UM APARELHO", "APARELHOS PAREADOS"]
        );
    }

    #[test]
    fn the_qr_button_is_faded_with_its_reason_until_the_relay_is_connected() {
        for status in [
            RemoteStatus::Off,
            RemoteStatus::Connecting,
            RemoteStatus::Failed(RelayFailure::Unreachable),
        ] {
            let content = build_remote(
                &Draft::new(&Config::default()),
                status,
                &token_with_vault(Ok(true)),
            );
            let row = row_with(&content, RemoteTarget::Pair).expect("never absent");
            assert!(
                row.unavailable
                    .as_deref()
                    .is_some_and(|note| note.contains("relay")),
                "{status:?}: {:?}",
                row.unavailable
            );
            let ControlView::Segmented { labels, .. } = &row.control else {
                panic!("a button");
            };
            assert_eq!(labels, &["Mostrar QR code"]);
        }
        let content = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Connected,
            &token_with_vault(Ok(true)),
        );
        let row = row_with(&content, RemoteTarget::Pair).unwrap();
        assert_eq!(row.unavailable, None);
        assert!(row_with(&content, RemoteTarget::Qr).is_none());
    }

    #[test]
    fn with_the_qr_in_view_the_button_becomes_cancel_and_the_qr_row_follows() {
        let matrix = crate::remote::qr::qr_matrix("porecatu://pair?x=1").unwrap();
        let content = build_remote_with(
            &Draft::new(&Config::default()),
            RemoteStatus::Connected,
            &token_with_vault(Ok(true)),
            Some(QrView {
                matrix: &matrix,
                secs: 272,
            }),
            &[],
        );
        let pair = row_with(&content, RemoteTarget::Pair).unwrap();
        let ControlView::Segmented { labels, .. } = &pair.control else {
            panic!("a button");
        };
        assert_eq!(labels, &["Cancelar"]);
        assert_eq!(pair.unavailable, None);

        let qr = row_with(&content, RemoteTarget::Qr).expect("the qr row");
        assert_eq!(qr.description, "Expira em 4:32");
        let ControlView::Qr { matrix: shown } = &qr.control else {
            panic!("the qr");
        };
        assert_eq!(shown, &matrix);
        // The side is `[appearance.remote] qr_size`, never a number of its own.
        let m = Metrics::from_config(&Config::default(), 52.0);
        assert_eq!(qr.control.size(&m), (m.qr_size, m.qr_size));
        assert_eq!(m.qr_size, 208.0);
        // Below the button row.
        let order: Vec<_> = rows_of(&content).iter().filter_map(|r| r.remote).collect();
        let at = |target| order.iter().position(|t| *t == target).unwrap();
        assert!(at(RemoteTarget::Qr) == at(RemoteTarget::Pair) + 1);
        // The link, which carries the token, is nowhere in the content.
        assert!(
            !format!("{content_blocks:?}", content_blocks = content.blocks).contains("porecatu://")
        );
    }

    #[test]
    fn the_qr_row_is_as_tall_as_the_qr() {
        let matrix = crate::remote::qr::qr_matrix("porecatu://pair?x=1").unwrap();
        let content = build_remote_with(
            &Draft::new(&Config::default()),
            RemoteStatus::Connected,
            &token_with_vault(Ok(true)),
            Some(QrView {
                matrix: &matrix,
                secs: 10,
            }),
            &[],
        );
        let m = Metrics::from_config(&Config::default(), 52.0);
        let index = content
            .blocks
            .iter()
            .position(
                |block| matches!(block, Block::Row(row) if row.remote == Some(RemoteTarget::Qr)),
            )
            .unwrap();
        let BlockGeometry::Row(geometry) = &content.geometry.blocks[index] else {
            panic!("a row");
        };
        assert_eq!(geometry.control.width, m.qr_size);
        assert_eq!(geometry.control.height, m.qr_size);
        assert!(geometry.rect.height >= m.qr_size);
    }

    #[test]
    fn the_device_list_says_so_when_empty_and_when_the_host_is_off() {
        let off = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Off,
            &token_with_vault(Ok(true)),
        );
        assert!(
            notes(&off)
                .iter()
                .any(|note| note.contains("Ligue o acesso remoto")),
            "{:?}",
            notes(&off)
        );
        assert!(
            !notes(&off)
                .iter()
                .any(|note| note.contains("Nenhum aparelho"))
        );

        let empty = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Connected,
            &token_with_vault(Ok(true)),
        );
        assert!(
            notes(&empty)
                .iter()
                .any(|note| note == "Nenhum aparelho pareado.")
        );
    }

    #[test]
    fn each_device_is_a_row_with_the_x_and_the_dot_of_the_connected_one() {
        let devices = [device("Pixel", true), device("iPad", false)];
        let content = build_remote_with(
            &Draft::new(&Config::default()),
            RemoteStatus::Connected,
            &token_with_vault(Ok(true)),
            None,
            &devices,
        );
        let rows: Vec<&RowView> = rows_of(&content)
            .into_iter()
            .filter(|row| matches!(row.remote, Some(RemoteTarget::Device(_))))
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].remote, Some(RemoteTarget::Device(0)));
        assert_eq!(rows[0].name, "Pixel");
        assert!(matches!(
            rows[0].control,
            ControlView::Device { connected: true }
        ));
        assert!(matches!(
            rows[1].control,
            ControlView::Device { connected: false }
        ));
        // Platform, paired on, last access: the line under the name.
        assert!(
            rows[0].description.starts_with("Android · pareado em "),
            "{}",
            rows[0].description
        );
        assert!(rows[0].description.ends_with("último acesso nunca"));
        // Not a pending edit: the dot is the connected one.
        assert!(!rows[0].pending);
        // No empty-list note beside real rows.
        assert!(
            !notes(&content)
                .iter()
                .any(|note| note.contains("Nenhum aparelho"))
        );
    }

    #[test]
    fn only_the_x_of_a_device_is_a_part_and_it_revokes() {
        let m = Metrics::from_config(&Config::default(), 52.0);
        let control = ControlView::Device { connected: false };
        let (width, height) = control.size(&m);
        let rect = Rect {
            x: 400.0,
            y: 100.0,
            width,
            height,
        };
        let remove = layout::device_remove_button(rect, &m);
        let center = (
            remove.x + remove.width / 2.0,
            remove.y + remove.height / 2.0,
        );
        assert_eq!(
            control.part_at(rect, &m, center),
            Some(ControlPart::ListRemove(0))
        );
        assert_eq!(control.part_at(rect, &m, (rect.x - 10.0, center.1)), None);
    }

    #[test]
    fn the_gestures_on_the_host_are_immediate_and_the_token_rows_are_not() {
        for target in [
            RemoteTarget::Pair,
            RemoteTarget::Qr,
            RemoteTarget::Device(0),
            RemoteTarget::Recreate,
        ] {
            assert!(target.is_immediate(), "{target:?}");
        }
        // The token (and the trash beside it) is a pending edit saved with the file.
        assert!(!RemoteTarget::Token.is_immediate());
    }

    #[test]
    fn recreating_the_identity_needs_a_host_and_comes_after_the_list() {
        let off = build_remote(
            &Draft::new(&Config::default()),
            RemoteStatus::Off,
            &token_with_vault(Ok(true)),
        );
        let row = row_with(&off, RemoteTarget::Recreate).expect("never absent");
        assert!(row.unavailable.is_some());

        let devices = [device("Pixel", false)];
        let on = build_remote_with(
            &Draft::new(&Config::default()),
            RemoteStatus::Connecting,
            &token_with_vault(Ok(true)),
            None,
            &devices,
        );
        let row = row_with(&on, RemoteTarget::Recreate).unwrap();
        assert_eq!(row.unavailable, None);
        assert!(matches!(
            &row.control,
            ControlView::Danger { label, .. } if label == "Recriar identidade"
        ));
        let order: Vec<_> = rows_of(&on).iter().filter_map(|r| r.remote).collect();
        assert_eq!(order.last(), Some(&RemoteTarget::Recreate));
    }
}
