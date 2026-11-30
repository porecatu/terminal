// SPDX-License-Identifier: GPL-3.0-or-later

//! Clipboard do sistema, encapsulado num único lugar (ADR-0013). Plano B
//! registrado no ADR é `copypasta`, caso o caminho do Wayland precise de
//! um handle do `winit` que o `arboard` não dê conta -- **não verificado
//! nesta etapa**: sem ambiente Linux/Wayland disponível para testar (ver
//! relatório da Etapa 6, "não consegui verificar").
//!
//! `arboard::Clipboard` é recriado a cada chamada no Windows e no macOS --
//! mais simples, e o custo de abrir/fechar a cada cópia/colagem é
//! desprezível perto da frequência dessas ações. **No X11 isso não vale**:
//! quem copia é o dono da seleção e precisa continuar vivo para entregá-la;
//! ao soltar o último `Clipboard`, o `arboard` entrega os dados a um
//! gerenciador de clipboard e destrói a janela dona -- sem gerenciador, o
//! conteúdo some na hora, para o próprio Porecatu e para qualquer outro
//! programa. Por isso, em Unix fora do macOS, um único `Clipboard` vive no
//! processo inteiro ([`with_clipboard`], ADR-0013, descobertas).

/// O clipboard como o campo de texto o vê (ADR-0115 §4): uma interface
/// mínima para que o teste injete um falso, sem tocar o `arboard`.
pub trait ClipboardIo {
    fn copy(&mut self, text: &str);
    /// `None` com o clipboard vazio, sem texto ou ilegível.
    fn paste(&mut self) -> Option<String>;
}

/// O clipboard do sistema: as funções livres abaixo.
pub struct SystemClipboard;

impl ClipboardIo for SystemClipboard {
    fn copy(&mut self, text: &str) {
        copy(text);
    }

    fn paste(&mut self) -> Option<String> {
        paste()
    }
}

/// Executa `op` com o `Clipboard` do processo, criado na primeira chamada e
/// mantido vivo depois (ver o topo do arquivo). Não é descartado em erro:
/// "clipboard vazio" também é erro, e soltá-lo apagaria o que acabamos de
/// copiar.
#[cfg(all(unix, not(target_os = "macos")))]
fn with_clipboard<T>(
    op: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, arboard::Error> {
    use std::sync::Mutex;

    static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

    let mut guard = CLIPBOARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.is_none() {
        *guard = Some(arboard::Clipboard::new()?);
    }
    match guard.as_mut() {
        Some(clipboard) => op(clipboard),
        None => Err(arboard::Error::ClipboardNotSupported),
    }
}

/// Windows e macOS: um `Clipboard` por chamada, como sempre foi.
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn with_clipboard<T>(
    op: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, arboard::Error> {
    let mut clipboard = arboard::Clipboard::new()?;
    op(&mut clipboard)
}

pub fn copy(text: &str) {
    if let Err(err) = with_clipboard(|clipboard| clipboard.set_text(text)) {
        eprintln!("porecatu: falha ao copiar para o clipboard: {err}");
    }
}

pub fn paste() -> Option<String> {
    match with_clipboard(|clipboard| clipboard.get_text()) {
        Ok(text) => Some(text),
        Err(err) => {
            eprintln!("porecatu: falha ao ler o clipboard: {err}");
            None
        }
    }
}

// Só em Unix fora do macOS: é a única plataforma com teste aqui, e no resto o
// `use super::*` ficaria sem uso (`-D warnings` no CI).
#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::*;

    /// Regressão do X11: o que `copy` põe no clipboard continua lá depois de
    /// ela voltar, para um leitor independente. Antes, o `Clipboard` era
    /// solto no fim de `copy` e o conteúdo sumia. Toca o clipboard **real**
    /// do usuário, por isso `ignore`: rode à mão numa sessão gráfica com
    /// `cargo test -p porecatu-ui clipboard -- --ignored`.
    #[test]
    #[ignore = "sobrescreve o clipboard do sistema; exige sessão gráfica"]
    fn copied_text_outlives_the_copy_call() {
        let marker = "porecatu-clipboard-regression";
        copy(marker);
        let mut reader = arboard::Clipboard::new().expect("sessão gráfica");
        assert_eq!(reader.get_text().ok().as_deref(), Some(marker));
        assert_eq!(paste().as_deref(), Some(marker));
    }
}
