// SPDX-License-Identifier: GPL-3.0-or-later

//! Is the window manager a tiling one (ADR-0126)? A tiling manager (i3, sway,
//! bspwm, Hyprland...) lays the windows out itself: minimizing has nowhere to
//! go and maximizing is ignored (or means "fill the tile"), so the chrome does
//! not draw those two buttons there. Only the close button stays.
//!
//! Detected once per process, from what the session already says: the desktop
//! variables, the sockets and variables the tiling compositors export, and --
//! on X11 -- the name the manager publishes on the root window
//! (`_NET_SUPPORTING_WM_CHECK` -> `_NET_WM_NAME`). Windows and macOS are never
//! tiling. Tests always see `false`, so the geometry never depends on the
//! machine that runs them.

/// Window managers and compositors that tile by default, lowercase. A name
/// matches when it is one of these, or starts with one followed by `-`
/// (`i3-gnome`, `awesome-git`).
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
const TILING: &[&str] = &[
    "i3",
    "sway",
    "bspwm",
    "awesome",
    "dwm",
    "xmonad",
    "qtile",
    "herbstluftwm",
    "spectrwm",
    "leftwm",
    "ratpoison",
    "stumpwm",
    "notion",
    "wmii",
    "hyprland",
    "niri",
    "river",
    "dwl",
    "regolith",
];

/// Variables a tiling compositor (or i3) exports to what it starts. Their
/// presence is enough: none of them is set in a session that is not that one.
#[cfg(all(not(test), unix, not(target_os = "macos")))]
const SESSION_MARKERS: &[&str] = &[
    "I3SOCK",
    "SWAYSOCK",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "NIRI_SOCKET",
];

/// Variables that name the desktop, possibly as a `:`-separated list.
#[cfg(all(not(test), unix, not(target_os = "macos")))]
const DESKTOP_VARIABLES: &[&str] = &[
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "DESKTOP_SESSION",
];

/// Whether `name` -- a window manager name, or one token of a desktop list --
/// is a tiling one.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub(crate) fn name_is_tiling(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    TILING.iter().any(|tiling| {
        name == *tiling
            || name
                .strip_prefix(tiling)
                .is_some_and(|rest| rest.starts_with('-'))
    })
}

/// Whether a `:`-separated desktop list (`XDG_CURRENT_DESKTOP`) names a tiling
/// manager.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
pub(crate) fn desktop_list_is_tiling(list: &str) -> bool {
    list.split(':').any(name_is_tiling)
}

/// Is the running session a tiling one? Cached for the process.
pub(crate) fn is_tiling() -> bool {
    #[cfg(test)]
    {
        false
    }
    #[cfg(not(test))]
    {
        static TILING_SESSION: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *TILING_SESSION.get_or_init(detect)
    }
}

#[cfg(all(not(test), not(unix)))]
fn detect() -> bool {
    false
}

#[cfg(all(not(test), target_os = "macos"))]
fn detect() -> bool {
    false
}

#[cfg(all(not(test), unix, not(target_os = "macos")))]
fn detect() -> bool {
    use std::env::var_os;
    if SESSION_MARKERS
        .iter()
        .any(|variable| var_os(variable).is_some_and(|value| !value.is_empty()))
    {
        return true;
    }
    if DESKTOP_VARIABLES
        .iter()
        .any(|variable| std::env::var(variable).is_ok_and(|list| desktop_list_is_tiling(&list)))
    {
        return true;
    }
    x11_manager_name().is_some_and(|name| name_is_tiling(&name))
}

/// The name the X11 window manager publishes, if there is a display, a manager
/// and it follows EWMH. Any failure is `None`: the buttons stay.
#[cfg(all(not(test), unix, not(any(target_os = "macos", target_os = "android"))))]
fn x11_manager_name() -> Option<String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    use x11rb::rust_connection::RustConnection;

    let (connection, screen) = RustConnection::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let atom = |name: &[u8]| -> Option<u32> {
        Some(connection.intern_atom(true, name).ok()?.reply().ok()?.atom)
    };
    let check = atom(b"_NET_SUPPORTING_WM_CHECK")?;
    let name = atom(b"_NET_WM_NAME")?;
    let utf8 = atom(b"UTF8_STRING")?;
    let manager = connection
        .get_property(false, root, check, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .next()?;
    let reply = connection
        .get_property(false, manager, name, utf8, 0, 64)
        .ok()?
        .reply()
        .ok()?;
    String::from_utf8(reply.value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_tiling_managers_are_recognized_whatever_the_case() {
        for name in [
            "i3", "sway", "bspwm", "awesome", "Hyprland", "xmonad", "qtile", "niri",
        ] {
            assert!(name_is_tiling(name), "{name}");
        }
    }

    #[test]
    fn stacking_and_compositing_managers_are_not_tiling() {
        for name in [
            "GNOME",
            "Mutter",
            "GNOME Shell",
            "KDE",
            "KWin",
            "Xfwm4",
            "Openbox",
            "Metacity",
            "Marco",
            "Cinnamon",
            "Muffin",
            "Fluxbox",
            "Wayfire",
            "LXQt",
            "",
        ] {
            assert!(!name_is_tiling(name), "{name:?}");
        }
    }

    #[test]
    fn a_name_that_only_starts_like_a_tiling_one_is_not() {
        for name in ["i3status", "swaylock", "riverside", "dwmblocks", "niris"] {
            assert!(!name_is_tiling(name), "{name}");
        }
    }

    #[test]
    fn a_dash_suffix_still_names_the_manager() {
        for name in ["i3-gnome", "awesome-git", "sway-session"] {
            assert!(name_is_tiling(name), "{name}");
        }
    }

    #[test]
    fn a_desktop_list_is_tiling_when_any_entry_is() {
        assert!(desktop_list_is_tiling("i3"));
        assert!(desktop_list_is_tiling("Regolith:GNOME"));
        assert!(desktop_list_is_tiling("sway:wlroots"));
        assert!(!desktop_list_is_tiling("ubuntu:GNOME"));
        assert!(!desktop_list_is_tiling("KDE"));
        assert!(!desktop_list_is_tiling(""));
    }

    #[test]
    fn the_tests_never_run_under_a_tiling_session() {
        assert!(!is_tiling());
    }
}
