//! Gallery layout follows the space allocated by the conversation, including splits.
use super::*;

const STACK_BELOW: f32 = 570.;
const CHART_GAP: f32 = 24.;
const CHART_SHARE: f32 = 0.52;
const HERO: f32 = 340.;
const COMPACT_SINGLE: f32 = 240.;
const ROW_HEIGHT: f32 = 300.;
const MIN_CELL: f32 = 80.;
const MIN_ROW_HEIGHT: f32 = 100.;
const WIDE: f32 = 1.3;
const RELATED_W: f32 = 72.;
const RELATED_H: f32 = 52.;

// Budget width by aspect ratio. Extreme shapes still fit inside the cell
// without stretching, leaving room for the source and keyboard target.
fn rows(width: f32, sizes: &[(u32, u32)]) -> Vec<Vec<(usize, f32)>> {
    let mut rows = Vec::new();
    let narrow = width < STACK_BELOW;
    for (batch, chunk) in sizes.chunks(3).enumerate() {
        let weights = chunk
            .iter()
            .map(|&(w, h)| (w as f32 / h as f32).clamp(0.5, 4.))
            .collect::<Vec<_>>();
        let mut place = |range: std::ops::Range<usize>, orphan: bool| {
            let gap = SPACE_2XL * (range.len() - 1) as f32;
            let sum = weights[range.clone()].iter().sum::<f32>();
            let limit = chunk[range.clone()]
                .iter()
                .map(|size| size.1)
                .min()
                .unwrap_or_default() as f32;
            let height = ((width - gap) / sum).min(limit.clamp(MIN_ROW_HEIGHT, ROW_HEIGHT));
            let mut row = Vec::new();
            let mut used = 0.;
            for i in range {
                let cell = (weights[i] * height).max(MIN_CELL).min(width);
                let cell = if orphan {
                    cell.min(((width - SPACE_2XL) / 2.).max(1.))
                } else {
                    cell
                };
                if !row.is_empty() && used + cell > width + 0.01 {
                    rows.push(std::mem::take(&mut row));
                    used = 0.;
                }
                row.push((batch * 3 + i, cell));
                used += cell + SPACE_2XL;
            }
            rows.push(row);
        };
        if narrow && chunk.len() == 3 {
            // A leading landscape gets its own line. Otherwise keep the last
            // square the same size as its two siblings when wrapping 2+1.
            let split = if weights[0] >= WIDE { 1 } else { 2 };
            place(0..split, false);
            place(split..3, split == 2);
        } else if narrow && chunk.len() == 2 && weights.iter().all(|&v| v >= WIDE) {
            place(0..1, false);
            place(1..2, false);
        } else {
            place(0..chunk.len(), false);
        }
    }
    rows
}

impl Gallery {
    fn preview_width(&self, cell_width: f32, pad: f32, chart: bool, w: u32, h: u32) -> f32 {
        let ratio = w as f32 / h as f32;
        let max = if self.screenshot.is_some() {
            SCREENSHOT_HEIGHT
        } else if self.slots.len() > 1 {
            ROW_HEIGHT
        } else if self.width >= STACK_BELOW && !chart && (0.8..=1.5).contains(&ratio) {
            COMPACT_SINGLE
        } else {
            HERO
        };
        (cell_width - pad * 2.)
            .max(1.)
            .min(w as f32)
            .min(max * ratio)
    }

    fn image_area(
        &self,
        n: usize,
        cell_width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let slot = &self.slots[n];
        let description = self.description(n);
        match &slot.state {
            Load::Ready(image, (w, h)) => {
                let ratio = *w as f32 / *h as f32;
                let kind = if self.screenshot.is_some() {
                    "image"
                } else {
                    previews::layout(&slot.spec.alt).0
                };
                let related = kind == "related";
                let chart = kind == "chart";
                let pad = if chart { SPACE_2XL } else { 0. };
                let width = self.preview_width(cell_width, pad, chart, *w, *h);
                let height = width / ratio;
                let overlay = !related
                    && !chart
                    && width >= ICON_BTN_W_SM + SPACE_2XL
                    && height >= ICON_BTN_W_SM + SPACE_2XL;
                let button = div()
                    .id(("preview-image", n))
                    .debug_selector(move || format!("agent-preview-image-{n}"))
                    .role(gpui::Role::Button)
                    .aria_label(format!("Enlarge {description}"))
                    .tab_index(0)
                    .tab_stop(true)
                    .track_focus(&slot.focus)
                    .relative()
                    .w(rpx(width + pad * 2.))
                    .max_w_full()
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
                    .when(!related, |b| {
                        b.rounded(rpx(RADIUS_GROUP)).border_color(c::BORDER_SOFT())
                    })
                    .when(chart, |b| {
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
                            .when(!related, |img| img.size_full().rounded(rpx(RADIUS_GROUP)))
                            .when(related, |img| {
                                img.w(rpx(RELATED_W)).h(rpx(RELATED_H)).flex_shrink_0()
                            })
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .when(overlay, |b| {
                        b.child(
                            div()
                                .absolute()
                                .top(rpx(SPACE_MD))
                                .right(rpx(SPACE_MD))
                                .size(rpx(ICON_BTN_W_SM))
                                .flex()
                                .justify_center()
                                .items_center()
                                .rounded(rpx(RADIUS_CONTROL))
                                .bg(c::BG_HOVER())
                                .border_1()
                                .border_color(c::BORDER())
                                .child(crate::icons::icon("zen", ICON_MD, c::FG_DIM())),
                        )
                    })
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

    fn card(&self, n: usize, cell_width: f32, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let slot = &self.slots[n];
        let publication = self.screenshot.is_some();
        let ready = matches!(slot.state, Load::Ready(..));
        let kind = previews::layout(&slot.spec.alt).0;
        let card = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(!publication && kind != "image", |card| {
                card.bg(c::BG_RAIL())
                    .border_1()
                    .border_color(c::BORDER_SOFT())
                    .rounded(rpx(RADIUS_GROUP))
            })
            .child(self.image_area(n, cell_width, window, cx));
        if ready && kind == "related" && !publication {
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
                        .children(slot.source_error.clone()),
                )
                .children(self.source(n, cx))
                .child(
                    transcript_action(("related-image", n), "Enlarge", false, window, cx)
                        .icon_only()
                        .tooltip("Enlarge")
                        .child(crate::icons::icon("chev-right", ICON_MD, c::FG_DIM()))
                        .on_click(cx.listener(move |this, _, w, cx| this.inspect(n, w, cx))),
                );
        }
        if publication {
            return card;
        }
        let caption = div()
            .min_w_0()
            .w_full()
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .pt(rpx(SPACE_SM))
            .line_height(rpx(CARD_LINE_SM_H))
            .when(kind == "chart", |d| d.px(rpx(SPACE_2XL)).pb(rpx(SPACE_MD)))
            .when(kind == "image", |d| match &slot.state {
                Load::Ready(_, (w, h)) => d.max_w(rpx(self
                    .preview_width(cell_width, 0., false, *w, *h)
                    .max(MIN_CELL))),
                _ => d,
            })
            .child(
                div()
                    .debug_selector(move || format!("preview-title-{n}"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c::FG())
                    .text_size(rpx(TEXT_BODY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.description(n)),
            )
            .children(self.source(n, cx));
        card.child(caption).children(slot.source_error.clone())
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
            for n in 0..self.slots.len() {
                self.request(n, cx);
            }
        }
        let narrow = self.width < STACK_BELOW;
        let (kind, _, finding) = previews::layout(&self.slots[0].spec.alt);
        let width = self.width.max(1.);
        if self.slots.len() > 1 {
            let sizes = self
                .slots
                .iter()
                .map(|slot| match &slot.state {
                    Load::Ready(_, size) => *size,
                    _ => (300, 300),
                })
                .collect::<Vec<_>>();
            for row in rows(width, &sizes) {
                let mut line = div().w_full().flex().items_start().gap(rpx(SPACE_2XL));
                for (n, cell_width) in row {
                    line = line.child(self.card(n, cell_width, window, cx).w(rpx(cell_width)));
                }
                group = group.child(line);
            }
        } else if kind == "chart" && !finding.is_empty() && self.screenshot.is_none() {
            let article = div()
                .min_w_0()
                .text_size(rpx(TEXT_BODY))
                .text_color(c::FG())
                .child(finding.to_owned());
            let card = self.card(
                0,
                if narrow {
                    width
                } else {
                    (width - CHART_GAP) * CHART_SHARE
                },
                window,
                cx,
            );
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
            group = group.child(self.card(0, width, window, cx));
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matched_and_mixed_rows_use_the_available_content_width() {
        let pair = [(1200, 600); 2];
        let squares = [(900, 900); 3];
        let mixed = [(1200, 800), (900, 900), (1024, 2048)];
        assert_eq!(rows(760., &pair), [vec![(0, 374.), (1, 374.)]]);
        assert_eq!(rows(328., &pair), [vec![(0, 328.)], vec![(1, 328.)]]);
        assert_eq!(
            rows(328., &squares),
            [vec![(0, 158.), (1, 158.)], vec![(2, 158.)]]
        );
        assert_eq!(rows(569., &mixed).len(), 2);
        assert_eq!(rows(570., &mixed).len(), 1);
        let wide = rows(760., &mixed);
        for (n, w) in &wide[0] {
            let (x, y) = mixed[*n];
            assert!((w * y as f32 / x as f32 - 736. / 3.).abs() < 0.01);
        }
        let narrow = rows(328., &mixed);
        assert_eq!(narrow[0], [(0, 328.)]);
        assert_eq!(narrow[1].len(), 2);
        assert!((narrow[1][0].1 - 2. * narrow[1][1].1).abs() < 0.01);
    }

    #[test]
    fn rows_keep_every_item_and_never_overflow() {
        let sizes = [
            (2048, 1),
            (1, 2048),
            (12, 12),
            (1024, 1024),
            (1024, 512),
            (512, 1024),
            (100, 60),
        ];
        for width in [64., 160., 328., 569., 570., 760.] {
            let layout = rows(width, &sizes);
            assert!(layout.iter().flatten().map(|(n, _)| *n).eq(0..sizes.len()));
            for row in layout {
                let gap = SPACE_2XL * (row.len() - 1) as f32;
                assert!(row.iter().map(|(_, w)| w).sum::<f32>() + gap <= width + 0.01);
            }
        }
    }
}
