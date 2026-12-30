//! Views — the `Render` implementations that make up the window.

use gpui::{rems, Rems};

/// A design pixel, expressed in rems so it scales with UI zoom: `px()` is immune to `Window::set_rem_size`, only
/// `rems()` scales, and the root view sets rem size to `REM_BASE * app_zoom * os_text_scale` once per frame (`shell::Shell::render`).
///
/// Deliberately **not** used for 1px hairlines, or anything that's physical window/viewport math rather than
/// element styling (mouse positions, window bounds, the terminal's own cell grid).
#[inline]
pub fn rpx(v: f32) -> Rems {
    rems(v / crate::zoom::REM_BASE)
}

pub(crate) mod artifact_open;
pub(crate) mod campfire;
pub mod motion;
pub(crate) mod package_update;
pub mod release_highlights;
pub(crate) mod session_pane;
pub mod settings_panel;
pub mod shell;
pub mod tokens;
mod worktree_launcher;

mod codex_view;
pub(crate) use codex_view::file_choices;
#[cfg(test)]
pub(crate) use codex_view::CodexView;
pub mod components;
mod file_browser;
pub(crate) mod inline_html;
mod mermaid;
mod review_summary;
pub mod status;

mod workspace_manager;

pub mod sidebar;
mod terminal_view;

mod toast_notice;

#[cfg(test)]
mod conformance;

#[cfg(test)]
mod file_drop_tests;

pub(crate) mod change_session;

pub mod connections_panel;

mod usage_panel;
