//! Grove SVG artwork shared by GPUI and the headless browser host.

/// Shared outline weight in the catalog's 16-unit view box.
const ICON_STROKE_WIDTH: f32 = 1.0;

pub(crate) fn wrap_svg(inner: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="{ICON_STROKE_WIDTH}" stroke-linecap="round" stroke-linejoin="round">{inner}</svg>"#
    )
}

pub(crate) fn svg_for(name: &str) -> String {
    // Reuse the standard Lucide asset; normalize its 24-unit outline weight
    // to Grove's 16-unit catalog without redrawing the artwork.
    if name == "chart-pie" {
        return include_str!("../vendor/gpui-component/assets/assets/icons/chart-pie.svg")
            .trim()
            .replace(
                "stroke-width=\"2\"",
                &format!("stroke-width=\"{}\"", ICON_STROKE_WIDTH * 1.5),
            );
    }
    // Project identity symbols use the shared catalog stroke, normalized from 24 units.
    let project_symbol = match name {
        "project-leaf" => Some(r#"<path d="M5 19C3 10 8 4 20 4c0 12-6 17-15 15Zm0 0L16 8"/>"#),
        "project-compass" => {
            Some(r#"<circle cx="12" cy="12" r="9"/><path d="m16 8-3 5-5 3 3-5 5-3Z"/>"#)
        }
        "project-layers" => Some(r#"<path d="m3 7 9-5 9 5-9 5-9-5Zm0 5 9 5 9-5M3 17l9 5 9-5"/>"#),
        "project-cube" => Some(r#"<path d="m12 2 9 5v10l-9 5-9-5V7l9-5Zm-9 5 9 5 9-5m-9 5v10"/>"#),
        "project-globe" => Some(
            r#"<circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4" ry="9"/><path d="M3 12h18"/>"#,
        ),
        "project-diamond" => Some(r#"<path d="m12 2 10 10-10 10L2 12 12 2Z"/>"#),
        "project-orbit" => Some(
            r#"<ellipse cx="12" cy="12" rx="10" ry="5" transform="rotate(-35 12 12)"/><circle cx="12" cy="12" r="3"/>"#,
        ),
        "project-mountain" => Some(r#"<path d="m2 20 10-17 10 17H2Zm5-9 3 3 3-3 3 3 2-1"/>"#),
        "project-wave" => {
            Some(r#"<path d="M2 8c4-6 6 6 10 0s6 6 10 0M2 16c4-6 6 6 10 0s6 6 10 0"/>"#)
        }
        "project-sun" => Some(
            r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l2 2m10 10 2 2M5 19l2-2M17 7l2-2"/>"#,
        ),
        "project-feather" => {
            Some(r#"<path d="M3 21 16 8M8 16C-1 6 15-4 21 3c5 7-4 17-13 13Zm5-5 6 1m-9 2 1-6"/>"#)
        }
        "project-gem" => Some(r#"<path d="m3 8 4-5h10l4 5-9 13L3 8Zm0 0h18M7 3l5 18 5-18"/>"#),
        "project-flower" => Some(
            r#"<path d="M12 7C5-4 0 8 7 12c-11 7 1 12 5 5 7 11 12-1 5-5 11-7-1-12-5-5Z"/><circle cx="12" cy="12" r="2"/>"#,
        ),
        "project-moon" => Some(r#"<path d="M20 15A9 9 0 0 1 9 3a9 9 0 1 0 11 12Z"/>"#),
        "project-bolt" => Some(r#"<path d="m13 2-9 12h7l-1 8 10-13h-8l1-7Z"/>"#),
        "project-hexagon" => Some(r#"<path d="m12 2 9 5v10l-9 5-9-5V7l9-5Z"/>"#),
        _ => None,
    };
    if let Some(inner) = project_symbol {
        return wrap_svg(&format!(
            r#"<g transform="scale(0.6666667)" stroke-width="{}">{inner}</g>"#,
            ICON_STROKE_WIDTH * 1.5
        ));
    }
    let inner = match name {
        "shuffle" => {
            r#"<path d="M2 4h2c3 0 5 8 8 8h2m-3-3 3 3-3 3M2 12h2c1.5 0 2.5-2 4-4m2-3c.7-.6 1.3-1 2-1h2m-3-3 3 3-3 3"/>"#
        }
        "toggle-on" => {
            r#"<rect x="1.5" y="4" width="13" height="8" rx="4"/><circle cx="10.5" cy="8" r="2" fill="currentColor" stroke="none"/>"#
        }
        "toggle-off" => {
            r#"<rect x="1.5" y="4" width="13" height="8" rx="4"/><circle cx="5.5" cy="8" r="2"/>"#
        }
        "sun" => {
            r#"<circle cx="8" cy="8" r="3"/><path d="M8 1v1M8 14v1M1 8h1M14 8h1M3 3l1 1M12 12l1 1M3 13l1-1M12 4l1-1"/>"#
        }
        "moon" => r#"<path d="M13.5 9.5A6 6 0 0 1 6.5 2a6 6 0 1 0 7 7.5Z"/>"#,
        "lightning" => r#"<path d="M9 1.5 3.5 9H8l-1 5.5L12.5 7H8z"/>"#,
        // Two opposing arrows distinguish refresh/retry from reset and restart.
        "refresh" => {
            r#"<path d="M13.5 5A5.5 5.5 0 0 0 4 3.5L2 5.5M2 2v3.5h3.5M2.5 11a5.5 5.5 0 0 0 9.5 1.5l2-2M14 14v-3.5h-3.5"/>"#
        }
        "eye" => {
            r#"<path d="M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8s-2.5 4.5-6.5 4.5S1.5 8 1.5 8Z"/><circle cx="8" cy="8" r="2"/>"#
        }
        "diff" => r#"<path d="M3 1.5h7l3 3v10H3zM10 1.5v3h3M5 7h5M7.5 4.5v5M5 12h5"/>"#,
        // Wrench: a neutral external tool identity, without implying a shell.
        "tool" => {
            r#"<path d="M9 2a4 4 0 0 0-4.2 5.2L1.8 10.2a2.1 2.1 0 0 0 3 3l3-3A4 4 0 0 0 13 6l-2.5 1-2-2z"/>"#
        }
        "person" => r#"<circle cx="8" cy="5" r="2.5"/><path d="M3 14v-1.5a5 5 0 0 1 10 0V14"/>"#,
        "history" => r#"<path d="M2 7a6 6 0 1 1 1.2 4M2 2v5h5M8 4v4l2.5 1.5"/>"#,
        "reset" => r#"<path d="M2.5 6a5.5 5.5 0 1 1 .5 5M2.5 2.5V6H6"/>"#,
        // Several checkout branches sharing one session context.
        "across-worktrees" => {
            r#"<circle cx="3.5" cy="3" r="1.5"/><circle cx="12.5" cy="3" r="1.5"/><circle cx="8" cy="13" r="1.5"/><path d="M3.5 4.5v2a3 3 0 0 0 3 3h3a3 3 0 0 0 3-3v-2M8 9.5v2"/>"#
        }
        "workspaces" => {
            r#"<rect x="2" y="5" width="9" height="9" rx="1.5"/><path d="M5 5V2h9v9h-3"/>"#
        }
        "home" => r#"<path d="m2 7 6-5 6 5v7H9.5v-4h-3v4H2z"/>"#,
        "plus" => r#"<path d="M8 3v10M3 8h10"/>"#,
        "reply" => r#"<path d="m6 3-4 4 4 4M2 7h7a5 5 0 0 1 5 5v1"/>"#,
        "copy" => r#"<rect x="5" y="5" width="8" height="8" rx="1"/><path d="M10 5V3H3v7h2"/>"#,
        "monitor" => {
            r#"<rect x="1" y="2" width="14" height="9.5" rx="1.5"/><path d="M8 11.5V14M5 14h6"/>"#
        }
        "laptop" => {
            r#"<rect x="2.5" y="2.5" width="11" height="8.5" rx="1"/><path d="M2.5 11 1 13q0 .5 1 .5h12q1 0 1-.5L13.5 11M7 12.25h2"/>"#
        }
        "share" => {
            r#"<path d="M5 3H2.5A1.5 1.5 0 0 0 1 4.5v6A1.5 1.5 0 0 0 2.5 12h11a1.5 1.5 0 0 0 1.5-1.5v-6A1.5 1.5 0 0 0 13.5 3H11M8 1v8M5.5 3.5 8 1l2.5 2.5M8 12v2.5m-3 0h6"/>"#
        }
        "link" => {
            r#"<path d="M6 5 8.5 2.5a3.54 3.54 0 1 1 5 5L11 10M5 6 2.5 8.5a3.54 3.54 0 1 0 5 5L10 11M5.5 10.5l5-5"/>"#
        }
        "connect" => {
            r#"<path d="M6 2H2.5A1.5 1.5 0 0 0 1 3.5V10a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 15 10V7M8 11.5V14M5 14h6M8 8l6-6M9 2h5v5"/>"#
        }
        "shield" => r#"<path d="M8 1 2 3.5V7q0 5 6 8 6-3 6-8V3.5Z"/><path d="m5 7.5 2 2 4-4"/>"#,
        "wifi" => {
            r#"<path d="M1 5a11 11 0 0 1 14 0M3.5 7.75a7 7 0 0 1 9 0M6 10.5a3 3 0 0 1 4 0"/><circle cx="8" cy="13" r=".6" fill="currentColor"/>"#
        }
        "window-maximize" => r#"<rect x="3" y="3" width="10" height="10" rx="1"/>"#,
        "window-restore" => {
            r#"<rect x="3" y="5" width="8" height="8" rx="1"/><path d="M5 5V3h8v8h-2"/>"#
        }
        "minus" => r#"<path d="M3 8h10"/>"#,
        "close" => r#"<path d="M4 4l8 8M12 4l-8 8"/>"#,
        "status-info" => r#"<circle cx="8" cy="8" r="6"/><path d="M8 7v4M8 4.5h.01"/>"#,
        "status-idle" => {
            r#"<circle cx="8" cy="8" r="6"/><circle cx="8" cy="8" r="1" fill="currentColor" stroke="none"/>"#
        }
        "status-success" => r#"<circle cx="8" cy="8" r="6"/><path d="m5 8 2 2 4-4"/>"#,
        "status-working" => r#"<path d="M8 2a6 6 0 1 1-4.24 1.76"/>"#,
        "status-attention" => {
            r#"<circle cx="8" cy="8" r="6"/><circle cx="8" cy="8" r="2" fill="currentColor" stroke="none"/>"#
        }
        "status-approval" => {
            r#"<path d="M8 1.5 13 3.5V8c0 3-3 5-5 6.5C6 13 3 11 3 8V3.5z"/><path d="m5.5 7.5 1.75 1.75 3.25-3.5"/>"#
        }
        "status-answer" => {
            r#"<path d="M13.5 7.5a5.5 5.5 0 0 1-7.9 5l-3.1 1 1-3.1a5.5 5.5 0 1 1 10-2.9Z"/><path d="M6.5 5.5a1.5 1.5 0 1 1 2.25 1.3C8 7.2 8 7.5 8 8M8 10h.01"/>"#
        }
        "status-limited" => {
            r#"<circle cx="8" cy="8" r="6"/><path d="M5 4.5h6M5 11.5h6M5.5 4.5C5.5 7 8 7 8 8s-2.5 1-2.5 3.5M10.5 4.5C10.5 7 8 7 8 8s2.5 1 2.5 3.5"/>"#
        }
        "status-disconnected" => {
            r#"<path d="m2 2 12 12M5.5 5.5 4 7a3.5 3.5 0 0 0 5 5l1.5-1.5M7 4l1.5-1.5a3.5 3.5 0 0 1 5 5L12 9M1.5 14.5 4 12M12 4l2.5-2.5"/>"#
        }
        "status-warning" => r#"<circle cx="8" cy="8" r="6"/><path d="M8 4.5v4M8 11h.01"/>"#,
        "status-failed" => r#"<circle cx="8" cy="8" r="6"/><path d="m5.5 5.5 5 5m0-5-5 5"/>"#,
        "status-canceled" => r#"<circle cx="8" cy="8" r="6"/><path d="m4 12 8-8"/>"#,
        "status-stopped" => r#"<circle cx="8" cy="8" r="6"/><path d="M5.5 8h5"/>"#,
        "status-unknown" => {
            r#"<circle cx="8" cy="8" r="6"/><path d="M6 6a2 2 0 1 1 3 1.73C8 8.3 8 8.5 8 9M8 11h.01"/>"#
        }
        "check" => r#"<path d="M3 8l4 4 6-7"/>"#,
        "send" => r#"<path d="m2 7 12-5-5 12-2-5-5-2zm5 2 7-7"/>"#,
        "play" => r#"<path d="M4.5 3.5l8 4.5-8 4.5z"/>"#,
        "chev-down" => r#"<path d="M4 6l4 4 4-4"/>"#,
        "chev-up" => r#"<path d="M4 10l4-4 4 4"/>"#,
        "chev-left" => r#"<path d="M10 4l-4 4 4 4"/>"#,
        "chev-right" => r#"<path d="M6 4l4 4-4 4"/>"#,
        "stop" => {
            r#"<rect x="4" y="4" width="8" height="8" rx="1" fill="currentColor" stroke="none"/>"#
        }
        "queue" => r#"<path d="M3 4h8M3 8h6M3 12h6M12 8v6M10 12l2 2 2-2"/>"#,
        "steer" => r#"<path d="M3 13V8a3 3 0 0 1 3-3h7M9 1l4 4-4 4"/>"#,
        // Main composer controls have individually balanced strokes at ICON_MD.
        "composer-paperclip" => {
            r#"<g stroke-width="1.25"><path d="M13.8 7.4 8 13.2a3.7 3.7 0 0 1-5.23-5.23l5.7-5.7a2.46 2.46 0 0 1 3.48 3.48l-5.7 5.7a1.22 1.22 0 0 1-1.73-1.73l5-5"/></g>"#
        }
        "composer-mic" => {
            r#"<g stroke-width="1.35"><rect x="5.6" y="1.6" width="4.8" height="8.1" rx="2.4"/><path d="M3.2 7.3a4.8 4.8 0 0 0 9.6 0M8 12.1v2.4"/></g>"#
        }
        "composer-send" => {
            r#"<g stroke-width="1.6"><path d="M8 14V2.25M2.75 7.5 8 2.25l5.25 5.25"/></g>"#
        }
        "arrow-up" => r#"<path d="M8 13V3M3.5 7.5 8 3l4.5 4.5"/>"#,
        "download" => {
            r#"<path d="M8 2.5v7m-3-3 3 3 3-3M2.5 10v2.5c0 .55.45 1 1 1h9c.55 0 1-.45 1-1V10"/>"#
        }
        "mic" => {
            r#"<rect x="6" y="1" width="4" height="9" rx="2"/><path d="M3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v3M6 15h4"/>"#
        }
        "mic-off" => {
            r#"<path d="m1 1 14 14M6 3a2 2 0 0 1 4 0v4M6 6v2a2 2 0 0 0 2 2M3.5 7.5a4.5 4.5 0 0 0 7 3.75M12.5 7.5l-.25 1.5M8 12v3M6 15h4"/>"#
        }
        "paperclip" => {
            r#"<path d="m5.5 8.5 4-4a2 2 0 0 1 2.8 2.8l-5.6 5.6a3.3 3.3 0 0 1-4.7-4.7l6-6"/><path d="m5 10 5.5-5.5"/>"#
        }
        "brain" => {
            r#"<path d="M8 3v10M8 4C6 1 3 2 3 5c-3 1-2 5 0 5 0 3 4 4 5 1M8 4c2-3 5-2 5 1 3 1 2 5 0 5 0 3-4 4-5 1"/>"#
        }
        "lock" => {
            r#"<rect x="3" y="7" width="10" height="7" rx="1"/><path d="M5 7V4a3 3 0 0 1 6 0v3"/>"#
        }
        "lock-open" => {
            r#"<rect x="3" y="7" width="10" height="7" rx="1"/><path d="M5 7V4a3 3 0 0 1 6 0"/>"#
        }
        "arrow-left" => r#"<path d="M13 8H3M7 4 3 8l4 4"/>"#,
        "external-link" => r#"<path d="M9 2h5v5M14 2 7 9M6 3H3v10h10v-3"/>"#,
        "session-link" => r#"<path d="M3 3v5.5a2 2 0 0 0 2 2h8M10 7.5l3 3-3 3"/>"#,
        "arrow-right" => r#"<path d="M3 8h10M9 4l4 4-4 4"/>"#,
        "panel-right" => {
            r#"<rect x="2" y="2.5" width="12" height="11" rx="1"/><path d="M10 2.5v11"/>"#
        }
        "message-circle" => {
            r#"<path d="M13.5 7.5a5.5 5.5 0 0 1-7.9 5l-3.1 1 1-3.1a5.5 5.5 0 1 1 10-2.9Z"/>"#
        }
        // Chevron pointing into a vertical bar — "collapse panel to the right".
        "sidebar-collapse" => {
            r#"<rect x="2" y="2.5" width="12" height="11" rx="1"/><path d="M6 2.5v11M10 6l-2 2 2 2"/>"#
        }
        "sidebar-expand" => {
            r#"<rect x="2" y="2.5" width="12" height="11" rx="1"/><path d="M6 2.5v11M9 6l2 2-2 2"/>"#
        }
        "add-project" => r#"<path d="M2 4.5h4l1.2 1.5H14v7H2zM10 7.5v4M8 9.5h4"/>"#,
        "add-terminal" => {
            r#"<rect x="1.5" y="3" width="13" height="10" rx="1.5"/><path d="M4 6.5l2 2-2 2M10 7v4M8 9h4"/>"#
        }
        "collapse-right" => r#"<path d="M6 4l4 4-4 4"/><path d="M13 3v10"/>"#,
        // Two stacked open chevrons + label hatches — "everything is open".
        "expand-all" => {
            r#"<path d="M3 4l2 2 2-2"/><path d="M3 10l2 2 2-2"/><path d="M9 5h4M9 11h4"/>"#
        }
        // One open + one closed chevron + label hatches — "expand only the
        // ones that matter" (sessions-only, the middle cycle state).
        "expand-sessions" => {
            r#"<path d="M3 4l2 2 2-2"/><path d="M4 9l2 2-2 2"/><path d="M9 5h4M9 11h4"/>"#
        }
        // Two stacked closed chevrons + label hatches — "everything is closed".
        "collapse-all" => {
            r#"<path d="M4 3l2 2-2 2"/><path d="M4 9l2 2-2 2"/><path d="M9 5h4M9 11h4"/>"#
        }
        // Three stacked full-width bars — "show the flat session list".
        // Deliberately unlike `expand-*` (which pair chevrons with hatches):
        // the rail's content-mode button must not read as a cycle button.
        "list" | "rail-sessions" => r#"<path d="M2.5 4h11M2.5 8h11M2.5 12h11"/>"#,
        // A trunk with two indented branch stubs — "show the project tree".
        "rail-tree" => {
            r#"<path d="M4 2.5v9.5"/><path d="M4 6h4M4 11h4"/><path d="M10.5 6h3M10.5 11h3"/>"#
        }
        "cog" => {
            r#"<circle cx="8" cy="8" r="2.75"/><path d="M13.081 5.895L13.368 6.800L14.914 6.905L14.914 9.095L13.368 9.200L13.081 10.105L12.644 10.947L13.663 12.114L12.114 13.663L10.947 12.644L10.105 13.081L9.200 13.368L9.095 14.914L6.905 14.914L6.800 13.368L5.895 13.081L5.053 12.644L3.886 13.663L2.337 12.114L3.356 10.947L2.919 10.105L2.632 9.200L1.086 9.095L1.086 6.905L2.632 6.800L2.919 5.895L3.356 5.053L2.337 3.886L3.886 2.337L5.053 3.356L5.895 2.919L6.800 2.632L6.905 1.086L9.095 1.086L9.200 2.632L10.105 2.919L10.947 3.356L12.114 2.337L13.663 3.886L12.644 5.053Z"/>"#
        }
        "star" => {
            r#"<path d="m8 1.5 1.9 4.1 4.6.6-3.4 3.1.9 4.5-4-2.2-4 2.2.9-4.5L1.5 6.2l4.6-.6z"/>"#
        }
        "star-filled" => {
            r#"<path fill="currentColor" stroke="none" d="m8 1.5 1.9 4.1 4.6.6-3.4 3.1.9 4.5-4-2.2-4 2.2.9-4.5L1.5 6.2l4.6-.6z"/>"#
        }
        "search" => r#"<circle cx="7" cy="7" r="4.5"/><path d="M10.4 10.4l3 3"/>"#,
        // Half-filled circle — light/dark theme toggle.
        "contrast" => {
            r#"<circle cx="8" cy="8" r="6"/><path d="M8 2a6 6 0 0 0 0 12z" fill="currentColor" stroke="none"/>"#
        }
        // Activity status glyphs.
        "question" => {
            r#"<path d="M5.8 6a2.2 2.2 0 1 1 3.2 2c-.8.5-1 .8-1 1.6"/><circle cx="8" cy="12.2" r="0.5" fill="currentColor" stroke="none"/>"#
        }
        "message-error" => r#"<path d="m8 1.5 5.5 3.2v6.6L8 14.5l-5.5-3.2V4.7zM6 6l4 4m0-4-4 4"/>"#,
        "message-warning" => {
            r#"<path d="m8 2 6 11H2zM8 6v3"/><circle cx="8" cy="11" r=".5" fill="currentColor" stroke="none"/>"#
        }
        "status-dot" => r#"<circle cx="8" cy="8" r="5" fill="currentColor" stroke="none"/>"#,
        "hexagon" => r#"<path d="m8 1.5 5.5 3.2v6.6L8 14.5l-5.5-3.2V4.7z"/>"#,
        "dot" => r#"<circle cx="8" cy="8" r="2" fill="currentColor" stroke="none"/>"#,
        "ring" => r#"<circle cx="8" cy="8" r="3.5"/>"#,
        // Task-list marks (see `crate::views::components::task_mark`): a
        // full-size empty ring for pending, and the same ring half filled for
        // an in-progress step waiting on the user. Done/halted/running reuse
        // `check`, `stop` and the spinner.
        "task-pending" => r#"<circle cx="8" cy="8" r="5.5"/>"#,
        "task-waiting" => {
            r#"<circle cx="8" cy="8" r="5.5"/><path d="M8 2.5a5.5 5.5 0 0 1 0 11z" fill="currentColor" stroke="none"/>"#
        }
        "terminal" | "term" => {
            r#"<rect x="1.5" y="3" width="13" height="10" rx="1.5"/><path d="M4.5 7l2 1.5-2 1.5M8 10h3.5"/>"#
        }
        "more" => {
            r#"<circle cx="3.5" cy="8" r="1.2" fill="currentColor" stroke="none"/><circle cx="8" cy="8" r="1.2" fill="currentColor" stroke="none"/><circle cx="12.5" cy="8" r="1.2" fill="currentColor" stroke="none"/>"#
        }
        "split" => {
            r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1.2"/><path d="M8 2.5v11"/>"#
        }
        // The single-pane counterpart of `split` — same rect outline, text
        // lines instead of the centre divider, so the pair is deliberately
        // built on the same shape and reads as one set.
        "unified" => {
            r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1.2"/><path d="M4.5 6h7M4.5 8h7M4.5 10h7"/>"#
        }
        "zen" => r#"<path d="M5 2.5H2.5V5M11 2.5h2.5V5M5 13.5H2.5V11M11 13.5h2.5V11"/>"#,
        "grid" => {
            // Four outline tiles share the catalog stroke weight.
            r#"<g><rect x="2" y="2" width="5" height="5" rx="1"/><rect x="9" y="2" width="5" height="5" rx="1"/><rect x="2" y="9" width="5" height="5" rx="1"/><rect x="9" y="9" width="5" height="5" rx="1"/></g>"#
        }
        // Circular arrow — restart / relaunch.
        "restart" => r#"<path d="M13 8a5 5 0 1 1-1.7-3.75M13 2.5V5h-2.5"/>"#,
        // Counter-clockwise arrow with a corner tick — "restore" (un-archive).
        // Distinct from `restart`, which spins the other way and reads as
        // "relaunch this session".
        "restore" => r#"<path d="M3.2 8a4.8 4.8 0 1 0 1.5-3.5"/><path d="M2.6 2.6v3.1h3.1"/>"#,
        "archive" => {
            r#"<rect x="2" y="2.5" width="12" height="3" rx=".6"/><path d="M3 5.5v7a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1v-7M6 8.5h4"/>"#
        }
        "edit" => r#"<path d="M11.5 2.5l2 2L6 12l-2.5.5L4 10z"/>"#,
        // I-beam text cursor — "rename" (distinct from the "edit" pencil).
        "rename" => r#"<path d="M5 3h6M8 3v10M5 13h6"/>"#,
        // Two overlapping sheets — "duplicate".
        "duplicate" => {
            r#"<rect x="3" y="5.5" width="8" height="8" rx="1"/><path d="M6 5.5V3.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-2"/>"#
        }
        "trash" => {
            r#"<path d="M3 4.5h10M6 4.5V3a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1v1.5M4.5 4.5l.5 8a1 1 0 0 0 1 .9h4a1 1 0 0 0 1-.9l.5-8"/>"#
        }
        // Claude wordmark glyph (Anthropic). Source: Bootstrap Icons.
        "claude" => {
            r#"<path fill="currentColor" stroke="none" d="m3.127 10.604 3.135-1.76.053-.153-.053-.085H6.11l-.525-.032-1.791-.048-1.554-.065-1.505-.08-.38-.081L0 7.832l.036-.234.32-.214.455.04 1.009.069 1.513.105 1.097.064 1.626.17h.259l.036-.105-.089-.065-.068-.064-1.566-1.062-1.695-1.121-.887-.646-.48-.327-.243-.306-.104-.67.435-.48.585.04.15.04.593.456 1.267.981 1.654 1.218.242.202.097-.068.012-.049-.109-.181-.9-1.626-.96-1.655-.428-.686-.113-.411a2 2 0 0 1-.068-.484l.496-.674L4.446 0l.662.089.279.242.411.94.666 1.48 1.033 2.014.302.597.162.553.06.17h.105v-.097l.085-1.134.157-1.392.154-1.792.052-.504.25-.605.497-.327.387.186.319.456-.045.294-.19 1.23-.37 1.93-.243 1.29h.142l.161-.16.654-.868 1.097-1.372.484-.545.565-.601.363-.287h.686l.505.751-.226.775-.707.895-.585.759-.839 1.13-.524.904.048.072.125-.012 1.897-.403 1.024-.186 1.223-.21.553.258.06.263-.218.536-1.307.323-1.533.307-2.284.54-.028.02.032.04 1.029.098.44.024h1.077l2.005.15.525.346.315.424-.053.323-.807.411-3.631-.863-.872-.218h-.12v.073l.726.71 1.331 1.202 1.667 1.55.084.383-.214.302-.226-.032-1.464-1.101-.565-.497-1.28-1.077h-.084v.113l.295.432 1.557 2.34.08.718-.112.234-.404.141-.444-.08-.911-1.28-.94-1.44-.759-1.291-.093.053-.448 4.821-.21.246-.484.186-.403-.307-.214-.496.214-.98.258-1.28.21-1.016.19-1.263.112-.42-.008-.028-.092.012-.953 1.307-1.448 1.957-1.146 1.227-.274.109-.477-.247.045-.44.266-.39 1.586-2.018.956-1.25.617-.723-.004-.105h-.036l-4.212 2.736-.75.096-.324-.302.04-.496.154-.162 1.267-.871z"/>"#
        }
        // OpenAI knot mark (used as the Codex icon). Source: Bootstrap Icons.
        "codex" => {
            r#"<path fill="currentColor" stroke="none" d="M14.949 6.547a3.94 3.94 0 0 0-.348-3.273 4.11 4.11 0 0 0-4.4-1.934A4.1 4.1 0 0 0 8.423.2 4.15 4.15 0 0 0 6.305.086a4.1 4.1 0 0 0-1.891.948 4.04 4.04 0 0 0-1.158 1.753 4.1 4.1 0 0 0-1.563.679A4 4 0 0 0 .554 4.72a3.99 3.99 0 0 0 .502 4.731 3.94 3.94 0 0 0 .346 3.274 4.11 4.11 0 0 0 4.402 1.933c.382.425.852.764 1.377.995.526.231 1.095.35 1.67.346 1.78.002 3.358-1.132 3.901-2.804a4.1 4.1 0 0 0 1.563-.68 4 4 0 0 0 1.14-1.253 3.99 3.99 0 0 0-.506-4.716m-6.097 8.406a3.05 3.05 0 0 1-1.945-.694l.096-.054 3.23-1.838a.53.53 0 0 0 .265-.455v-4.49l1.366.778q.02.011.025.035v3.722c-.003 1.653-1.361 2.992-3.037 2.996m-6.53-2.75a2.95 2.95 0 0 1-.36-2.01l.095.057L5.29 12.09a.53.53 0 0 0 .527 0l3.949-2.246v1.555a.05.05 0 0 1-.022.041L6.473 13.3c-1.454.826-3.311.335-4.15-1.098m-.85-6.94A3.02 3.02 0 0 1 3.07 3.949v3.785a.51.51 0 0 0 .262.451l3.93 2.237-1.366.779a.05.05 0 0 1-.048 0L2.585 9.342a2.98 2.98 0 0 1-1.113-4.094zm11.216 2.571L8.747 5.576l1.362-.776a.05.05 0 0 1 .048 0l3.265 1.86a3 3 0 0 1 1.173 1.207 2.96 2.96 0 0 1-.27 3.2 3.05 3.05 0 0 1-1.36.997V8.279a.52.52 0 0 0-.276-.445m1.36-2.015-.097-.057-3.226-1.855a.53.53 0 0 0-.53 0L6.249 6.153V4.598a.04.04 0 0 1 .019-.04L9.533 2.7a3.07 3.07 0 0 1 3.257.139c.474.325.843.778 1.066 1.303.223.526.289 1.103.191 1.664zM5.503 8.575 4.139 7.8a.05.05 0 0 1-.026-.037V4.049c0-.57.166-1.127.476-1.607s.752-.864 1.275-1.105a3.08 3.08 0 0 1 3.234.41l-.096.054-3.23 1.838a.53.53 0 0 0-.265.455zm.742-1.577 1.758-1 1.762 1v2l-1.755 1-1.762-1z"/>"#
        }
        // OpenCode favicon shape — outer terminal frame with an inset block.
        // Source: opencode.ai/favicon.svg, scaled from 512 → 16.
        "opencode" => {
            r#"<rect x="4" y="3" width="8" height="10" rx="0.5"/><rect x="6" y="5" width="4" height="6" fill="currentColor" stroke="none"/>"#
        }
        // Git branch — two nodes on a trunk plus a branch node.
        "git-branch" => {
            r#"<circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="3.5" r="1.5"/><path d="M11.5 5v1.5a3 3 0 0 1-3 3H4.5M4.5 5v6"/>"#
        }
        // Pull request — separate head/base trunks with an incoming branch.
        "git-pull-request" => {
            r#"<circle cx="4" cy="3" r="1.5"/><circle cx="4" cy="13" r="1.5"/><circle cx="12" cy="13" r="1.5"/><path d="M4 4.5v7M8 3h1a3 3 0 0 1 3 3v5.5M8 3l2-2M8 3l2 2"/>"#
        }
        // Generic git commit — a node on a horizontal line.
        "git" => r#"<circle cx="8" cy="8" r="2.5"/><path d="M1.5 8h4M10.5 8h4"/>"#,
        // Outgoing commits — upload to the upstream bar.
        "git-push" => r#"<path d="M8 13V5M4.5 8.5 8 5l3.5 3.5M3 2.5h10"/>"#,
        // Separate layers retain the upstream bar while the busy arrow rises.
        "git-push-bar" => r#"<path d="M3 2.5h10"/>"#,
        "git-push-arrow" => r#"<path d="M8 13V5M4.5 8.5 8 5l3.5 3.5"/>"#,
        // Publish a new remote branch — cloud upload.
        "git-publish" => {
            r#"<path d="M4.5 11.5H4a2.5 2.5 0 0 1-.2-5A4.25 4.25 0 0 1 12 5.4a3 3 0 0 1 .5 6.1H12M8 14V8m-2.5 2.5L8 8l2.5 2.5"/>"#
        }
        // Git branch with a slash through it — git disabled.
        "no-git" => {
            r#"<circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="3.5" r="1.5"/><path d="M11.5 5v1.5a3 3 0 0 1-3 3H4.5M4.5 5v6"/><path d="M2.5 13.5l11-11"/>"#
        }
        "gallery" => {
            r#"<path d="M5 1.5h6M3.5 4h9"/><rect x="2" y="6.5" width="12" height="8" rx="1.5"/>"#
        }
        "file" => r#"<path d="M4 1.5h5l3 3V14.5H4zM9 1.5v3h3"/>"#,
        // Simple folder outline.
        "folder" => {
            r#"<path d="M2 4.5a1 1 0 0 1 1-1h3l1.2 1.5H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z"/>"#
        }
        // Open folder outline.
        "folder-open" => {
            r#"<path d="M2 12V4.5a1 1 0 0 1 1-1h3l1.2 1.5H12a1 1 0 0 1 1 1V7"/><path d="M2 12l1.7-4.2a1 1 0 0 1 .93-.63h9.1a.6.6 0 0 1 .56.82L14 12a1 1 0 0 1-.93.63H3a1 1 0 0 1-1-.63z"/>"#
        }
        // ⌘ command / place-of-interest mark — macOS shortcut modifier.
        // Source: Bootstrap Icons (16×16 grid, fill-based like claude/codex).
        "enter" => r#"<path d="M13 3v5H3m4-4L3 8l4 4"/>"#,
        "control" => r#"<path d="m3.5 10 4.5-4.5 4.5 4.5"/>"#,
        "shift" => r#"<path d="m3 7 5-5 5 5h-3v6H6V7z"/>"#,
        "command" => {
            r#"<path fill="currentColor" stroke="none" d="M3.5 2A1.5 1.5 0 0 1 5 3.5V5H3.5a1.5 1.5 0 1 1 0-3M6 5V3.5A2.5 2.5 0 1 0 3.5 6H5v4H3.5A2.5 2.5 0 1 0 6 12.5V11h4v1.5a2.5 2.5 0 1 0 2.5-2.5H11V6h1.5A2.5 2.5 0 1 0 10 3.5V5zm4 1v4H6V6zm1-1V3.5A1.5 1.5 0 1 1 12.5 5zm0 6h1.5a1.5 1.5 0 1 1-1.5 1.5zm-6 0v1.5A1.5 1.5 0 1 1 3.5 11zM5 5H3.5A1.5 1.5 0 0 1 5 3.5z"/>"#
        }
        // Four-point sparkle — initialize / new.
        "sparkle" => {
            r#"<path d="M8 2.5c.6 2.6 1.9 3.9 4.5 4.5C9.9 7.6 8.6 8.9 8 11.5 7.4 8.9 6.1 7.6 3.5 7 6.1 6.4 7.4 5.1 8 2.5z"/>"#
        }
        _ => "",
    };
    wrap_svg(inner)
}
