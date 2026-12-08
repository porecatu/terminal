// SPDX-License-Identifier: GPL-3.0-or-later

//! Logical modality of the terminal windows while the settings screen is open
//! (ADR-0124). On Windows the OS disables them (`EnableWindow`, ADR-0064 §2)
//! and none of these events arrive; elsewhere the `winit` 0.30 has no owner
//! window nor a way to disable one, and this gate is what blocks them: every
//! keyboard, pointer and close event of a terminal window is discarded, the
//! way `settings::editor_modal::gate` does for the screen behind the profile
//! editor. Pure: no window, the caller executes the decision.

use winit::event::{ElementState, WindowEvent};

/// What a terminal window does with one of its events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    /// Takes the usual path.
    Pass,
    /// Dropped. `bring_modal_to_front`: the gesture asked something of the
    /// window (a press, the close button, gaining the focus) and the modal on
    /// top -- the profile editor, or else the settings screen -- is brought to
    /// the front instead, as the OS does on Windows when the disabled window is
    /// clicked. `cursor_left`: the pointer moved over the blocked window, and
    /// the hover it would light is put out instead, and the arrow is shown in
    /// place of the icon the window had when it was blocked (on Windows the
    /// disabled window already shows it).
    Discard {
        bring_modal_to_front: bool,
        cursor_left: bool,
    },
}

/// The decision for `event` of a terminal window, `blocked` while the settings
/// screen is open. `Focused(true)` is not here: it still runs (the focus
/// order, the cursor), and the caller brings the modal to the front after it.
/// Whatever is not input -- redraw, resize, move, scale, focus loss, the
/// modifiers, the pointer leaving -- always passes: the window keeps painting
/// and keeps its state right under the mask.
pub(crate) fn gate(blocked: bool, event: &WindowEvent) -> Gate {
    if !blocked {
        return Gate::Pass;
    }
    let discard = |bring_modal_to_front| Gate::Discard {
        bring_modal_to_front,
        cursor_left: false,
    };
    match event {
        // Alt+F4, the compositor's close: on Windows the disabled window
        // never gets it, and closing it here would close the terminal under
        // pending settings (ADR-0064 §2).
        WindowEvent::CloseRequested => discard(true),
        WindowEvent::MouseInput { state, .. } => discard(*state == ElementState::Pressed),
        WindowEvent::CursorMoved { .. } => Gate::Discard {
            bring_modal_to_front: false,
            cursor_left: true,
        },
        WindowEvent::KeyboardInput { .. }
        | WindowEvent::Ime(_)
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::Touch(_)
        | WindowEvent::TouchpadPressure { .. }
        | WindowEvent::PinchGesture { .. }
        | WindowEvent::PanGesture { .. }
        | WindowEvent::DoubleTapGesture { .. }
        | WindowEvent::RotationGesture { .. }
        | WindowEvent::DroppedFile(_)
        | WindowEvent::HoveredFile(_)
        | WindowEvent::HoveredFileCancelled => discard(false),
        _ => Gate::Pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    use winit::event::{DeviceId, Ime, MouseButton, MouseScrollDelta, TouchPhase};

    fn press(state: ElementState) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        }
    }

    fn moved() -> WindowEvent {
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(10.0, 10.0),
        }
    }

    fn wheel() -> WindowEvent {
        WindowEvent::MouseWheel {
            device_id: DeviceId::dummy(),
            delta: MouseScrollDelta::LineDelta(0.0, 1.0),
            phase: TouchPhase::Moved,
        }
    }

    fn inputs() -> Vec<WindowEvent> {
        vec![
            WindowEvent::CloseRequested,
            press(ElementState::Pressed),
            press(ElementState::Released),
            moved(),
            wheel(),
            WindowEvent::Ime(Ime::Commit("a".into())),
            WindowEvent::DroppedFile("/tmp/x".into()),
        ]
    }

    #[test]
    fn unblocked_every_event_passes() {
        for event in inputs() {
            assert_eq!(gate(false, &event), Gate::Pass, "{event:?}");
        }
    }

    #[test]
    fn blocked_no_input_and_no_close_reaches_the_window() {
        for event in inputs() {
            assert!(
                matches!(gate(true, &event), Gate::Discard { .. }),
                "{event:?} must not reach a blocked terminal window"
            );
        }
    }

    #[test]
    fn only_a_press_and_the_close_bring_the_modal_to_the_front() {
        let fronts = |event: &WindowEvent| {
            matches!(
                gate(true, event),
                Gate::Discard {
                    bring_modal_to_front: true,
                    ..
                }
            )
        };
        assert!(fronts(&WindowEvent::CloseRequested));
        assert!(fronts(&press(ElementState::Pressed)));
        assert!(!fronts(&press(ElementState::Released)));
        assert!(!fronts(&moved()));
        assert!(!fronts(&wheel()));
    }

    #[test]
    fn a_pointer_move_puts_the_hover_out_instead() {
        assert_eq!(
            gate(true, &moved()),
            Gate::Discard {
                bring_modal_to_front: false,
                cursor_left: true
            }
        );
    }

    #[test]
    fn painting_and_window_state_still_pass_when_blocked() {
        for event in [
            WindowEvent::RedrawRequested,
            WindowEvent::Resized(PhysicalSize::new(800, 600)),
            WindowEvent::Moved(PhysicalPosition::new(0, 0)),
            WindowEvent::Focused(false),
            WindowEvent::Focused(true),
            WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
        ] {
            assert_eq!(gate(true, &event), Gate::Pass, "{event:?}");
        }
    }
}
