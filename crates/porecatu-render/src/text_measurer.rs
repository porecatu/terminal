// SPDX-License-Identifier: GPL-3.0-or-later

//! Medição de texto sem GPU (ADR-0018). `TextMeasurer` é dono do
//! `FontSystem` e do `fontdb` com as faces embutidas (ADR-0025),
//! construível sem `wgpu::Device` nem `wgpu::Queue` -- é o que torna o
//! layout da barra de abas a função pura que a seção 7 da arquitetura
//! promete: um teste constrói o seu próprio `TextMeasurer` sem abrir
//! janela.
//!
//! Em runtime, `porecatu-ui` guarda **um** `TextMeasurer` por processo
//! (dentro de [`crate::GpuContext`]) e empresta o `FontSystem` dele ao
//! pipeline de texto no `prepare` -- um `FontSystem` só, nunca dois
//! carregando as mesmas faces em paralelo.

use std::collections::HashMap;

use glyphon::cosmic_text::{Fallback, FeatureTag, FontFeatures, PlatformFallback};
use glyphon::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight, fontdb};
use unicode_script::Script;

use crate::primitives::{FontFace, SansWeight};

// Face do design (ADR-0026, supersede ADR-0025): **Iosevka Fixed** para
// terminal e chrome -- uma família só. O ADR-0025 tinha introduzido a
// Iosevka Aile para o chrome; ela e a Fixed são variantes desenhadas
// diferente dentro da mesma superfamília (Aile é a proporcional/humanista,
// Fixed é a monoespaçada sem ligadura), e lado a lado na barra a diferença
// de desenho lia como duas fontes, não como uma identidade só -- pedido do
// usuário para unificar. Recortada por `scripts/subset-fonts.py`; o
// recorte é permitido porque a OFL da Iosevka **não** tem cláusula de
// Reserved Font Name.
const MONO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/IosevkaFixed-Regular.ttf");
const MONO_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/IosevkaFixed-Medium.ttf");
/// Sexta face: os ícones do chrome (ver [`crate::icon`]). Licença ISC,
/// compatível com a GPLv3.
const ICONS: &[u8] = include_bytes!("../../../assets/fonts/Lucide.ttf");

/// Default de `FontFamilies` -- usado por [`TextMeasurer::new`] (todo teste
/// de layout puro do workspace) e é o mesmo valor que
/// `[terminal.font] family` / `[appearance.tabs] font_family` trazem por
/// default em `porecatu.example.toml` (RF-5.1, RF-4.10): trocar a config não
/// muda nada aqui, só o caminho de produção (`TextMeasurer::with_families`,
/// via `GpuContext::new`).
const DEFAULT_FAMILY: &str = "Iosevka Fixed";
/// Nome interno (`name` ID 1) do `Lucide.ttf` -- minúsculo, como o arquivo
/// declara; `Family::Name` é o que casa a face no `fontdb`. Ícone não é
/// configurável (ADR-0024): a face por trás do chrome nunca muda com a
/// config do usuário.
const ICON_FAMILY: &str = "lucide";

/// Reticências usadas pelo truncamento (RF-1.10).
const ELLIPSIS: char = '…';

/// Famílias resolvidas da config, e o multiplicador de espaçamento entre
/// caracteres do terminal -- o que desce como **parâmetro** em vez de
/// constante (RF-5.1 `[terminal.font] family`, RF-5.2 `fallback`, RF-4.10
/// `[appearance.tabs] font_family`, RF-5.6 `letter_spacing`), porque
/// `porecatu-render` não pode depender de `porecatu-config` (regra de
/// dependência, CLAUDE.md). Quem monta isto é `porecatu-ui`, a partir de
/// `Config`; a face de ícones fica de fora -- não é configurável.
#[derive(Debug, Clone)]
pub struct FontFamilies {
    /// `[terminal.font] family`.
    pub mono: String,
    /// `[terminal.font] fallback`, em ordem -- entra em
    /// [`Fallback::common_fallback`], **depois** do fallback específico de
    /// script (CJK etc.) que a plataforma já resolve, e **antes** do
    /// fallback genérico da plataforma (não o substitui: RF-5.8 exige que
    /// fonte ausente ainda caia numa monoespaçada do sistema, não em nada).
    pub mono_fallback: Vec<String>,
    /// `[appearance.tabs] font_family` -- chrome (título de aba, rótulo de
    /// grupo, menu). `Sans` aqui é o nome do papel, não de uma família
    /// proporcional separada (ADR-0026): por default é o mesmo valor de
    /// `mono`, mas a config permite divergir.
    pub sans: String,
    /// `[terminal.font] letter_spacing` -- fração de `size_px` somada ao
    /// avanço de cada glyph mono (RF-5.6). `0.0` é o default: idêntico ao
    /// comportamento de antes desta etapa.
    pub mono_letter_spacing_em: f32,
}

impl Default for FontFamilies {
    fn default() -> Self {
        Self {
            mono: DEFAULT_FAMILY.to_owned(),
            mono_fallback: Vec::new(),
            sans: DEFAULT_FAMILY.to_owned(),
            mono_letter_spacing_em: 0.0,
        }
    }
}

/// `cosmic_text::Fallback` customizado: a cadeia ordenada do usuário
/// (`[terminal.font] fallback`, RF-5.2) tentada **antes** do fallback comum
/// da plataforma, com fallback de script (CJK etc.) e proibido inalterados
/// -- é o que preserva RF-5.8 ("cai para monoespaçada do sistema") mesmo com
/// a cadeia do usuário exaurida, em vez de substituir a rede de segurança
/// que já existia.
///
/// As strings do usuário precisam ser `&'static str` porque é a assinatura
/// que `Fallback::common_fallback` exige -- `Box::leak` é aceitável aqui
/// porque roda **uma vez**, na construção do `TextMeasurer` do processo
/// (etapa 4/hot reload pode reconstruir isto por recarga de fonte; se
/// virar recarga frequente, revisar).
struct ConfiguredFallback {
    common: Vec<&'static str>,
}

impl ConfiguredFallback {
    fn new(user_chain: &[String]) -> Self {
        let mut common: Vec<&'static str> = user_chain
            .iter()
            .map(|s| -> &'static str { Box::leak(s.clone().into_boxed_str()) })
            .collect();
        common.extend_from_slice(PlatformFallback.common_fallback());
        Self { common }
    }
}

impl Fallback for ConfiguredFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &self.common
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }
}

/// Monta os `Attrs` de shaping para `font`, na família resolvida de
/// `families`.
///
/// Sem `size_px`: `letter_spacing` (RF-5.6) não entra em pixel apesar do
/// nome do campo em `cosmic_text::Attrs::letter_spacing` sugerir isso --
/// achado depurando o drift do `align_mono_advance_to`. `shape.rs`
/// (`x_advance = pos.x_advance/font_scale + letter_spacing_opt.0`) soma o
/// valor bruto direto ao avanço **já normalizado pela em**
/// (`pos.x_advance/font_scale`, tipicamente ~0.5-0.6), e só multiplica a
/// soma inteira por `font_size` depois (`ShapeGlyph::width`). Ou seja: o
/// parâmetro é em **em**, não em pixel -- multiplicar por `size_px` aqui
/// (como este código fazia antes, quando a função ainda recebia esse
/// parâmetro) aplica a escala **duas vezes**: a config `letter_spacing =
/// 0.0` (default) nunca disparava o ramo abaixo, então o bug ficou
/// dormente desde que RF-5.6 existe -- só apareceu quando
/// `align_mono_advance_to` (que corrige o avanço mono pra bater com a
/// grade arredondada, ver o comentário lá) passou a escrever um valor
/// **não-zero** aqui pela primeira vez: um "M" de 6.5px virava 13px (dobro
/// do esperado 7px) em vez de 7px.
pub(crate) fn attrs_for<'a>(font: FontFace, families: &'a FontFamilies) -> Attrs<'a> {
    match font {
        FontFace::Mono { bold } => {
            // A grade assume avanço aditivo (`fits_the_grid`, `paint.rs`):
            // um `TextRun` de várias células não re-mede o avanço real do
            // trecho, confia que cada glyph ocupa exatamente o que
            // `advance_em` mediu isolado. Isso só é garantido *por
            // construção* na Iosevka Fixed embutida, que `subset-fonts.py`
            // recorta sem `kern`/`liga`/`calt`/`dlig`. Uma família
            // configurada pelo usuário (`[terminal.font] family`, RF-5.1)
            // pode ser monoespaçada e ainda trazer `kern` no arquivo --
            // `harfbuzz`/`cosmic-text` aplica a feature por default sempre
            // que a fonte a declara, mesmo sem par nenhum sendo testado por
            // `advance_em` (que mede um caractere isolado, nunca um par).
            // O efeito só aparece com o par certo em cena e cresce com o
            // comprimento da linha -- cada kerning a mais desloca o resto
            // do run, e a checagem de grade não vê nada de errado. Desligar
            // as quatro aqui estende a mesma garantia para qualquer fonte
            // mono, não só a embutida.
            let mut features = FontFeatures::new();
            features.disable(FeatureTag::KERNING);
            features.disable(FeatureTag::STANDARD_LIGATURES);
            features.disable(FeatureTag::CONTEXTUAL_LIGATURES);
            features.disable(FeatureTag::CONTEXTUAL_ALTERNATES);
            features.disable(FeatureTag::DISCRETIONARY_LIGATURES);
            let attrs = Attrs::new()
                .family(Family::Name(&families.mono))
                .weight(if bold { Weight::MEDIUM } else { Weight::NORMAL })
                .font_features(features);
            if families.mono_letter_spacing_em != 0.0 {
                attrs.letter_spacing(families.mono_letter_spacing_em)
            } else {
                attrs
            }
        }
        FontFace::Sans { weight } => {
            let weight = match weight {
                SansWeight::Regular => Weight::NORMAL,
                SansWeight::Medium => Weight::MEDIUM,
                // A Iosevka Fixed só embute 400/500 (ADR-0026); sem um
                // arquivo 600 próprio, o `fontdb` casa pelo peso
                // registrado mais próximo (Medium). Ninguém pede
                // `SemiBold` hoje -- se um widget vier a precisar de um
                // 600 de verdade, `scripts/subset-fonts.py` precisa de
                // `IosevkaFixed-SemiBold.ttf` na lista de faces.
                SansWeight::SemiBold => Weight::SEMIBOLD,
            };
            Attrs::new()
                .family(Family::Name(&families.sans))
                .weight(weight)
        }
        FontFace::System { weight } => {
            let weight = match weight {
                SansWeight::Regular => Weight::NORMAL,
                SansWeight::Medium => Weight::MEDIUM,
                SansWeight::SemiBold => Weight::SEMIBOLD,
            };
            // Genérica `sans-serif`: o `fontdb` a resolve para a família
            // registrada em `set_sans_serif_family` (ver `build`).
            Attrs::new().family(Family::SansSerif).weight(weight)
        }
        FontFace::Icon => Attrs::new()
            .family(Family::Name(ICON_FAMILY))
            .weight(Weight::NORMAL),
    }
}

/// Distância do **topo da caixa de linha** de um `TextRun` até o centro
/// vertical da altura de versal (a tinta do `H`) de `font`, em múltiplos de
/// `size_px`. `None` se o `H` não shapar/rasterizar.
///
/// Existe porque o `cosmic-text` põe a baseline segundo ascent/descent da
/// **própria** face dentro da linha de `size_px * 1.2`: cada família assenta
/// o texto numa altura diferente, e o chrome inteiro centra texto por
/// `origem = centro - size_px / 2`, conta que só acerta para a face cujas
/// métricas casam com ela (a Segoe UI, de ascent alto, saía 1-2px baixa).
/// Medido da rasterização real (baseline do `cosmic-text` e tinta do `H` via
/// `swash`) num tamanho grande, para não herdar o arredondamento ao pixel; o
/// resultado escala linearmente com `size_px`.
pub(crate) fn cap_center_fraction(
    font_system: &mut FontSystem,
    families: &FontFamilies,
    font: FontFace,
) -> Option<f32> {
    use glyphon::SwashCache;

    const REFERENCE_PX: f32 = 200.0;
    let metrics = Metrics::new(REFERENCE_PX, REFERENCE_PX * 1.2);
    let mut buffer = Buffer::new(font_system, metrics);
    buffer.set_size(None, None);
    let attrs = attrs_for(font, families);
    buffer.set_text("H", &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(font_system, false);

    let run = buffer.layout_runs().next()?;
    let glyph = run.glyphs.first()?;
    let physical = glyph.physical((0.0, 0.0), 1.0);
    let mut swash = SwashCache::new();
    let image = swash.get_image_uncached(font_system, physical.cache_key)?;
    // `placement.top` é a tinta acima da baseline (positivo para cima).
    let ink_center_above_baseline =
        image.placement.top as f32 - image.placement.height as f32 / 2.0;
    Some((run.line_y - ink_center_above_baseline) / REFERENCE_PX)
}

/// Caixa da tinta de um texto, em múltiplos de `size_px`, relativa à origem
/// de um `TextRun` desenhado com ele: `x` a partir da posição da pena, `y`
/// para baixo a partir do topo da caixa de linha (`size_px * 1.2`, a mesma
/// de `text.rs`). Escala linearmente com `size_px`.
///
/// Existe porque o **avanço** não diz quanto um glyph de fallback ocupa de
/// verdade: o `⏵` da Segoe UI Symbol avança 1 em e pinta 0.31 em, o `⚠` da
/// Segoe UI Emoji avança 1.37 em e pinta 1.06 em. Encolher pelo avanço
/// deixava o primeiro quase invisível sem necessidade nenhuma.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkBox {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl InkBox {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
}

/// Tamanho em que [`TextMeasurer::ink_em`] rasteriza, antes de normalizar.
/// Grande pelo mesmo motivo de [`cap_center_fraction`]: a `placement` do
/// `swash` vem em pixel inteiro, e o erro de arredondamento cai com o
/// tamanho.
const INK_PROBE_SIZE: f32 = 128.0;

/// Erro máximo de [`TextMeasurer::ink_em`], em fração da em: dois pixels
/// de [`INK_PROBE_SIZE`] -- um do arredondamento da `placement` do
/// `swash` para pixel inteiro, um da borda de antialias, que conta como
/// tinta. Quem compara tinta com a largura da célula usa esta folga, senão
/// um glyph desenhado para encostar na borda (o braille da Segoe UI Symbol
/// termina em 0.599 em, numa célula de 0.6) sai medido além dela.
pub const INK_SLACK_EM: f32 = 2.0 / INK_PROBE_SIZE;

/// Teto do cache de tinta de grafemas compostos. Caractere único tem um
/// conjunto pequeno e estável; cluster é texto arbitrário (ZWJ, combinantes)
/// e não pode crescer sem limite numa sessão longa.
const CLUSTER_INK_CACHE_LIMIT: usize = 1024;

/// Tamanho em que [`TextMeasurer::advance_em`] mede, antes de normalizar
/// pela em. Grande de propósito: o avanço vem do shaping em ponto
/// flutuante, e medir num tamanho de tela deixaria o arredondamento
/// grande perto da tolerância de quem compara com a largura da célula.
const ADVANCE_PROBE_SIZE: f32 = 64.0;

pub struct TextMeasurer {
    font_system: FontSystem,
    /// Famílias e espaçamento resolvidos (RF-5.1, RF-5.2, RF-5.6, RF-4.10) --
    /// ver [`FontFamilies`]. Guardado aqui (não só passado por parâmetro)
    /// porque o cache de `advance_em` abaixo depende deles: mudar de família
    /// sem reconstruir o `TextMeasurer` deixaria o cache com avanços da
    /// família antiga. Sem consumidor de troca em runtime nesta etapa (hot
    /// reload é a etapa 4) -- quando existir, precisa limpar o cache junto.
    families: FontFamilies,
    /// Avanço por caractere, em múltiplos da em. Existe porque a grade
    /// consulta isto **por célula desenhada**, e shapar um caractere por
    /// célula por frame é exatamente a armadilha de performance que o
    /// CLAUDE.md registra. O conjunto de caracteres distintos numa sessão
    /// é pequeno e estável, então o cache satura rápido.
    advance_cache: HashMap<(char, FontFace), f32>,
    /// Tinta por caractere ([`InkBox`]), pelo mesmo motivo do cache de
    /// avanço: a grade consulta isto por célula de fallback desenhada.
    ink_cache: HashMap<(char, FontFace), Option<InkBox>>,
    /// Tinta por grafema composto, com teto ([`CLUSTER_INK_CACHE_LIMIT`]).
    cluster_ink_cache: HashMap<(String, FontFace), Option<InkBox>>,
    /// `[terminal.font] letter_spacing` como a config pediu, sem a correção
    /// de `align_mono_advance_to` -- que vive em
    /// `families.mono_letter_spacing_em` e é refeita a cada tamanho novo a
    /// partir **deste** valor, nunca da correção anterior.
    configured_letter_spacing_em: f32,
    /// RF-5.8/RF-11.25: `[terminal.font] family` configurada que não bateu
    /// com nenhuma face carregada (nem embutida, nem do sistema) -- `Some`
    /// com o nome exatamente como o usuário escreveu. O fallback já
    /// funciona sozinho (a cadeia comum do `fontdb`/`cosmic-text` resolve
    /// pra uma monoespaçada do sistema); isto só existe para quem chama
    /// saber o que avisar. `None` no caminho comum (a Iosevka Fixed
    /// embutida sempre bate).
    missing_mono_family: Option<String>,
}

impl TextMeasurer {
    fn build(families: FontFamilies) -> Self {
        let mut db = fontdb::Database::new();
        for bytes in [MONO_REGULAR, MONO_MEDIUM, ICONS] {
            db.load_font_data(bytes.to_vec());
        }
        db.load_system_fonts();
        // Fonte de interface do sistema (`FontFace::System`). No Linux, a do
        // GNOME ou a `sans-serif` do fontconfig, resolvida aqui porque a do
        // `fontdb` pode nomear uma família que não está instalada
        // (`system_font`).
        #[cfg(target_os = "windows")]
        db.set_sans_serif_family("Segoe UI");
        #[cfg(target_os = "macos")]
        db.set_sans_serif_family("Helvetica Neue");
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
        if let Some(family) = crate::system_font::interface_family(&db) {
            db.set_sans_serif_family(family);
        }
        let missing_mono_family = (!db
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| *name == families.mono)))
        .then(|| families.mono.clone());
        let fallback = ConfiguredFallback::new(&families.mono_fallback);
        let font_system =
            FontSystem::new_with_locale_and_db_and_fallback("en-US".to_string(), db, fallback);
        Self {
            font_system,
            configured_letter_spacing_em: families.mono_letter_spacing_em,
            families,
            advance_cache: HashMap::new(),
            ink_cache: HashMap::new(),
            cluster_ink_cache: HashMap::new(),
            missing_mono_family,
        }
    }

    /// Nome de `[terminal.font] family` quando ela não foi encontrada
    /// (RF-5.8/RF-11.25) -- `porecatu-render` não sabe empilhar aviso
    /// nenhum (não conhece `porecatu-ui::warning`), só entrega o fato; quem
    /// decide onde/como avisar é `porecatu-ui`, uma vez, no primeiro
    /// `GpuContext::new` do processo.
    pub fn missing_mono_family(&self) -> Option<&str> {
        self.missing_mono_family.as_deref()
    }

    /// Registra as faces embutidas e **depois** as do sistema, com as
    /// famílias default (`FontFamilies::default()`) -- usado por todo teste
    /// de layout puro do workspace, que não quer saber de config.
    ///
    /// A ordem de registro é a decisão inteira. O ADR-0016 quer as duas
    /// coisas ao mesmo tempo: as faces do design vencem para as famílias que
    /// ele declara, *e* a cadeia de fallback do RF-5.2 continua vindo do
    /// sistema ("permanece fora do binário"). Carregar as embutidas
    /// primeiro entrega as duas -- o `fontdb` resolve empate de família
    /// pela ordem de registro, então uma cópia do sistema da Iosevka
    /// nunca ganha, e todo o resto do sistema fica disponível para o que
    /// nenhuma face embutida cobre (emoji e CJK, hoje).
    ///
    /// Sem a segunda metade não há fallback **nenhum**: um codepoint fora
    /// das faces embutidas não desenha, sem erro nem tofu. Foi o que
    /// aconteceu na época da IBM Plex com o braille dos gráficos do `btop`
    /// (ela não tinha um só dos 256), com os geométricos e com os
    /// dingbats. A Iosevka cobre os três (ADR-0025), mas a cadeia
    /// continua sendo o que segura o resto do Unicode.
    pub fn new() -> Self {
        Self::build(FontFamilies::default())
    }

    /// Mesma construção, com famílias/fallback/espaçamento vindos da config
    /// do usuário (RF-5.1, RF-5.2, RF-5.6, RF-4.10) -- caminho de produção,
    /// usado por `GpuContext::new`. `porecatu-render` nunca lê `Config`; quem
    /// resolve os campos é `porecatu-ui`.
    pub fn with_families(families: FontFamilies) -> Self {
        Self::build(families)
    }

    /// Avanço de `ch` na face `font`, em múltiplos de `size_px`.
    ///
    /// Serve à grade do terminal para saber se um caractere é desenhado
    /// pela face mono pedida ou por uma de fallback: na mono, todo
    /// caractere avança exatamente uma célula; um glyph que veio do
    /// sistema avança o que a fonte dele mandar -- 1.26 célula num
    /// braille, 2.29 num triângulo geométrico. Sem essa informação, um
    /// caractere de fallback empurra todo o resto da linha para a
    /// direita, e a grade deixa de ser grade.
    pub fn advance_em(&mut self, ch: char, font: FontFace) -> f32 {
        if let Some(&cached) = self.advance_cache.get(&(ch, font)) {
            return cached;
        }
        let mut buffer = [0u8; 4];
        let advance = self.measure_width(ch.encode_utf8(&mut buffer), font, ADVANCE_PROBE_SIZE)
            / ADVANCE_PROBE_SIZE;
        self.advance_cache.insert((ch, font), advance);
        advance
    }

    /// Caixa da tinta de `ch` na face `font` ([`InkBox`], em múltiplos de
    /// `size_px`), `None` se nada é pintado (espaço, glyph ausente).
    ///
    /// Serve à grade para encaixar um glyph de fallback na célula pelo que
    /// ele **pinta**, não pelo que avança. Cacheado: depois da primeira
    /// medição de cada caractere, não rasteriza nada.
    pub fn ink_em(&mut self, ch: char, font: FontFace) -> Option<InkBox> {
        if let Some(&cached) = self.ink_cache.get(&(ch, font)) {
            return cached;
        }
        let mut buffer = [0u8; 4];
        let ink = self.measure_ink(ch.encode_utf8(&mut buffer), font);
        self.ink_cache.insert((ch, font), ink);
        ink
    }

    /// [`Self::ink_em`] para um grafema composto (base + combinantes, ZWJ).
    pub fn cluster_ink_em(&mut self, text: &str, font: FontFace) -> Option<InkBox> {
        let key = (text.to_owned(), font);
        if let Some(&cached) = self.cluster_ink_cache.get(&key) {
            return cached;
        }
        let ink = self.measure_ink(text, font);
        if self.cluster_ink_cache.len() >= CLUSTER_INK_CACHE_LIMIT {
            self.cluster_ink_cache.clear();
        }
        self.cluster_ink_cache.insert(key, ink);
        ink
    }

    /// Rasteriza `text` em [`INK_PROBE_SIZE`] e une a tinta de todos os
    /// glyphs, na mesma conta de posição que o `glyphon` usa para desenhar
    /// (`x = pena + placement.left`, `y = baseline + deslocamento -
    /// placement.top`).
    fn measure_ink(&mut self, text: &str, font: FontFace) -> Option<InkBox> {
        use glyphon::SwashCache;

        if text.is_empty() {
            return None;
        }
        let metrics = Metrics::new(INK_PROBE_SIZE, INK_PROBE_SIZE * 1.2);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(None, None);
        let attrs = attrs_for(font, &self.families);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut swash = SwashCache::new();
        let mut ink: Option<InkBox> = None;
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                let Some(image) =
                    swash.get_image_uncached(&mut self.font_system, physical.cache_key)
                else {
                    continue;
                };
                let placement = image.placement;
                if placement.width == 0 || placement.height == 0 {
                    continue;
                }
                let left = (physical.x + placement.left) as f32;
                let top = run.line_y + physical.y as f32 - placement.top as f32;
                let glyph_ink = InkBox {
                    left,
                    right: left + placement.width as f32,
                    top,
                    bottom: top + placement.height as f32,
                };
                ink = Some(match ink {
                    None => glyph_ink,
                    Some(acc) => InkBox {
                        left: acc.left.min(glyph_ink.left),
                        right: acc.right.max(glyph_ink.right),
                        top: acc.top.min(glyph_ink.top),
                        bottom: acc.bottom.max(glyph_ink.bottom),
                    },
                });
            }
        }
        ink.map(|ink| InkBox {
            left: ink.left / INK_PROBE_SIZE,
            right: ink.right / INK_PROBE_SIZE,
            top: ink.top / INK_PROBE_SIZE,
            bottom: ink.bottom / INK_PROBE_SIZE,
        })
    }

    /// Famílias resolvidas -- usado por `WindowSurface::render` para montar
    /// os `Attrs` do pipeline de texto (`text.rs`) com a mesma família que
    /// mediu a grade, sem duplicar a resolução.
    pub fn families(&self) -> &FontFamilies {
        &self.families
    }

    /// Reconstrói `FontSystem`/`missing_mono_family` para as famílias novas
    /// e limpa `advance_cache` -- exatamente o consumidor de troca em
    /// runtime que o comentário do campo `families` previa. Chamado pelo
    /// hot reload de config (ADR-0030 classe B): `[terminal.font] family`/
    /// `fallback` mudam a largura de célula tanto quanto `size`, mas sem
    /// isto o `TextMeasurer` seguia medindo e desenhando com a família
    /// antiga -- `measure_mono_cell` seria recalculado, só que a partir do
    /// mesmo `FontSystem` de antes.
    pub fn set_families(&mut self, families: FontFamilies) {
        *self = Self::build(families);
    }

    /// `FontSystem` e `FontFamilies` emprestados **juntos**, sem clonar
    /// `FontFamilies` a cada frame (que aloca -- `String`/`Vec<String>` --
    /// no caminho quente do render, a armadilha de performance de sempre).
    /// Um `&mut self` só, com os dois campos projetados aqui dentro: um
    /// getter de cada um sozinho não compõe, porque por fora do `impl` cada
    /// método enxerga `&mut self`/`&self` inteiro, não os campos.
    pub(crate) fn font_system_and_families_mut(&mut self) -> (&mut FontSystem, &FontFamilies) {
        (&mut self.font_system, &self.families)
    }
    /// Largura de avanço de `text` numa face e tamanho, numa linha só, sem
    /// quebra -- é o avanço que se quer medir, não um layout.
    pub fn measure_width(&mut self, text: &str, font: FontFace, size_px: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let metrics = Metrics::new(size_px, size_px * 1.2);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(None, None);
        let attrs = attrs_for(font, &self.families);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        buffer
            .layout_runs()
            .next()
            .map(|run| run.glyphs.iter().map(|glyph| glyph.w).sum())
            .unwrap_or(0.0)
    }

    /// Largura de avanço de `M` na mono e altura de linha pedida -- decide
    /// a largura/altura de célula da grade (a grade é derivada da métrica
    /// de fonte, não o contrário).
    ///
    /// Mede com o espaçamento **configurado**, descartando a correção que
    /// `align_mono_advance_to` tenha feito para o tamanho anterior. Medir
    /// com ela fazia o zoom derivar: a correção de 13px (`+0.5px`) entrava
    /// inteira na medição de 14px, a célula arredondava para 8 em vez de 7,
    /// a correção crescia, e a cada ida e volta de zoom as letras se
    /// afastavam (ou se sobrepunham) mais. Quem chama alinha logo depois.
    pub fn measure_mono_cell(&mut self, size_px: f32, line_height_px: f32) -> (f32, f32) {
        self.reset_mono_alignment();
        let width = self.measure_width("M", FontFace::Mono { bold: false }, size_px);
        (width, line_height_px)
    }

    /// Volta `mono_letter_spacing_em` ao valor da config, sem correção.
    fn reset_mono_alignment(&mut self) {
        if self.families.mono_letter_spacing_em != self.configured_letter_spacing_em {
            self.families.mono_letter_spacing_em = self.configured_letter_spacing_em;
            self.advance_cache.clear();
            // O espaçamento muda a posição do segundo glyph em diante de um
            // cluster; a tinta de um caractere só não depende dele.
            self.cluster_ink_cache.clear();
        }
    }

    /// Corrige `mono_letter_spacing_em` para que o avanço renderizado de
    /// cada glyph mono bata **exatamente** com `target_width_px` -- a
    /// largura de célula já arredondada ao pixel físico
    /// (`snap_cell_metrics_to_pixel_grid` em `porecatu-ui`).
    ///
    /// Sem isto, a grade (posição de coluna, cursor, resize do PTY) usa a
    /// largura **arredondada**, enquanto `text.rs` renderiza cada glyph no
    /// avanço **natural** da fonte -- que só coincide com o arredondado por
    /// acaso (a Iosevka Fixed embutida foi calibrada pra isso, `FONT_SIZE_PX
    /// = 14.0`, ver o comentário em `porecatu-ui`; uma fonte configurada
    /// pelo usuário não tem por que bater). A diferença entre os dois é
    /// pequena por caractere (fração de pixel), mas `paint_row_text` batcha
    /// várias células no mesmo `TextRun` assumindo avanço aditivo -- ela
    /// soma ao longo da linha inteira. É esse acúmulo que faz o cursor
    /// "atrasar" atrás do texto conforme a linha cresce, e um `TextRun` de
    /// cor nova (ex. o `ERROR` de um log colorido) desenhar por cima da
    /// cauda do run anterior: o run anterior renderizou mais largo que as
    /// colunas que a grade contou pra ele.
    ///
    /// Idempotente e sem memória: parte sempre do espaçamento configurado
    /// (nunca da correção de uma chamada anterior), então a mesma chamada
    /// dá o mesmo resultado não importa o histórico de zoom. Precisa ser chamado de novo
    /// sempre que `size_px`/`target_width_px` mudar (fonte, zoom, hot
    /// reload) -- é por isso que existe como método, não só uma conta feita
    /// uma vez na construção.
    pub fn align_mono_advance_to(&mut self, target_width_px: f32, size_px: f32) {
        if size_px <= 0.0 {
            return;
        }
        self.reset_mono_alignment();
        let current_advance_px = self.advance_em('M', FontFace::Mono { bold: false }) * size_px;
        let delta_em = (target_width_px - current_advance_px) / size_px;
        if delta_em.abs() <= f32::EPSILON {
            return;
        }
        self.families.mono_letter_spacing_em += delta_em;
        self.advance_cache.clear();
        self.cluster_ink_cache.clear();
    }

    /// RF-1.10: trunca `text` para caber em `max_width`, cortando por
    /// caractere e acrescentando reticências. Devolve o texto (truncado ou
    /// não) e se houve corte -- o booleano é o que decide se a aba mostra
    /// tooltip.
    ///
    /// **Um shaping**, não um por caractere. A versão anterior remedia o
    /// prefixo a cada caractere (`Buffer` novo + `shape_until_scroll` por
    /// candidato, mais um `String::clone`), e isso roda por aba a cada
    /// layout da barra -- que acontece por frame e por `CursorMoved`. Como
    /// a largura de aba virou fixa, todo título mais longo que o teto caía
    /// nesse laço. Aqui o texto é shapado uma vez e o corte sai do avanço
    /// acumulado dos glyphs.
    ///
    /// Cortar por glyph difere de remedir o prefixo só se houver ligadura
    /// ou kerning entre o último caractere mantido e o primeiro
    /// descartado. As faces do projeto são recortadas mantendo apenas
    /// `ccmp,locl,mark,mkmk` (`scripts/subset-fonts.py`) -- sem `liga`,
    /// `calt` ou `kern`, o avanço é aditivo. Mesma garantia por construção
    /// que o ADR-0025 usa para a variante Fixed.
    pub fn truncate(
        &mut self,
        text: &str,
        font: FontFace,
        size_px: f32,
        max_width: f32,
    ) -> (String, bool) {
        if text.is_empty() {
            return (String::new(), false);
        }

        let metrics = Metrics::new(size_px, size_px * 1.2);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(None, None);
        let attrs = attrs_for(font, &self.families);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let glyphs: Vec<(usize, f32)> = buffer
            .layout_runs()
            .next()
            .map(|run| run.glyphs.iter().map(|g| (g.start, g.w)).collect())
            .unwrap_or_default();

        let total: f32 = glyphs.iter().map(|&(_, w)| w).sum();
        if total <= max_width {
            return (text.to_string(), false);
        }

        let ellipsis_width = self.measure_width(&ELLIPSIS.to_string(), font, size_px);
        let budget = (max_width - ellipsis_width).max(0.0);

        // O corte é o menor `start` entre os glyphs descartados, não o
        // `start` do primeiro deles: sob BiDi a ordem visual dos glyphs não
        // é a ordem de byte do texto, e o mínimo é o único ponto que não
        // deixa para trás um trecho já orçado.
        let mut used = 0.0;
        let mut cut = text.len();
        for &(start, w) in &glyphs {
            if used + w > budget {
                cut = cut.min(start);
            } else {
                used += w;
            }
        }

        let mut result = String::with_capacity(cut + ELLIPSIS.len_utf8());
        result.push_str(&text[..cut]);
        result.push(ELLIPSIS);
        (result, true)
    }

    /// Índice de byte em `text` mais próximo de `local_x` (relativo à
    /// origem do texto, mesma convenção de `origin.0` em `TextRun`) --
    /// o problema inverso de `truncate`: em vez de "onde cortar pra
    /// caber", "que índice está sob este x". Usado por clique/arraste do
    /// mouse num campo de texto pra posicionar cursor/seleção (ADR-0035).
    ///
    /// **Um shaping**, mesma técnica de `truncate` -- sem cache próprio,
    /// porque roda só quando há clique/arraste dentro do campo, não no
    /// caminho quente de frame. Arredonda pro glyph mais próximo: corta na
    /// metade dele, como qualquer editor de texto faz.
    pub fn index_at_offset(
        &mut self,
        text: &str,
        font: FontFace,
        size_px: f32,
        local_x: f32,
    ) -> usize {
        if text.is_empty() || local_x <= 0.0 {
            return 0;
        }

        let metrics = Metrics::new(size_px, size_px * 1.2);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_size(None, None);
        let attrs = attrs_for(font, &self.families);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let mut x = 0.0;
        let glyphs: Vec<(usize, f32, f32)> = buffer
            .layout_runs()
            .next()
            .map(|run| {
                run.glyphs
                    .iter()
                    .map(|g| {
                        let entry = (g.start, x, g.w);
                        x += g.w;
                        entry
                    })
                    .collect()
            })
            .unwrap_or_default();

        for (start, glyph_x, w) in glyphs {
            if local_x < glyph_x + w / 2.0 {
                return start;
            }
        }
        text.len()
    }
}

impl Default for TextMeasurer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: f32 = 12.5;

    /// Regressão: `fits_the_grid`/`paint_row_text` batcham várias células
    /// num `TextRun` só assumindo avanço aditivo -- garantido por
    /// construção na Iosevka Fixed embutida (sem `kern`/ligadura, ver
    /// `subset-fonts.py`), mas não numa fonte de sistema configurada pelo
    /// usuário que ainda tenha essas tabelas. Sem desligar a feature aqui,
    /// um par kernado desloca o resto da linha e a checagem por caractere
    /// isolado nunca vê o problema -- o cursor "atrasa" conforme a linha
    /// cresce. Não depende de uma fonte com `kern` estar disponível em CI:
    /// confere os `Attrs` montados, não o resultado do shaping.
    #[test]
    fn mono_attrs_disable_kerning_and_ligatures() {
        let families = FontFamilies::default();
        let attrs = attrs_for(FontFace::Mono { bold: false }, &families);
        let disabled = [
            FeatureTag::KERNING,
            FeatureTag::STANDARD_LIGATURES,
            FeatureTag::CONTEXTUAL_LIGATURES,
            FeatureTag::CONTEXTUAL_ALTERNATES,
            FeatureTag::DISCRETIONARY_LIGATURES,
        ];
        for tag in disabled {
            assert!(
                attrs
                    .font_features
                    .features
                    .iter()
                    .any(|f| f.tag == tag && f.value == 0),
                "feature {tag:?} deveria estar desligada nos Attrs de FontFace::Mono"
            );
        }
    }

    #[test]
    fn empty_string_measures_zero() {
        let mut m = TextMeasurer::new();
        assert_eq!(
            m.measure_width("", FontFace::Mono { bold: false }, SIZE),
            0.0
        );
    }

    #[test]
    fn longer_text_measures_wider() {
        let mut m = TextMeasurer::new();
        let short = m.measure_width(
            "a",
            FontFace::Sans {
                weight: SansWeight::Regular,
            },
            SIZE,
        );
        let long = m.measure_width(
            "a longer title",
            FontFace::Sans {
                weight: SansWeight::Regular,
            },
            SIZE,
        );
        assert!(long > short);
    }

    /// RF-5.1/RF-5.6: `with_families` é o caminho de produção
    /// (`GpuContext::new`, a partir de `Config`) -- família e
    /// `letter_spacing` diferentes do default precisam ter efeito
    /// mensurável, senão a chave da config não tem consumidor de verdade.
    #[test]
    fn letter_spacing_widens_mono_measurement() {
        let mut default_measurer = TextMeasurer::new();
        let baseline = default_measurer.measure_width("MM", FontFace::Mono { bold: false }, SIZE);

        let mut spaced = TextMeasurer::with_families(FontFamilies {
            mono_letter_spacing_em: 0.5,
            ..FontFamilies::default()
        });
        let spaced_width = spaced.measure_width("MM", FontFace::Mono { bold: false }, SIZE);

        assert!(spaced_width > baseline);
    }

    /// `with_families(FontFamilies::default())` tem de medir exatamente
    /// como `new()` -- é a garantia de que o caminho de produção com a
    /// config default (`letter_spacing = 0.0`, famílias default) não muda
    /// nada, só troca a fonte da medida (ADR-0028: sem mudança de
    /// aparência com a config default).
    #[test]
    fn with_default_families_matches_new() {
        let mut a = TextMeasurer::new();
        let mut b = TextMeasurer::with_families(FontFamilies::default());
        let font = FontFace::Mono { bold: false };
        assert_eq!(
            a.measure_width("porecatu", font, SIZE),
            b.measure_width("porecatu", font, SIZE)
        );
        assert_eq!(
            a.measure_mono_cell(SIZE, SIZE * 1.75),
            b.measure_mono_cell(SIZE, SIZE * 1.75)
        );
    }

    /// RF-5.8/RF-11.25: a família embutida (default) sempre bate -- nunca
    /// avisa no caminho comum.
    #[test]
    fn default_family_is_never_missing() {
        let m = TextMeasurer::new();
        assert_eq!(m.missing_mono_family(), None);
    }

    #[test]
    fn unknown_family_is_reported_by_exact_name() {
        let m = TextMeasurer::with_families(FontFamilies {
            mono: "Uma Fonte Que Não Existe".to_owned(),
            ..FontFamilies::default()
        });
        assert_eq!(m.missing_mono_family(), Some("Uma Fonte Que Não Existe"));
    }

    #[test]
    fn mono_cell_has_positive_size() {
        let mut m = TextMeasurer::new();
        let (width, height) = m.measure_mono_cell(SIZE, SIZE * 1.75);
        assert!(width > 0.0);
        assert_eq!(height, SIZE * 1.75);
    }

    #[test]
    fn truncate_leaves_short_text_untouched() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        let (text, truncated) = m.truncate("vim", font, SIZE, 1000.0);
        assert_eq!(text, "vim");
        assert!(!truncated);
    }

    #[test]
    fn truncate_cuts_long_text_with_ellipsis() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        let full_width = m.measure_width("vim: a very long file name.rs", font, SIZE);
        let (text, truncated) = m.truncate(
            "vim: a very long file name.rs",
            font,
            SIZE,
            full_width / 2.0,
        );
        assert!(truncated);
        assert!(text.ends_with('…'));
        assert!(text.len() < "vim: a very long file name.rs".len());
        assert!(m.measure_width(&text, font, SIZE) <= full_width / 2.0);
    }

    /// A troca do laço por prefixo pelo caminho de um shaping só não pode
    /// mudar onde o corte cai. A referência aqui é a implementação
    /// anterior, escrita à mão: mede cada prefixo e para no primeiro que
    /// estoura o orçamento.
    #[test]
    fn truncate_cuts_where_the_per_prefix_loop_would() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        let titles = [
            "cargo build --workspace",
            "vim: a very long file name.rs",
            r"C:\Projetos\_study\porecatu -- powershell",
            "acentuação e cedilha não podem cortar no meio do byte",
        ];
        for title in titles {
            let full = m.measure_width(title, font, SIZE);
            for divisor in [1.5_f32, 2.0, 3.0, 6.0] {
                let cap = full / divisor;

                let ellipsis_width = m.measure_width(&ELLIPSIS.to_string(), font, SIZE);
                let budget = (cap - ellipsis_width).max(0.0);
                let mut reference = String::new();
                for ch in title.chars() {
                    let mut candidate = reference.clone();
                    candidate.push(ch);
                    if m.measure_width(&candidate, font, SIZE) > budget {
                        break;
                    }
                    reference = candidate;
                }
                reference.push(ELLIPSIS);

                let (got, truncated) = m.truncate(title, font, SIZE, cap);
                assert!(truncated, "{title:?} em {cap} deveria cortar");
                assert_eq!(got, reference, "{title:?} em {cap}");
            }
        }
    }

    /// Corte que cai dentro de um caractere multibyte tem de sair num
    /// limite de caractere -- `LayoutGlyph::start` é indice de byte, e
    /// fatiar no lugar errado é panic, não texto torto.
    #[test]
    fn truncate_respects_char_boundaries() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        let text = "áéíóú çãõ ünïcödé";
        let full = m.measure_width(text, font, SIZE);
        for steps in 1..=20 {
            let (got, _) = m.truncate(text, font, SIZE, full * steps as f32 / 20.0);
            assert!(got.ends_with(ELLIPSIS) || got == text);
        }
    }

    /// Pina `BASELINE_FROM_TOP` na metrica real da face: shapa um icone,
    /// le onde o `cosmic-text` pos a baseline e refaz a conta que a
    /// constante documenta. Quebra se a face de icones trocar de metrica
    /// vertical ou se a altura de linha do projeto sair de `1.2`.
    #[test]
    fn icon_baseline_matches_the_shaped_metrics() {
        let mut m = TextMeasurer::new();
        let size = 10.0_f32;
        let metrics = Metrics::new(size, size * 1.2);
        let mut buffer = Buffer::new(&mut m.font_system, metrics);
        buffer.set_size(None, None);
        let attrs = attrs_for(FontFace::Icon, &m.families);
        buffer.set_text(crate::icon::X.glyph, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut m.font_system, false);

        let run = buffer.layout_runs().next().expect("icone deveria shapar");
        let baseline = (run.line_y - run.line_top) / size;
        assert!(
            (baseline - 1.1).abs() < 0.001,
            "BASELINE_FROM_TOP desatualizado: medido {baseline}"
        );
    }

    /// Regressao: os icones do chrome eram glyphs Unicode (U+2715, U+25B6,
    /// U+25BC) que a IBM Plex Sans nao tem no `cmap`. Como o `fontdb`
    /// nunca carrega fonte do sistema, nao havia fallback e eles nao
    /// desenhavam nada. Medir cada codepoint e o que pega a face sumindo
    /// do binario ou o codepoint mudando de valor.
    #[test]
    fn every_named_icon_has_a_glyph_in_the_icon_face() {
        let mut m = TextMeasurer::new();
        for (name, icon) in crate::icon::ALL {
            let width = m.measure_width(icon.glyph, FontFace::Icon, SIZE);
            assert!(width > 0.0, "icone `{name}` nao tem glyph na face");
        }
    }

    /// Toda glyph desta face avanca 1 em, largura de tinta a parte -- e a
    /// premissa de `Icon::centered_origin` nao medir texto. Se cair, o
    /// centramento horizontal do chrome sai errado em silencio.
    #[test]
    fn every_icon_advances_exactly_one_em() {
        let mut m = TextMeasurer::new();
        for (name, icon) in crate::icon::ALL {
            let advance = m.measure_width(icon.glyph, FontFace::Icon, SIZE);
            assert!(
                (advance - SIZE).abs() < 0.01,
                "icone `{name}` avanca {advance}, nao 1 em ({SIZE})"
            );
        }
    }

    /// Pina a caixa de tinta de cada icone contra a rasterizacao real: o
    /// `swash` devolve onde os pixels de fato caem em volta da origem, e e
    /// dai que saem `ink_width_em`/`ink_height_em`. Sem isto as duas
    /// constantes seriam numero escolhido a olho -- exatamente o que o
    /// CLAUDE.md proibe.
    #[test]
    fn ink_box_of_every_icon_matches_the_rasterized_glyph() {
        use glyphon::{SwashCache, SwashContent};

        let mut m = TextMeasurer::new();
        let mut swash = SwashCache::new();
        // Grande o bastante para o erro de arredondamento do rasterizador
        // (~1px) ficar abaixo da tolerancia de 0.02 em.
        let size = 200.0_f32;

        for (name, icon) in crate::icon::ALL {
            let metrics = Metrics::new(size, size * 1.2);
            let mut buffer = Buffer::new(&mut m.font_system, metrics);
            buffer.set_size(None, None);
            let attrs = attrs_for(FontFace::Icon, &m.families);
            buffer.set_text(icon.glyph, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut m.font_system, false);

            let run = buffer.layout_runs().next().expect("icone deveria shapar");
            let glyph = run.glyphs.first().expect("um glyph");
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let image = swash
                .get_image_uncached(&mut m.font_system, physical.cache_key)
                .expect("icone deveria rasterizar");
            assert_ne!(
                image.content,
                SwashContent::Color,
                "icone `{name}` deveria ser mascara, nao bitmap colorido"
            );
            let placement = image.placement;

            let width_em = placement.width as f32 / size;
            let height_em = placement.height as f32 / size;
            assert!(
                (width_em - icon.ink_width_em).abs() < 0.02,
                "ink_width_em de `{name}` desatualizado: medido {width_em}"
            );
            assert!(
                (height_em - icon.ink_height_em).abs() < 0.02,
                "ink_height_em de `{name}` desatualizado: medido {height_em}"
            );
            // O desenho e centrado na em nos dois eixos -- e o que
            // permite `centered_origin` centrar a em e acertar o desenho
            // com uma constante so, sem dado por icone.
            let center_x = (placement.left as f32 + placement.width as f32 / 2.0) / size;
            let center_y_above_baseline =
                (placement.top as f32 - placement.height as f32 / 2.0) / size;
            assert!(
                (center_x - 0.5).abs() < 0.02,
                "desenho de `{name}` nao e centrado na em em X: {center_x}"
            );
            // Unica excecao: o `monitor-smartphone` desce
            // `MONITOR_SMARTPHONE_DROP_EM` abaixo do centro, e quem o centra
            // compensa (`icon.rs`).
            let expected_y = if name == "monitor-smartphone" {
                0.5 - crate::icon::MONITOR_SMARTPHONE_DROP_EM
            } else {
                0.5
            };
            assert!(
                (center_y_above_baseline - expected_y).abs() < 0.02,
                "desenho de `{name}` nao e centrado na em em Y: {center_y_above_baseline}"
            );
        }
    }

    /// Confirma com dado, não só leitura, a causa 2 da costura de blocos:
    /// se a tinta rasterizada de U+2588 (bloco cheio) cobre a caixa de
    /// avanço da mono inteira, ou sobra bearing/gap numa das bordas. É o
    /// que decide se blocos/box-drawing precisam sair da fonte e virar
    /// geometria nossa (`porecatu-ui/src/box_glyphs.rs`), ou se a correção
    /// de arredondamento de pixel (`porecatu-render/src/quad.rs`) já
    /// bastaria. Roda com `--nocapture` pra ver a folga medida.
    #[test]
    fn full_block_glyph_ink_coverage_of_its_advance_box() {
        use glyphon::{SwashCache, SwashContent};

        let mut m = TextMeasurer::new();
        let mut swash = SwashCache::new();
        let size = 200.0_f32;
        let font = FontFace::Mono { bold: false };

        let advance_em = m.advance_em('█', font);
        let metrics = Metrics::new(size, size * 1.2);
        let mut buffer = Buffer::new(&mut m.font_system, metrics);
        buffer.set_size(None, None);
        let attrs = attrs_for(font, &m.families);
        buffer.set_text("█", &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut m.font_system, false);

        let run = buffer.layout_runs().next().expect("bloco deveria shapar");
        let glyph = run.glyphs.first().expect("um glyph");
        let physical = glyph.physical((0.0, 0.0), 1.0);
        let image = swash
            .get_image_uncached(&mut m.font_system, physical.cache_key)
            .expect("bloco deveria rasterizar");
        assert_ne!(image.content, SwashContent::Color);
        let placement = image.placement;

        let advance_px = advance_em * size;
        let left_gap_px = placement.left as f32;
        let right_gap_px = advance_px - (placement.left as f32 + placement.width as f32);
        // Altura: a caixa vertical do glyph é `size * 1.2` (line height),
        // não `size` -- mesma caixa que `text.rs` usa pra rasterizar.
        let line_height_px = size * 1.2;
        let top_gap_px = line_height_px * 1.1 - placement.top as f32;
        let bottom_gap_px = line_height_px - (top_gap_px + placement.height as f32);

        eprintln!(
            "U+2588 em {size}px: avanço={advance_px:.2}px, tinta {}x{} em ({}, topo {}) -- \
             folga esquerda={left_gap_px:.2}px direita={right_gap_px:.2}px \
             topo={top_gap_px:.2}px baixo={bottom_gap_px:.2}px",
            placement.width, placement.height, placement.left, placement.top,
        );

        // Não afirma "sem folga" -- é exatamente o que este teste existe
        // pra medir. Só protege contra o glyph não rasterizar nada.
        assert!(placement.width > 0 && placement.height > 0);
    }

    #[test]
    fn truncate_tiny_budget_still_returns_ellipsis() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        let (text, truncated) = m.truncate("qualquer coisa", font, SIZE, 0.0);
        assert!(truncated);
        assert_eq!(text, "…");
    }

    #[test]
    fn index_at_offset_at_or_before_zero_is_zero() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        assert_eq!(m.index_at_offset("abc", font, SIZE, 0.0), 0);
        assert_eq!(m.index_at_offset("abc", font, SIZE, -5.0), 0);
    }

    #[test]
    fn index_at_offset_past_the_end_is_the_full_length() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        let width = m.measure_width("abc", font, SIZE);
        assert_eq!(m.index_at_offset("abc", font, SIZE, width + 100.0), 3);
    }

    #[test]
    fn index_at_offset_rounds_to_the_nearest_glyph_boundary() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        // Repetir o mesmo caractere garante glyphs de largura igual --
        // um pouco antes e um pouco depois do centro do glyph do meio
        // devem arredondar para bordas diferentes.
        let one = m.measure_width("a", font, SIZE);
        assert_eq!(m.index_at_offset("aaa", font, SIZE, one * 1.4), 1);
        assert_eq!(m.index_at_offset("aaa", font, SIZE, one * 1.6), 2);
    }

    #[test]
    fn index_at_offset_never_lands_inside_a_multibyte_char() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Sans {
            weight: SansWeight::Regular,
        };
        // "á" é 2 bytes em UTF-8 -- o índice devolvido tem que ser 0 ou 2,
        // nunca 1 (que fatiaria o caractere ao meio).
        let width = m.measure_width("á", font, SIZE);
        let idx = m.index_at_offset("á", font, SIZE, width / 2.0);
        assert!(idx == 0 || idx == 2, "índice {idx} corta o caractere");
    }

    /// Regressão: a `Iosevka Fixed` embutida foi calibrada pra 14px exato
    /// (`FONT_SIZE_PX`, `porecatu-ui`) -- a 13px o avanço natural de `M`
    /// (0.5 em) já não bate pixel inteiro (6.5px), exatamente o cenário que
    /// expõe o bug sem depender de nenhuma fonte de sistema instalada: a
    /// grade (`snap_cell_metrics_to_pixel_grid`, replicado aqui) arredonda
    /// a célula pra 7px, mas sem `align_mono_advance_to` o render usaria os
    /// 6.5px naturais -- 0.5px de erro por caractere, que cresce com a
    /// linha (era exatamente o que fazia o cursor "atrasar" atrás do texto
    /// digitado e um `TextRun` de cor nova desenhar por cima da cauda do
    /// anterior).
    /// Regressão: diminuir e restaurar o zoom várias vezes fazia a célula
    /// crescer a cada volta, porque `measure_mono_cell` media com a
    /// correção do tamanho anterior. A mesma sequência de `apply_zoom`
    /// (medir, arredondar ao pixel físico, alinhar) tem de voltar à célula
    /// e ao avanço do começo, em qualquer escala.
    #[test]
    fn zoom_round_trips_do_not_drift_the_cell() {
        let font = FontFace::Mono { bold: false };
        for scale in [1.0_f32, 1.25, 1.5] {
            let mut m = TextMeasurer::new();
            let zoom_to = |m: &mut TextMeasurer, size: f32| {
                let (width, _) = m.measure_mono_cell(size, size * 1.2);
                let snapped = (width * scale).round().max(1.0) / scale;
                m.align_mono_advance_to(snapped, size);
                (snapped, m.measure_width("MMMMMMMMMM", font, size))
            };
            let start = zoom_to(&mut m, 14.0);
            for _ in 0..5 {
                zoom_to(&mut m, 13.0);
                zoom_to(&mut m, 12.0);
                let back = zoom_to(&mut m, 14.0);
                assert_eq!(back.0, start.0, "célula derivou em escala {scale}");
                assert!(
                    (back.1 - start.1).abs() < 0.01,
                    "avanço derivou em escala {scale}: {} contra {}",
                    back.1,
                    start.1
                );
            }
        }
    }

    #[test]
    fn align_mono_advance_removes_drift_at_a_size_that_does_not_snap() {
        let mut m = TextMeasurer::new();
        let size = 13.0_f32;
        let font = FontFace::Mono { bold: false };

        let natural = m.measure_width("M", font, size);
        assert!(
            (natural - 6.5).abs() < 0.01,
            "premissa do teste furou: 'M' a 13px deveria ser 6.5, veio {natural}"
        );

        // Mesma conta de `snap_cell_metrics_to_pixel_grid` em `porecatu-ui`
        // (scale 1.0): arredonda ao pixel físico.
        let snapped_width = natural.round().max(1.0);
        assert_eq!(snapped_width, 7.0);

        m.align_mono_advance_to(snapped_width, size);

        let text = "a linha cresce e o cursor nao pode atrasar atras do texto digitado";
        let n = text.chars().count() as f32;
        let whole = m.measure_width(text, font, size);
        assert!(
            (whole - n * snapped_width).abs() < 0.01,
            "avanço deveria bater exatamente com a grade: medido {whole}, esperado {}",
            n * snapped_width
        );

        // Idempotente: chamar de novo com o mesmo alvo não move nada.
        m.align_mono_advance_to(snapped_width, size);
        let whole_again = m.measure_width(text, font, size);
        assert_eq!(whole, whole_again);
    }

    /// `FontFace::System` pede a família genérica `sans-serif` (que o `fontdb`
    /// resolve para a fonte de interface do sistema), no peso pedido -- não a
    /// família do terminal.
    #[test]
    fn the_system_face_asks_for_sans_serif_in_the_requested_weight() {
        let families = FontFamilies::default();
        for (weight, expected) in [
            (SansWeight::Regular, Weight::NORMAL),
            (SansWeight::Medium, Weight::MEDIUM),
            (SansWeight::SemiBold, Weight::SEMIBOLD),
        ] {
            let attrs = attrs_for(FontFace::System { weight }, &families);
            assert_eq!(attrs.family, Family::SansSerif);
            assert_eq!(attrs.weight, expected);
        }
        let sans = attrs_for(
            FontFace::Sans {
                weight: SansWeight::Regular,
            },
            &families,
        );
        assert_eq!(sans.family, Family::Name(&families.sans));
    }

    /// No Linux a `sans-serif` vem do fontconfig (`system_font`): letras,
    /// espaços e dígitos do chrome saem da mesma face, em todo peso. Com a
    /// do `fontdb` ("FreeSans", ausente no Debian 13), espaço e dígito
    /// caíam na Noto Color Emoji e o semibold numa serifada.
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
    #[test]
    fn the_system_face_draws_spaces_and_digits_with_the_letters_face() {
        let mut m = TextMeasurer::new();
        for weight in [
            SansWeight::Regular,
            SansWeight::Medium,
            SansWeight::SemiBold,
        ] {
            let attrs = attrs_for(FontFace::System { weight }, &m.families);
            let mut buffer = Buffer::new(&mut m.font_system, Metrics::new(14.0, 16.8));
            buffer.set_text("Remote access 12", &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut m.font_system, false);
            let run = buffer.layout_runs().next().expect("uma linha");
            let first = run.glyphs[0].font_id;
            let faces: Vec<_> = run
                .glyphs
                .iter()
                .map(|g| {
                    m.font_system
                        .db()
                        .face(g.font_id)
                        .map(|f| f.families[0].0.clone())
                })
                .collect();
            assert!(
                run.glyphs.iter().all(|g| g.font_id == first),
                "{weight:?}: faces misturadas {faces:?}"
            );
        }
    }

    /// O centro da altura de versal fica dentro da linha de `1.2` em e abaixo
    /// do meio da em: é o número que o render usa para centrar a fonte do
    /// sistema onde o chrome mira (`origem + size_px / 2`).
    #[test]
    fn cap_center_sits_inside_the_line_box_for_every_text_face() {
        let mut m = TextMeasurer::new();
        for font in [
            FontFace::Mono { bold: false },
            FontFace::Sans {
                weight: SansWeight::Regular,
            },
            FontFace::System {
                weight: SansWeight::Regular,
            },
            FontFace::System {
                weight: SansWeight::SemiBold,
            },
        ] {
            let fraction = cap_center_fraction(&mut m.font_system, &m.families, font)
                .unwrap_or_else(|| panic!("o H deveria rasterizar em {font:?}"));
            assert!(
                (0.3..1.2).contains(&fraction),
                "{font:?}: centro de versal em {fraction} em fora da linha"
            );
        }
    }

    /// A tinta de `H` na Iosevka Fixed embutida: 0.372 em de largura e a
    /// altura de versal, 0.735 em (`fontTools`, no TTF recortado) -- e
    /// espaço não pinta nada.
    #[test]
    fn ink_of_a_capital_matches_the_font_outline() {
        let mut m = TextMeasurer::new();
        let font = FontFace::Mono { bold: false };
        let ink = m.ink_em('H', font).expect("H pinta");
        // Rasterizado em pixel inteiro a 128 px, com borda de antialias.
        assert!((ink.width() - 0.372).abs() < 0.03, "{ink:?}");
        assert!((ink.height() - 0.735).abs() < 0.03, "{ink:?}");
        assert!(ink.left >= 0.0 && ink.right <= 0.5, "{ink:?}");
        assert!(ink.top > 0.0 && ink.bottom < 1.2, "{ink:?}");
        assert_eq!(m.ink_em(' ', font), None);
        assert_eq!(m.cluster_ink_em("H", font), Some(ink));
    }

    /// Se `ch` é desenhado por uma face **embutida** (as que entram por
    /// `load_font_data`, `Source::Binary`) e o glyph usado, na face mono
    /// default.
    ///
    /// A origem da face, não o nome da família: uma Iosevka Fixed completa
    /// instalada no sistema tem o mesmo nome da embutida, e comparar nomes
    /// fazia o resultado depender do que a máquina tem instalado.
    fn shaped_by_embedded_face(m: &mut TextMeasurer, ch: char) -> (bool, u16) {
        let font = FontFace::Mono { bold: false };
        let (font_system, families) = m.font_system_and_families_mut();
        let mut buffer = Buffer::new(font_system, Metrics::new(SIZE, SIZE * 1.2));
        buffer.set_size(None, None);
        let attrs = attrs_for(font, families);
        buffer.set_text(&ch.to_string(), &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(font_system, false);
        let glyph = buffer.layout_runs().next().unwrap().glyphs[0].clone();
        let embedded = font_system
            .db()
            .face(glyph.font_id)
            .is_some_and(|face| matches!(face.source, fontdb::Source::Binary(_)));
        (embedded, glyph.glyph_id)
    }

    /// ADR-0117: o recorte tira da Iosevka Fixed embutida os caracteres de
    /// largura dupla e os que ela desenha pequenos demais (`⚠`, `⏴⏵⏶⏷`),
    /// e mantém os vizinhos de bloco. Sem fonte do sistema que os cubra, o
    /// `cosmic-text` pode cair no `.notdef` da Iosevka (glyph 0) -- o que
    /// não pode é desenhá-los com um glyph dela. Vale com ou sem uma Iosevka
    /// completa instalada no sistema: o que se confere é a face embutida
    /// (pela origem), não o nome da família.
    #[test]
    fn the_embedded_face_leaves_wide_and_shrunken_symbols_to_the_fallback() {
        let mut m = TextMeasurer::new();
        for ch in [
            '\u{26A0}', '\u{23F4}', '\u{23F5}', '\u{23F6}', '\u{23F7}', '\u{2705}', '\u{2B50}',
            '\u{26A1}', '\u{231B}', '\u{274C}', '\u{25FE}',
        ] {
            let (embedded, glyph) = shaped_by_embedded_face(&mut m, ch);
            assert!(
                !embedded || glyph == 0,
                "U+{:04X} ainda sai da Iosevka embutida",
                ch as u32
            );
        }
        for ch in [
            '\u{25CF}', '\u{23FA}', '\u{273D}', '\u{2026}', '\u{2192}', '\u{2713}', '\u{25B6}',
            '\u{2800}',
        ] {
            let (embedded, glyph) = shaped_by_embedded_face(&mut m, ch);
            assert!(
                embedded && glyph != 0,
                "U+{:04X} não saiu da Iosevka embutida",
                ch as u32
            );
        }
    }
}
