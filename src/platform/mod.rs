//! Platform-gated leaves. Everything here is `#[cfg]`-split at the function
//! level, so callers never branch on the target themselves.

pub mod clipboard;

pub mod dock;

pub mod window_chrome;

pub mod inline_html;

pub mod text_preferences;

pub mod visual_capture;

pub mod desktop_notifications;

// Native text shaping without opening a windowing platform on a test thread.
#[cfg(test)]
pub(crate) fn test_text_system() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    #[cfg(target_os = "macos")]
    {
        // Initializing MacPlatform requires the AppKit main thread. CoreText
        // is usable on test workers and is the same shaper MacPlatform uses.
        std::sync::Arc::new(gpui_apple::AppleTextSystem::new())
    }

    #[cfg(not(target_os = "macos"))]
    {
        gpui_platform::current_platform(true).text_system()
    }
}
