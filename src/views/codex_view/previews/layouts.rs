//! Gallery layout follows the space allocated by the conversation, including splits.
use super::*;

const STACK_BELOW: f32 = 570.;
const CHART_GAP: f32 = 24.;
const CHART_SHARE: f32 = 0.52;
const HERO: f32 = 340.;
const COMPACT_SINGLE: f32 = 240.;
const COMPACT_HERO: f32 = 268.;
const PAIR: f32 = 300.;
const RAIL: usize = 4;
const THUMB: f32 = 128.;
const RELATED_W: f32 = 72.;
const RELATED_H: f32 = 52.;

impl Gallery {
    fn select(&mut self, n: usize, cx: &mut Context<Self>) {
        self.selected = n;
        self.request(n, cx);
        cx.notify();
    }

    fn controls(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let len = self.slots.len();
        let step = |previous: bool| {
            let n = if previous {
                (self.selected + len - 1) % len
            } else {
                (self.selected + 1) % len
            };
            let (label, icon) = if previous {
                ("Previous image", "arrow-left")
            } else {
                ("Next image", "arrow-right")
            };
            transcript_action(label, label, false, window, cx)
                .icon_only()
                .tooltip(label)
                .child(crate::icons::icon(icon, ICON_MD, c::FG_DIM()))
                .on_click(cx.listener(move |this, _, _, cx| this.select(n, cx)))
        };
        div()
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .child(step(true))
            .child(format!("{} of {len}", self.selected + 1))
            .child(step(false))
    }

    fn rail(&self, range: std::ops::Range<usize>, cx: &Context<Self>) -> gpui::Div {
        let mut rail = div()
            .w_full()
            .flex()
            .gap(rpx(SPACE_LG))
            .px(rpx(SPACE_2XL))
            .pb(rpx(SPACE_2XL));
        for n in range {
            let slot = &self.slots[n];
            let active = n == self.selected;
            let thumb = div()
                .id(("gallery-thumb", n))
                .debug_selector(move || format!("gallery-thumb-{n}"))
                .role(gpui::Role::Button)
                .aria_selected(active)
                .aria_label(format!(
                    "{} · {} of {}{}",
                    self.description(n),
                    n + 1,
                    self.slots.len(),
                    if active { " · Selected" } else { "" }
                ))
                .tab_index(0)
                .tab_stop(true)
                .flex_1()
                .min_w_0()
                .relative()
                .aspect_ratio(1.3)
                .max_h(rpx(THUMB))
                .rounded(rpx(RADIUS_CONTROL))
                .overflow_hidden()
                .cursor_pointer()
                .border_2()
                .border_color(if active {
                    c::STATUS_SUCCESS()
                } else {
                    c::BORDER()
                })
                .when(!active, |b| b.hover(|s| s.border_color(c::FG_DIM())))
                .focus_visible(|s| s.border_color(c::STATUS_INFO()))
                .on_click(cx.listener(move |this, _, _, cx| this.select(n, cx)))
                .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") && !e.is_held {
                        this.select(n, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                }));
            let thumb = match &slot.state {
                Load::Ready(image, _) => thumb.child(
                    gpui::img(image.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                ),
                _ => thumb
                    .flex()
                    .items_center()
                    .justify_center()
                    .child((n + 1).to_string()),
            };
            rail = rail.child(thumb);
        }
        rail
    }

    fn image_area(&self, n: usize, window: &Window, cx: &Context<Self>) -> AnyElement {
        let slot = &self.slots[n];
        let description = self.description(n);
        match &slot.state {
            Load::Ready(image, ratio) => {
                let kind = if self.screenshot.is_some() {
                    "image"
                } else {
                    previews::layout(&slot.spec.alt).0
                };
                let related = kind == "related";
                let publication = self.screenshot.is_some();
                let pair = self.slots.len() == 2;
                let narrow = self.width < STACK_BELOW;
                let pad = if publication || related {
                    0.
                } else if pair || narrow || kind == "chart" {
                    SPACE_2XL
                } else {
                    SPACE_20
                };
                let width = if pair && !narrow {
                    (self.width - SPACE_2XL) / 2.
                } else if kind == "chart" && !narrow {
                    (self.width - CHART_GAP) * CHART_SHARE
                } else {
                    self.width
                };
                let max = if publication {
                    SCREENSHOT_HEIGHT
                } else if pair {
                    PAIR
                } else if !narrow && kind == "image" && (0.8..=1.5).contains(ratio) {
                    if self.slots.len() > 2 {
                        COMPACT_HERO
                    } else {
                        COMPACT_SINGLE
                    }
                } else {
                    HERO
                };
                let height =
                    ((width - pad * 2. - 2.).max(1.) / if pair { 1.3 } else { *ratio }).min(max);
                let button = div()
                    .id(("preview-image", n))
                    .debug_selector(move || format!("agent-preview-image-{n}"))
                    .role(gpui::Role::Button)
                    .aria_label(format!("Enlarge {description}"))
                    .tab_index(0)
                    .tab_stop(true)
                    .track_focus(&slot.focus)
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(rpx(pad))
                    .when(!related, |b| b.h(rpx(height + pad * 2.)))
                    .when(related, |b| {
                        b.w(rpx(RELATED_W)).h(rpx(RELATED_H)).flex_shrink_0()
                    })
                    .overflow_hidden()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(!related && !publication, |b| {
                        b.bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(c::alpha(c::STATUS_SUCCESS(), 0.10), 0.),
                            gpui::linear_color_stop(c::alpha(c::STATUS_SUCCESS(), 0.04), 1.),
                        ))
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(c::FG_DIM()))
                    .focus_visible(|s| s.border_color(c::STATUS_INFO()))
                    .child(
                        gpui::img(image.clone())
                            .min_h_0()
                            .min_w_0()
                            .when(!related, |img| img.size_full())
                            .when(related, |img| {
                                img.w(rpx(RELATED_W)).h(rpx(RELATED_H)).flex_shrink_0()
                            })
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.inspect(n, w, cx)))
                    .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") && !e.is_held {
                            this.inspect(n, w, cx);
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    }));
                button.into_any_element()
            }
            Load::Unavailable(reason) => div().p(rpx(SPACE_2XL)).child(*reason).into_any_element(),
            Load::Failed(err) => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(rpx(SPACE_MD))
                .p(rpx(SPACE_2XL))
                .child(err.clone())
                .child(
                    transcript_action(("retry-preview", n), "Retry", false, window, cx)
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/refresh.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.slots[n].state = Load::Idle;
                            this.request(n, cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            _ if self.screenshot.is_some() => self.screenshot_pending(cx),
            _ => div()
                .p(rpx(SPACE_2XL))
                .child("Loading preview…")
                .into_any_element(),
        }
    }

    fn card(&self, n: usize, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let slot = &self.slots[n];
        let publication = self.screenshot.is_some();
        let ready = matches!(slot.state, Load::Ready(..));
        let multiple = self.slots.len() > 2;
        let mut card = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!publication, |card| {
                card.bg(c::BG_RAIL())
                    .border_1()
                    .border_color(c::BORDER_SOFT())
                    .rounded(rpx(RADIUS_GROUP))
            })
            .child(self.image_area(n, window, cx));
        if ready && previews::layout(&slot.spec.alt).0 == "related" && !publication {
            return card
                .flex_row()
                .p(rpx(SPACE_LG))
                .items_center()
                .gap(rpx(SPACE_2XL))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(rpx(TEXT_BODY))
                                .text_color(c::FG())
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(self.description(n)),
                        )
                        .child("Related screenshot")
                        .children(self.source(n, cx)),
                )
                .child(
                    transcript_action(("related-image", n), "Enlarge", false, window, cx)
                        .icon_only()
                        .tooltip("Enlarge")
                        .child(crate::icons::icon("chev-right", ICON_MD, c::FG_DIM()))
                        .on_click(cx.listener(move |this, _, w, cx| this.inspect(n, w, cx))),
                );
        }
        if !ready && publication {
            return card;
        }
        let label = if publication {
            "Screenshot".to_owned()
        } else {
            self.description(n)
        };
        let mut caption = div()
            .w_full()
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .py(rpx(SPACE_MD))
            .when(!publication, |d| d.px(rpx(SPACE_2XL)))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .when(!publication, |d| {
                                d.text_color(c::FG())
                                    .text_size(rpx(TEXT_BODY))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                            })
                            .child(label),
                    )
                    .children(self.source(n, cx)),
            );
        if multiple {
            caption = caption.child(self.controls(window, cx));
        } else if ready {
            caption = caption.child(
                transcript_action(("enlarge-screenshot", n), "Enlarge", false, window, cx)
                    .icon(
                        gpui_component::Icon::default()
                            .path("icons/zen.svg")
                            .size(rpx(ICON_SM)),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.inspect(n, w, cx))),
            );
        }
        card = card.child(caption);
        if multiple {
            card = card.child(self.rail(self.visible_range(), cx));
        }
        card
    }

    pub(super) fn visible_range(&self) -> std::ops::Range<usize> {
        let count = self.slots.len();
        let first = self
            .selected
            .saturating_sub(1)
            .min(count.saturating_sub(RAIL));
        first..(first + RAIL).min(count)
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let mut group = div()
            .w_full()
            .min_w_0()
            .relative()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL))
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM())
            .child(
                gpui::canvas(
                    move |bounds, w, cx| {
                        let width = f32::from(bounds.size.width) * crate::zoom::REM_BASE
                            / f32::from(w.rem_size());
                        // Keep the measurement available for synchronous redraws,
                        // then invalidate after prepaint so native resizes see it too.
                        let _ = owner.update(cx, |gallery, cx| {
                            if (gallery.width - width).abs() > 0.5 {
                                gallery.width = width;
                                let next = cx.weak_entity();
                                w.on_next_frame(move |_, cx| {
                                    let _ = next.update(cx, |_, cx| cx.notify());
                                });
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            );
        if self.screenshot.is_none() {
            self.request(self.selected, cx);
            for n in self.visible_range() {
                self.request(n, cx);
            }
        }
        let narrow = self.width < STACK_BELOW;
        let (kind, _, finding) = previews::layout(&self.slots[0].spec.alt);
        if self.slots.len() == 2 {
            group = group.when(!narrow, |d| d.flex_row().items_start());
            for n in 0..2 {
                group = group.child(self.card(n, window, cx).when(!narrow, |d| d.flex_1()));
            }
        } else if kind == "chart" && !finding.is_empty() && self.screenshot.is_none() {
            let article = div()
                .min_w_0()
                .text_size(rpx(TEXT_BODY))
                .text_color(c::FG())
                .child(finding.to_owned());
            let card = self.card(0, window, cx);
            group = if narrow {
                group.child(article).child(card)
            } else {
                group
                    .flex_row()
                    .gap(rpx(CHART_GAP))
                    .items_center()
                    .child(card.w(gpui::relative(CHART_SHARE)))
                    .child(article.flex_1())
            };
        } else {
            group = group.child(self.card(self.selected, window, cx));
        }
        group
    }
}
