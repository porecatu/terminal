// SPDX-License-Identifier: Apache-2.0
//! Handling of the xdg-dialog protocol (Porecatu patch): a toplevel declared a
//! modal dialog of its parent, so the compositor hands the parent's focus to it.

use sctk::globals::GlobalData;
use sctk::reexports::client::globals::{BindError, GlobalList};
use sctk::reexports::client::{delegate_dispatch, Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::dialog::v1::client::xdg_dialog_v1::XdgDialogV1;
use wayland_protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1;

use crate::platform_impl::wayland::state::WinitState;

/// The `xdg_wm_dialog_v1` global.
#[derive(Debug, Clone)]
pub struct XdgWmDialogState {
    manager: XdgWmDialogV1,
}

impl XdgWmDialogState {
    pub fn new(
        globals: &GlobalList,
        queue_handle: &QueueHandle<WinitState>,
    ) -> Result<Self, BindError> {
        let manager = globals.bind(queue_handle, 1..=1, GlobalData)?;
        Ok(Self { manager })
    }

    pub fn global(&self) -> &XdgWmDialogV1 {
        &self.manager
    }
}

/// The dialog object of one toplevel; at most one per toplevel.
pub fn get_dialog(
    manager: &XdgWmDialogV1,
    toplevel: &XdgToplevel,
    queue_handle: &QueueHandle<WinitState>,
) -> XdgDialogV1 {
    manager.get_xdg_dialog(toplevel, queue_handle, ())
}

impl Dispatch<XdgWmDialogV1, GlobalData, WinitState> for XdgWmDialogState {
    fn event(
        _: &mut WinitState,
        _: &XdgWmDialogV1,
        _: <XdgWmDialogV1 as Proxy>::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
        unreachable!("no events defined for xdg_wm_dialog_v1");
    }
}

impl Dispatch<XdgDialogV1, (), WinitState> for XdgWmDialogState {
    fn event(
        _: &mut WinitState,
        _: &XdgDialogV1,
        _: <XdgDialogV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
        unreachable!("no events defined for xdg_dialog_v1");
    }
}

delegate_dispatch!(WinitState: [XdgWmDialogV1: GlobalData] => XdgWmDialogState);
delegate_dispatch!(WinitState: [XdgDialogV1: ()] => XdgWmDialogState);
