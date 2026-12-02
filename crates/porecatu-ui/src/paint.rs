// SPDX-License-Identifier: GPL-3.0-or-later

//! Traduz snapshot + paleta em primitivas de desenho (docs/arquitetura.md
//! seção 5) -- é aqui, não em `porecatu-render`, que "célula" e "grade"
//! deixam de existir e viram quad/run de texto.
//!
//! Um `TextRun` por trecho contíguo de mesma cor/peso numa linha, deixado
//! para o `glyphon`/`cosmic-text` posicionar internamente -- **enquanto
//! todo caractere do trecho avançar uma célula**, que é o que a face mono
//! garante para o que ela cobre.
//!
//! O que ela não cobre vem por fallback do sistema (ADR-0016), e aí o
//! avanço é o da fonte de fallback: 1.26 célula num braille, 2.29 num
//! triângulo geométrico. Num run compartilhado isso empurra todo o resto
//! da linha para a direita -- os gráficos de braille do `btop` saem
//! escorrendo. Então o trecho **quebra** nesses caracteres: cada um vira
//! um `TextRun` próprio, ancorado na célula dele e reduzido para caber
//! nela. É o "posicionar cada glyph manualmente pela grade" que estava
//! anotado aqui como pendente até virar visível na prática.
//!
//! O encaixe é pela **tinta** do glyph, não pelo avanço (`place_fallback`),
//! e um símbolo de uma célula seguido de célula vazia pode usar as duas --
//! senão o `⚠` da Segoe UI Emoji saía a 44% e o `⏵` da Segoe UI Symbol
//! quase sumia. A posição é contínua na tinta: o que sai da célula é
//! empurrado para dentro pelo excesso, nunca recentrado.
//!
//! A quebra é por caractere que precisa dela, não por célula: uma linha de
//! ASCII continua sendo um run só.

use porecatu_render::{
    Color, FontFace, INK_SLACK_EM, ImageId, InkBox, Primitive, Quad, Rect, RoundedQuad,
    TextMeasurer, TextRun,
};
use porecatu_term::{
    Cell, CellFlags, CellText, CursorShape, GridSnapshot, HyperlinkSpan, OccurrenceSpan,
    SelectionSpan,
};

use crate::background_image;
use crate::box_glyphs;
use crate::chrome::push_shadow;
use crate::palette::{self, ResolvedTermPalette, TRANSPARENT};
use crate::tab_bar::TabBarStyle;

#[derive(Debug, Clone, Copy)]
pub struct CellMetrics {
    pub width: f32,
    pub height: f32,
}

/// Cursor já resolvido por `lib.rs` -- cor (`[terminal.colors] cursor`, ou a
/// cor do grupo da aba ativa se `follows_group_color`, RF-5.22 comentário),
/// espessura de traço (`[terminal.cursor] width`, usada por beam e
/// cursor-underline -- **não** pelo contorno do vazado, que tem 1px fixo
/// ([`HOLLOW_CURSOR_BORDER_WIDTH`]), nem pelo sublinhado SGR, que
/// deriva a espessura do `font_size_px`) e se o formato bloco deve sair
/// vazado (`unfocused_hollow`, RF-5.24: janela sem foco). `paint.rs` não
/// conhece `Workspace` nem foco de janela -- por isso a decisão chega já
/// tomada, não como `&Config`.
#[derive(Debug, Clone, Copy)]
pub struct CursorAppearance {
    pub color: Color,
    pub width: f32,
    pub hollow: bool,
    /// Fase do piscar (`cursor_blink`): `false` = quadro em que o cursor
    /// pisca apagado. Cursor que não pisca passa sempre `true`.
    pub blink_on: bool,
}

/// Altura do cursor bloco, em fração de `font_size_px` -- **não**
/// `metrics.height` (a altura de linha, com o `line_height` configurável
/// embutido pra dar respiro entre linhas). Um cursor do tamanho da linha
/// inteira sobra bem abaixo do glyph, na folga que o line-height reserva
/// pra próxima linha -- visível assim que o quadro do terminal parou de
/// escondê-lo atrás de si (`frame::GeometryPrimitive`).
///
/// Vem do mockup (`docs/design/mockup-estatico.html`, `.caret-blk`):
/// 15px de cursor sobre 12.5px de fonte -- a proporção 15/12.5, não os
/// 15px em si (o mockup ainda é IBM Plex, seção 4.4 da espec. visual). E
/// bate com o `1.2` que `text.rs` usa como line-height do **glyph**
/// (`Metrics::new(size_px, size_px * 1.2)`) -- não coincidência, é a
/// mesma caixa. Por isso o cursor fica colado no topo da linha (`row_y`),
/// não centralizado em `metrics.height`: a caixa do glyph também começa
/// ali, não no meio da folga que o line-height reserva embaixo.
const CURSOR_HEIGHT_RATIO: f32 = 1.2;

/// Retângulo do box arredondado do terminal: a área abaixo da barra
/// (`bar_height`), colado nela em cima e recuado por
/// `style.terminal_frame_margin` (`[appearance.terminal_frame] margin`) nos
/// outros três lados -- pedido do usuário, "mesmo espaço que tem entre as
/// abas e a borda da trilha do topo do app". **Só nos três lados que não
/// encostam na barra** (esquerda, direita, base): em cima o box começa
/// colado em `bar_height`, sem gap -- um gap ali é uma linha visível entre
/// a trilha e o terminal, pedido do usuário para eliminar.
///
/// `status_bar_height` (`status_bar::height`, ADR-0048 §5) é a faixa do
/// rodapé, e quando ela existe o box **encosta nela**, sem `margin` --
/// exatamente como já encosta na barra de abas em cima, e pela mesma
/// razão: a faixa é outra barra de chrome, não a borda da janela, e um
/// vão entre as duas lê como uma linha a mais. Com a barra desligada o
/// `margin` da base volta a valer contra a borda da janela, e a conta é
/// byte a byte a de antes de a barra existir.
///
/// A barra **encolhe** a grade: é esta linha que tira as linhas do PTY, e
/// é a diferença deliberada contra a barra de busca, que sobrepõe
/// (ADR-0041) por ser transitória.
pub fn terminal_box_rect(
    style: &TabBarStyle,
    bar_height: f32,
    status_bar_height: f32,
    logical_width: f32,
    logical_height: f32,
) -> Rect {
    let margin = style.terminal_frame_margin;
    let bottom_margin = if status_bar_height > 0.0 { 0.0 } else { margin };
    Rect {
        x: margin,
        y: bar_height,
        width: (logical_width - margin * 2.0).max(0.0),
        height: (logical_height - bar_height - status_bar_height - bottom_margin).max(0.0),
    }
}

/// Retângulo onde a grade em si é desenhada: [`terminal_box_rect`] recuado
/// por `style.terminal_frame_padding` (`[appearance.terminal_frame]
/// padding`) nos quatro lados -- fonte única para `build_primitives` e para
/// quem precisa saber onde a grade começa/termina fora dele
/// (`grid_size`/`cell_at_cursor` em `lib.rs`), pra não duplicar a conta em
/// dois lugares (a mesma fórmula copiada em dois lugares é a armadilha
/// registrada em `chrome::bar_height`).
pub fn terminal_content_rect(
    style: &TabBarStyle,
    bar_height: f32,
    status_bar_height: f32,
    logical_width: f32,
    logical_height: f32,
) -> Rect {
    let box_rect = terminal_box_rect(
        style,
        bar_height,
        status_bar_height,
        logical_width,
        logical_height,
    );
    pane_content_rect(box_rect, style)
}

/// Generalização de [`terminal_content_rect`] para o quadro de **um
/// painel** (ADR-0053 §5): mesmo recuo de `style.terminal_frame_padding`
/// nos quatro lados, aplicado a um retângulo já subdividido por
/// `panes::layout` em vez do quadro externo da aba inteira. Com um painel
/// só, o retângulo de entrada já é o `terminal_box_rect` inteiro, e o
/// resultado é idêntico ao de `terminal_content_rect`.
pub fn pane_content_rect(pane_box_rect: Rect, style: &TabBarStyle) -> Rect {
    let padding = style.terminal_frame_padding;
    Rect {
        x: pane_box_rect.x + padding,
        y: pane_box_rect.y + padding,
        width: (pane_box_rect.width - padding * 2.0).max(0.0),
        height: (pane_box_rect.height - padding * 2.0).max(0.0),
    }
}

/// Topo lógico da linha `row` -- sempre esta mesma expressão, nunca
/// recomputada como "`row_y` da linha anterior + `metrics.height`": duas
/// contas matematicamente iguais podem divergir por 1 ULP de ponto
/// flutuante dependendo do valor, e depois do arredondamento por quad em
/// `quad.rs` (`snap_rect_to_physical_pixels`, que arredonda os dois cantos
/// de **um** quad, sem saber que o vizinho deveria compartilhar a mesma
/// borda) isso vira uma costura de 1px entre duas linhas -- só numa linha
/// específica, a que por acaso cai bem na fronteira de arredondamento, e
/// que muda de lugar se `y_offset` mudar (barra de status ligada/desligada,
/// redimensionamento). Usar a mesma função para "o fim da linha `row`" e "o
/// início da linha `row + 1`" garante que os dois cálculos cheguem no
/// mesmo `f32`, então `quad.rs` arredonda os dois pro mesmo pixel físico.
fn row_top(y_offset: f32, row: usize, metrics: CellMetrics) -> f32 {
    y_offset + row as f32 * metrics.height
}

/// Mesma razão de [`row_top`], eixo X -- já não tinha sintoma visível (o
/// avanço de coluna passa por `align_mono_advance_to`, que aparentemente
/// evita a fronteira de arredondamento na prática), mas nada garante isso
/// pra todo tamanho de fonte/escala configurável, então `paint_row_backgrounds`
/// usa esta função nos dois lados de cada célula pela mesma razão.
fn col_left(x_offset: f32, col: usize, metrics: CellMetrics) -> f32 {
    x_offset + col as f32 * metrics.width
}

/// Constrói as primitivas do box arredondado do terminal e da grade lá
/// dentro. `box_rect`: [`terminal_box_rect`] -- a grade começa
/// `style.terminal_frame_padding` adiante da borda do box, nos dois eixos.
/// Sem imagem de fundo: o caso dos testes de pintura que não a tocam. O app
/// chama [`build_primitives_with_image`] direto.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn build_primitives(
    snapshot: &GridSnapshot,
    metrics: CellMetrics,
    font_size_px: f32,
    box_rect: Rect,
    style: &TabBarStyle,
    term_pal: &ResolvedTermPalette,
    cursor: CursorAppearance,
    measurer: &mut TextMeasurer,
    hyperlink_hover: &[HyperlinkSpan],
) -> Vec<Primitive> {
    build_primitives_with_image(
        snapshot,
        metrics,
        font_size_px,
        box_rect,
        style,
        term_pal,
        cursor,
        measurer,
        hyperlink_hover,
        None,
    )
}

/// A imagem de fundo pronta para ser pintada num painel (PRD-017): a textura
/// do processo, o tamanho dela em pixels e a escala da janela, que decide o
/// "tamanho natural" (`placement`). O alfa e o modo vêm da paleta resolvida.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackgroundImagePaint {
    pub image: ImageId,
    pub size_px: (u32, u32),
    pub scale: f32,
}

/// [`build_primitives`] com a imagem de fundo do terminal. `background_image`
/// é `Some` só com a textura `Ready` -- `Loading` e `Failed` chegam como
/// `None` e o painel desenha como sempre, e a imagem anterior continua
/// enquanto a nova carrega (ADR-0061 §7, quem decide é `lib.rs`).
///
/// A imagem da janela (PRD-018) não passa por aqui: ela abre `Layer::Grid`,
/// e com ela configurada `lib.rs` desliga o `backdrop_punch` -- o fundo do
/// quadro se mistura sobre ela em vez de furar até o desktop (revisão do
/// ADR-0062 §4).
#[allow(clippy::too_many_arguments)]
pub fn build_primitives_with_image(
    snapshot: &GridSnapshot,
    metrics: CellMetrics,
    font_size_px: f32,
    box_rect: Rect,
    style: &TabBarStyle,
    term_pal: &ResolvedTermPalette,
    cursor: CursorAppearance,
    measurer: &mut TextMeasurer,
    hyperlink_hover: &[HyperlinkSpan],
    background_image: Option<BackgroundImagePaint>,
) -> Vec<Primitive> {
    let cols = snapshot.cols;
    let mut primitives = Vec::new();

    push_frame_background(&mut primitives, box_rect, style, term_pal, background_image);

    let x_offset = box_rect.x + style.terminal_frame_padding;
    let y_offset = box_rect.y + style.terminal_frame_padding;

    for row in 0..snapshot.rows {
        let row_y = row_top(y_offset, row, metrics);
        // Fim desta linha == início da próxima, pela mesma função --
        // ver o comentário de `row_top`.
        let row_bottom = row_top(y_offset, row + 1, metrics);
        paint_row_backgrounds(
            snapshot,
            row,
            cols,
            x_offset,
            row_y,
            row_bottom,
            metrics,
            term_pal,
            &mut primitives,
        );
        paint_row_text(
            snapshot,
            row,
            cols,
            x_offset,
            row_y,
            row_bottom,
            metrics,
            font_size_px,
            term_pal,
            measurer,
            &mut primitives,
        );
        paint_row_underlines(
            snapshot,
            row,
            cols,
            x_offset,
            row_y,
            metrics,
            font_size_px,
            term_pal,
            hyperlink_hover,
            &mut primitives,
        );
    }

    if let Some((row, col)) = snapshot.cursor.position
        && snapshot.cursor.visible
        && cursor.blink_on
    {
        // Sem centralizar em `metrics.height`: o glyph não ocupa a linha
        // inteira (ela tem `line_height` de folga, toda embaixo). `text.rs`
        // monta o buffer do glyph com `Metrics::new(size_px, size_px *
        // 1.2)` -- a caixa do texto começa em `row_y`, não no meio da linha
        // -- e é esse `1.2` que `CURSOR_HEIGHT_RATIO` replica.
        let cursor_height = font_size_px * CURSOR_HEIGHT_RATIO;
        let row_y = row_top(y_offset, row, metrics);
        let cell_x = col_left(x_offset, col, metrics);
        primitives.push(cursor_primitive(
            snapshot.cursor.shape,
            cursor,
            Rect {
                x: cell_x,
                y: row_y,
                width: metrics.width,
                height: cursor_height,
            },
        ));
    }

    primitives
}

/// The background of a pane's frame, with no cells: shadow, the blurred
/// backdrop of the acrylic, the `[terminal] background` fill with its
/// `background_opacity` and the terminal's background image. The one path
/// both [`build_primitives_with_image`] and the task manager (PRD-024,
/// ADR-0095 §4) go through, so the two frames look the same.
pub(crate) fn push_frame_background(
    primitives: &mut Vec<Primitive>,
    box_rect: Rect,
    style: &TabBarStyle,
    term_pal: &ResolvedTermPalette,
    background_image: Option<BackgroundImagePaint>,
) {
    if style.terminal_frame_shadow_enabled {
        push_shadow(primitives, box_rect, style.terminal_frame_corner_radius);
    }
    // PRD-019/ADR-0068 §6: com o acrílico ativo, a imagem da janela desfocada
    // entra entre a sombra e o fundo do quadro, recortada pelo quadro e pelo
    // raio dele. O fundo, com `background_opacity`, faz o papel de tingimento.
    // A amostra é por coordenada de tela (`porecatu-render`), então a máscara
    // é só a deste quadro -- dois painéis vizinhos mostram pedaços contínuos
    // da mesma imagem desfocada.
    if term_pal.acrylic {
        primitives.push(Primitive::BlurredBackdrop {
            mask: box_rect,
            mask_radius: style.terminal_frame_corner_radius,
        });
    }
    let frame_fill = RoundedQuad {
        rect: box_rect,
        radius: style.terminal_frame_corner_radius,
        color: term_pal.background,
        border_color: TRANSPARENT,
        border_width: 0.0,
    };
    // Com imagem da janela, `backdrop_punch` chega `false` (revisão do
    // ADR-0062 §4): o fundo translúcido e o de cada célula se misturam sobre
    // a imagem, que abre `Layer::Grid` -- o mesmo pixel numa surface opaca ou
    // transparente.
    primitives.push(backdrop_fill(term_pal, frame_fill));
    // PRD-017/ADR-0061 §4: a imagem fica **acima** do fundo do quadro e
    // **abaixo** de tudo que a grade desenha (fundo de célula, texto,
    // seleção, busca, hyperlink, cursor) -- por isso é empurrada aqui, entre o
    // `backdrop_fill` e o primeiro `paint_row_backgrounds`. O retângulo é o
    // quadro inteiro do painel, padding incluído (RF-17.8), e a máscara é o
    // mesmo quadro com o raio dele.
    if let Some(paint) = background_image {
        let alpha = term_pal.background_image_alpha();
        if alpha > 0.0 {
            let placement = background_image::placement(
                term_pal.background_image_mode,
                box_rect,
                paint.size_px,
                paint.scale,
            );
            primitives.push(Primitive::Image {
                rect: placement.rect,
                uv: placement.uv,
                repeat: placement.repeat,
                mask: box_rect,
                mask_radius: style.terminal_frame_corner_radius,
                alpha,
                image: paint.image,
            });
        }
    }
}

/// Espessura do contorno do cursor vazado (RF-5.24, painel sem foco do
/// ADR-0053): "preenchimento transparente e borda de 1px", espec §2.7.1.
/// Não é `[terminal.cursor] width`, que é a largura do beam: com o default
/// de 7 px, o contorno por dentro enchia a célula e o vazado saía cheio.
const HOLLOW_CURSOR_BORDER_WIDTH: f32 = 1.0;

/// Formato do cursor (`snapshot.cursor.shape`, RF-5.22/RF-5.25 -- DECSCUSR
/// do programa já venceu o default da config dentro do motor, ver
/// `porecatu-term::TermEngine`) sobre a célula `cell_rect`. `Hidden` nunca
/// chega aqui -- `build_primitives` só chama isto com `snapshot.cursor.
/// visible`, e `visible` é `shape != Hidden` (`porecatu-term::engine`).
fn cursor_primitive(shape: CursorShape, cursor: CursorAppearance, cell_rect: Rect) -> Primitive {
    // `HollowBlock` é o que o próprio DECSCUSR pode pedir (motor completo,
    // mesmo sem uso hoje) -- vazado independente de `cursor.hollow`
    // (RF-5.24 é só o efeito de "sem foco" sobre a forma configurada).
    // Sem foco (`cursor.hollow`), qualquer forma vira o contorno do bloco --
    // como xterm/Alacritty/WezTerm; só o bloco virava, e com barra ou
    // sublinhado a opção parecia morta.
    match shape {
        CursorShape::Hidden => unreachable!("chamado só com `visible == true`"),
        CursorShape::Block if !cursor.hollow => Primitive::Quad(Quad {
            rect: cell_rect,
            color: cursor.color,
        }),
        CursorShape::Block
        | CursorShape::HollowBlock
        | CursorShape::Beam
        | CursorShape::Underline
            if cursor.hollow =>
        {
            Primitive::RoundedQuad(RoundedQuad {
                rect: cell_rect,
                radius: 0.0,
                color: TRANSPARENT,
                border_color: cursor.color,
                border_width: HOLLOW_CURSOR_BORDER_WIDTH,
            })
        }
        CursorShape::Block | CursorShape::HollowBlock => Primitive::RoundedQuad(RoundedQuad {
            rect: cell_rect,
            radius: 0.0,
            color: TRANSPARENT,
            border_color: cursor.color,
            border_width: HOLLOW_CURSOR_BORDER_WIDTH,
        }),
        CursorShape::Beam => Primitive::Quad(Quad {
            rect: Rect {
                width: cursor.width,
                ..cell_rect
            },
            color: cursor.color,
        }),
        CursorShape::Underline => Primitive::Quad(Quad {
            rect: Rect {
                y: cell_rect.y + cell_rect.height - cursor.width,
                height: cursor.width,
                ..cell_rect
            },
            color: cursor.color,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row_backgrounds(
    snapshot: &GridSnapshot,
    row: usize,
    cols: usize,
    x_offset: f32,
    row_y: f32,
    row_bottom: f32,
    metrics: CellMetrics,
    term_pal: &ResolvedTermPalette,
    out: &mut Vec<Primitive>,
) {
    for col in 0..cols {
        let cell = &snapshot.cells[row * cols + col];
        let selected = is_selected(snapshot.selection, row, col);
        let occurrence = occurrence_at(&snapshot.occurrences, row, col);
        let (_, bg) = resolved_colors(cell, selected, occurrence, term_pal);
        if bg != term_pal.background {
            // `col_left`/`row_y`/`row_bottom`, não `col as f32 *
            // metrics.width`/`metrics.height` soltos -- a célula vizinha
            // (linha de baixo, coluna ao lado) usa a mesma função pro
            // mesmo limite, então os dois fecham no mesmo pixel físico
            // depois do arredondamento em `quad.rs` (ver `row_top`).
            let x0 = col_left(x_offset, col, metrics);
            let x1 = col_left(x_offset, col + 1, metrics);
            let rect = Rect {
                x: x0,
                y: row_y,
                width: x1 - x0,
                height: row_bottom - row_y,
            };
            if term_pal.background_opacity < 1.0 {
                out.push(backdrop_fill(
                    term_pal,
                    RoundedQuad {
                        rect,
                        radius: 0.0,
                        color: bg,
                        border_color: TRANSPARENT,
                        border_width: 0.0,
                    },
                ));
            } else {
                out.push(Primitive::Quad(Quad { rect, color: bg }));
            }
        }
    }
}

/// Fundo do terminal (quadro ou célula) com `background_opacity` aplicada.
/// Em surface transparente substitui o que há atrás -- é o que deixa o
/// desktop aparecer; em opaca, mistura à cor da barra. Com opacidade 1.0 é
/// o `RoundedQuad` de sempre.
fn backdrop_fill(term_pal: &ResolvedTermPalette, quad: RoundedQuad) -> Primitive {
    if term_pal.background_opacity >= 1.0 {
        return Primitive::RoundedQuad(quad);
    }
    let quad = RoundedQuad {
        color: term_pal.with_backdrop_alpha(quad.color),
        ..quad
    };
    if term_pal.backdrop_punch {
        Primitive::Backdrop(quad)
    } else {
        Primitive::RoundedQuad(quad)
    }
}

/// Folga na comparação de avanço, **em fração da em** -- não em pixels.
/// O avanço vem do shaping em ponto flutuante; um caractere da própria
/// face mono bate na casa do centésimo, um de fallback erra por muito
/// mais que isto.
///
/// A unidade importa: comparar em pixels obriga a escolher entre a
/// largura de célula **natural** e a **arredondada ao pixel físico** por
/// `snap_cell_metrics_to_pixel_grid` (`lib.rs`), e as duas diferem por até
/// meio pixel -- dez vezes esta folga. Foi o que aconteceu quando o
/// snapping entrou: toda célula passou a reprovar, cada caractere virou um
/// `TextRun` próprio e a grade inteira foi re-shapada por frame. Em em a
/// pergunta não depende de tamanho de fonte nem de escala de janela.
const ADVANCE_TOLERANCE: f32 = 0.05;

/// Caractere de referência da grade: o mesmo que
/// `TextMeasurer::measure_mono_cell` usa para derivar a largura de célula.
/// Comparar contra o avanço **dele** é o que torna o teste independente do
/// arredondamento aplicado depois à célula.
const GRID_REFERENCE_CHAR: char = 'M';

/// Quantas células este caractere deveria ocupar segundo a grade -- duas
/// para largura dupla (a segunda vem como `WIDE_SPACER`, decisão 4 da
/// seção 4.1 do `porecatu-term`), uma para o resto.
fn cell_span(cell: &Cell) -> f32 {
    if cell.flags.contains(CellFlags::WIDE) {
        2.0
    } else {
        1.0
    }
}

/// Se este caractere pode viajar num run compartilhado: o avanço dele tem
/// de ser o que a grade reservou para ele. Cluster (grafema composto)
/// nunca pode -- o avanço dele não é o de um caractere só, e o cache de
/// `advance_em` é por caractere.
fn fits_the_grid(cell: &Cell, bold: bool, measurer: &mut TextMeasurer) -> bool {
    let CellText::Char(ch) = cell.text else {
        return false;
    };
    let font = FontFace::Mono { bold };
    // Os dois lados saem do cache de `advance_em`: depois do warmup isto
    // não shapa nada, e é o caminho percorrido uma vez por célula.
    let expected = measurer.advance_em(GRID_REFERENCE_CHAR, font) * cell_span(cell);
    (measurer.advance_em(ch, font) - expected).abs() <= ADVANCE_TOLERANCE
}

#[allow(clippy::too_many_arguments)]
fn paint_row_text(
    snapshot: &GridSnapshot,
    row: usize,
    cols: usize,
    x_offset: f32,
    row_y: f32,
    row_bottom: f32,
    metrics: CellMetrics,
    font_size_px: f32,
    term_pal: &ResolvedTermPalette,
    measurer: &mut TextMeasurer,
    out: &mut Vec<Primitive>,
) {
    // Mesma conta de `paint_row_underlines`: ~10% do em, mínimo 1px --
    // espessura de traço leve pro box-drawing (`box_glyphs::push`).
    let box_glyph_thickness = (font_size_px * 0.1).round().max(1.0);

    let mut col = 0;
    while col < cols {
        let cell = &snapshot.cells[row * cols + col];
        if cell.flags.contains(CellFlags::WIDE_SPACER) {
            col += 1;
            continue;
        }

        let selected = is_selected(snapshot.selection, row, col);
        let occurrence = occurrence_at(&snapshot.occurrences, row, col);
        let (fg, _) = resolved_colors(cell, selected, occurrence, term_pal);
        let bold = cell.flags.contains(CellFlags::BOLD);

        // Bloco/box-drawing (U+2580-259F, núcleo reto de U+2500-254B): sai
        // como `Quad` nosso, não como glyph da fonte -- ver
        // `box_glyphs`, motivado por `text_measurer.rs`
        // (`full_block_glyph_ink_coverage_of_its_advance_box`) mostrar que
        // a tinta rasterizada não bate com a caixa de linha que `text.rs`
        // usa pra posicionar cada linha.
        if let CellText::Char(ch) = cell.text
            && box_glyphs::is_covered(ch)
        {
            // `col_left`/`row_y`/`row_bottom`: mesma razão de
            // `paint_row_backgrounds` -- um bloco precisa fechar sem
            // costura contra o vizinho de cima/baixo/lado, mesmo quando
            // esse vizinho é outro bloco ou um fundo de célula comum.
            let x0 = col_left(x_offset, col, metrics);
            let x1 = col_left(x_offset, col + cell_span(cell) as usize, metrics);
            let cell_rect = Rect {
                x: x0,
                y: row_y,
                width: x1 - x0,
                height: row_bottom - row_y,
            };
            box_glyphs::push(ch, cell_rect, fg, box_glyph_thickness, out);
            col += 1;
            continue;
        }

        // Caractere que não avança o que a grade reservou sai sozinho,
        // ancorado na célula e encolhido para caber nela -- senão
        // empurraria o resto do run e transbordaria para a célula
        // seguinte.
        if !fits_the_grid(cell, bold, measurer) {
            let mut text = String::new();
            push_cell_text(cell, &snapshot.clusters, &mut text);
            if !text.trim().is_empty() {
                let x0 = col_left(x_offset, col, metrics);
                let slot = FallbackSlot {
                    x: x0,
                    y: row_y,
                    width: col_left(x_offset, col + cell_span(cell) as usize, metrics) - x0,
                    height: row_bottom - row_y,
                    spill: next_cell_is_blank(snapshot, row, col, cols, cell)
                        .then_some(metrics.width),
                };
                let font = FontFace::Mono { bold };
                let ink = match cell.text {
                    CellText::Char(ch) => measurer.ink_em(ch, font),
                    CellText::Cluster { .. } => measurer.cluster_ink_em(&text, font),
                };
                let (origin, size_px) = match ink {
                    Some(ink) => place_fallback(ink, font_size_px, slot),
                    None => (
                        (slot.x, slot.y),
                        fitted_size(cell, &text, bold, font_size_px, slot.width, measurer),
                    ),
                };
                out.push(Primitive::Text(TextRun {
                    origin,
                    text,
                    font,
                    size_px,
                    color: fg,
                }));
            }
            col += 1;
            continue;
        }

        let start_col = col;
        let mut text = String::new();

        while col < cols {
            let cell = &snapshot.cells[row * cols + col];
            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                col += 1;
                continue;
            }
            let cell_selected = is_selected(snapshot.selection, row, col);
            let cell_occurrence = occurrence_at(&snapshot.occurrences, row, col);
            let (cell_fg, _) = resolved_colors(cell, cell_selected, cell_occurrence, term_pal);
            let cell_bold = cell.flags.contains(CellFlags::BOLD);
            if cell_fg != fg || cell_bold != bold {
                break;
            }
            if let CellText::Char(ch) = cell.text
                && box_glyphs::is_covered(ch)
            {
                // Sai do run pra ser tratado como quad no início do laço
                // externo -- `col` não avança, a próxima volta pega esta
                // mesma célula de novo.
                break;
            }
            if !fits_the_grid(cell, bold, measurer) {
                break;
            }
            push_cell_text(cell, &snapshot.clusters, &mut text);
            col += 1;
        }

        if !text.trim().is_empty() {
            out.push(Primitive::Text(TextRun {
                origin: (x_offset + start_col as f32 * metrics.width, row_y),
                text,
                font: FontFace::Mono { bold },
                size_px: font_size_px,
                color: fg,
            }));
        }
    }
}

/// Onde um glyph de fallback pode pintar: a(s) célula(s) dele e, se a
/// seguinte está vazia, a largura dela (`spill`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct FallbackSlot {
    x: f32,
    y: f32,
    /// Largura das células do caractere (uma, ou duas se `WIDE`).
    width: f32,
    height: f32,
    /// Largura extra que o glyph pode tomar à direita, quando a célula
    /// seguinte está vazia -- `None` quando não pode.
    spill: Option<f32>,
}

/// Se o glyph de `cell` pode transbordar para a célula à direita: só
/// caractere de uma célula, e só com a seguinte em branco (espaço, sem ser
/// metade de um largo). É a mesma regra do kitty e do WezTerm
/// (`allow_square_glyphs_to_overflow_width = "WhenFollowedBySpace"`): um
/// `⚠ ` ou `✔ ` vindo de fonte de símbolo tem tinta de quase duas células,
/// e o texto que os programas escrevem já deixa o espaço depois dele.
fn next_cell_is_blank(
    snapshot: &GridSnapshot,
    row: usize,
    col: usize,
    cols: usize,
    cell: &Cell,
) -> bool {
    if cell.flags.contains(CellFlags::WIDE) || col + 1 >= cols {
        return false;
    }
    let next = &snapshot.cells[row * cols + col + 1];
    next.text == CellText::Char(' ')
        && !next
            .flags
            .intersects(CellFlags::WIDE | CellFlags::WIDE_SPACER)
}

/// Origem e tamanho de um glyph de fallback, a partir da tinta dele
/// ([`InkBox`], em fração da em) -- função pura.
///
/// Toda comparação de tinta com a caixa tem a folga da medição
/// ([`INK_SLACK_EM`]), e toda correção de posição é **contínua** --
/// proporcional ao excesso. Glyphs de uma mesma família (os 256 padrões de
/// braille) têm tintas diferentes; uma regra com degrau faria cada padrão
/// cair de um lado dele, e o gráfico do `btop` dançava conforme rolava.
///
/// - **Escala** só encolhe, e só o quanto a tinta pede: a largura disponível
///   é a da célula e, se a tinta passa dela (além da folga), mais `spill`;
///   a altura é a da linha. Um glyph cuja tinta cabe sai no tamanho da
///   fonte, por maior que seja o avanço dele.
/// - **Horizontal**: fica onde a fonte o põe (pena no `x` da célula) e,
///   se a tinta sai do espaço disponível, é empurrado para dentro pelo
///   mínimo; só a tinta mais larga que o espaço é centrada nele. Não mover
///   o que já cabe preserva glyph que ocupa só parte da célula de
///   propósito (sextantes, meios-blocos de fontes de símbolo).
/// - **Vertical**: encolhe em torno do centro da tinta no tamanho cheio,
///   então símbolo continua no meio da linha e pontuação continua embaixo;
///   se ainda sair da linha, é empurrado para dentro.
fn place_fallback(ink: InkBox, font_size_px: f32, slot: FallbackSlot) -> ((f32, f32), f32) {
    let ink_width = ink.width() * font_size_px;
    let ink_height = ink.height() * font_size_px;
    let slack = INK_SLACK_EM * font_size_px;
    let room = match slot.spill {
        Some(extra) if ink_width > slot.width + slack => slot.width + extra,
        _ => slot.width,
    };
    let mut scale = 1.0_f32;
    if ink_width > room + slack {
        scale = scale.min(room / ink_width);
    }
    if ink_height > slot.height + slack {
        scale = scale.min(slot.height / ink_height);
    }
    let size_px = font_size_px * scale;

    let left = ink.left * size_px;
    let right = ink.right * size_px;
    let x = if right - left > room {
        slot.x + (room - (right - left)) / 2.0 - left
    } else if left < 0.0 {
        slot.x - left
    } else if right > room {
        slot.x - (right - room)
    } else {
        slot.x
    };

    let center = (ink.top + ink.bottom) / 2.0 * font_size_px;
    let mut y = slot.y + center * (1.0 - scale);
    let top = y + ink.top * size_px;
    let bottom = y + ink.bottom * size_px;
    if top < slot.y {
        y += slot.y - top;
    } else if bottom > slot.y + slot.height {
        y -= bottom - (slot.y + slot.height);
    }

    ((x, y), size_px)
}

/// Tamanho em que `text` cabe em `target_width`, pelo avanço -- só para
/// glyph sem tinta mensurável (`place_fallback` cobre o resto). Só encolhe: um glyph de
/// fallback mais estreito que a célula fica onde está, porque esticá-lo
/// deformaria o desenho sem ganhar alinhamento nenhum -- o `x` da próxima
/// célula não depende dele.
///
/// `target_width` é a largura de célula **arredondada ao pixel físico**
/// (`snap_cell_metrics_to_pixel_grid` em `lib.rs`), ao contrário do teste
/// de `fits_the_grid`: aqui a pergunta é "cabe na célula desenhada?", e a
/// célula desenhada é a arredondada.
///
/// Caractere único resolve pelo cache de `advance_em`; só cluster (grafema
/// composto, raro) paga um shaping -- este caminho roda por célula de
/// fallback por frame, e uma tela de braille do `btop` é feita inteira
/// dele.
fn fitted_size(
    cell: &Cell,
    text: &str,
    bold: bool,
    font_size_px: f32,
    target_width: f32,
    measurer: &mut TextMeasurer,
) -> f32 {
    let font = FontFace::Mono { bold };
    let advance = match cell.text {
        CellText::Char(ch) => measurer.advance_em(ch, font) * font_size_px,
        CellText::Cluster { .. } => measurer.measure_width(text, font, font_size_px),
    };
    if advance <= target_width || advance <= f32::EPSILON {
        return font_size_px;
    }
    font_size_px * (target_width / advance)
}

fn push_cell_text(cell: &Cell, clusters: &str, out: &mut String) {
    match cell.text {
        CellText::Char(c) => out.push(c),
        CellText::Cluster { start, end } => out.push_str(&clusters[start as usize..end as usize]),
    }
}

/// Se `(row, col)` está dentro do span de seleção -- retangular pra
/// `is_block`, por linha lógica (início/meio/fim) pros outros três modos.
fn is_selected(selection: Option<SelectionSpan>, row: usize, col: usize) -> bool {
    let Some(sel) = selection else {
        return false;
    };
    if row < sel.start_row || row > sel.end_row {
        return false;
    }
    if sel.is_block || sel.start_row == sel.end_row {
        return col >= sel.start_col && col <= sel.end_col;
    }
    if row == sel.start_row {
        return col >= sel.start_col;
    }
    if row == sel.end_row {
        return col <= sel.end_col;
    }
    true // linha inteira entre a primeira e a última da seleção
}

/// Se `(row, col)` cai numa ocorrência de busca (ADR-0041 §4/§5) --
/// `Some(true)`/`Some(false)` conforme ela é a ativa ou não, `None` fora de
/// qualquer ocorrência. Mesma lógica de `is_selected` (linha única vs.
/// multi-linha), sem o caso `is_block` -- ocorrência nunca é retangular.
fn occurrence_at(occurrences: &[OccurrenceSpan], row: usize, col: usize) -> Option<bool> {
    occurrences.iter().find_map(|occ| {
        if row < occ.start_row || row > occ.end_row {
            return None;
        }
        let inside = if occ.start_row == occ.end_row {
            col >= occ.start_col && col <= occ.end_col
        } else if row == occ.start_row {
            col >= occ.start_col
        } else if row == occ.end_row {
            col <= occ.end_col
        } else {
            true
        };
        inside.then_some(occ.active)
    })
}

/// Sublinhado real (SGR, flag `UNDERLINE` -- nunca desenhado antes desta
/// etapa, achado ao implementar a affordance do ADR-0042 §3: a espec
/// citava \"o pintor já desenha\", e não havia primitiva nenhuma para isso)
/// e a affordance de hyperlink sob o modificador de abertura (mesma flag
/// visual, RF-11.11) -- um traço por trecho contíguo de mesma cor.
///
/// Espessura: ~10% de `font_size_px`, arredondado para o pixel físico mais
/// próximo, mínimo 1px. Antes reusava `cursor.width` (7 px por default),
/// que invadia o glyph (50% da fonte a 14 px). O cursor beam/underline-
/// cursor continua usando `cursor.width` -- só o sublinhado de texto SGR
/// é que agora usa essa espessura fina derivada da fonte.
#[allow(clippy::too_many_arguments)]
fn paint_row_underlines(
    snapshot: &GridSnapshot,
    row: usize,
    cols: usize,
    x_offset: f32,
    row_y: f32,
    metrics: CellMetrics,
    font_size_px: f32,
    term_pal: &ResolvedTermPalette,
    hyperlink_hover: &[HyperlinkSpan],
    out: &mut Vec<Primitive>,
) {
    // ~10% do em, arredondado para 1px mínimo -- convencional em terminais.
    let thickness = (font_size_px * 0.1).round().max(1.0);

    let underlined_at = |col: usize| -> bool {
        snapshot.cells[row * cols + col]
            .flags
            .contains(CellFlags::UNDERLINE)
            || hyperlink_hover_at(hyperlink_hover, row, col)
    };

    let mut col = 0;
    while col < cols {
        if !underlined_at(col) {
            col += 1;
            continue;
        }
        let start_col = col;
        let cell = &snapshot.cells[row * cols + col];
        let selected = is_selected(snapshot.selection, row, col);
        let occurrence = occurrence_at(&snapshot.occurrences, row, col);
        let (fg, _) = resolved_colors(cell, selected, occurrence, term_pal);

        while col < cols && underlined_at(col) {
            let cell = &snapshot.cells[row * cols + col];
            let cell_selected = is_selected(snapshot.selection, row, col);
            let cell_occurrence = occurrence_at(&snapshot.occurrences, row, col);
            let (cell_fg, _) = resolved_colors(cell, cell_selected, cell_occurrence, term_pal);
            if cell_fg != fg {
                break;
            }
            col += 1;
        }

        out.push(Primitive::Quad(Quad {
            rect: Rect {
                x: x_offset + start_col as f32 * metrics.width,
                y: row_y + metrics.height - thickness,
                width: (col - start_col) as f32 * metrics.width,
                height: thickness,
            },
            color: fg,
        }));
    }
}

/// Se `(row, col)` cai num dos spans de hover (ADR-0042 §3): já é o
/// subconjunto com o mesmo id do span sob o cursor, resolvido por
/// `lib.rs` -- aqui só testa contenção, uma linha por span (hyperlink
/// nunca cruza quebra de linha, diferente de seleção/ocorrência).
fn hyperlink_hover_at(spans: &[HyperlinkSpan], row: usize, col: usize) -> bool {
    spans
        .iter()
        .any(|s| s.row == row && col >= s.start_col && col <= s.end_col)
}

fn resolved_colors(
    cell: &Cell,
    selected: bool,
    occurrence: Option<bool>,
    term_pal: &ResolvedTermPalette,
) -> (Color, Color) {
    if selected || occurrence == Some(false) {
        // Seleção (ou ocorrência não ativa, mesma cor -- ADR-0041 §5)
        // domina a cor da célula -- não combina com `INVERSE` nem com a
        // cor original; é o mesmo comportamento da maioria dos terminais
        // (destaque uniforme, independente do que estava sob ele).
        return (term_pal.selection_foreground, term_pal.selection_background);
    }
    if occurrence == Some(true) {
        // Ocorrência ativa (RF-11.7): acento e o escuro que a pílula de
        // grupo já usa sobre cor cheia -- nenhuma cor nova.
        return (palette::OCCURRENCE_ACTIVE_TEXT, term_pal.cursor);
    }

    let bold = cell.flags.contains(CellFlags::BOLD);
    let mut fg = term_pal.resolve(cell.fg, true, bold);
    let mut bg = term_pal.resolve(cell.bg, false, bold);
    if cell.flags.contains(CellFlags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    (fg, bg)
}

#[cfg(test)]
mod status_bar_geometry_tests {
    use super::*;
    use crate::status_bar;
    use crate::tab_bar::TabBarStyle;

    const BAR: f32 = 52.0;
    const W: f32 = 900.0;
    const H: f32 = 600.0;

    /// O que a conta era antes da barra de status existir -- escrito à
    /// mão de propósito, para o teste abaixo comparar contra algo que
    /// não vem da mesma função que ele verifica.
    fn height_before_the_status_bar(style: &TabBarStyle) -> f32 {
        H - BAR - style.terminal_frame_margin
    }

    #[test]
    fn disabled_status_bar_gives_back_exactly_the_old_rect() {
        // Regressão zero: com `enabled = false`, a área do terminal tem
        // de ser byte a byte a de antes desta entrega. É o que torna o
        // opt-out real, em vez de "quase igual".
        let mut style = TabBarStyle::DEFAULT;
        style.status_bar_enabled = false;
        let rect = terminal_box_rect(&style, BAR, status_bar::height(&style), W, H);
        assert_eq!(rect.height, height_before_the_status_bar(&style));
        assert_eq!(rect.y, BAR);
        assert_eq!(rect.x, style.terminal_frame_margin);
    }

    #[test]
    fn enabled_status_bar_takes_its_height_and_gives_back_the_bottom_margin() {
        // A barra tira a própria altura e **devolve** o `margin` da base,
        // porque com ela o box encosta na faixa em vez de na borda da
        // janela. Líquido: a grade perde `altura - margin`, não `altura`.
        let style = TabBarStyle::DEFAULT;
        let h = status_bar::height(&style);
        assert!(h > 0.0, "ligada por padrão (RF-9.1)");
        let rect = terminal_box_rect(&style, BAR, h, W, H);
        assert_eq!(
            rect.height,
            height_before_the_status_bar(&style) - h + style.terminal_frame_margin
        );
    }

    #[test]
    fn the_box_touches_the_status_bar_with_no_gap() {
        // ADR-0048 §5, revisto depois de ver a barra em tela: o box
        // encosta na faixa, como já encostava na barra de abas em cima --
        // um vão entre duas barras de chrome lê como uma linha a mais,
        // que é o mesmo motivo pelo qual o topo nunca teve gap.
        let style = TabBarStyle::DEFAULT;
        let h = status_bar::height(&style);
        let rect = terminal_box_rect(&style, BAR, h, W, H);
        assert_eq!(
            rect.y + rect.height,
            H - h,
            "sem folga entre o box e a faixa"
        );
    }

    #[test]
    fn content_rect_inherits_the_status_bar_inset() {
        let style = TabBarStyle::DEFAULT;
        let h = status_bar::height(&style);
        let box_rect = terminal_box_rect(&style, BAR, h, W, H);
        let content = terminal_content_rect(&style, BAR, h, W, H);
        assert_eq!(
            content.height,
            box_rect.height - style.terminal_frame_padding * 2.0,
            "a grade herda o recuo sem lógica própria -- a fórmula mora numa função só"
        );
    }

    #[test]
    fn a_window_shorter_than_its_own_chrome_never_goes_negative() {
        let style = TabBarStyle::DEFAULT;
        let rect = terminal_box_rect(&style, BAR, status_bar::height(&style), W, 10.0);
        assert_eq!(rect.height, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use porecatu_term::GridSnapshot;

    const SIZE: f32 = 14.0;

    /// A célula sai da métrica da face mono, como em runtime -- fixar um
    /// número aqui amarraria o teste à largura de avanço de uma fonte
    /// específica, e foi exatamente o que quebrou os quatro testes na
    /// troca da IBM Plex pela Iosevka (ADR-0025), que é mais estreita.
    fn cell(m: &mut porecatu_render::TextMeasurer) -> CellMetrics {
        let (width, height) = m.measure_mono_cell(SIZE, SIZE * 1.75);
        CellMetrics { width, height }
    }

    fn snapshot(text: &str) -> GridSnapshot {
        let chars: Vec<char> = text.chars().collect();
        let cells = chars
            .iter()
            .map(|&c| Cell {
                text: CellText::Char(c),
                ..Cell::default()
            })
            .collect();
        GridSnapshot {
            cols: chars.len(),
            rows: 1,
            cells,
            ..GridSnapshot::default()
        }
    }

    fn runs(primitives: &[Primitive]) -> Vec<(f32, String, f32)> {
        primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(run) => Some((run.origin.0, run.text.clone(), run.size_px)),
                _ => None,
            })
            .collect()
    }

    /// Linha de ASCII continua sendo um run só -- a quebra por caractere
    /// existe para o que sai da face mono, e não pode custar um run por
    /// célula no caso comum.
    /// Retângulo de teste do box do terminal -- grande o bastante para não
    /// recortar nada, com origem em (0, 0) para que o `x_offset`/`y_offset`
    /// resultante seja só `style.terminal_frame_padding`, sem a margem
    /// (já descontada por quem monta `box_rect` em runtime).
    fn test_box_rect() -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 1000.0,
        }
    }

    fn test_term_pal() -> ResolvedTermPalette {
        ResolvedTermPalette::from_config(&porecatu_config::Config::default())
    }

    fn test_cursor() -> CursorAppearance {
        CursorAppearance {
            color: TRANSPARENT,
            width: 7.0,
            hollow: false,
            blink_on: true,
        }
    }

    fn image_paint() -> BackgroundImagePaint {
        BackgroundImagePaint {
            image: ImageId::from_raw(1),
            size_px: (200, 100),
            scale: 1.0,
        }
    }

    /// Índice da primeira primitiva que satisfaz `f`.
    fn position(primitives: &[Primitive], f: impl Fn(&Primitive) -> bool) -> Option<usize> {
        primitives.iter().position(f)
    }

    /// Fundo do quadro, depois a imagem, depois os fundos de célula, depois o
    /// texto (RF-17.9, ADR-0061 §4).
    #[test]
    fn the_image_sits_between_the_frame_backdrop_and_the_cell_backgrounds() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell_metrics = cell(&mut m);
        let mut snap = snapshot("ab");
        snap.cells[0].bg = porecatu_term::TermColor::Rgb {
            r: 200,
            g: 60,
            b: 60,
        };
        let out = build_primitives_with_image(
            &snap,
            cell_metrics,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
            Some(image_paint()),
        );
        let frame = position(&out, |p| matches!(p, Primitive::RoundedQuad(_))).unwrap();
        let image = position(&out, |p| matches!(p, Primitive::Image { .. })).unwrap();
        let cell_bg = position(&out, |p| matches!(p, Primitive::Quad(_))).unwrap();
        let text = position(&out, |p| matches!(p, Primitive::Text(_))).unwrap();
        assert!(frame < image, "imagem acima do fundo do quadro");
        assert!(image < cell_bg, "fundo de célula acima da imagem");
        assert!(cell_bg < text, "texto acima do fundo de célula");
        assert_eq!(
            out.iter()
                .filter(|p| matches!(p, Primitive::Image { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn the_image_is_the_whole_frame_masked_by_the_frame_radius() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell_metrics = cell(&mut m);
        let style = TabBarStyle::DEFAULT;
        let box_rect = Rect {
            x: 6.0,
            y: 52.0,
            width: 400.0,
            height: 300.0,
        };
        let out = build_primitives_with_image(
            &snapshot("a"),
            cell_metrics,
            SIZE,
            box_rect,
            &style,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
            Some(image_paint()),
        );
        let Some(Primitive::Image {
            rect,
            mask,
            mask_radius,
            repeat,
            alpha,
            image,
            ..
        }) = out
            .iter()
            .find(|p| matches!(p, Primitive::Image { .. }))
            .cloned()
        else {
            panic!("sem imagem");
        };
        // `stretch` (o padrão): o quadro inteiro, padding incluído.
        assert_eq!(rect, box_rect);
        assert_eq!(mask, box_rect);
        assert_eq!(mask_radius, style.terminal_frame_corner_radius);
        assert!(!repeat);
        assert_eq!(alpha, 1.0);
        assert_eq!(image, ImageId::from_raw(1));
    }

    #[test]
    fn without_a_ready_image_the_pane_paints_as_before() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell_metrics = cell(&mut m);
        let args = |m: &mut porecatu_render::TextMeasurer, image| {
            build_primitives_with_image(
                &snapshot("ab"),
                cell_metrics,
                SIZE,
                test_box_rect(),
                &TabBarStyle::DEFAULT,
                &test_term_pal(),
                test_cursor(),
                m,
                &[],
                image,
            )
        };
        let without = args(&mut m, None);
        assert!(!without.iter().any(|p| matches!(p, Primitive::Image { .. })));
        // E é pixel por pixel a lista de `build_primitives`.
        let plain = build_primitives(
            &snapshot("ab"),
            cell_metrics,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
        );
        assert_eq!(format!("{without:?}"), format!("{plain:?}"));
    }

    // ---- acrílico (PRD-019, ADR-0068 §6) --------------------------------

    fn acrylic_pal(acrylic: bool, opacity: f64) -> ResolvedTermPalette {
        let mut pal = punch_pal(opacity, false);
        pal.acrylic = acrylic;
        pal
    }

    fn acrylic_primitives(
        m: &mut porecatu_render::TextMeasurer,
        pal: &ResolvedTermPalette,
        box_rect: Rect,
        image: Option<BackgroundImagePaint>,
    ) -> Vec<Primitive> {
        let metrics = cell(m);
        let mut snap = snapshot("ab");
        snap.cells[0].bg = porecatu_term::TermColor::Rgb {
            r: 200,
            g: 60,
            b: 60,
        };
        build_primitives_with_image(
            &snap,
            metrics,
            SIZE,
            box_rect,
            &TabBarStyle::DEFAULT,
            pal,
            test_cursor(),
            m,
            &[],
            image,
        )
    }

    fn blurred_masks(out: &[Primitive]) -> Vec<(Rect, f32)> {
        out.iter()
            .filter_map(|p| match p {
                Primitive::BlurredBackdrop { mask, mask_radius } => Some((*mask, *mask_radius)),
                _ => None,
            })
            .collect()
    }

    /// Sem o acrílico ativo -- desligado ou bloqueado, nos dois o campo da
    /// paleta é `false` -- a lista é a de hoje, pixel por pixel, com e sem
    /// imagem do terminal, opaca e translúcida.
    #[test]
    fn without_the_acrylic_the_list_is_the_one_from_before() {
        let mut m = porecatu_render::TextMeasurer::new();
        for opacity in [1.0, 0.6] {
            for image in [None, Some(image_paint())] {
                let off = acrylic_primitives(
                    &mut m,
                    &acrylic_pal(false, opacity),
                    test_box_rect(),
                    image,
                );
                let reference = {
                    // O mesmo `punch_pal` que não conhece o campo novo.
                    let pal = punch_pal(opacity, false);
                    assert!(!pal.acrylic);
                    acrylic_primitives(&mut m, &pal, test_box_rect(), image)
                };
                assert_eq!(format!("{off:?}"), format!("{reference:?}"));
                assert!(blurred_masks(&off).is_empty());
            }
        }
    }

    /// Com o acrílico, a única diferença da lista é **uma** primitiva a mais,
    /// o `BlurredBackdrop`; o resto, na mesma ordem.
    #[test]
    fn the_acrylic_adds_exactly_one_blurred_backdrop_and_changes_nothing_else() {
        let mut m = porecatu_render::TextMeasurer::new();
        let off = acrylic_primitives(
            &mut m,
            &acrylic_pal(false, 0.6),
            test_box_rect(),
            Some(image_paint()),
        );
        let on = acrylic_primitives(
            &mut m,
            &acrylic_pal(true, 0.6),
            test_box_rect(),
            Some(image_paint()),
        );
        assert_eq!(on.len(), off.len() + 1);
        let without_blur: Vec<_> = on
            .iter()
            .filter(|p| !matches!(p, Primitive::BlurredBackdrop { .. }))
            .collect();
        assert_eq!(
            format!("{without_blur:?}"),
            format!("{:?}", off.iter().collect::<Vec<_>>())
        );
    }

    /// Sombra, depois o desfoque, depois o fundo do quadro, a imagem do
    /// terminal, o fundo de célula e o texto (ADR-0068 §6).
    #[test]
    fn the_blurred_backdrop_sits_between_the_shadow_and_the_frame_fill() {
        let mut m = porecatu_render::TextMeasurer::new();
        let out = acrylic_primitives(
            &mut m,
            &acrylic_pal(true, 0.6),
            test_box_rect(),
            Some(image_paint()),
        );
        let blurred = position(&out, |p| matches!(p, Primitive::BlurredBackdrop { .. })).unwrap();
        // A sombra são `RoundedQuad`s pretos empilhados; o fundo do quadro é o
        // `RoundedQuad` com a cor do terminal.
        let first_shadow = position(&out, |p| matches!(p, Primitive::RoundedQuad(_))).unwrap();
        let frame = position(
            &out,
            |p| matches!(p, Primitive::RoundedQuad(q) if q.color.r > 0.0 || q.color.g > 0.0 || q.color.b > 0.0),
        )
        .unwrap();
        let image = position(&out, |p| matches!(p, Primitive::Image { .. })).unwrap();
        // Translúcido, o fundo da célula também é `RoundedQuad` (o vermelho).
        let cell_bg = position(
            &out,
            |p| matches!(p, Primitive::RoundedQuad(q) if q.rect != test_box_rect() && q.color.r > 0.7),
        )
        .unwrap();
        let text = position(&out, |p| matches!(p, Primitive::Text(_))).unwrap();
        assert!(first_shadow < blurred, "sombra abaixo do desfoque");
        assert!(blurred < frame, "fundo do quadro acima do desfoque");
        assert!(frame < image, "imagem do terminal acima do fundo");
        assert!(image < cell_bg && cell_bg < text);
        // A imagem do terminal não é desfocada: continua uma `Image` nítida.
        assert_eq!(blurred_masks(&out).len(), 1);
    }

    #[test]
    fn the_blurred_backdrop_is_the_frame_rect_with_the_frame_radius() {
        let mut m = porecatu_render::TextMeasurer::new();
        let style = TabBarStyle::DEFAULT;
        let box_rect = Rect {
            x: 6.0,
            y: 52.0,
            width: 400.0,
            height: 300.0,
        };
        let out = acrylic_primitives(&mut m, &acrylic_pal(true, 0.6), box_rect, None);
        assert_eq!(
            blurred_masks(&out),
            vec![(box_rect, style.terminal_frame_corner_radius)]
        );
    }

    /// Dois painéis vizinhos: cada um desenha o desfoque com a máscara do
    /// próprio quadro, e as duas máscaras não se tocam -- o vão fica de fora
    /// (a continuidade vem da amostragem por coordenada de tela).
    #[test]
    fn two_neighbouring_panes_mask_only_their_own_frames() {
        let mut m = porecatu_render::TextMeasurer::new();
        let left = Rect {
            x: 6.0,
            y: 52.0,
            width: 200.0,
            height: 300.0,
        };
        let right = Rect {
            x: 212.0,
            y: 52.0,
            width: 200.0,
            height: 300.0,
        };
        let pal = acrylic_pal(true, 0.6);
        let mut all = acrylic_primitives(&mut m, &pal, left, None);
        all.extend(acrylic_primitives(&mut m, &pal, right, None));
        let masks: Vec<Rect> = blurred_masks(&all)
            .into_iter()
            .map(|(rect, _)| rect)
            .collect();
        assert_eq!(masks, vec![left, right]);
        assert!(left.x + left.width < right.x, "há um vão entre os quadros");
    }

    // ---- imagem da janela sob o quadro (revisão do ADR-0062 §4) -------

    /// Paleta de terminal a `opacity`, com ou sem furo até o desktop.
    fn punch_pal(opacity: f64, punch: bool) -> ResolvedTermPalette {
        let mut config = porecatu_config::Config::default();
        config.terminal.background_opacity = opacity;
        let mut pal = ResolvedTermPalette::from_config(&config);
        pal.backdrop_punch = punch;
        pal
    }

    /// Com imagem da janela, `lib.rs` desliga o furo: o fundo translúcido do
    /// quadro e o de uma célula com cor própria se misturam (`RoundedQuad`)
    /// sobre o que está embaixo -- a imagem da janela, na cabeça de
    /// `Layer::Grid` --, nunca `Backdrop`, e o quadro não desenha imagem
    /// nenhuma da janela por conta própria.
    #[test]
    fn without_the_punch_a_translucent_frame_blends_over_what_is_underneath() {
        let mut m = porecatu_render::TextMeasurer::new();
        let metrics = cell(&mut m);
        let mut snap = snapshot("ab");
        snap.cells[0].bg = porecatu_term::TermColor::Rgb {
            r: 200,
            g: 60,
            b: 60,
        };
        let out = build_primitives_with_image(
            &snap,
            metrics,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &punch_pal(0.6, false),
            test_cursor(),
            &mut m,
            &[],
            None,
        );
        assert!(
            !out.iter().any(|p| matches!(p, Primitive::Backdrop(_))),
            "nada fura até o desktop"
        );
        assert!(!out.iter().any(|p| matches!(p, Primitive::Image { .. })));
        let fill = out
            .iter()
            .find_map(|p| match p {
                Primitive::RoundedQuad(q) if q.rect == test_box_rect() && q.color.a > 0.0 => {
                    Some(q)
                }
                _ => None,
            })
            .expect("o fundo do quadro");
        assert!((fill.color.a - 0.6).abs() < 1e-6);
    }

    #[test]
    fn zero_effective_alpha_paints_no_image() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell_metrics = cell(&mut m);
        let mut config = porecatu_config::Config::default();
        config.terminal.background_image.opacity = 0.0;
        let pal = ResolvedTermPalette::from_config(&config);
        let out = build_primitives_with_image(
            &snapshot("a"),
            cell_metrics,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &pal,
            test_cursor(),
            &mut m,
            &[],
            Some(image_paint()),
        );
        assert!(!out.iter().any(|p| matches!(p, Primitive::Image { .. })));
    }

    #[test]
    fn the_image_alpha_is_opacity_times_background_opacity() {
        let alpha = |opacity: f32, background: f64| {
            let mut config = porecatu_config::Config::default();
            config.terminal.background_image.opacity = opacity;
            config.terminal.background_opacity = background;
            ResolvedTermPalette::from_config(&config).background_image_alpha()
        };
        // O exemplo do RF-17.12: terminal a 0.8, imagem a 0.5 -> 0.4.
        assert!((alpha(0.5, 0.8) - 0.4).abs() < 1e-6);
        assert_eq!(alpha(1.0, 1.0), 1.0);
        assert!((alpha(1.0, 0.5) - 0.5).abs() < 1e-6, "nunca opaca");
        assert!((alpha(0.35, 0.6) - 0.21).abs() < 1e-6);
        assert_eq!(alpha(0.0, 0.7), 0.0);
        assert_eq!(alpha(0.9, 0.0), 0.0);
        // Fora da faixa é limitada, não propaga.
        assert_eq!(alpha(5.0, 1.0), 1.0);
        assert_eq!(alpha(-1.0, 1.0), 0.0);
    }

    #[test]
    fn the_mode_and_opacity_come_from_the_resolved_palette() {
        let mut config = porecatu_config::Config::default();
        config.terminal.background_image.mode = porecatu_config::BackgroundImageMode::Tile;
        let pal = ResolvedTermPalette::from_config(&config);
        let mut m = porecatu_render::TextMeasurer::new();
        let cell_metrics = cell(&mut m);
        let out = build_primitives_with_image(
            &snapshot("a"),
            cell_metrics,
            SIZE,
            Rect {
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 200.0,
            },
            &TabBarStyle::DEFAULT,
            &pal,
            test_cursor(),
            &mut m,
            &[],
            Some(image_paint()),
        );
        let Some(Primitive::Image { repeat, uv, .. }) = out
            .iter()
            .find(|p| matches!(p, Primitive::Image { .. }))
            .cloned()
        else {
            panic!("sem imagem");
        };
        // 400x200 de quadro sobre uma imagem natural de 200x100: 2x2 ladrilhos.
        assert!(repeat);
        assert_eq!((uv.width, uv.height), (2.0, 2.0));
    }

    /// Regressão: `row_y + metrics.height` (fim de uma linha) e `y_offset +
    /// (row + 1) as f32 * metrics.height` (início da próxima) são duas
    /// contas matematicamente iguais que podem divergir por 1 ULP de ponto
    /// flutuante -- depois do arredondamento por quad em
    /// `porecatu-render/quad.rs` (que arredonda os dois cantos de **um**
    /// quad, sem saber que o vizinho deveria compartilhar a mesma borda),
    /// isso vira uma costura de 1px numa linha específica, que muda de
    /// lugar conforme `y_offset` (ex.: barra de status ligada/desligada).
    /// `row_top`/`col_left` fecham isso por construção -- este teste varre
    /// várias combinações de tamanho de fonte/offset pra pegar de volta se
    /// alguém reintroduzir a conta duplicada em vez de reusar a função.
    #[test]
    fn adjacent_row_and_column_backgrounds_share_an_exact_edge() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cols = 3;
        let rows = 6;
        let cells = vec![
            Cell {
                bg: porecatu_term::TermColor::Rgb {
                    r: 200,
                    g: 60,
                    b: 60,
                },
                ..Cell::default()
            };
            rows * cols
        ];
        let snap = GridSnapshot {
            cols,
            rows,
            cells,
            ..GridSnapshot::default()
        };

        for size in [13.0_f32, 14.0, 14.3, 15.7, 16.0, 18.25] {
            for y in [0.0_f32, 1.0, 33.0, 52.3, 100.7] {
                let (width, height) = m.measure_mono_cell(size, size * 1.2);
                let cell_metrics = CellMetrics { width, height };
                let box_rect = Rect {
                    x: 0.0,
                    y,
                    width: 1000.0,
                    height: 1000.0,
                };
                let out = build_primitives(
                    &snap,
                    cell_metrics,
                    size,
                    box_rect,
                    &TabBarStyle::DEFAULT,
                    &test_term_pal(),
                    test_cursor(),
                    &mut m,
                    &[],
                );

                let mut by_col: HashMap<i64, Vec<(f32, f32)>> = HashMap::new();
                for p in &out {
                    if let Primitive::Quad(q) = p {
                        by_col
                            .entry((q.rect.x * 1024.0).round() as i64)
                            .or_default()
                            .push((q.rect.y, q.rect.y + q.rect.height));
                    }
                }
                for edges in by_col.values_mut() {
                    edges.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                    for w in edges.windows(2) {
                        assert_eq!(
                            w[0].1, w[1].0,
                            "costura entre linhas em size={size} y_offset={y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn plain_ascii_line_stays_a_single_run() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        let out = build_primitives(
            &snapshot("cargo build"),
            cell,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
        );
        let runs = runs(&out);
        assert_eq!(runs.len(), 1, "esperava um run só, veio {runs:?}");
        assert_eq!(runs[0].1, "cargo build");
        assert_eq!(runs[0].2, SIZE);
    }

    /// A regressão que esta correção desfaz. `metrics.width` chega à
    /// pintura **arredondado ao pixel físico**
    /// (`snap_cell_metrics_to_pixel_grid`), e o teste de grade comparava
    /// contra ele: em escala 1.0 a diferença é meio pixel, dez vezes a
    /// tolerância, então toda célula reprovava. Cada caractere virava um
    /// `TextRun` próprio, com um shaping sem cache cada -- ~4000 por frame
    /// numa grade 80x24, contra ~24. O helper `cell` acima não arredonda,
    /// e foi por isso que os testes existentes não pegaram nada.
    ///
    /// Toda escala aqui, não só a do desenvolvedor: é justamente onde o
    /// arredondamento cai que o bug aparecia ou não.
    #[test]
    fn snapped_cell_metrics_still_yield_one_run_per_line() {
        let mut m = porecatu_render::TextMeasurer::new();
        let (width, height) = m.measure_mono_cell(SIZE, SIZE * 1.75);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let cell = crate::snap_cell_metrics_to_pixel_grid(width, height, scale);
            let out = build_primitives(
                &snapshot("cargo build --workspace"),
                cell,
                SIZE,
                test_box_rect(),
                &TabBarStyle::DEFAULT,
                &test_term_pal(),
                test_cursor(),
                &mut m,
                &[],
            );
            let runs = runs(&out);
            assert_eq!(
                runs.len(),
                1,
                "escala {scale}: celula {} contra avanco natural {width},                  a linha quebrou em {} runs",
                cell.width,
                runs.len()
            );
        }
    }

    /// Box drawing, blocos e **braille** a Iosevka cobre inteiros, no
    /// avanço da célula (ADR-0025) -- nenhum deles pode disparar a
    /// quebra, senão as molduras do Claude Code e os gráficos do `btop`
    /// virariam um run por caractere.
    #[test]
    fn box_drawing_and_braille_travel_in_the_shared_run() {
        let mut m = porecatu_render::TextMeasurer::new();
        let out = build_primitives(
            &snapshot("\u{250C}\u{2500}\u{2510}\u{2588}\u{283F}\u{28FF}"),
            cell(&mut porecatu_render::TextMeasurer::new()),
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
        );
        assert_eq!(runs(&out).len(), 1);
    }

    /// Um caractere fora da face embutida no meio da linha. Com a IBM
    /// Plex Mono esse era o caso do braille dos gráficos do `btop`; a
    /// Iosevka cobre braille (ADR-0025), então o teste usa um emoji, que
    /// segue vindo do sistema por decisão (nem a Iosevka nem o recorte o
    /// incluem). O que se verifica é o mecanismo: run próprio, ancorado
    /// no `x` da célula, com o texto seguinte de volta na célula certa.
    #[test]
    fn fallback_char_gets_its_own_run_anchored_to_its_cell() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        let out = build_primitives(
            &snapshot("ab\u{1F600}cd"),
            cell,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
        );
        let runs = runs(&out);
        assert_eq!(runs.len(), 3, "esperava tres runs, veio {runs:?}");

        let padding = TabBarStyle::DEFAULT.terminal_frame_padding;
        assert_eq!(runs[0].1, "ab");
        assert_eq!(runs[0].0, padding);

        assert_eq!(runs[1].1, "\u{1F600}");
        // A origem do run pode sair do `x` da célula (`place_fallback`
        // centra a tinta); o que não pode é a tinta sair da célula.
        if let Some(ink) = m.ink_em('\u{1F600}', FontFace::Mono { bold: false }) {
            let left = runs[1].0 + ink.left * runs[1].2;
            let right = runs[1].0 + ink.right * runs[1].2;
            let cell_x = padding + 2.0 * cell.width;
            assert!(
                left >= cell_x - 0.5 && right <= cell_x + cell.width + 0.5,
                "glyph de fallback fora da celula dele: {left}..{right}"
            );
        }

        assert_eq!(runs[2].1, "cd");
        assert_eq!(
            runs[2].0,
            padding + 3.0 * cell.width,
            "texto depois do fallback saiu da grade"
        );
    }

    /// E o glyph de fallback é encolhido para não invadir a célula
    /// seguinte -- a **tinta** dele, que é o que se vê; o avanço da fonte de
    /// onde ele veio pode ser bem maior que ela.
    #[test]
    fn fallback_char_is_shrunk_to_fit_its_cell() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        let out = build_primitives(
            &snapshot("\u{1F600}"),
            cell,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            test_cursor(),
            &mut m,
            &[],
        );
        let runs = runs(&out);
        assert_eq!(runs.len(), 1);
        let size = runs[0].2;
        let Some(ink) = m.ink_em('\u{1F600}', FontFace::Mono { bold: false }) else {
            return; // sem fonte de emoji na máquina: nada pintado, nada a medir
        };
        let width = ink.width() * size;
        // Folga em pixels, não `ADVANCE_TOLERANCE` -- essa constante é em
        // fração da em, e aqui se compara largura desenhada com largura de
        // célula. Meio pixel cobre o arredondamento da rasterização.
        assert!(
            width <= cell.width + 0.5,
            "glyph de fallback com {width} numa celula de {}",
            cell.width
        );
    }

    /// Com a célula seguinte vazia, um glyph de fallback de uma célula usa
    /// as duas (`next_cell_is_blank`): o `⚠ ` que os programas escrevem
    /// sai inteiro, não a menos da metade. Sem o espaço, continua numa só.
    #[test]
    fn fallback_char_followed_by_a_blank_cell_may_use_both() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        let font = FontFace::Mono { bold: false };
        let Some(ink) = m.ink_em('\u{1F600}', font) else {
            return; // sem fonte de emoji na máquina
        };
        let drawn = |text: &str, m: &mut porecatu_render::TextMeasurer| {
            let out = build_primitives(
                &snapshot(text),
                cell,
                SIZE,
                test_box_rect(),
                &TabBarStyle::DEFAULT,
                &test_term_pal(),
                test_cursor(),
                m,
                &[],
            );
            runs(&out)[0].2
        };

        let spilled = drawn("\u{1F600} a", &mut m);
        let width = ink.width() * spilled;
        assert!(width > cell.width + 0.5, "nao usou a celula vazia: {width}");
        assert!(
            width <= 2.0 * cell.width + 0.5,
            "passou de duas celulas: {width}"
        );

        let glued = drawn("\u{1F600}a", &mut m);
        assert!(ink.width() * glued <= cell.width + 0.5);
        assert!(glued < spilled);
    }

    fn slot(spill: Option<f32>) -> FallbackSlot {
        FallbackSlot {
            x: 100.0,
            y: 50.0,
            width: 8.0,
            height: 20.0,
            spill,
        }
    }

    fn ink(left: f32, right: f32, top: f32, bottom: f32) -> InkBox {
        InkBox {
            left,
            right,
            top,
            bottom,
        }
    }

    /// O caso do `⏵` da Segoe UI Symbol: avança 1 em, mas a tinta cabe na
    /// célula. Sai no tamanho da fonte; se a tinta já está dentro da célula
    /// na posição natural, fica nela.
    #[test]
    fn ink_that_fits_keeps_the_font_size_and_position() {
        let (origin, size) = place_fallback(ink(0.1, 0.4, 0.3, 0.9), 16.0, slot(None));
        assert_eq!(size, 16.0);
        assert_eq!(origin, (100.0, 50.0));
    }

    /// Tinta que cabe, mas que a fonte põe para fora da célula (sobra de
    /// avanço à esquerda): empurrada para dentro pelo mínimo, sem encolher
    /// e sem recentrar -- o deslocamento é do tamanho do excesso.
    #[test]
    fn ink_that_fits_but_sits_outside_is_pushed_inside() {
        // 0.4 a 0.7 em a 16 px: 6.4 a 11.2 px, numa célula de 8.
        let (origin, size) = place_fallback(ink(0.4, 0.7, 0.3, 0.9), 16.0, slot(None));
        assert_eq!(size, 16.0);
        let right = origin.0 + 0.7 * 16.0;
        assert!((right - 108.0).abs() < 1e-4, "{right}");
    }

    /// O braille do `btop` vindo da Segoe UI Symbol (fonte configurada sem
    /// braille): a tinta de `⡇` cabe na célula, a de `⣿` sai medida um fio
    /// além dela pela borda de antialias da rasterização. Os dois têm a
    /// coluna esquerda no mesmo lugar da fonte, e ela tem de continuar no
    /// mesmo lugar na tela -- recentrar só o `⣿` fazia o gráfico dançar
    /// conforme rolava.
    #[test]
    fn braille_patterns_keep_their_columns_put() {
        let left_column = ink(0.154, 0.325, 0.2, 1.17);
        let full = ink(0.154, 0.605, 0.2, 1.17);
        for spill in [None, Some(8.4)] {
            let slot = FallbackSlot {
                x: 100.0,
                y: 50.0,
                width: 8.4,
                height: 17.0,
                spill,
            };
            let (a, size_a) = place_fallback(left_column, 14.0, slot);
            let (b, size_b) = place_fallback(full, 14.0, slot);
            assert_eq!(size_a, size_b, "{spill:?}");
            let left_a = a.0 + left_column.left * size_a;
            let left_b = b.0 + full.left * size_b;
            assert!(
                (left_a - left_b).abs() <= 0.1,
                "coluna esquerda andou {} px ({spill:?})",
                left_b - left_a
            );
            assert_eq!(a.1, b.1, "{spill:?}");
        }
    }

    /// Passar da célula só pela folga da rasterização não toma a célula
    /// vazia nem encolhe o glyph; passar de verdade, sim.
    #[test]
    fn spill_needs_more_than_raster_slack() {
        let slack = porecatu_render::INK_SLACK_EM * 16.0;
        let hair = (8.0 + slack / 2.0) / 16.0;
        let (origin, size) = place_fallback(ink(0.0, hair, 0.2, 1.0), 16.0, slot(Some(8.0)));
        assert_eq!(size, 16.0);
        let right = origin.0 + hair * 16.0;
        assert!(
            origin.0 >= 100.0 - slack && right <= 108.0 + slack,
            "{origin:?}..{right}"
        );

        let (origin, size) = place_fallback(ink(0.0, 0.9, 0.2, 1.0), 16.0, slot(Some(8.0)));
        assert_eq!(size, 16.0);
        assert!(origin.0 + 0.9 * 16.0 > 108.0, "nao transbordou");
    }

    /// Mais larga que a célula, sem célula vazia ao lado: encolhe até a
    /// tinta caber na célula.
    #[test]
    fn wide_ink_without_spill_shrinks_to_the_cell() {
        let (origin, size) = place_fallback(ink(0.1, 1.1, 0.2, 1.0), 16.0, slot(None));
        assert!((size - 8.0).abs() < 1e-4, "{size}");
        let left = origin.0 + 0.1 * size;
        let right = origin.0 + 1.1 * size;
        assert!(
            left >= 100.0 - 1e-4 && right <= 108.0 + 1e-4,
            "{left}..{right}"
        );
    }

    /// Com a célula seguinte vazia, a mesma tinta cabe nas duas e sai no
    /// tamanho da fonte, centrada nelas.
    #[test]
    fn wide_ink_with_spill_uses_two_cells() {
        // 0.0 a 0.9 em a 16 px: 14.4 px, em 16 de espaço.
        let (origin, size) = place_fallback(ink(0.0, 0.9, 0.2, 1.0), 16.0, slot(Some(8.0)));
        assert_eq!(size, 16.0);
        assert_eq!(origin, (100.0, 50.0));

        // Mais larga que duas células: encolhe até elas, centrada.
        let (origin, size) = place_fallback(ink(0.2, 1.4, 0.2, 1.0), 16.0, slot(Some(8.0)));
        assert!((size - 16.0 / 1.2 * 1.0).abs() < 1e-3, "{size}");
        let left = origin.0 + 0.2 * size;
        assert!((left - 100.0).abs() < 1e-3, "{left}");
    }

    /// A célula vazia só entra se a tinta não cabe na própria: um glyph
    /// estreito não é centrado em duas células.
    #[test]
    fn spill_is_not_used_when_the_ink_fits_its_cell() {
        let (origin, size) = place_fallback(ink(0.4, 0.7, 0.3, 0.9), 16.0, slot(Some(8.0)));
        assert_eq!(size, 16.0);
        let right = origin.0 + 0.7 * 16.0;
        assert!(right <= 108.0 + 1e-4, "{right}");
    }

    /// Encolher é em torno do centro da tinta no tamanho cheio -- um
    /// símbolo no meio da linha continua no meio -- e o que passa da altura
    /// da linha encolhe até ela e é empurrado para dentro.
    #[test]
    fn shrinking_keeps_the_ink_centre_and_stays_inside_the_row() {
        let full = ink(0.0, 1.0, 0.25, 0.75);
        let (origin, size) = place_fallback(full, 16.0, slot(None));
        let centre = origin.1 + 0.5 * size;
        assert!((centre - (50.0 + 0.5 * 16.0)).abs() < 1e-4, "{centre}");

        let tall = ink(0.0, 0.4, -0.2, 1.4);
        let (origin, size) = place_fallback(tall, 16.0, slot(None));
        let top = origin.1 + -0.2 * size;
        let bottom = origin.1 + 1.4 * size;
        assert!(
            top >= 50.0 - 1e-4 && bottom <= 70.0 + 1e-4,
            "{top}..{bottom}"
        );
    }

    #[test]
    fn spill_needs_a_blank_narrow_neighbour() {
        let blank = |text: &str, col: usize| {
            let snap = snapshot(text);
            next_cell_is_blank(&snap, 0, col, snap.cols, &snap.cells[col])
        };
        assert!(blank("x a", 0));
        assert!(!blank("xa", 0));
        assert!(!blank("x", 0), "ultima coluna");

        let mut snap = snapshot("x  ");
        snap.cells[0].flags = CellFlags::WIDE;
        assert!(
            !next_cell_is_blank(&snap, 0, 0, 3, &snap.cells[0]),
            "largo nunca transborda"
        );

        let mut snap = snapshot("x  ");
        snap.cells[1].flags = CellFlags::WIDE_SPACER;
        assert!(!next_cell_is_blank(&snap, 0, 0, 3, &snap.cells[0]));
    }

    fn snapshot_with_cursor(shape: CursorShape) -> GridSnapshot {
        let mut snap = snapshot("x");
        snap.cursor = porecatu_term::Cursor {
            position: Some((0, 0)),
            shape,
            visible: true,
            blinking: false,
        };
        snap
    }

    fn cursor_primitives(snapshot: &GridSnapshot, cursor: CursorAppearance) -> Vec<Primitive> {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        build_primitives(
            snapshot,
            cell,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            cursor,
            &mut m,
            &[],
        )
    }

    /// RF-5.22: formato bloco, com foco, é um `Quad` preenchido cobrindo a
    /// célula inteira -- o desenho de sempre, sem regressão.
    #[test]
    fn block_cursor_focused_is_a_filled_quad() {
        let out = cursor_primitives(
            &snapshot_with_cursor(CursorShape::Block),
            CursorAppearance {
                color: TRANSPARENT,
                width: 7.0,
                hollow: false,
                blink_on: true,
            },
        );
        assert!(matches!(out.last(), Some(Primitive::Quad(_))));
    }

    /// RF-5.24: sem foco e `unfocused_hollow` ligado, o bloco sai vazado --
    /// contorno, não preenchimento.
    #[test]
    fn block_cursor_hollow_is_an_outlined_rounded_quad() {
        let out = cursor_primitives(
            &snapshot_with_cursor(CursorShape::Block),
            CursorAppearance {
                color: TRANSPARENT,
                width: 7.0,
                hollow: true,
                blink_on: true,
            },
        );
        match out.last() {
            Some(Primitive::RoundedQuad(q)) => {
                // 1px da espec §2.7.1, não a `width` do beam (7).
                assert_eq!(q.border_width, HOLLOW_CURSOR_BORDER_WIDTH);
                assert_eq!(q.color, TRANSPARENT);
            }
            other => panic!("esperava RoundedQuad vazado, veio {other:?}"),
        }
    }

    /// RF-5.22: DECSCUSR pedindo `HollowBlock` sai vazado mesmo com a
    /// janela em foco -- `hollow: false` não sobrepõe o formato do motor.
    #[test]
    fn decscusr_hollow_block_is_outlined_even_when_focused() {
        let out = cursor_primitives(
            &snapshot_with_cursor(CursorShape::HollowBlock),
            CursorAppearance {
                color: TRANSPARENT,
                width: 7.0,
                hollow: false,
                blink_on: true,
            },
        );
        assert!(matches!(out.last(), Some(Primitive::RoundedQuad(_))));
    }

    /// RF-5.22: barra vertical usa `cursor.width` como largura do traço, não
    /// a largura da célula inteira.
    #[test]
    fn beam_cursor_uses_configured_stroke_width() {
        let out = cursor_primitives(
            &snapshot_with_cursor(CursorShape::Beam),
            CursorAppearance {
                color: TRANSPARENT,
                width: 3.0,
                hollow: false,
                blink_on: true,
            },
        );
        match out.last() {
            Some(Primitive::Quad(q)) => assert_eq!(q.rect.width, 3.0),
            other => panic!("esperava Quad da barra, veio {other:?}"),
        }
    }

    /// RF-5.22: sublinhado usa `cursor.width` como altura do traço, colado
    /// na base da célula.
    #[test]
    fn underline_cursor_sits_at_the_bottom_of_the_cell() {
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        let out = build_primitives(
            &snapshot_with_cursor(CursorShape::Underline),
            cell,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &test_term_pal(),
            CursorAppearance {
                color: TRANSPARENT,
                width: 2.0,
                hollow: false,
                blink_on: true,
            },
            &mut m,
            &[],
        );
        let cursor_height = SIZE * CURSOR_HEIGHT_RATIO;
        match out.last() {
            Some(Primitive::Quad(q)) => {
                assert_eq!(q.rect.height, 2.0);
                assert_eq!(
                    q.rect.y,
                    TabBarStyle::DEFAULT.terminal_frame_padding + cursor_height - 2.0
                );
            }
            other => panic!("esperava Quad do sublinhado, veio {other:?}"),
        }
    }

    /// Sem foco, barra e sublinhado também viram o contorno do bloco --
    /// `unfocused_hollow` não pode parecer morta nessas duas formas.
    #[test]
    fn unfocused_beam_and_underline_become_the_hollow_block() {
        for shape in [CursorShape::Beam, CursorShape::Underline] {
            let out = cursor_primitives(
                &snapshot_with_cursor(shape),
                CursorAppearance {
                    color: TRANSPARENT,
                    width: 2.0,
                    hollow: true,
                    blink_on: true,
                },
            );
            assert!(
                matches!(out.last(), Some(Primitive::RoundedQuad(_))),
                "{shape:?} sem foco deveria sair como contorno de bloco"
            );
        }
    }

    /// Fase apagada do piscar: o cursor não é desenhado nesse quadro.
    #[test]
    fn cursor_is_not_drawn_in_the_off_blink_phase() {
        let appearance = |blink_on| CursorAppearance {
            color: TRANSPARENT,
            width: 2.0,
            hollow: false,
            blink_on,
        };
        let on = cursor_primitives(&snapshot_with_cursor(CursorShape::Block), appearance(true));
        let off = cursor_primitives(&snapshot_with_cursor(CursorShape::Block), appearance(false));
        assert_eq!(on.len(), off.len() + 1);
    }

    fn box_fill(opacity: f32, punch: bool) -> Primitive {
        let mut pal = test_term_pal();
        pal.background_opacity = opacity;
        pal.backdrop_punch = punch;
        let mut m = porecatu_render::TextMeasurer::new();
        let cell = cell(&mut m);
        let out = build_primitives(
            &snapshot(" "),
            cell,
            SIZE,
            test_box_rect(),
            &TabBarStyle::DEFAULT,
            &pal,
            test_cursor(),
            &mut m,
            &[],
        );
        out.into_iter()
            .find(|p| match p {
                Primitive::RoundedQuad(q) | Primitive::Backdrop(q) => q.rect == test_box_rect(),
                _ => false,
            })
            .expect("quadro do terminal")
    }

    /// `background_opacity = 1.0` é o desenho de sempre: quadro opaco,
    /// misturado, sem `Backdrop`.
    #[test]
    fn full_opacity_keeps_the_opaque_blended_box() {
        match box_fill(1.0, true) {
            Primitive::RoundedQuad(q) => assert_eq!(q.color.a, 1.0),
            other => panic!("esperava RoundedQuad opaco, veio {other:?}"),
        }
    }

    /// Surface transparente: o fundo translúcido substitui o destino.
    #[test]
    fn translucent_box_on_a_transparent_surface_is_a_backdrop() {
        match box_fill(0.5, true) {
            Primitive::Backdrop(q) => assert!((q.color.a - 0.5).abs() < 1e-6),
            other => panic!("esperava Backdrop, veio {other:?}"),
        }
    }

    /// Surface opaca: o alfa seria ignorado pelo compositor e o resultado
    /// sairia escurecido; o fundo se mistura à barra, sem `Backdrop`.
    #[test]
    fn translucent_box_on_an_opaque_surface_only_blends() {
        match box_fill(0.5, false) {
            Primitive::RoundedQuad(q) => assert!((q.color.a - 0.5).abs() < 1e-6),
            other => panic!("esperava RoundedQuad translúcido, veio {other:?}"),
        }
    }
}
