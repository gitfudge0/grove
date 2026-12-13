//! Synchronize AppKit chrome while retaining a titled, resizable window.
#![cfg_attr(target_os = "macos", allow(unsafe_code))]
#![allow(unexpected_cfgs)]

/// Platform policy is explicit so every target can be checked on one host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlPlatform {
    Mac,
    Windows,
    Linux,
}
impl ControlPlatform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Mac
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    Close,
    Minimize,
    Fullscreen,
    Maximize,
}
impl WindowAction {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Close => "window-close",
            Self::Minimize => "window-minimize",
            Self::Fullscreen => "window-fullscreen",
            Self::Maximize => "window-maximize",
        }
    }
    pub fn label(self, fullscreen: bool, maximized: bool) -> &'static str {
        match self {
            Self::Close => "Close window",
            Self::Minimize => "Minimize window",
            Self::Fullscreen if fullscreen => "Exit full screen",
            Self::Fullscreen => "Enter full screen",
            Self::Maximize if maximized => "Restore window",
            Self::Maximize => "Maximize window",
        }
    }
}
pub fn controls(
    platform: ControlPlatform,
    decorations: gpui::Decorations,
    supported: gpui::WindowControls,
) -> Vec<WindowAction> {
    use WindowAction::{Close, Fullscreen, Maximize, Minimize};
    match platform {
        ControlPlatform::Mac => vec![Close, Minimize, Fullscreen],
        // Transparent titlebars hide the native Windows caption buttons.
        ControlPlatform::Windows => vec![Minimize, Maximize, Close],
        ControlPlatform::Linux if matches!(decorations, gpui::Decorations::Server) => vec![],
        ControlPlatform::Linux => [
            supported.minimize.then_some(Minimize),
            supported.maximize.then_some(Maximize),
            Some(Close),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Caption {
    Hidden,
    Persistent,
    Reveal,
}

fn linux_caption(desktop: &str, signature: bool, server: bool) -> Caption {
    let mut names = desktop
        .split(':')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .peekable();
    if server
        || (names.peek().is_none() && signature)
        || names.any(|name| name.eq_ignore_ascii_case("hyprland"))
    {
        Caption::Hidden
    } else {
        Caption::Reveal
    }
}

#[cfg(test)]
thread_local! { pub(crate) static TEST_CAPTION: std::cell::Cell<Caption> = const { std::cell::Cell::new(Caption::Persistent) }; }

pub(crate) fn caption(window: &gpui::Window) -> Caption {
    if ControlPlatform::current() != ControlPlatform::Linux {
        return Caption::Persistent;
    }
    #[cfg(test)]
    {
        let _ = window;
        TEST_CAPTION.get()
    }
    #[cfg(not(test))]
    {
        static DESKTOP: std::sync::OnceLock<Caption> = std::sync::OnceLock::new();
        if matches!(window.window_decorations(), gpui::Decorations::Server) {
            return Caption::Hidden;
        }
        *DESKTOP.get_or_init(|| {
            linux_caption(
                &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
                std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|id| !id.is_empty()),
                false,
            )
        })
    }
}

pub(crate) fn window_actions(window: &gpui::Window) -> Vec<WindowAction> {
    let decorations = window.window_decorations();
    // GPUI TestWindow cannot negotiate client decorations. These layout fixtures
    // exercise the client-owned header; policy tests cover server ownership.
    #[cfg(test)]
    let decorations = {
        let _ = decorations;
        gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        }
    };
    controls(
        ControlPlatform::current(),
        decorations,
        window.window_controls(),
    )
}

/// Horizontal space occupied by trailing caption controls and their outer inset.
pub(crate) fn trailing_inset(window: &gpui::Window) -> f32 {
    use crate::views::tokens::{CHROME_CONTROL_H, SPACE_LG};
    let platform = ControlPlatform::current();
    if platform == ControlPlatform::Mac || caption(window) != Caption::Persistent {
        return 0.;
    }
    let count = window_actions(window).len();
    if count == 0 {
        0.
    } else {
        count as f32 * CHROME_CONTROL_H + SPACE_LG
    }
}

/// A press on app-owned window chrome, with the original event AppKit needs
/// when the pointer begins to drag.
pub(crate) struct MacTitlebarPress {
    #[cfg(all(target_os = "macos", not(test)))]
    event: Option<objc::rc::StrongPtr>,
}

impl MacTitlebarPress {
    pub(crate) fn capture(window: &gpui::Window) -> Self {
        #[cfg(all(target_os = "macos", not(test)))]
        {
            use objc::runtime::Object;
            use objc::{class, msg_send, sel, sel_impl};

            const LEFT_MOUSE_DOWN: usize = 1; // NSEventTypeLeftMouseDown
            let event = with_appkit_window(window, |native| {
                // SAFETY: GPUI dispatches the pointer event on AppKit's main
                // thread. Retain currentEvent before the dispatch returns.
                unsafe {
                    let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
                    let event: *mut Object = msg_send![app, currentEvent];
                    if event.is_null() {
                        return None;
                    }
                    let kind: usize = msg_send![event, type];
                    let owner: *mut Object = msg_send![event, window];
                    (kind == LEFT_MOUSE_DOWN && owner == native)
                        .then(|| objc::rc::StrongPtr::retain(event))
                }
            })
            .flatten();
            Self { event }
        }
        // GPUI's TestWindow has no native window handle.
        #[cfg(any(not(target_os = "macos"), test))]
        {
            let _ = window;
            Self {}
        }
    }

    pub(crate) fn begin_drag(self, window: &gpui::Window) -> bool {
        #[cfg(all(target_os = "macos", not(test)))]
        {
            use objc::runtime::Object;
            use objc::{msg_send, sel, sel_impl};

            let Some(event) = self.event else {
                return false;
            };
            with_appkit_window(window, |native| {
                let raw_event = *event;
                // SAFETY: Both objects are live for this synchronous main-thread
                // call. AppKit requires the original mouse-down for this window.
                unsafe {
                    let owner: *mut Object = msg_send![raw_event, window];
                    if owner != native {
                        return false;
                    }
                    let _: () = msg_send![native, performWindowDragWithEvent: raw_event];
                }
                true
            })
            .unwrap_or(false)
        }
        #[cfg(any(not(target_os = "macos"), test))]
        {
            let _ = window;
            false
        }
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn with_appkit_window<T>(
    window: &gpui::Window,
    run: impl FnOnce(*mut objc::runtime::Object) -> T,
) -> Option<T> {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(view) = handle.as_raw() else {
        return None;
    };
    // SAFETY: GPUI supplies a live NSView on AppKit's main thread. A non-null
    // NSWindow is borrowed for the duration of the synchronous operation.
    let native: *mut Object = unsafe { msg_send![view.ns_view.as_ptr().cast::<Object>(), window] };
    (!native.is_null()).then(|| run(native))
}

#[cfg(target_os = "macos")]
pub fn sync_native_buttons(window: &gpui::Window) {
    use objc::runtime::{Object, BOOL, YES};
    use objc::{msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // The app-owned header renders the themed window controls. Hide the AppKit
    // duplicates while retaining titled-window menus, resizing and fullscreen.
    let hidden = YES;
    // SAFETY: GPUI calls this on the AppKit main thread. Its borrowed handle owns a
    // live NSView; the documented window/standardWindowButton selectors return
    // borrowed objects. Only visibility changes, never the window's style mask.
    unsafe {
        let view = handle.ns_view.as_ptr().cast::<Object>();
        let native: *mut Object = msg_send![view, window];
        if native.is_null() {
            return;
        }
        for kind in [0_u64, 1, 2] {
            let button: *mut Object = msg_send![native, standardWindowButton: kind];
            if !button.is_null() {
                let current: BOOL = msg_send![button, isHidden];
                if current != hidden {
                    let _: () = msg_send![button, setHidden: hidden];
                }
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn sync_native_buttons(_window: &gpui::Window) {}

/// Match native window appearance to the selected application theme, independently
/// of the OS setting. The window retains the named AppKit appearance.
#[cfg(target_os = "macos")]
pub fn sync_theme_appearance(window: &gpui::Window, dark: bool) {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSAppearanceNameAqua: *mut Object;
        static NSAppearanceNameDarkAqua: *mut Object;
    }

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: called during GPUI rendering on AppKit's main thread. GPUI owns
    // the borrowed view/window, AppKit owns the named appearance, and NSWindow
    // retains it through setAppearance:. Compare first to avoid repaint loops.
    unsafe {
        let view = handle.ns_view.as_ptr().cast::<Object>();
        let native: *mut Object = msg_send![view, window];
        if native.is_null() {
            return;
        }
        let name = if dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        };
        let desired: *mut Object = msg_send![class!(NSAppearance), appearanceNamed: name];
        if desired.is_null() {
            return;
        }
        let current: *mut Object = msg_send![native, appearance];
        if current != desired {
            let _: () = msg_send![native, setAppearance: desired];
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn sync_theme_appearance(_window: &gpui::Window, _dark: bool) {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linux_desktop_ownership() {
        for desktop in ["Hyprland", "foo:HYPRLAND", "hyprland:wlroots"] {
            assert_eq!(linux_caption(desktop, false, false), Caption::Hidden);
        }
        assert_eq!(linux_caption("", true, false), Caption::Hidden);
        assert_eq!(linux_caption("GNOME", true, false), Caption::Reveal);
        assert_eq!(linux_caption("", false, false), Caption::Reveal);
        assert_eq!(linux_caption("KDE", false, true), Caption::Hidden);
    }

    #[test]
    fn platform_controls_have_native_order_and_semantics() {
        use WindowAction::{Close, Fullscreen, Maximize, Minimize};
        let supported = gpui::WindowControls::default();
        let client = gpui::Decorations::Client {
            tiling: gpui::Tiling::default(),
        };
        assert_eq!(
            controls(ControlPlatform::Mac, client, supported),
            [Close, Minimize, Fullscreen]
        );
        assert_eq!(
            controls(
                ControlPlatform::Windows,
                gpui::Decorations::Server,
                supported
            ),
            [Minimize, Maximize, Close]
        );
        assert_eq!(
            controls(ControlPlatform::Linux, client, supported),
            [Minimize, Maximize, Close]
        );
        assert_eq!(
            controls(ControlPlatform::Linux, gpui::Decorations::Server, supported),
            [] as [crate::platform::window_chrome::WindowAction; 0]
        );
        for minimize in [false, true] {
            for maximize in [false, true] {
                let actions = controls(
                    ControlPlatform::Linux,
                    client,
                    gpui::WindowControls {
                        minimize,
                        maximize,
                        ..supported
                    },
                );
                assert_eq!(actions.contains(&Minimize), minimize);
                assert_eq!(actions.contains(&Maximize), maximize);
                assert_eq!(actions.last(), Some(&Close));
                assert!(!actions.contains(&Fullscreen));
            }
        }
        assert_eq!(Maximize.label(false, false), "Maximize window");
        assert_eq!(Maximize.label(false, true), "Restore window");
        assert_eq!(Fullscreen.label(false, false), "Enter full screen");
        assert_eq!(Fullscreen.label(true, false), "Exit full screen");
    }
}
