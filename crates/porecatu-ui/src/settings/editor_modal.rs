// SPDX-License-Identifier: GPL-3.0-or-later

//! As decisões puras da modalidade do editor de perfil (ADR-0080 §2, §6): o
//! que a tela de configurações faz com o input enquanto o editor existe, e o
//! que acontece com o editor quando a tela fecha. Sem janela e sem `winit` --
//! quem as executa é `SettingsWindow`, que tem as duas janelas.

/// Um evento de entrada que chega à tela de configurações.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input {
    Key,
    MouseMove,
    MousePress,
    MouseRelease,
    Wheel,
}

/// O que a tela faz com um evento de entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    /// Segue o caminho de sempre.
    Pass,
    /// A modalidade é lógica (macOS, Wayland, X11: o SO não desabilita a tela):
    /// o evento é descartado e nada muda no rascunho. Um clique, além disso,
    /// traz o editor para a frente. `show_arrow`: o ponteiro andou sobre a tela
    /// bloqueada, e ela mostra a seta em vez de ficar com o ícone que tinha ao
    /// ser bloqueada (no Windows o SO desabilitado já mostra a seta).
    Discard {
        bring_editor_to_front: bool,
        show_arrow: bool,
    },
}

/// Com o editor aberto, a tela descarta todo input de teclado e de mouse. No
/// Windows o SO já a desabilita e nada chega; esta é a defesa das outras
/// plataformas (e do que escapa).
pub(crate) fn gate(editor_open: bool, input: Input) -> Gate {
    if !editor_open {
        return Gate::Pass;
    }
    Gate::Discard {
        bring_editor_to_front: input == Input::MousePress,
        show_arrow: input == Input::MouseMove,
    }
}

/// Por que a tela de configurações vai fechar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseReason {
    /// O botão de fechar, `Esc` ou o gesto do sistema (onde a tela não está
    /// desabilitada).
    Request,
    /// O app vai encerrar (a última janela de terminal fechou, ou `app.quit`).
    Quit,
}

/// Fechar a tela com o editor aberto fecha o editor **como Cancelar** primeiro
/// (§6); só então segue o fluxo de pendências do ADR-0059 §2, com o que já
/// estava no rascunho. A cópia do editor nunca é pendência.
pub(crate) fn closes_editor_first(editor_open: bool, _reason: CloseReason) -> bool {
    editor_open
}

/// Whether the settings screen stops being a pointer target (empty input
/// region) while the profile editor exists.
///
/// X11: always, the window manager would otherwise raise the screen over the
/// editor on click (ADR-0126). Wayland: only under a tiling compositor, which
/// ignores `xdg_dialog_v1.set_modal` and raises the clicked floating window
/// over its own child, burying the editor with no way to reach it; the
/// compositors that honour the modal (Mutter, KWin) keep the region whole, an
/// empty one would change what they deliver (ADR-0125). Unused on Windows,
/// where the OS disables the screen.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn screen_drops_pointer(x11: bool, wayland: bool, tiling: bool) -> bool {
    x11 || (wayland && tiling)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_drops_the_pointer_on_x11_and_on_a_tiling_wayland_only() {
        assert!(screen_drops_pointer(true, false, false));
        assert!(screen_drops_pointer(true, false, true));
        assert!(screen_drops_pointer(false, true, true));
        assert!(!screen_drops_pointer(false, true, false));
        assert!(!screen_drops_pointer(false, false, true));
        assert!(!screen_drops_pointer(false, false, false));
    }

    const INPUTS: [Input; 5] = [
        Input::Key,
        Input::MouseMove,
        Input::MousePress,
        Input::MouseRelease,
        Input::Wheel,
    ];

    #[test]
    fn with_the_editor_open_the_screen_discards_every_keyboard_and_mouse_input() {
        for input in INPUTS {
            assert!(
                matches!(gate(true, input), Gate::Discard { .. }),
                "{input:?} must not reach the screen"
            );
        }
    }

    #[test]
    fn only_a_click_brings_the_editor_to_the_front() {
        for input in INPUTS {
            assert_eq!(
                gate(true, input),
                Gate::Discard {
                    bring_editor_to_front: input == Input::MousePress,
                    show_arrow: input == Input::MouseMove,
                },
                "{input:?}"
            );
        }
    }

    #[test]
    fn only_a_pointer_move_asks_for_the_arrow() {
        for input in INPUTS {
            let arrow = matches!(
                gate(true, input),
                Gate::Discard {
                    show_arrow: true,
                    ..
                }
            );
            assert_eq!(arrow, input == Input::MouseMove, "{input:?}");
        }
    }

    #[test]
    fn without_the_editor_nothing_is_discarded() {
        for input in INPUTS {
            assert_eq!(gate(false, input), Gate::Pass, "{input:?}");
        }
    }

    #[test]
    fn closing_the_screen_cancels_the_open_editor_first_whatever_the_reason() {
        for reason in [CloseReason::Request, CloseReason::Quit] {
            assert!(closes_editor_first(true, reason), "{reason:?}");
            assert!(!closes_editor_first(false, reason), "{reason:?}");
        }
    }
}
