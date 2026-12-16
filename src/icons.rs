//! The in-memory SVG icon sprite (spec §6), served to gpui through
//! [`crate::assets::Assets`] and tinted with `text_color`.
//!
//! Pulled forward from Plan 06 by carried amendment 4: the sidebar's chevrons,
//! git glyph, plus button, `main` tag, hover-action icons and the 12-frame
//! spinner are Appendix A sidebar content, so they cannot wait.
//!
//! `svg_for` is `src/gui/icons.rs:88-198` ported verbatim — a pure
//! `&str -> String`, so the two front ends draw the same shapes. Nothing is
//! shipped as a file: [`Assets::load`](crate::assets::Assets) answers
//! `icons/<name>.svg` and `icons/spinner-<frame>.svg` straight out of this
//! table. The color is **not** baked into the SVG text (`stroke="currentColor"`
//! / `fill="currentColor"`), so one path serves every tint. [`icon`] resolves
//! Claude and Codex brand colors centrally, including compact status variants.
//!
//! **Verified at ZED_REV `1a246ef`:** `Svg` has no `color` method; it paints
//! with `style.text.color` (`crates/gpui/src/elements/svg.rs:110`), so the tint
//! is `Styled::text_color`.

// File-level by design: this module is a sprite sheet. Every glyph in the set
// is declared whether or not a screen currently draws it, so an unused entry is
// the point rather than a defect.
#![allow(dead_code)]

use crate::icon_catalog::{svg_for, wrap_svg};
use crate::views::rpx;
use gpui::{svg, Hsla, InteractiveElement as _, SharedString, Styled as _, Svg};

use crate::entities::animation_clock::{spinner_frame, SPINNER_FRAMES};

/// A square icon by sprite name. Provider marks retain their brand colors;
/// all other glyphs use the caller’s semantic tint.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    let provider = matches!(
        name.strip_prefix("compact-status-").unwrap_or(name),
        "claude" | "codex"
    );
    let neutral = !provider && (color == crate::theme::FG_DIM() || color == crate::theme::FG());
    let color = match name.strip_prefix("compact-status-").unwrap_or(name) {
        "claude" => crate::theme::CLAUDE_BRAND(),
        "codex" => crate::theme::OPENAI_BRAND(),
        _ => color,
    };
    let glyph = svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(rpx(size))
        .text_color(color);
    if neutral {
        glyph.group_hover("neutral-control", |style| {
            style.text_color(crate::theme::FG())
        })
    } else {
        glyph
    }
}

/// Action glyphs follow their button's foreground through hover and focus.
pub fn action_icon(name: &str, size: f32) -> impl gpui::IntoElement {
    ActionIcon {
        name: name.to_owned().into(),
        size,
    }
}

#[derive(gpui::IntoElement)]
struct ActionIcon {
    name: SharedString,
    size: f32,
}

impl gpui::RenderOnce for ActionIcon {
    fn render(self, window: &mut gpui::Window, _: &mut gpui::App) -> impl gpui::IntoElement {
        // SVG paint needs an explicit tint; resolve the owning button's current
        // foreground here rather than choosing a second independent icon color.
        icon(&self.name, self.size, window.text_style().color)
    }
}

/// The rotating Working/loading arc. `tick` is the animation clock; the arc
/// advances one of [`SPINNER_FRAMES`] fixed steps every 3 ticks — parity with
/// `src/gui/icons.rs:136-138`.
pub fn spinner(size: f32, color: Hsla, tick: u64) -> Svg {
    let frame = spinner_frame(tick);
    svg()
        .path(SharedString::from(format!("icons/spinner-{frame}.svg")))
        .size(rpx(size))
        .text_color(color)
}

pub const SUCCESS_DRAW_FRAMES: usize = 24;

/// The SVG text for `path`, or `None` when `path` is not an icon path.
pub fn svg_for_path(path: &str) -> Option<String> {
    let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    if let Some(frame) = name.strip_prefix("status-success-draw-") {
        let frame: usize = frame.parse().ok()?;
        if frame > SUCCESS_DRAW_FRAMES {
            return None;
        }
        // Catalog check follows (5,8) -> (7,10) -> (11,6), at constant path speed.
        let distance = frame as f32 / SUCCESS_DRAW_FRAMES as f32 * 3.;
        let check = if distance <= 1. {
            format!("M5 8L{} {}", 5. + 2. * distance, 8. + 2. * distance)
        } else {
            format!(
                "M5 8L7 10L{} {}",
                7. + 2. * (distance - 1.),
                10. - 2. * (distance - 1.)
            )
        };
        return Some(wrap_svg(&format!(
            r#"<circle cx="8" cy="8" r="6"/><path d="{check}"/>"#
        )));
    }
    if let Some(frame) = name.strip_prefix("spinner-") {
        let frame: u64 = frame.parse().ok()?;
        if frame >= SPINNER_FRAMES {
            return None;
        }
        // Open ~270 degree arc, gapped at the top-left, so the rotation is
        // visible (`src/gui/icons.rs:125-129`).
        let deg = frame * (360 / SPINNER_FRAMES);
        return Some(wrap_svg(&format!(
            r#"<path d="M8 2a6 6 0 1 1-4.24 1.76" transform="rotate({deg} 8 8)"/>"#
        )));
    }
    if let Some(glyph) = name.strip_prefix("compact-status-") {
        // Variant A's 12px clearance circle is centered at (14,14) in the
        // centered 16px agent. Removing its pixels preserves the real surface
        // underneath, including translucent rails and keyboard/hover fills.
        let source = svg_for(glyph);
        let (root, body) = source.split_once('>')?;
        let body = body.strip_suffix("</svg>")?;
        return Some(format!(
            r#"{root}><defs><mask id="compact-status-clearance" maskUnits="userSpaceOnUse" x="-16" y="-16" width="48" height="48"><rect x="-16" y="-16" width="48" height="48" fill="white" stroke="none"/><circle cx="14" cy="14" r="6" fill="black" stroke="none"/></mask></defs><g mask="url(#compact-status-clearance)">{body}</g></svg>"#
        ));
    }
    Some(svg_for(name))
}

#[cfg(test)]
mod tests {
    #[test]
    fn success_draw_frames_preserve_ring_and_finish_at_catalog_endpoint() {
        for frame in 0..=super::SUCCESS_DRAW_FRAMES {
            let svg =
                super::svg_for_path(&format!("icons/status-success-draw-{frame}.svg")).unwrap();
            assert!(svg.contains(r#"<circle cx="8" cy="8" r="6"/>"#));
            assert!(svg.contains("M5 8"));
        }
        let last = super::svg_for_path(&format!(
            "icons/status-success-draw-{}.svg",
            super::SUCCESS_DRAW_FRAMES
        ))
        .unwrap();
        assert!(last.contains("M5 8L7 10L11 6"));
        assert!(super::svg_for_path("icons/status-success-draw-25.svg").is_none());
        assert!(super::svg_for_path("icons/status-success-draw-invalid.svg").is_none());
    }

    use super::*;

    #[test]
    fn every_sidebar_glyph_has_a_shape() {
        // The names the sidebar rows and header actually ask for.
        for name in [
            "plus",
            "copy",
            "sidebar-collapse",
            "sidebar-expand",
            "add-project",
            "workspaces",
            "across-worktrees",
            "add-terminal",
            "chev-down",
            "chev-up",
            "chev-right",
            "collapse-all",
            "expand-all",
            "expand-sessions",
            "rail-sessions",
            "list",
            "rail-tree",
            "git",
            "git-pull-request",
            "no-git",
            "play",
            "send",
            "term",
            "terminal",
            "more",
            "trash",
            "window-maximize",
            "window-restore",
            "close",
            "check",
            "dot",
            "status-dot",
            "status-info",
            "status-idle",
            "status-success",
            "status-working",
            "status-attention",
            "status-approval",
            "status-answer",
            "status-limited",
            "status-disconnected",
            "status-warning",
            "status-failed",
            "status-canceled",
            "status-stopped",
            "status-unknown",
            "hexagon",
            "ring",
            "task-pending",
            "task-waiting",
            "stop",
            "question",
            "restart",
            "refresh",
            "eye",
            "diff",
            "tool",
        ] {
            let svg = svg_for(name);
            assert!(svg.starts_with("<svg"), "{name} is not an svg");
            assert!(
                svg.len() > wrap_svg("").len(),
                "{name} has an empty sprite body"
            );
        }
    }

    #[test]
    fn an_unknown_name_degrades_to_an_empty_svg_rather_than_a_panic() {
        assert_eq!(svg_for("no-such-icon"), wrap_svg(""));
    }

    #[test]
    fn asset_paths_resolve_only_under_the_icons_prefix() {
        assert!(svg_for_path("icons/plus.svg").is_some());
        assert!(svg_for_path("fonts/JetBrainsMono-Regular.ttf").is_none());
        assert!(svg_for_path("icons/plus").is_none());
        assert!(svg_for_path("plus.svg").is_none());
    }

    #[test]
    fn compact_status_clearance_removes_only_the_lower_right_circle() {
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(crate::assets::Assets));
        for glyph in ["codex", "claude", "opencode", "terminal"] {
            let masked = svg_for_path(&format!("icons/compact-status-{glyph}.svg")).unwrap();
            let source = svg_for(glyph);
            let original = renderer
                .render_single_frame(source.as_bytes(), 8.0)
                .unwrap();
            let cleared = renderer
                .render_single_frame(masked.as_bytes(), 8.0)
                .unwrap();
            // resvg isolates masked groups in an offscreen layer, which can
            // change edge AA. A no-op mask provides an equivalent-layer control.
            let cutout = r#"<circle cx="14" cy="14" r="6" fill="black" stroke="none"/>"#;
            assert_eq!(
                masked.matches(cutout).count(),
                1,
                "{glyph}: expected one clearance circle"
            );
            let control_source = masked.replacen(cutout, "", 1);
            let control = renderer
                .render_single_frame(control_source.as_bytes(), 8.0)
                .unwrap();
            let width = original.size(0).width.0 as usize;
            let pixels_per_unit = width as f32 / 16.0;
            let original = original.as_bytes(0).unwrap();
            let cleared = cleared.as_bytes(0).unwrap();
            let control = control.as_bytes(0).unwrap();
            let mut removed = 0;
            let mut preserved = 0;
            let mut exterior_differences = 0;
            let mut exterior_max_delta = 0;
            let mut exterior_total_delta = 0u64;
            let mut original_exterior_alpha = 0u64;
            let mut cleared_exterior_alpha = 0u64;
            for (index, ((before, after), control)) in original
                .as_chunks::<4>()
                .0
                .iter()
                .zip(cleared.as_chunks::<4>().0)
                .zip(control.as_chunks::<4>().0)
                .enumerate()
            {
                let x = (index % width) as f32 / pixels_per_unit;
                let y = (index / width) as f32 / pixels_per_unit;
                let distance = ((x - 14.0).powi(2) + (y - 14.0).powi(2)).sqrt();
                if distance < 5.5 {
                    assert_eq!(after[3], 0, "{glyph}: clearance at ({x}, {y})");
                    removed += usize::from(before[3] > 0);
                } else if distance > 6.5 {
                    let delta = before[3].abs_diff(after[3]);
                    exterior_differences += usize::from(delta > 0);
                    exterior_max_delta = exterior_max_delta.max(delta);
                    exterior_total_delta += u64::from(delta);
                    assert_eq!(
                        control, after,
                        "{glyph}: clearance changed exterior at ({x}, {y})"
                    );
                    original_exterior_alpha += u64::from(before[3]);
                    cleared_exterior_alpha += u64::from(after[3]);
                    preserved += usize::from(after[3] > 0);
                }
            }
            eprintln!("{glyph}: exterior differing={exterior_differences}, max alpha delta={exterior_max_delta}, total alpha delta={exterior_total_delta}, retained alpha={cleared_exterior_alpha}/{original_exterior_alpha}");
            assert!(
                cleared_exterior_alpha * 100 >= original_exterior_alpha * 99,
                "{glyph}: at least 99% of exterior identity alpha must survive"
            );
            assert!(removed > 0, "{glyph}: mask must remove some glyph pixels");
            assert!(preserved > 0, "{glyph}: identity must remain visible");
        }
    }

    #[test]
    fn all_twelve_spinner_frames_resolve_and_differ() {
        let frames: Vec<String> = (0..SPINNER_FRAMES)
            .map(|f| {
                let Some(svg) = svg_for_path(&format!("icons/spinner-{f}.svg")) else {
                    unreachable!("frame {f} must resolve")
                };
                svg
            })
            .collect();
        assert_eq!(frames.len(), 12);
        // 360/12 = 30 degrees per step, so no two frames share a transform.
        for f in 1..frames.len() {
            assert_ne!(frames[0], frames[f]);
        }
        assert!(svg_for_path(&format!("icons/spinner-{SPINNER_FRAMES}.svg")).is_none());
        assert!(svg_for_path("icons/spinner-x.svg").is_none());
    }

    /// Parity with `src/gui/icons.rs:136-138`: one step every 3 ticks.
    #[test]
    fn the_spinner_advances_every_three_ticks() {
        assert_eq!(spinner_frame(0), spinner_frame(2));
        assert_ne!(spinner_frame(2), spinner_frame(3));
    }
}

/// Manual native catalog QA: actual Linux rendering without opening user sessions.
#[cfg(all(test, target_os = "linux"))]
mod native_qa {
    use super::*;
    use crate::views::tokens::{ICON_LG, ICON_SM, SPACE_3XL, SPACE_LG, SPACE_SM};
    use gpui::{div, prelude::*, AppContext, IntoElement};

    struct IconProbe;
    impl gpui::Render for IconProbe {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            let mut column = div()
                .flex()
                .flex_col()
                .p(rpx(SPACE_3XL))
                .gap(rpx(SPACE_LG))
                .size_full()
                .bg(crate::theme::BG())
                .text_color(crate::theme::FG())
                .font_family(crate::fonts::UI_FAMILY);
            for (glyph, label) in [
                ("tool", "External tool"),
                ("terminal", "Shell execution"),
                ("search", "Search"),
                ("file", "Read file"),
                ("edit", "Edit / review response"),
                ("check", "Approve & implement"),
                ("arrow-left", "Back to plan"),
                ("diff", "View diff"),
                ("cog", "Default agent setting"),
                ("lock", "Permissions"),
                ("eye", "Read only / plan mode"),
                ("refresh", "Refresh / retry"),
                ("restart", "Restart process"),
                ("restore", "Restore saved session"),
                ("reset", "Reset values"),
            ] {
                column = column.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .child(icon(glyph, ICON_SM, crate::theme::FG_DIM()))
                        .child(icon(glyph, ICON_LG, crate::theme::FG_DIM()))
                        .child(label),
                );
            }
            column
        }
    }

    #[test]
    #[ignore = "opens an isolated native X11 icon catalog window"]
    fn icon_catalog_linux_capture() {
        gpui_platform::application()
            .with_assets(crate::assets::Assets)
            .run(|cx| {
                gpui_component::init(cx);
                crate::fonts::register(cx).unwrap();
                let window = cx
                    .open_window(
                        gpui::WindowOptions {
                            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                                gpui::point(gpui::px(40.), gpui::px(40.)),
                                gpui::size(gpui::px(540.), gpui::px(650.)),
                            ))),
                            ..Default::default()
                        },
                        |window, cx| {
                            window.set_window_title("Grove icon catalog QA");
                            let probe = cx.new(|_| IconProbe);
                            cx.new(|cx| gpui_component::Root::new(probe, window, cx))
                        },
                    )
                    .unwrap();
                cx.activate(true);
                cx.spawn(async move |cx| {
                    for (theme, rem) in [
                        ("grove-dark", 16.),
                        ("grove-light", 16.),
                        ("grove-dark", 24.),
                    ] {
                        cx.update(|cx| {
                            grove_core::theme::set_by_name(theme);
                            crate::theme::sync_component_theme(cx);
                            gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem);
                        });
                        cx.update_window(window.into(), |_, window, _| {
                            window.set_rem_size(gpui::px(rem));
                            window.refresh();
                        })
                        .unwrap();
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(600))
                            .await;
                        let output = format!("/tmp/grove-icon-catalog-{theme}-{rem}.png");
                        assert!(std::process::Command::new("import")
                            .args(["-window", "Grove icon catalog QA", &output])
                            .status()
                            .unwrap()
                            .success());
                        eprintln!("Native icon capture: {output}");
                    }
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }
}

#[cfg(test)]
mod project_identity_tests {
    #[test]
    fn every_project_symbol_has_catalog_artwork() {
        let mut names = std::collections::HashSet::new();
        for &(glyph, label) in grove_core::storage::identity::SYMBOLS {
            assert_ne!(label, "");
            assert!(names.insert(glyph));
            let artwork = super::svg_for(glyph);
            assert!(artwork.contains("<g transform="), "{glyph}");
            assert!(
                artwork.contains("<path") || artwork.contains("<circle"),
                "{glyph}"
            );
        }
    }
}
