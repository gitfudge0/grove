//! Release-authored, opt-in highlights. Replays never alter first-run bookkeeping.
mod tour;

use super::status::{self, StatusKind};
use super::{rpx, tokens::*};
use crate::{assets::Assets, theme as c};
use gpui::{
    div, img, prelude::*, App, Context, EventEmitter, FocusHandle, FontWeight, MouseButton,
    StyledImage, Window,
};
use grove_core::release_highlights::{Manifest, MediaKind, ReleaseHighlights};

pub fn manifest() -> Option<Manifest> {
    let asset = Assets::get("highlights/manifest.json")?;
    Manifest::parse(&asset.data).ok()
}

pub fn selected(debug: bool) -> Option<ReleaseHighlights> {
    let debug = debug && cfg!(debug_assertions);
    let manifest = manifest()?;
    let version = if debug && cfg!(debug_assertions) {
        std::env::var("GROVE_HIGHLIGHTS_VERSION")
            .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into())
    } else {
        env!("CARGO_PKG_VERSION").into()
    };
    manifest
        .release(&version)
        .filter(|release| !release.slides.is_empty() && (debug || release.enabled))
        .cloned()
}

#[derive(Clone)]
pub struct Closed;

pub struct ReleaseCarousel {
    release: ReleaseHighlights,
    tour: Option<tour::Tour>,
    index: usize,
    playing: bool,
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    media_error: Option<String>,
    #[cfg(test)]
    image_source_override: Option<gpui::ImageSource>,
}
impl EventEmitter<Closed> for ReleaseCarousel {}

impl ReleaseCarousel {
    pub fn new(release: ReleaseHighlights, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let return_focus = window.focused(cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let tour = if tour::matches(&release) {
            tour::Tour::new(window, cx)
        } else {
            None
        };
        Self {
            tour,
            release,
            index: 0,
            playing: true,
            focus,
            return_focus,
            media_error: None,
            #[cfg(test)]
            image_source_override: None,
        }
    }
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tour = None;
        if let Some(focus) = self.return_focus.take() {
            focus.focus(window, cx);
        }
        cx.emit(Closed);
    }
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index + 1 == self.release.slides.len() {
            self.close(window, cx);
        } else {
            self.select(self.index + 1, cx);
        }
    }
    fn back(&mut self, cx: &mut Context<Self>) {
        self.select(self.index.saturating_sub(1), cx);
    }
    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.index = index;
        self.playing = true;
        self.media_error = None;
        cx.notify();
    }
    fn toggle_animation(&mut self, cx: &mut Context<Self>) {
        self.playing = !self.playing;
        cx.notify();
    }
    fn animation_enabled(&self, cx: &App) -> bool {
        self.playing && !cx.reduce_motion()
    }
    fn cycle_focus(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        for _ in 0..128 {
            if reverse {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            if self.focus.contains_focused(window, cx) {
                break;
            }
        }
        if !self.focus.contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        if let Some(tour) = &self.tour {
            if tour.focus.is_focused(window) {
                tour.native.focus();
                tour.native
                    .report_theme(&format!("window.focusExample({reverse})"), true);
            }
        }
    }
    fn key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Leave AppKit key equivalents to WebKit while a sample control owns focus.
        #[cfg(target_os = "macos")]
        if self
            .tour
            .as_ref()
            .is_some_and(|tour| tour.native.owns_focus())
        {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.close(window, cx),
            "right" => self.next(window, cx),
            "left" => self.back(cx),
            "tab" => self.cycle_focus(event.keystroke.modifiers.shift, window, cx),
            "enter" | "space" => return,
            _ => {
                cx.stop_propagation();
                return;
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }
    fn play_video(&mut self, cx: &mut Context<Self>) {
        let Some(slide) = self.release.slides.get(self.index) else {
            return;
        };
        let Some(media) = &slide.media else {
            return;
        };
        match materialize(&media.src) {
            Ok(path) => {
                #[cfg(target_os = "macos")]
                let result = std::process::Command::new("open").arg(&path).spawn();
                #[cfg(target_os = "windows")]
                let result = std::process::Command::new("explorer.exe")
                    .arg(&path)
                    .spawn();
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let result = std::process::Command::new("xdg-open").arg(&path).spawn();
                if let Err(error) = result {
                    self.media_error = Some(error.to_string());
                    cx.notify();
                }
            }
            Err(error) => {
                self.media_error = Some(error.to_string());
                cx.notify();
            }
        }
    }
}

/// Only embedded media can leave the application; manifest paths are never URLs.
fn materialize(src: &str) -> anyhow::Result<std::path::PathBuf> {
    let path = std::path::Path::new(src);
    anyhow::ensure!(
        src.starts_with("highlights/")
            && path
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_))),
        "Invalid media path"
    );
    let asset = Assets::get(src).ok_or_else(|| anyhow::anyhow!("Media unavailable"))?;
    let cache = grove_core::storage::config_dir()?
        .join("cache/release-highlights")
        .join(
            path.parent()
                .ok_or_else(|| anyhow::anyhow!("Missing media directory"))?,
        );
    fs_err::create_dir_all(&cache)?;
    let filename = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Missing media filename"))?;
    let destination = cache.join(filename);
    fs_err::write(&destination, &asset.data)?;
    Ok(destination)
}

fn button(
    id: &'static str,
    label: &'static str,
    window: &Window,
    cx: &App,
) -> gpui_component::button::Button {
    super::components::form_action(id, label, id == "highlights-next", window, cx).icon(
        gpui_component::Icon::default().path(match id {
            "highlights-next" => "icons/arrow-right.svg",
            "highlights-back" => "icons/arrow-left.svg",
            "highlights-video" | "highlights-gif" => "icons/play.svg",
            _ => "icons/close.svg",
        }),
    )
}
fn unavailable() -> gpui::AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(c::FG_DIM())
        .child("Preview unavailable. You can still explore this update.")
        .into_any_element()
}
impl gpui::Focusable for ReleaseCarousel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for ReleaseCarousel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(slide) = self.release.slides.get(self.index) else {
            return div().into_any_element();
        };
        let scale = f32::from(window.rem_size()) / crate::zoom::REM_BASE;
        let interactive = self.tour.is_some();
        let modal_width = if interactive || slide.media.is_some() {
            MODAL_W_XL
        } else {
            MODAL_W_LG
        };
        let width = modal_width
            .min((f32::from(window.viewport_size().width) / scale - SPACE_LG * 2.0).max(0.0));
        let height = (f32::from(window.viewport_size().height) / scale - SPACE_LG * 2.0).max(0.0);
        let compact = interactive && width < tour::COMPACT_WIDTH;
        let stacked = interactive && width < tour::STACKED_WIDTH;
        let animated = self.animation_enabled(cx);
        let media = slide.media.as_ref().map(|authored_media| {
            let source = match authored_media.kind {
                MediaKind::Image => Some(authored_media.src.clone()),
                MediaKind::Gif if animated => Some(authored_media.src.clone()),
                MediaKind::Gif | MediaKind::Video => authored_media.poster.clone(),
            };
            let media_height = (width * 9.0 / 16.0).min(height * 0.52);
            let mut media = div()
                .id("highlights-media")
                .debug_selector(|| "highlights-media".into())
                .w_full()
                .h(rpx(media_height))
                .flex_shrink_0()
                .overflow_hidden()
                .bg(c::BG())
                .relative()
                .aria_label(authored_media.alt.clone());
            media = media.child(match source {
                Some(source) if Assets::get(&source).is_some() => {
                    let image_source = gpui::ImageSource::from(gpui::SharedString::from(source));
                    #[cfg(test)]
                    let image_source = self.image_source_override.clone().unwrap_or(image_source);
                    let image_width = (width - 2.0).max(0.0);
                    let (image_width, image_height, image_left, image_top) = match &authored_media.frame {
                        Some(frame) => {
                            let image_width = image_width * frame.zoom;
                            let image_height = image_width / frame.aspect_ratio;
                            (image_width, image_height,
                                -(image_width - (width - 2.0)).max(0.0) * frame.position_x,
                                -(image_height - media_height).max(0.0) * frame.position_y)
                        }
                        None => (image_width, media_height, 0.0, 0.0),
                    };
                    let image_radius = RADIUS_CHROME * authored_media.frame.as_ref().map_or(1.0, |frame| frame.zoom);
                    let retry_source = image_source.clone();
                    let carousel = cx.entity().downgrade();
                    img(image_source).id(format!("highlights-image-{}-{}", self.index, animated)).debug_selector(|| "highlights-image".into()).absolute().left(rpx(image_left)).top(rpx(image_top)).w(rpx(image_width)).h(rpx(image_height)).rounded(rpx(image_radius)).object_fit(gpui::ObjectFit::Contain)
                        .with_fallback(move || {
                            let source = retry_source.clone(); let key_source = retry_source.clone(); let key_carousel = carousel.clone(); let carousel = carousel.clone();
                            div().size_full().flex().flex_col().gap(rpx(SPACE_LG)).items_center().justify_center().text_color(c::FG_DIM())
                                .child("Preview could not be decoded. The highlight is still available below.")
                                .child(super::components::settings_control("highlights-retry", "Retry media preview", false, true).child(crate::icons::icon("refresh", ICON_SM, c::FG_DIM())).child("Retry")
                                    .on_click(move |_, _, cx| { source.remove_asset(cx); let _ = carousel.update(cx, |_, cx| cx.notify()); })
                                    .on_key_down(move |event, window, cx| { if matches!(event.keystroke.key.as_str(), "enter" | "space") { key_source.remove_asset(cx); let _ = key_carousel.update(cx, |_, cx| cx.notify()); window.prevent_default(); cx.stop_propagation(); } }))
                                .into_any_element()
                        }).into_any_element()
                },
                _ => unavailable(),
            });
            if let Some(frame) = &authored_media.frame {
                if let Some([left, top, marker_width, marker_height]) = frame.highlight {
                    let image_width = (width - 2.0).max(0.0) * frame.zoom;
                    let image_height = image_width / frame.aspect_ratio;
                    let image_left = -(image_width - (width - 2.0)).max(0.0) * frame.position_x;
                    let image_top = -(image_height - media_height).max(0.0) * frame.position_y;
                    media = media.child(
                        div()
                            .debug_selector(|| "highlights-image-focus".into())
                            .absolute()
                            .left(rpx(image_left + image_width * left))
                            .top(rpx(image_top + image_height * top))
                            .w(rpx(image_width * marker_width))
                            .h(rpx(image_height * marker_height))
                            .rounded(rpx(RADIUS_CONTROL))
                            .border_2()
                            .border_color(c::FG()),
                    );
                }
            }
            match authored_media.kind {
                MediaKind::Gif if !cx.reduce_motion() => {
                    media = media.child(
                        div()
                            .absolute()
                            .bottom(rpx(SPACE_LG))
                            .right(rpx(SPACE_LG))
                            .child(
                                button(
                                    "highlights-gif",
                                    if animated {
                                        "Pause animation"
                                    } else {
                                        "Play animation"
                                    },
                                    window,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_animation(cx);
                                })),
                            ),
                    );
                }
                MediaKind::Video => {
                    media = media.child(
                        div()
                            .absolute()
                            .bottom(rpx(SPACE_LG))
                            .right(rpx(SPACE_LG))
                            .child(
                                button("highlights-video", "Play video", window, cx)
                                    .on_click(cx.listener(|this, _, _, cx| this.play_video(cx))),
                            ),
                    );
                }
                _ => {}
            }
            media
        });
        let media = media.map(IntoElement::into_any_element).or_else(|| {
            self.tour
                .as_mut()
                .map(|tour| tour.render(self.index, scale, width, height, cx))
        });
        let mut dots = div().id("highlights-progress").flex().aria_label(format!(
            "Highlight {} of {}",
            self.index + 1,
            self.release.slides.len()
        ));
        for index in 0..self.release.slides.len() {
            dots = dots.child(
                div()
                    .id(format!("highlights-dot-{index}"))
                    .role(gpui::Role::RadioButton)
                    .cursor_pointer()
                    .aria_selected(index == self.index)
                    .hover(|style| style.bg(c::BG_HOVER()).text_color(c::FG()))
                    .focus_visible(|style| style.bg(c::BG_HOVER()))
                    .tab_index(0)
                    .aria_label(format!(
                        "Highlight {} · {}",
                        index + 1,
                        self.release.slides[index].title
                    ))
                    .w(rpx(if compact {
                        tour::COMPACT_STEP_WIDTH
                    } else {
                        CONTROL_H
                    }))
                    .h(rpx(CONTROL_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select(index, cx);
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.select(index, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                                cx.notify();
                            }
                        },
                    ))
                    .child(div().w(rpx(DOT_SM)).h(rpx(DOT_SM)).rounded_full().bg(
                        if index == self.index {
                            c::FG()
                        } else {
                            c::BORDER_STRONG()
                        },
                    )),
            );
        }
        if interactive && width >= tour::COMPACT_WIDTH {
            dots = dots.child(
                div()
                    .flex()
                    .items_center()
                    .ml(rpx(SPACE_MD))
                    .text_size(rpx(TEXT_MICRO))
                    .text_color(c::FG_DIM())
                    .child(format!(
                        "{} of {}",
                        self.index + 1,
                        self.release.slides.len()
                    )),
            );
        }
        div()
            .id("release-highlights-overlay")
            .debug_selector(|| "release-highlights-overlay".into())
            .absolute()
            .inset_0()
            .occlude()
            .bg(c::SCRIM())
            .flex()
            .items_center()
            .justify_center()
            .capture_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(tour) = &this.tour {
                        crate::platform::inline_html::NativeDocument::focus_host(window);
                        if tour.focus.is_focused(window) {
                            this.focus.focus(window, cx);
                        }
                    }
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("release-highlights")
                    .debug_selector(|| "release-highlights".into())
                    .track_focus(&self.focus)
                    .w(rpx(width))
                    .max_h(rpx(height))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .rounded(rpx(RADIUS_PANEL))
                    .border_1()
                    .border_color(c::BORDER())
                    .bg(c::SURFACE_RAISED())
                    .text_color(c::FG())
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(rpx(SPACE_2XL))
                            .py(rpx(SPACE_LG))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .gap(rpx(SPACE_MD))
                                    .items_center()
                                    .text_size(rpx(TEXT_BODY))
                                    .when(interactive && width > 300., |row| {
                                        row.child(img("icon/32x32.png").size(rpx(ICON_MD)))
                                            .font_weight(FontWeight::MEDIUM)
                                    })
                                    .child(self.release.title.clone())
                                    .when(width >= tour::COMPACT_WIDTH, |row| {
                                        row.child(
                                            div()
                                                .text_size(rpx(TEXT_SMALL))
                                                .text_color(c::FG_DIM())
                                                .child(format!("· {}", self.release.version)),
                                        )
                                    }),
                            )
                            .child(button("highlights-close", "Close", window, cx).on_click(
                                cx.listener(|this, _, window, cx| this.close(window, cx)),
                            )),
                    )
                    .child(
                        div()
                            .id("highlights-content")
                            .debug_selector(|| "highlights-content".into())
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .when_some(media, gpui::ParentElement::child)
                            .child(if interactive {
                                tour::captions(&self.release, self.index, compact)
                            } else {
                                div()
                                    .debug_selector(|| "highlights-copy".into())
                                    .flex_shrink_0()
                                    .p(rpx(SPACE_2XL))
                                    .flex()
                                    .flex_col()
                                    .gap(rpx(SPACE_SM))
                                    .child(
                                        div()
                                            .text_size(rpx(TEXT_DISPLAY))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(slide.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(rpx(TEXT_BODY))
                                            .text_color(c::FG_DIM())
                                            .child(slide.description.clone()),
                                    )
                                    .when_some(self.media_error.clone(), |element, error| {
                                        element.child(status::label(
                                            "release-media-error",
                                            StatusKind::Failed,
                                            error,
                                            ICON_SM,
                                            cx,
                                        ))
                                    })
                            }),
                    )
                    .child(
                        div()
                            .debug_selector(|| "highlights-footer".into())
                            .flex_shrink_0()
                            .px(rpx(if compact { SPACE_LG } else { SPACE_2XL }))
                            .pb(rpx(SPACE_2XL))
                            .flex()
                            .when(stacked, gpui::Styled::flex_col)
                            .when(!stacked, gpui::Styled::flex_wrap)
                            .gap(rpx(SPACE_SM))
                            .items_center()
                            .justify_between()
                            .child(dots)
                            .child(
                                div()
                                    .when(!stacked, gpui::Styled::ml_auto)
                                    .flex()
                                    .gap(rpx(SPACE_SM))
                                    .when(self.index > 0, |row| {
                                        row.child(
                                            button("highlights-back", "Back", window, cx).on_click(
                                                cx.listener(|this, _, _, cx| this.back(cx)),
                                            ),
                                        )
                                    })
                                    .child(
                                        button(
                                            "highlights-next",
                                            if self.index + 1 == self.release.slides.len() {
                                                "Done"
                                            } else {
                                                "Next"
                                            },
                                            window,
                                            cx,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.next(window, cx);
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::release_highlights::{HighlightMedia, HighlightSlide};
    fn release() -> ReleaseHighlights {
        ReleaseHighlights {
            version: "1.0.2".into(),
            enabled: false,
            title: "What's new".into(),
            slides: (0..3)
                .map(|index| HighlightSlide {
                    id: format!("slide-{index}"),
                    title: format!("Feature {index}"),
                    description: "A user-visible improvement.".into(),
                    media: Some(HighlightMedia {
                        kind: MediaKind::Image,
                        src: "highlights/missing.png".into(),
                        alt: "Feature preview".into(),
                        poster: None,
                        captions: None,
                        frame: None,
                    }),
                })
                .collect(),
        }
    }
    #[gpui::test]
    fn manual_navigation_stops_at_end_and_restores_focus(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (carousel, cx) =
            cx.add_window_view(|window, cx| ReleaseCarousel::new(release(), window, cx));
        cx.update(|window, cx| {
            carousel.update(cx, |this, cx| {
                this.back(cx);
                assert_eq!(this.index, 0);
                this.next(window, cx);
                assert_eq!(this.index, 1);
                this.next(window, cx);
                assert_eq!(this.index, 2);
                let original = cx.focus_handle();
                this.return_focus = Some(original.clone());
                this.next(window, cx);
                assert_eq!(this.index, 2);
                assert!(original.is_focused(window));
            });
        });
    }
    #[gpui::test]
    fn dismiss_and_reopen_resets_slide_and_animation(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (carousel, cx) =
            cx.add_window_view(|window, cx| ReleaseCarousel::new(release(), window, cx));
        cx.update(|window, cx| {
            carousel.update(cx, |this, cx| {
                this.next(window, cx);
                this.playing = true;
                this.close(window, cx);
                *this = ReleaseCarousel::new(release(), window, cx);
                assert_eq!(this.index, 0);
                assert!(this.playing);
                assert!(this.focus.is_focused(window));
            });
        });
    }
    #[gpui::test]
    fn gif_autoplays_can_pause_and_restarts_on_navigation(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let release = manifest().unwrap().release("1.0.2").unwrap().clone();
        assert_eq!(
            release.slides[0].media.as_ref().unwrap().kind,
            MediaKind::Gif
        );
        let (carousel, cx) =
            cx.add_window_view(|window, cx| ReleaseCarousel::new(release, window, cx));
        cx.update(|window, cx| {
            carousel.update(cx, |this, cx| {
                assert!(
                    this.animation_enabled(cx),
                    "GIF should start playing on open"
                );
                this.toggle_animation(cx);
                assert!(!this.animation_enabled(cx));
                this.toggle_animation(cx);
                assert!(this.animation_enabled(cx));
                this.toggle_animation(cx);
                this.next(window, cx);
                this.back(cx);
                assert_eq!(this.index, 0);
                assert!(
                    this.animation_enabled(cx),
                    "returning to GIF starts playback"
                );
                this.toggle_animation(cx);
                this.select(0, cx);
                assert!(
                    this.animation_enabled(cx),
                    "selecting a dot starts playback"
                );
                cx.set_reduce_motion(true);
                assert!(
                    !this.animation_enabled(cx),
                    "reduced motion must retain poster"
                );
                this.select(0, cx);
                assert!(!this.animation_enabled(cx));
                cx.set_reduce_motion(false);
                assert!(this.animation_enabled(cx));
            });
        });
    }
    #[gpui::test]
    fn arrow_navigation_and_tab_stay_inside_modal(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let (carousel, cx) =
            cx.add_window_view(|window, cx| ReleaseCarousel::new(release(), window, cx));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.simulate_keystrokes("right");
        assert_eq!(cx.update(|_, cx| carousel.read(cx).index), 1);
        cx.simulate_keystrokes("left");
        assert_eq!(cx.update(|_, cx| carousel.read(cx).index), 0);
        for _ in 0..10 {
            cx.simulate_keystrokes("tab");
        }
        assert!(cx.update(|window, cx| carousel.read(cx).focus.contains_focused(window, cx)));
        cx.simulate_keystrokes("escape");
    }
    #[gpui::test]
    fn text_only_highlights_render_without_media_and_keep_navigation(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let release = manifest().unwrap().release("1.0.8").unwrap().clone();
        assert!(release.slides.iter().all(|slide| slide.media.is_none()));
        let count = release.slides.len();
        let (carousel, cx) =
            cx.add_window_view(|window, cx| ReleaseCarousel::new(release, window, cx));
        for (width, height) in [(1280.0, 800.0), (360.0, 480.0)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
            for index in 0..count {
                cx.update(|window, cx| {
                    carousel.update(cx, |this, cx| {
                        this.select(index, cx);
                        this.play_video(cx);
                        assert!(this.media_error.is_none());
                    });
                    let _ = window.draw(cx);
                });
                cx.run_until_parked();
                cx.update(|window, cx| {
                    let _ = window.draw(cx);
                });
                assert!(cx.debug_bounds("highlights-media").is_none());
                assert!(cx.debug_bounds("highlights-image").is_none());
                let panel = cx.debug_bounds("release-highlights").unwrap();
                let copy = cx.debug_bounds("highlights-copy").unwrap();
                let footer = cx.debug_bounds("highlights-footer").unwrap();
                assert!(panel.top() >= gpui::px(0.0) && panel.bottom() <= gpui::px(height));
                assert!(panel.left() >= gpui::px(0.0) && panel.right() <= gpui::px(width));
                assert!(copy.bottom() <= footer.top());
                assert!(footer.bottom() <= panel.bottom());
            }
        }
        cx.update(|_, cx| {
            carousel.update(cx, |this, cx| this.select(0, cx));
        });
        cx.simulate_keystrokes("right");
        assert_eq!(cx.update(|_, cx| carousel.read(cx).index), 1);
        cx.simulate_keystrokes("left");
        assert_eq!(cx.update(|_, cx| carousel.read(cx).index), 0);
        cx.simulate_keystrokes("tab");
        assert!(cx.update(|window, cx| carousel.read(cx).focus.contains_focused(window, cx)));
    }

    #[gpui::test]
    fn decoded_screenshot_stays_inside_media_and_before_copy(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let mut release = manifest().unwrap().release("1.0.2").unwrap().clone();
        release.slides[0].media.as_mut().unwrap().frame = None;
        let media = release.slides[0].media.as_ref().unwrap();
        let bytes = Assets::get(media.poster.as_ref().unwrap_or(&media.src))
            .unwrap()
            .data
            .into_owned();
        let image = std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes));
        let image_for_view = image.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let mut carousel = ReleaseCarousel::new(release, window, cx);
            // TestAppContext has no embedded asset source. Supply the same bundled bytes
            // directly so this regression exercises decoded intrinsic image dimensions.
            carousel.image_source_override = Some(image_for_view.into());
            carousel
        });
        for (width, height) in [(707.0, 629.0), (1280.0, 800.0), (360.0, 480.0)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                let _ = window.draw(cx);
                assert!(
                    image.clone().get_render_image(window, cx).is_some(),
                    "screenshot must be decoded"
                );
            });
            let panel = cx.debug_bounds("release-highlights").unwrap();
            let media = cx.debug_bounds("highlights-media").unwrap();
            let screenshot = cx.debug_bounds("highlights-image").unwrap();
            let copy = cx.debug_bounds("highlights-copy").unwrap();
            let footer = cx.debug_bounds("highlights-footer").unwrap();
            assert!(panel.top() >= gpui::px(0.0) && panel.bottom() <= gpui::px(height));
            assert!(panel.left() >= gpui::px(0.0) && panel.right() <= gpui::px(width));
            assert!(screenshot.top() >= media.top() && screenshot.bottom() <= media.bottom(), "decoded screenshot overflows media at {width}x{height}: {screenshot:?} / {media:?}");
            assert!(screenshot.left() >= media.left() && screenshot.right() <= media.right());
            assert!(
                media.bottom() <= copy.top(),
                "media overlaps copy at {width}x{height}"
            );
            assert!(
                copy.bottom() <= footer.top(),
                "copy overlaps controls at {width}x{height}"
            );
        }
    }

    #[gpui::test]
    fn authored_zoom_keeps_expand_control_visible_without_overlapping_copy(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let release = manifest().unwrap().release("1.0.2").unwrap().clone();
        let image = std::sync::Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Gif,
            Assets::get(&release.slides[0].media.as_ref().unwrap().src)
                .unwrap()
                .data
                .into_owned(),
        ));
        let image_for_view = image.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let mut carousel = ReleaseCarousel::new(release, window, cx);
            carousel.image_source_override = Some(image_for_view.into());
            carousel
        });
        for (width, height) in [(707.0, 629.0), (1280.0, 800.0), (360.0, 480.0)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                let _ = window.draw(cx);
                let decoded = image
                    .clone()
                    .get_render_image(window, cx)
                    .expect("authored GIF must decode");
                assert_eq!(decoded.frame_count(), 2);
            });
            let media = cx.debug_bounds("highlights-media").unwrap();
            let screenshot = cx.debug_bounds("highlights-image").unwrap();

            let copy = cx.debug_bounds("highlights-copy").unwrap();
            assert!(
                screenshot.size.width > media.size.width * 2.0,
                "authored zoom must magnify screenshot"
            );
            // Real capture coordinates of the expand and collapse controls. Both must
            // stay visible in the authored crop as the two-state animation alternates.
            for (x, y) in [
                (50.0 / 2560.0, 50.0 / 1602.0),
                (486.0 / 2560.0, 116.0 / 1602.0),
            ] {
                let x = screenshot.left() + screenshot.size.width * x;
                let y = screenshot.top() + screenshot.size.height * y;
                assert!(x >= media.left() && x <= media.right());
                assert!(y >= media.top() && y <= media.bottom());
            }
            assert!(media.bottom() <= copy.top());
        }
    }

    #[test]
    fn authored_manifest_media_are_bundled() {
        let manifest = manifest().expect("bundled manifest must parse");
        for release in manifest.releases {
            for slide in release.slides {
                let Some(media) = &slide.media else {
                    continue;
                };
                for path in std::iter::once(&media.src)
                    .chain(media.poster.iter())
                    .chain(media.captions.iter())
                {
                    assert!(
                        Assets::get(path).is_some(),
                        "Missing embedded release media: {path}"
                    );
                }
            }
        }
    }
    #[test]
    fn media_materialization_rejects_external_and_traversal_paths() {
        for source in [
            "https://example.com/demo.mp4",
            "highlights/../demo.mp4",
            "/tmp/demo.mp4",
            "file:///tmp/demo.mp4",
        ] {
            assert!(materialize(source).is_err());
        }
    }
}
