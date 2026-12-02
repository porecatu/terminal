// SPDX-License-Identifier: GPL-3.0-or-later

//! A fonte de interface do sistema (`FontFace::System`, ADR-0084, revisto
//! pelo ADR-0123): o **tamanho** em toda plataforma, lido do sistema uma
//! vez por processo, e a **família** no Linux, a do ambiente gráfico (GNOME,
//! KDE, XFCE, MATE ou o `settings.ini` do GTK) ou, sem ela, a que o
//! fontconfig dá para a genérica `sans-serif`.
//!
//! A `sans-serif` é resolvida aqui porque o `fontdb` resolve a genérica
//! errado: lê as regras
//! `<alias>` do fontconfig e fica com o primeiro nome da **última** regra
//! de `sans-serif`, instalado ou não. No Debian 13 é "FreeSans" (do
//! `65-nonlatin.conf`), que quase nunca está instalada; sem a família, o
//! `cosmic-text` desenha o chrome pela cadeia de fallback, que começa pela
//! do terminal (`[terminal.font] fallback`): espaços e dígitos saíam da
//! Noto Color Emoji, com o avanço de um emoji, e o semibold numa serifada
//! qualquer (achado ao vivo no GNOME, ver `docs/descobertas.md`).
//!
//! O fontconfig de verdade junta as regras na ordem dos arquivos: cada
//! `<prefer>` entra antes da genérica, depois dos que já entraram; cada
//! `<accept>` entra logo depois dela, à frente dos anteriores; cada
//! `<default>` vai para o fim. A primeira família da lista que está
//! instalada é a que o `fc-match sans-serif` devolve.

/// Primeira família instalada da lista que o fontconfig monta para uma
/// genérica a partir das suas regras `<alias>`, na ordem dos arquivos.
/// Cada regra é `(prefer, accept, default)`. `None` se nenhuma estiver
/// instalada. Fora do Linux só os testes a usam.
#[cfg_attr(
    not(all(unix, not(any(target_os = "macos", target_os = "android")))),
    allow(dead_code)
)]
pub(crate) fn first_installed_family<'a>(
    rules: &[(&'a [String], &'a [String], &'a [String])],
    is_installed: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    let prefer = rules.iter().flat_map(|(prefer, _, _)| prefer.iter());
    let accept = rules.iter().rev().flat_map(|(_, accept, _)| accept.iter());
    let default = rules.iter().flat_map(|(_, _, default)| default.iter());
    prefer
        .chain(accept)
        .chain(default)
        .map(String::as_str)
        .find(|family| is_installed(family))
}

/// Lê a configuração do fontconfig pelos mesmos caminhos do `fontdb`
/// (`FONTCONFIG_FILE`, `fonts.conf` do usuário, `/etc/fonts`) e devolve a
/// família de `sans-serif` que está em `db`.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
pub(crate) fn fontconfig_sans_serif(db: &glyphon::fontdb::Database) -> Option<String> {
    use std::path::{Path, PathBuf};

    let mut config = fontconfig_parser::FontConfig::default();
    if let Ok(file) = std::env::var("FONTCONFIG_FILE") {
        let _ = config.merge_config(Path::new(&file));
    } else {
        let user_config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")));
        let read_global = match user_config_home {
            Some(dir) => config
                .merge_config(&dir.join("fontconfig/fonts.conf"))
                .is_err(),
            None => true,
        };
        if read_global {
            let _ = config.merge_config(Path::new("/etc/fonts/local.conf"));
        }
        let _ = config.merge_config(Path::new("/etc/fonts/fonts.conf"));
    }

    let rules: Vec<_> = config
        .aliases
        .iter()
        .filter(|alias| {
            alias.alias.eq_ignore_ascii_case("sans-serif")
                || alias.alias.eq_ignore_ascii_case("sans serif")
        })
        .map(|alias| {
            (
                alias.prefer.as_slice(),
                alias.accept.as_slice(),
                alias.default.as_slice(),
            )
        })
        .collect();
    first_installed_family(&rules, |family| {
        db.faces()
            .any(|face| face.families.iter().any(|(name, _)| name == family))
    })
    .map(str::to_owned)
}

/// Tamanho de `FontFace::System` quando o sistema não diz o seu, em pixels
/// lógicos: 9pt da Segoe UI no Windows, 13pt no macOS e 10pt nas demais, o
/// padrão de GTK e Qt (ADR-0123). É também o tamanho que os testes usam,
/// para a geometria não depender da máquina.
#[cfg(target_os = "windows")]
pub const SYSTEM_UI_FONT_FALLBACK_PX: f32 = 12.0;
#[cfg(target_os = "macos")]
pub const SYSTEM_UI_FONT_FALLBACK_PX: f32 = 13.0;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const SYSTEM_UI_FONT_FALLBACK_PX: f32 = 13.33;

/// Tamanho da fonte de interface do sistema, em pixels lógicos (a escala do
/// monitor fica com o render, como em todo valor lógico). Lido do sistema
/// uma vez por processo (ADR-0123); [`SYSTEM_UI_FONT_FALLBACK_PX`] se a
/// leitura falha.
pub fn system_ui_font_size() -> f32 {
    system_ui_font().size_px
}

/// A fonte de interface do sistema, lida uma vez por processo: trocar a
/// fonte no sistema vale ao reabrir o app.
pub(crate) struct SystemUiFont {
    /// Família escolhida no ambiente gráfico (só no Linux; Windows e macOS
    /// usam a família fixa do ADR-0084). Ainda não conferida no `fontdb`.
    #[cfg_attr(
        not(all(unix, not(any(target_os = "macos", target_os = "android")))),
        allow(dead_code)
    )]
    pub(crate) family: Option<String>,
    pub(crate) size_px: f32,
}

pub(crate) fn system_ui_font() -> &'static SystemUiFont {
    static FONT: std::sync::OnceLock<SystemUiFont> = std::sync::OnceLock::new();
    FONT.get_or_init(read_system_ui_font)
}

fn positive(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.0).then_some(value)
}

#[cfg(target_os = "windows")]
fn read_system_ui_font() -> SystemUiFont {
    SystemUiFont {
        family: None,
        size_px: windows_message_font().unwrap_or(SYSTEM_UI_FONT_FALLBACK_PX),
    }
}

/// `MessageFont` de `HKCU\Control Panel\Desktop\WindowMetrics` (a fonte de
/// mensagem do `NONCLIENTMETRICS`, a Segoe UI 9pt de fábrica), escrita na
/// resolução de `AppliedDPI`, vezes o "Tamanho do texto" da acessibilidade
/// (`TextScaleFactor`), que o Windows não aplica sozinho às fontes de
/// sistema de um app Win32.
#[cfg(target_os = "windows")]
fn windows_message_font() -> Option<f32> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let user = RegKey::predef(HKEY_CURRENT_USER);
    let metrics = user
        .open_subkey(r"Control Panel\Desktop\WindowMetrics")
        .ok()?;
    let logfont = metrics.get_raw_value("MessageFont").ok()?;
    let applied_dpi: u32 = metrics.get_value("AppliedDPI").unwrap_or(96);
    let text_scale: u32 = user
        .open_subkey(r"Software\Microsoft\Accessibility")
        .and_then(|key| key.get_value("TextScaleFactor"))
        .unwrap_or(100);
    windows_message_font_px(&logfont.bytes, applied_dpi, text_scale)
}

/// Pixels lógicos de um `LOGFONTW` gravado (`lfHeight`, o primeiro `i32`,
/// em pixels de `applied_dpi`), vezes `text_scale_percent` / 100.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn windows_message_font_px(
    logfont: &[u8],
    applied_dpi: u32,
    text_scale_percent: u32,
) -> Option<f32> {
    let height = i32::from_le_bytes(logfont.get(..4)?.try_into().ok()?);
    if applied_dpi == 0 {
        return None;
    }
    let percent = if text_scale_percent == 0 {
        100
    } else {
        text_scale_percent
    };
    positive(height.unsigned_abs() as f32 * 96.0 / applied_dpi as f32 * percent as f32 / 100.0)
}

/// `NSFont.systemFontSize`: no macOS, ponto e pixel lógico são a mesma
/// unidade.
#[cfg(target_os = "macos")]
fn read_system_ui_font() -> SystemUiFont {
    SystemUiFont {
        family: None,
        size_px: positive(objc2_app_kit::NSFont::systemFontSize() as f32)
            .unwrap_or(SYSTEM_UI_FONT_FALLBACK_PX),
    }
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    all(unix, not(target_os = "android"))
)))]
fn read_system_ui_font() -> SystemUiFont {
    SystemUiFont {
        family: None,
        size_px: SYSTEM_UI_FONT_FALLBACK_PX,
    }
}

/// Tamanho escrito numa descrição de fonte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FontSize {
    Points(f32),
    Pixels(f32),
}

impl FontSize {
    /// Em pixels lógicos: 1pt = 96/72 px, a resolução lógica de GTK e Qt.
    #[cfg_attr(
        not(all(unix, not(any(target_os = "macos", target_os = "android")))),
        allow(dead_code)
    )]
    pub(crate) fn logical_px(self) -> f32 {
        match self {
            Self::Points(points) => points * 96.0 / 72.0,
            Self::Pixels(pixels) => pixels,
        }
    }
}

/// Família e tamanho de uma descrição de fonte, como o ambiente os escreve.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FontSpec {
    pub(crate) family: Option<String>,
    pub(crate) size: Option<FontSize>,
}

/// Palavras de estilo que o Pango aceita no fim de uma descrição de fonte
/// (`pango_font_description_from_string`), sem hífen e em minúsculas.
const PANGO_STYLE_WORDS: &[&str] = &[
    "normal",
    "roman",
    "oblique",
    "italic",
    "smallcaps",
    "allsmallcaps",
    "petitecaps",
    "allpetitecaps",
    "unicase",
    "titlecaps",
    "ultracondensed",
    "extracondensed",
    "condensed",
    "semicondensed",
    "semiexpanded",
    "expanded",
    "extraexpanded",
    "ultraexpanded",
    "thin",
    "ultralight",
    "extralight",
    "light",
    "semilight",
    "demilight",
    "book",
    "regular",
    "medium",
    "semibold",
    "demibold",
    "bold",
    "ultrabold",
    "extrabold",
    "heavy",
    "black",
    "ultrablack",
    "extrablack",
    "ultraheavy",
    "notrotated",
    "south",
    "upsidedown",
    "north",
    "rotatedleft",
    "east",
    "rotatedright",
    "west",
];

/// Descrição de fonte do Pango, o formato de GNOME, MATE, XFCE e do
/// `settings.ini` do GTK: `"Família [estilos] [tamanho] [@variações]"`
/// (`"Cantarell 11"`, `"Noto Sans Bold 10"`, `"Inter 14px"`). Uma lista de
/// famílias terminada em vírgula não tem palavras de estilo arrancadas,
/// como no Pango; numa lista, vale a primeira. O peso é ignorado: o chrome
/// pede os seus.
#[cfg_attr(
    not(all(unix, not(any(target_os = "macos", target_os = "android")))),
    allow(dead_code)
)]
pub(crate) fn parse_pango(description: &str) -> FontSpec {
    fn split_last(text: &str) -> (&str, &str) {
        match text.rsplit_once(char::is_whitespace) {
            Some((head, word)) => (head.trim_end(), word),
            None => ("", text),
        }
    }
    fn is_style(word: &str) -> bool {
        let word = word.replace('-', "").to_ascii_lowercase();
        PANGO_STYLE_WORDS.contains(&word.as_str())
    }

    let mut rest = description.trim();
    let (head, word) = split_last(rest);
    if word.starts_with('@') {
        rest = head;
    }
    let (head, word) = split_last(rest);
    let size = parse_size(word);
    if size.is_some() {
        rest = head;
    }
    if let Some(list) = rest.strip_suffix(',') {
        rest = list;
    } else {
        loop {
            let (head, word) = split_last(rest);
            if word.is_empty() || !is_style(word) {
                break;
            }
            rest = head;
        }
    }
    FontSpec {
        family: first_family(rest),
        size,
    }
}

fn parse_size(word: &str) -> Option<FontSize> {
    let (number, pixels) = match word.strip_suffix("px") {
        Some(number) => (number, true),
        None => (word, false),
    };
    let value = positive(number.parse().ok()?)?;
    Some(if pixels {
        FontSize::Pixels(value)
    } else {
        FontSize::Points(value)
    })
}

fn first_family(list: &str) -> Option<String> {
    list.split(',')
        .next()
        .map(str::trim)
        .filter(|family| !family.is_empty())
        .map(str::to_owned)
}

/// Fonte no formato do Qt (`QFont::toString`), o da chave `font` do
/// `kdeglobals`: `"Noto Sans,10,-1,5,400,0,0,0,0,0"` -- família, tamanho
/// em pontos e, se ele for -1, tamanho em pixels.
#[cfg_attr(
    not(all(unix, not(any(target_os = "macos", target_os = "android")))),
    allow(dead_code)
)]
pub(crate) fn parse_qt_font(value: &str) -> FontSpec {
    let mut fields = value.split(',');
    let family = fields.next().and_then(first_family);
    let mut number = || {
        fields
            .next()
            .and_then(|field| field.trim().parse::<f32>().ok())
            .and_then(positive)
    };
    let points = number();
    let pixels = number();
    FontSpec {
        family,
        size: points
            .map(FontSize::Points)
            .or(pixels.map(FontSize::Pixels)),
    }
}

/// Valor de `key` na seção `[section]` de um arquivo INI (`kdeglobals`,
/// `settings.ini` do GTK).
#[cfg_attr(
    not(all(unix, not(any(target_os = "macos", target_os = "android")))),
    allow(dead_code)
)]
pub(crate) fn ini_value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut in_section = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_section = name == section;
        } else if in_section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim());
        }
    }
    None
}

/// Texto de uma string GVariant como o `gsettings get` a imprime
/// (`'Cantarell 11'`, ou entre aspas duplas quando o texto tem apóstrofo).
#[cfg_attr(
    not(all(unix, not(any(target_os = "macos", target_os = "android")))),
    allow(dead_code)
)]
pub(crate) fn gvariant_string(printed: &str) -> Option<String> {
    let printed = printed.trim();
    let inner = printed
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .or_else(|| {
            printed
                .strip_prefix('"')
                .and_then(|rest| rest.strip_suffix('"'))
        })?;
    let mut text = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        text.push(if c == '\\' { chars.next()? } else { c });
    }
    Some(text)
}

/// Ambiente gráfico do Linux, pelo `XDG_CURRENT_DESKTOP`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Desktop {
    /// GNOME e derivados que o declaram (`ubuntu:GNOME`, `Budgie:GNOME`).
    Gnome,
    Kde,
    Xfce,
    Mate,
    /// Qualquer outro, ou nenhum (i3, sway, Cinnamon...): o `settings.ini`
    /// do GTK.
    Other,
}

#[cfg_attr(
    not(all(unix, not(any(target_os = "macos", target_os = "android")))),
    allow(dead_code)
)]
pub(crate) fn desktop_kind(current_desktop: &str) -> Desktop {
    let has = |wanted: &str| {
        current_desktop
            .split(':')
            .any(|name| name.eq_ignore_ascii_case(wanted))
    };
    if has("GNOME") {
        Desktop::Gnome
    } else if has("KDE") {
        Desktop::Kde
    } else if has("XFCE") {
        Desktop::Xfce
    } else if has("MATE") {
        Desktop::Mate
    } else {
        Desktop::Other
    }
}

/// Fonte de interface do ambiente gráfico (ADR-0123): família e tamanho de
/// onde aquele ambiente os guarda, mais o fator de escala de texto do GNOME
/// no Wayland. Nenhuma leitura passa pelo D-Bus: `gsettings` e
/// `xfconf-query` leem o banco direto, alguns milissegundos.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn read_system_ui_font() -> SystemUiFont {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let (spec, scale) = match desktop_kind(&desktop) {
        Desktop::Gnome => {
            let spec = gsettings("org.gnome.desktop.interface", "font-name")
                .and_then(|printed| gvariant_string(&printed))
                .map(|description| parse_pango(&description))
                .unwrap_or_default();
            (spec, gnome_text_scaling_factor())
        }
        Desktop::Kde => (kde_font().unwrap_or_default(), 1.0),
        Desktop::Xfce => (
            run("xfconf-query", &["-c", "xsettings", "-p", "/Gtk/FontName"])
                .map(|description| parse_pango(&description))
                .unwrap_or_default(),
            1.0,
        ),
        Desktop::Mate => (
            gsettings("org.mate.interface", "font-name")
                .and_then(|printed| gvariant_string(&printed))
                .map(|description| parse_pango(&description))
                .unwrap_or_default(),
            1.0,
        ),
        Desktop::Other => (gtk_settings_font().unwrap_or_default(), 1.0),
    };
    let size_px = spec
        .size
        .map(FontSize::logical_px)
        .unwrap_or(SYSTEM_UI_FONT_FALLBACK_PX);
    SystemUiFont {
        family: spec.family,
        size_px: positive(size_px * scale).unwrap_or(SYSTEM_UI_FONT_FALLBACK_PX),
    }
}

/// `text-scaling-factor` do GNOME ("Texto grande" da acessibilidade), só
/// no Wayland: no X11 o `gsd-xsettings` já o põe no `Xft.dpi`, de onde o
/// `winit` tira o fator de escala da janela, e aplicá-lo aqui o dobraria.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn gnome_text_scaling_factor() -> f32 {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty());
    if !wayland {
        return 1.0;
    }
    gsettings("org.gnome.desktop.interface", "text-scaling-factor")
        .and_then(|printed| printed.parse().ok())
        .and_then(positive)
        .unwrap_or(1.0)
}

/// `[General] font` do primeiro `kdeglobals` que a tem, do usuário para o
/// sistema (`XDG_CONFIG_HOME`, depois `XDG_CONFIG_DIRS`).
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn kde_font() -> Option<FontSpec> {
    config_files("kdeglobals").into_iter().find_map(|path| {
        let text = std::fs::read_to_string(path).ok()?;
        ini_value(&text, "General", "font").map(parse_qt_font)
    })
}

/// `gtk-font-name` do `settings.ini` do GTK 3 ou 4, do usuário para o
/// sistema: o que um app GTK usa fora de GNOME, MATE e XFCE.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn gtk_settings_font() -> Option<FontSpec> {
    ["gtk-3.0/settings.ini", "gtk-4.0/settings.ini"]
        .into_iter()
        .flat_map(config_files)
        .find_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            ini_value(&text, "Settings", "gtk-font-name").map(parse_pango)
        })
}

/// `relative` em `XDG_CONFIG_HOME` (ou `~/.config`) e em cada pasta de
/// `XDG_CONFIG_DIRS` (ou `/etc/xdg`), nessa ordem.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn config_files(relative: &str) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;

    let non_empty = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let home = non_empty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| non_empty("HOME").map(|home| PathBuf::from(home).join(".config")));
    let dirs = non_empty("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".into());
    home.into_iter()
        .chain(std::env::split_paths(&dirs))
        .map(|dir| dir.join(relative))
        .collect()
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn gsettings(schema: &str, key: &str) -> Option<String> {
    run("gsettings", &["get", schema, key])
}

/// Saída de um comando curto, sem a quebra de linha final; `None` se ele
/// não existe ou falha.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
fn run(program: &str, args: &[&str]) -> Option<String> {
    use std::process::{Command, Stdio};

    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}

/// Fonte de interface do chrome no Linux: a família do ambiente gráfico,
/// se está em `db` (com o nome como está lá); senão a `sans-serif` do
/// fontconfig.
#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
pub(crate) fn interface_family(db: &glyphon::fontdb::Database) -> Option<String> {
    let desktop_family = system_ui_font().family.as_deref().and_then(|family| {
        db.faces()
            .flat_map(|face| face.families.iter())
            .find(|(name, _)| name.eq_ignore_ascii_case(family))
            .map(|(name, _)| name.clone())
    });
    desktop_family.or_else(|| fontconfig_sans_serif(db))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A regra que o `fontdb` escolhia (a última) perde para a primeira
    /// família instalada das anteriores -- o caso do Debian 13.
    #[test]
    fn the_first_installed_preferred_family_wins_over_later_rules() {
        let lgc = names(&["DejaVu LGC Sans"]);
        let latin = names(&["Noto Sans", "DejaVu Sans", "Arial"]);
        let nonlatin = names(&["FreeSans", "Arial Unicode MS"]);
        let none: Vec<String> = Vec::new();
        let rules = [
            (lgc.as_slice(), none.as_slice(), none.as_slice()),
            (latin.as_slice(), none.as_slice(), none.as_slice()),
            (nonlatin.as_slice(), none.as_slice(), none.as_slice()),
        ];
        let installed = ["DejaVu Sans", "FreeSans", "Arial"];
        assert_eq!(
            first_installed_family(&rules, |f| installed.contains(&f)),
            Some("DejaVu Sans")
        );
    }

    /// `<accept>` vem depois de todo `<prefer>`, a da regra mais nova
    /// primeiro; `<default>` por último, na ordem dos arquivos.
    #[test]
    fn accept_comes_after_prefer_newest_first_and_default_last() {
        let none: Vec<String> = Vec::new();
        let prefer = names(&["Missing"]);
        let accept_old = names(&["Old Accept"]);
        let accept_new = names(&["New Accept"]);
        let default = names(&["Default One"]);
        let rules = [
            (prefer.as_slice(), accept_old.as_slice(), none.as_slice()),
            (none.as_slice(), accept_new.as_slice(), default.as_slice()),
        ];
        let all = ["Old Accept", "New Accept", "Default One"];
        assert_eq!(
            first_installed_family(&rules, |f| all.contains(&f)),
            Some("New Accept")
        );
        assert_eq!(
            first_installed_family(&rules, |f| f == "Default One"),
            Some("Default One")
        );
        assert_eq!(first_installed_family(&rules, |_| false), None);
    }

    fn spec(family: Option<&str>, size: Option<FontSize>) -> FontSpec {
        FontSpec {
            family: family.map(str::to_owned),
            size,
        }
    }

    #[test]
    fn pango_description_gives_family_and_size() {
        use FontSize::{Pixels, Points};
        for (description, family, size) in [
            ("Cantarell 11", Some("Cantarell"), Some(Points(11.0))),
            (
                "Iosevka Fixed 11",
                Some("Iosevka Fixed"),
                Some(Points(11.0)),
            ),
            (
                "Noto Sans Bold Italic 10",
                Some("Noto Sans"),
                Some(Points(10.0)),
            ),
            (
                "Noto Sans Semi-Bold 10.5",
                Some("Noto Sans"),
                Some(Points(10.5)),
            ),
            (
                "Ubuntu Sans 11 @wght=400",
                Some("Ubuntu Sans"),
                Some(Points(11.0)),
            ),
            ("Inter 14px", Some("Inter"), Some(Pixels(14.0))),
            ("Adwaita Sans", Some("Adwaita Sans"), None),
            (
                "Book Antiqua Bold, 12",
                Some("Book Antiqua Bold"),
                Some(Points(12.0)),
            ),
            (
                "Fira Sans,Noto Sans 11",
                Some("Fira Sans"),
                Some(Points(11.0)),
            ),
            ("12", None, Some(Points(12.0))),
            ("", None, None),
        ] {
            assert_eq!(
                parse_pango(description),
                spec(family, size),
                "{description}"
            );
        }
    }

    #[test]
    fn points_are_96_over_72_logical_pixels() {
        assert_eq!(FontSize::Points(9.0).logical_px(), 12.0);
        assert_eq!(FontSize::Points(12.0).logical_px(), 16.0);
        assert_eq!(FontSize::Pixels(14.0).logical_px(), 14.0);
    }

    #[test]
    fn qt_font_gives_points_or_pixels() {
        assert_eq!(
            parse_qt_font("Noto Sans,10,-1,5,50,0,0,0,0,0"),
            spec(Some("Noto Sans"), Some(FontSize::Points(10.0)))
        );
        assert_eq!(
            parse_qt_font("Inter,10.5,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"),
            spec(Some("Inter"), Some(FontSize::Points(10.5)))
        );
        assert_eq!(
            parse_qt_font("Hack,-1,14,5,50,0,0,0,0,0"),
            spec(Some("Hack"), Some(FontSize::Pixels(14.0)))
        );
        assert_eq!(parse_qt_font(""), spec(None, None));
    }

    #[test]
    fn ini_value_reads_only_the_named_section() {
        let text =
            "[KDE]\nfont=Wrong,9\n\n[General]\nColorScheme=Breeze\n font = Noto Sans,10,-1 \n";
        assert_eq!(ini_value(text, "General", "font"), Some("Noto Sans,10,-1"));
        assert_eq!(ini_value(text, "KDE", "font"), Some("Wrong,9"));
        assert_eq!(ini_value(text, "General", "missing"), None);
        assert_eq!(ini_value(text, "Settings", "font"), None);
    }

    #[test]
    fn windows_message_font_scales_by_dpi_and_text_size() {
        let logfont = |height: i32| {
            let mut bytes = height.to_le_bytes().to_vec();
            bytes.extend_from_slice(&[0; 88]);
            bytes
        };
        assert_eq!(windows_message_font_px(&logfont(-12), 96, 100), Some(12.0));
        assert_eq!(windows_message_font_px(&logfont(-18), 144, 100), Some(12.0));
        assert_eq!(windows_message_font_px(&logfont(-12), 96, 150), Some(18.0));
        assert_eq!(windows_message_font_px(&logfont(-12), 96, 0), Some(12.0));
        assert_eq!(windows_message_font_px(&logfont(0), 96, 100), None);
        assert_eq!(windows_message_font_px(&logfont(-12), 0, 100), None);
        assert_eq!(windows_message_font_px(&[1, 2], 96, 100), None);
    }

    #[test]
    fn gvariant_string_unquotes_what_gsettings_prints() {
        assert_eq!(
            gvariant_string("'Iosevka Fixed 11'\n").as_deref(),
            Some("Iosevka Fixed 11")
        );
        assert_eq!(
            gvariant_string("\"Joe's Sans 11\"").as_deref(),
            Some("Joe's Sans 11")
        );
        assert_eq!(gvariant_string("'It\\'s 9'").as_deref(), Some("It's 9"));
        assert_eq!(gvariant_string("No such key"), None);
    }

    #[test]
    fn desktop_kind_reads_the_desktop_list() {
        for (desktop, kind) in [
            ("GNOME", Desktop::Gnome),
            ("ubuntu:GNOME", Desktop::Gnome),
            ("Budgie:GNOME", Desktop::Gnome),
            ("KDE", Desktop::Kde),
            ("XFCE", Desktop::Xfce),
            ("MATE", Desktop::Mate),
            ("X-Cinnamon", Desktop::Other),
            ("i3", Desktop::Other),
            ("", Desktop::Other),
        ] {
            assert_eq!(desktop_kind(desktop), kind, "{desktop}");
        }
    }
}
