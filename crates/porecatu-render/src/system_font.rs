// SPDX-License-Identifier: GPL-3.0-or-later

//! A família que o fontconfig dá para a genérica `sans-serif`, no Linux --
//! a fonte de interface do chrome (`FontFace::System`, ADR-0084).
//!
//! Existe porque o `fontdb` resolve a genérica errado: lê as regras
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
}
