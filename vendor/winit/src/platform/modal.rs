// SPDX-License-Identifier: Apache-2.0
//! Modal dialogs on X11 and Wayland (Porecatu patch, not in upstream winit
//! 0.30.13).

use crate::window::Window;

/// Additional methods on [`Window`] to declare it a modal dialog of another.
pub trait WindowExtModal {
    /// Declares this window a modal dialog of `parent`: `xdg_toplevel.set_parent`
    /// plus `xdg_dialog_v1.set_modal` on Wayland, `WM_TRANSIENT_FOR` plus
    /// `_NET_WM_STATE_MODAL` on X11. The compositor keeps it above `parent`
    /// and, where it honors modality (Mutter, for one), gives it the focus
    /// whenever `parent` would get it. Call it before the window is first
    /// shown. Filtering the parent's input is still the application's job.
    fn set_modal_parent(&self, parent: &Window);
}

impl WindowExtModal for Window {
    #[inline]
    fn set_modal_parent(&self, parent: &Window) {
        self.window.set_modal_parent(&parent.window)
    }
}
