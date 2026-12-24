//! Bundled, offline examples for the connected-computers release. The carousel
//! owns navigation, copy and dismissal even when a system webview is unavailable.
use super::ReleaseCarousel;
use crate::{
    platform::inline_html::{LoadStatus, NativeDocument},
    theme as c,
    views::{inline_html, rpx, tokens::*},
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use gpui::{div, prelude::*, App, Context, Window};
use grove_core::release_highlights::ReleaseHighlights;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

pub(super) const COMPACT_WIDTH: f32 = 412.;
pub(super) const STACKED_WIDTH: f32 = 296.;
pub(super) const COMPACT_STEP_WIDTH: f32 = 20.;
const SLIDES: [&str; 7] = [
    "background-sessions",
    "pair-computers",
    "session-location",
    "browser-access",
    "session-pane",
    "inline-replies",
    "artifact-feedback",
];

pub(super) fn matches(release: &ReleaseHighlights) -> bool {
    release.slides.iter().all(|s| s.media.is_none())
        && release.slides.iter().map(|s| s.id.as_str()).eq(SLIDES)
}

fn document(reduced: bool) -> String {
    let template = include_str!("tour/examples.html")
        .replace("[[DESK]]", include_str!("tour/desk.svg"))
        .replace(
            "[[LAPTOP]]",
            include_str!("../../../assets/computers/laptop.svg"),
        )
        .replace(
            "[[DESKTOP]]",
            include_str!("../../../assets/computers/desktop.svg"),
        )
        .replace(
            "[[LOGO]]",
            &format!(
                "data:image/png;base64,{}",
                STANDARD.encode(include_bytes!("../../../assets/icon/32x32.png"))
            ),
        );
    let mut examples = String::new();
    for (i, part) in template.split("[[i:").enumerate() {
        if i == 0 {
            examples.push_str(part);
        } else if let Some((icon, tail)) = part.split_once("]]") {
            examples.push_str(&crate::icon_catalog::svg_for(icon).replacen(
                "<svg ",
                &format!(r#"<svg class="g-ic g-i-{icon}" aria-hidden="true" "#),
                1,
            ));
            examples.push_str(tail);
        }
    }
    // No manifest strings, filesystem paths or session data enter the document.
    inline_html::sandboxed(
        &format!(
            r#"<style>{}</style><body id="gt-main"><div id="gt-app"><div class="gt-media">{}{examples}</div></div><script>{}</script></body>"#,
            include_str!("tour/examples.css"),
            include_str!("tour/night.svg"),
            include_str!("tour/examples.js")
        ),
        reduced,
    )
}

fn preferences(index: usize, scale: f32, reduced: bool) -> String {
    use std::fmt::Write as _;
    let mut css = String::new();
    for (name, color) in [
        ("surface", c::SURFACE_RAISED()),
        ("bg", c::BG()),
        ("rail", c::BG_RAIL()),
        ("fg", c::FG()),
        ("dim", c::FG_DIM()),
        ("border", c::BORDER()),
        ("strong", c::BORDER_STRONG()),
        ("hover", c::BG_HOVER()),
        ("field", c::FIELD_FILL()),
        ("info", c::STATUS_INFO()),
        ("ok", c::STATUS_SUCCESS()),
        ("attention", c::STATUS_WARNING()),
        ("negative", c::STATUS_ERROR()),
        ("connection", c::MAGENTA()),
        ("brand", c::OPENAI_BRAND()),
        ("claude", c::CLAUDE_BRAND()),
        ("atlas", c::PROJECT_IDENTITY(0)),
        ("base", c::PROJECT_IDENTITY(1)),
    ] {
        let _ = write!(
            css,
            "--g-{name}:hsl({} {}% {}% / {});",
            color.h * 360.,
            color.s * 100.,
            color.l * 100.,
            color.a
        );
    }
    format!(
        "{};document.documentElement.style.cssText='{css}zoom:{scale}';window.showExample('{}')",
        inline_html::preference_script(reduced),
        SLIDES[index]
    )
}

pub(super) struct Tour {
    pub(super) native: Rc<NativeDocument>,
    pub(super) focus: gpui::FocusHandle,
    _poll: gpui::Task<()>,
    applied: String,
}

impl Tour {
    pub(super) fn new(window: &mut Window, cx: &mut Context<ReleaseCarousel>) -> Option<Self> {
        let native = Rc::new(NativeDocument::new(&document(cx.reduce_motion()))?);
        native.prepare(window).ok()?;
        let started = Instant::now();
        let poll = cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            if !this
                .update_in(cx, |this, window, cx| {
                    let Some(tour) = &this.tour else { return false };
                    match tour.native.status() {
                        LoadStatus::Loading if started.elapsed() < Duration::from_secs(10) => {
                            return true
                        }
                        LoadStatus::Ready => {}
                        _ => {
                            tour.native.hide();
                            this.tour = None;
                            cx.notify();
                            return false;
                        }
                    }
                    if tour.applied.is_empty() {
                        cx.notify();
                    }
                    // Only the bundled examples can request movement inside this modal.
                    let Some(action) = tour.native.take_workflow_response() else {
                        return true;
                    };
                    NativeDocument::focus_host(window);
                    // A static illustration has no tab stop. Transfer focus before
                    // changing slides, otherwise the retiring example takes it away.
                    if matches!(action.as_str(), "next" | "back" | "pair") {
                        this.focus.focus(window, cx);
                    }
                    match action.as_str() {
                        "next" => this.next(window, cx),
                        "back" => this.back(cx),
                        "pair" => this.select(1, cx),
                        "close" => this.close(window, cx),
                        "next-focus" => this.cycle_focus(false, window, cx),
                        "previous-focus" => this.cycle_focus(true, window, cx),
                        _ => {}
                    }
                    true
                })
                .unwrap_or(false)
            {
                break;
            }
        });
        Some(Self {
            native,
            focus: cx.focus_handle().tab_index(0),
            _poll: poll,
            applied: String::new(),
        })
    }

    pub(super) fn render(
        &mut self,
        index: usize,
        scale: f32,
        width: f32,
        available: f32,
        cx: &App,
    ) -> gpui::AnyElement {
        // Fit the illustration inside the panel border even at maximum UI zoom.
        // Native captions and controls retain the user's full text size.
        let example_scale = scale.min((width * scale - 2.).max(1.) / MIN_MEDIA_WIDTH);
        let height = media_height(width, available) * example_scale / scale;
        let mut media = div()
            .id("highlights-media")
            .debug_selector(|| "highlights-media".into())
            .w_full()
            .h(rpx(height))
            .flex_shrink_0()
            .overflow_hidden()
            .bg(c::SURFACE_RAISED());
        if self.native.status() == LoadStatus::Ready {
            let interactive = !matches!(SLIDES[index], "background-sessions" | "browser-access");
            media = media
                .track_focus(&self.focus.clone().tab_stop(interactive))
                .aria_label(if interactive {
                    "Interactive example"
                } else {
                    "Illustration"
                });
            let script = preferences(index, example_scale, cx.reduce_motion());
            if self.applied != script {
                self.native.report_theme(&script, true);
                self.applied = script;
            }
            let native = self.native.clone();
            media = media.child(
                gpui::canvas(
                    |bounds, window, _| bounds.intersect(&window.content_mask().bounds),
                    move |bounds, clip, window, _| {
                        if clip.is_empty() {
                            native.hide();
                        } else {
                            native.show(bounds, clip, window);
                        }
                    },
                )
                .size_full(),
            );
        } else {
            media = media
                .flex()
                .items_center()
                .justify_center()
                .text_size(rpx(TEXT_BODY))
                .text_color(c::FG_DIM())
                .child("Loading example…");
        }
        media.into_any_element()
    }
}

impl Drop for Tour {
    fn drop(&mut self) {
        self.native.hide();
    }
}

const MEDIA_HEIGHT: f32 = 359.;
const SHORT_MEDIA_HEIGHT: f32 = 332.;
const MIN_MEDIA_WIDTH: f32 = 294.;
const MIN_MEDIA_HEIGHT: f32 = 300.;
const CAPTION_MIN_HEIGHT: f32 = 107.;
const CAPTION_LINE: f32 = 20.;

fn media_height(width: f32, available: f32) -> f32 {
    let ideal = if width < 550. {
        MIN_MEDIA_HEIGHT
    } else if available <= 784. {
        SHORT_MEDIA_HEIGHT
    } else {
        MEDIA_HEIGHT
    };
    (available - CAPTION_MIN_HEIGHT - 2. * CONTROL_H - 2. * SPACE_3XL)
        .clamp(MIN_MEDIA_HEIGHT, ideal)
}

/// One shared grid cell lets the longest wrapped caption size every slide.
/// Hidden siblings take part in layout only. No assumed line counts or font metrics.
pub(super) fn captions(release: &ReleaseHighlights, selected: usize, compact: bool) -> gpui::Div {
    div()
        .debug_selector(|| "highlights-copy".into())
        .grid()
        .grid_cols(1)
        .flex_shrink_0()
        .min_h(rpx(CAPTION_MIN_HEIGHT))
        .p(rpx(if compact { SPACE_2XL } else { SPACE_3XL }))
        .children(release.slides.iter().enumerate().map(|(index, slide)| {
            div()
                .col_start(1)
                .row_start(1)
                .min_w_0()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_SM))
                .when(index != selected, gpui::Styled::invisible)
                .child(
                    div()
                        .text_size(rpx(TEXT_DISPLAY))
                        .line_height(rpx(TEXT_DISPLAY + SPACE_MD))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(slide.title.clone()),
                )
                .child(
                    div()
                        .text_size(rpx(TEXT_BODY))
                        .text_color(c::FG_DIM())
                        .line_height(rpx(CAPTION_LINE))
                        .child(description(slide)),
                )
        }))
}

fn description(slide: &grove_core::release_highlights::HighlightSlide) -> gpui::StyledText {
    let labels: &[&str] = match slide.id.as_str() {
        "pair-computers" => &[
            "Settings → Computers",
            "Share this computer",
            "Connect to a computer",
        ],
        "session-location" => &["Full access", "Across worktrees"],
        "browser-access" => &["Settings → Web access → Open in browser"],
        "session-pane" => &["Session", "Changes", "Artifacts", "Files", "Side chat"],
        "inline-replies" => &["Reply", "Add reply"],
        "artifact-feedback" => &["Comment", "Review feedback", "Send to session"],
        _ => &[],
    };
    let highlights = labels.iter().filter_map(|label| {
        let start = slide.description.find(label)?;
        Some((
            start..start + label.len(),
            gpui::HighlightStyle {
                color: Some(c::FG()),
                font_weight: Some(gpui::FontWeight::MEDIUM),
                ..Default::default()
            },
        ))
    });
    gpui::StyledText::new(slide.description.clone()).with_highlights(highlights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_tour_examples_follow_release_order_and_are_self_contained() {
        let manifest = super::super::manifest().unwrap();
        let release = manifest.release("1.3.0").unwrap();
        assert!(matches(release));
        let mut seen = vec!["1.1.0".to_owned(), "1.2.4-dev".to_owned()];
        assert!(release.should_auto_open(&release.version, &seen));
        release.mark_seen(&mut seen);
        assert!(!release.should_auto_open(&release.version, &seen));
        let source = document(true);
        let scenes: Vec<_> = source
            .split("data-slide=\"")
            .skip(1)
            .map(|s| s.split_once('"').unwrap().0)
            .collect();
        assert_eq!(scenes, SLIDES);
        assert!(!source.contains("[[i:"));
        assert!(!source.contains("[[LOGO]]"));
        assert!(!source.contains("src=\"http"));
        assert!(source.contains("connect-src 'none'"));
        let mut changed = release.clone();
        changed.slides.swap(0, 1);
        assert!(!matches(&changed));
    }
    #[gpui::test]
    fn tour_keeps_navigation_stable_across_scenes_and_releases_media(
        cx: &mut gpui::TestAppContext,
    ) {
        use std::cell::Cell;
        cx.update(gpui_component::init);
        let release = super::super::manifest()
            .unwrap()
            .release("1.3.0")
            .unwrap()
            .clone();
        let visible = Rc::new(Cell::new(false));
        let probe = visible.clone();
        let (carousel, cx) = cx.add_window_view(move |window, cx| {
            let mut carousel = ReleaseCarousel::new(release, window, cx);
            carousel.tour = Some(Tour {
                native: Rc::new(NativeDocument::with_visibility_probe(probe)),
                focus: cx.focus_handle().tab_index(0),
                _poll: gpui::Task::ready(()),
                applied: String::new(),
            });
            carousel
        });
        for (width, height) in [(1220., 860.), (320., 640.), (248., 460.)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
            let mut first = None;
            for index in 0..SLIDES.len() {
                cx.update(|window, cx| {
                    carousel.update(cx, |this, cx| this.select(index, cx));
                    let _ = window.draw(cx);
                });
                cx.run_until_parked();
                cx.update(|window, cx| {
                    let _ = window.draw(cx);
                });
                let panel = cx.debug_bounds("release-highlights").unwrap();
                let footer = cx.debug_bounds("highlights-footer").unwrap();
                let media = cx.debug_bounds("highlights-media").unwrap();
                let copy = cx.debug_bounds("highlights-copy").unwrap();
                assert!(visible.get());
                let content = cx.debug_bounds("highlights-content").unwrap();
                assert!(media.bottom() <= copy.top() && content.bottom() <= footer.top());
                if height >= 640. {
                    assert!(copy.bottom() <= footer.top());
                }
                assert!(panel.bottom() <= gpui::px(height));
                assert!(footer.bottom() <= panel.bottom() && panel.right() <= gpui::px(width));
                assert_eq!(
                    *first.get_or_insert(footer.top()),
                    footer.top(),
                    "{width}, scene {index}"
                );
            }
        }
        cx.simulate_keystrokes("escape");
        assert!(!visible.get());
    }
}
