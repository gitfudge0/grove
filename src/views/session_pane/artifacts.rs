//! Session-scoped output presentation shared by local inventories and remote grants.
//! Owners retain the immutable open target. Filtering never renumbers a revision.
use crate::{
    icons::icon,
    theme as c,
    views::{codex_view::relative_message_time, components, rpx, tokens::*},
};
use gpui::{div, prelude::*, AnyElement, Context, Div, Entity, Focusable, Stateful, Window};
use gpui_component::{
    input::{Input, InputEvent, InputState},
    Sizable,
};
use grove_core::artifacts::FileOpening;
use std::{cell::RefCell, collections::HashSet, rc::Rc};

const FILTER_HEIGHT: f32 = CONTROL_H + SPACE_LG;
const FILTER: &str = "Filter session artifacts";
const TITLE_LINE: f32 = 18.;

#[derive(Clone, Default)]
pub(crate) struct OutputState(Rc<RefCell<Preferences>>);

#[derive(Default)]
struct Preferences {
    filter: Option<(Entity<InputState>, gpui::Subscription)>,
    expanded: HashSet<String>,
    previous: Option<HashSet<String>>,
    unread: HashSet<String>,
}

/// Callers supply contiguous histories, latest first, in inventory order.
pub(crate) struct Revision<'a> {
    pub id: &'a str,
    pub group: &'a str,
    pub title: &'a str,
    pub kind: &'a str,
    pub updated_at: u64,
    pub file: Option<FileOpening>,
    pub stale: bool,
}

impl Revision<'_> {
    fn destination(&self) -> &'static str {
        match self.file {
            Some(FileOpening::Browser) => "the browser",
            Some(FileOpening::External) => "an external app",
            _ => "Grove",
        }
    }

    fn glyph(&self) -> &'static str {
        match self.kind {
            "Plan" => "list",
            "Review" => "diff",
            "Report" | "Dashboard" => "chart-pie",
            "Visual" | "Canvas" => "gallery",
            _ => "file",
        }
    }

    fn metadata(&self, latest: bool) -> String {
        let mut label = self.kind.to_owned();
        if self.stale {
            label.push_str(" · Source changed");
        } else if self.updated_at > 0 {
            label.push_str(" · ");
            label.push_str(&relative_message_time(self.updated_at));
        }
        match self.file {
            Some(FileOpening::Browser) => label.push_str(" · Browser"),
            Some(FileOpening::External) => label.push_str(" · External app"),
            _ => {}
        }
        if latest {
            label.push_str(" · Latest");
        }
        label
    }

    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.title.to_lowercase().contains(query)
            || self.kind.to_lowercase().contains(query)
    }

    fn action<T: 'static>(
        &self,
        version: usize,
        cx: &Context<T>,
        open: impl Fn(&mut T, &str, &mut Window, &mut Context<T>) + 'static,
    ) -> Stateful<Div> {
        let id = self.id.to_owned();
        let label = format!(
            "Open {}, version {version}, in {}",
            self.title,
            self.destination()
        );
        control(format!("checkout-artifact-{id}"), label.clone())
            .w_full()
            .min_w_0()
            .justify_start()
            .text_color(c::FG())
            .gap(rpx(SPACE_LG))
            .tooltip(move |window, cx| components::tooltip(label.clone(), window).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| open(this, &id, window, cx)))
    }
}

fn control(id: String, label: String) -> Stateful<Div> {
    components::focusable_inline_disclosure(id, label)
        .focus_visible(|style| style.bg(c::BG_HOVER()).text_color(c::FG()))
}

pub(crate) fn empty(glyph: &'static str, title: &'static str, body: &'static str) -> Div {
    div()
        .debug_selector(|| "checkout-artifacts-empty".into())
        .flex()
        .items_start()
        .gap(rpx(SPACE_LG))
        .py(rpx(CONTROL_H))
        .px(rpx(SPACE_3XL))
        .text_size(rpx(TEXT_SMALL))
        .line_height(rpx(TITLE_LINE))
        .text_color(c::FG_DIM())
        .child(
            icon(glyph, ICON_LG, c::FG_DIM())
                .mt(rpx(SPACE_XS))
                .flex_shrink_0(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_color(c::FG())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_size(rpx(TEXT_BODY))
                        .mb(rpx(SPACE_SM))
                        .child(title),
                )
                .child(body),
        )
}

fn section() -> Div {
    super::stack().px(rpx(SPACE_3XL)).py(rpx(SPACE_2XL))
}

impl OutputState {
    /// Observe only complete inventories. The first fetch establishes a baseline,
    /// and a refresh, pagination or a sort alone cannot light the tab.
    pub(crate) fn observe<'a>(&self, ids: impl Iterator<Item = &'a str>) {
        let next = ids.map(str::to_owned).collect::<HashSet<_>>();
        let mut state = self.0.borrow_mut();
        if let Some(previous) = state.previous.take() {
            state.unread.retain(|id| next.contains(id));
            state.unread.extend(next.difference(&previous).cloned());
        }
        state.previous = Some(next);
    }

    pub(crate) fn unseen(&self) -> bool {
        !self.0.borrow().unread.is_empty()
    }

    pub(crate) fn toggle(&self, group: &str) {
        let mut state = self.0.borrow_mut();
        if !state.expanded.remove(group) {
            state.expanded.insert(group.to_owned());
        }
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn filter_input(&self) -> Entity<InputState> {
        self.0.borrow().filter.as_ref().unwrap().0.clone()
    }

    fn filter<T: 'static>(&self, window: &mut Window, cx: &mut Context<T>) -> (Div, String) {
        let input = self
            .0
            .borrow_mut()
            .filter
            .get_or_insert_with(|| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder(FILTER));
                let subscription = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                });
                (input, subscription)
            })
            .0
            .clone();
        let query = input.read(cx).value();
        let focus = input.read(cx).focus_handle(cx);
        let focused = focus.is_focused(window);
        let field = components::search_field_well(focused)
            .debug_selector(|| "checkout-artifact-filter".into())
            .h(rpx(FILTER_HEIGHT))
            .px(rpx(SPACE_LG))
            .gap(rpx(SPACE_SM))
            .when(focused, |field| field.border_color(c::BORDER_STRONG()))
            .cursor_text()
            .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
            .child(icon("search", ICON_MD, c::FG_DIM()).flex_shrink_0())
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&input)
                        .small()
                        .text_size(rpx(TEXT_SMALL))
                        .file_drop_overlay(components::file_drop_overlay())
                        .aria_label(FILTER)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .p_0(),
                ),
            )
            .when(!query.is_empty(), |field| {
                field.child(
                    control("checkout-artifact-clear".into(), "Clear filter".into())
                        .debug_selector(|| "checkout-artifact-clear".into())
                        .child(icon("close", ICON_SM, c::FG_DIM()))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            input.update(cx, |input, cx| input.set_value("", window, cx));
                            input.read(cx).focus_handle(cx).focus(window, cx);
                            cx.notify();
                        })),
                )
            });
        (field, query.trim().to_lowercase())
    }

    pub(crate) fn render<T: 'static>(
        &self,
        rows: &[Revision<'_>],
        window: &mut Window,
        cx: &mut Context<T>,
        open: impl Fn(&mut T, &str, &mut Window, &mut Context<T>) + Clone + 'static,
    ) -> AnyElement {
        self.0.borrow_mut().unread.clear();
        if rows.is_empty() {
            return empty(
                "gallery",
                "No artifacts yet",
                "Plans, reports and files shared in this session will appear here.",
            )
            .into_any_element();
        }
        let (field, query) = self.filter(window, cx);
        let mut page = super::stack()
            .debug_selector(|| "checkout-artifacts".into())
            .text_size(rpx(TEXT_BODY))
            .text_color(c::FG())
            .child(section().pb_0().child(field));

        let (files, documents): (Vec<_>, Vec<_>) = rows
            .chunk_by(|a, b| a.group == b.group)
            .enumerate()
            .filter(|(_, versions)| versions.iter().any(|row| row.matches(&query)))
            .partition(|(_, versions)| versions[0].file.is_some());
        if files.is_empty() && documents.is_empty() {
            page = page.child(empty(
                "search",
                "No matching artifacts",
                "Try another title or file type.",
            ));
        }
        let mut divided = false;
        for (title, groups) in [("Session artifacts", documents), ("Linked files", files)] {
            if groups.is_empty() {
                continue;
            }
            let mut section = section()
                .when(divided, |s| s.border_t_1().border_color(c::BORDER_SOFT()))
                .child(
                    div()
                        .debug_selector(|| "checkout-artifacts-heading".into())
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(rpx(CONTROL_H + SPACE_XS))
                        .mb(rpx(SPACE_SM))
                        .text_size(rpx(TEXT_SMALL))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                        .child(
                            div()
                                .text_color(c::FG_DIM())
                                .text_size(rpx(TEXT_MICRO))
                                .child(groups.len().to_string()),
                        ),
                );
            divided = true;
            for (position, versions) in groups {
                section = section.child(self.history(position, versions, cx, open.clone()));
            }
            page = page.child(section);
        }
        page.into_any_element()
    }

    fn history<T: 'static>(
        &self,
        position: usize,
        versions: &[Revision<'_>],
        cx: &Context<T>,
        open: impl Fn(&mut T, &str, &mut Window, &mut Context<T>) + Clone + 'static,
    ) -> Div {
        let latest = &versions[0];
        let count = versions.len();
        let group = latest.group.to_owned();
        let expanded = self.0.borrow().expanded.contains(&group);
        let verb = if expanded { "Collapse" } else { "Expand" };
        let output = self.clone();
        let toggle = control(
            format!("checkout-versions-{group}"),
            format!("{verb} details and versions of {}", latest.title),
        )
        .debug_selector(move || format!("checkout-artifact-toggle-{position}"))
        .aria_expanded(expanded)
        .w_auto()
        .min_w(rpx(CONTROL_H))
        .gap(rpx(SPACE_SM))
        .text_size(rpx(TEXT_MICRO))
        .when(count > 1, |d| d.child(format!("v{count}")))
        .child(icon(
            if expanded { "chev-down" } else { "chev-right" },
            ICON_SM,
            c::FG_DIM(),
        ))
        .on_click(cx.listener(move |_, _, _, cx| {
            output.toggle(&group);
            cx.notify();
        }));
        let primary = latest
            .action(count, cx, open.clone())
            .debug_selector(|| "checkout-artifact-row".into())
            .flex_1()
            .h_auto()
            .items_start()
            .child(
                div()
                    .h(rpx(TITLE_LINE))
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .child(icon(latest.glyph(), ICON_MD, c::FG_DIM())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_XS))
                    .child(
                        div()
                            .whitespace_normal()
                            .when(!expanded, |d| d.line_clamp(2).text_ellipsis())
                            .debug_selector(move || format!("checkout-artifact-title-{position}"))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .line_height(rpx(TITLE_LINE))
                            .child(latest.title.to_owned()),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .text_size(rpx(TEXT_MICRO))
                            .line_height(rpx(SPACE_3XL))
                            .text_color(if latest.stale {
                                c::AMBER()
                            } else {
                                c::FG_DIM()
                            })
                            .child(latest.metadata(expanded && count > 1)),
                    ),
            )
            .when(
                matches!(
                    latest.file,
                    Some(FileOpening::Browser | FileOpening::External)
                ),
                |row| row.child(icon("external-link", ICON_SM, c::FG_DIM()).flex_shrink_0()),
            );
        let mut item = div()
            .min_w_0()
            .pt(rpx(SPACE_LG))
            .pb(rpx(if expanded { SPACE_SM } else { SPACE_LG }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(rpx(SPACE_LG))
                    .child(primary)
                    .child(toggle),
            );
        if expanded {
            let mut details = div()
                .ml(rpx(ICON_MD / 2.))
                .pl(rpx(SPACE_2XL + SPACE_XS))
                .mt(rpx(SPACE_SM))
                .min_w_0()
                .border_l_1()
                .border_color(c::BORDER_SOFT())
                .text_color(c::FG_DIM())
                .text_size(rpx(TEXT_MICRO))
                .child(
                    div()
                        .py(rpx(SPACE_SM))
                        .child(format!("Opens in {}", latest.destination())),
                )
                .when(count > 1, |d| {
                    d.child(div().py(rpx(SPACE_XS)).child("Earlier versions"))
                });
            for (offset, version) in versions.iter().enumerate().skip(1) {
                let number = count - offset;
                details = details.child(
                    version
                        .action(number, cx, open.clone())
                        .debug_selector(|| "checkout-artifact-version".into())
                        .text_size(rpx(TEXT_SMALL))
                        .h_auto()
                        .min_h(rpx(CONTROL_H + SPACE_SM))
                        .gap(rpx(SPACE_MD))
                        .child(icon("history", ICON_SM, c::FG_DIM()).flex_shrink_0())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .py(rpx(SPACE_SM))
                                .child(version.title.to_owned()),
                        )
                        .child(
                            div()
                                .text_size(rpx(TEXT_MICRO))
                                .text_color(c::FG_DIM())
                                .child(format!("v{number}")),
                        ),
                );
            }
            if latest.stale {
                details = details.child(format!(
                    "Source changed since this {}.",
                    latest.kind.to_lowercase()
                ));
            }
            item = item.child(details);
        }
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_distinguishes_latest_external_and_stale_outputs() {
        let mut row = Revision {
            id: "html",
            group: "doc",
            title: "Draft",
            kind: "HTML",
            updated_at: 0,
            file: Some(FileOpening::Browser),
            stale: false,
        };
        assert_eq!(row.metadata(true), "HTML · Browser · Latest");
        row.file = None;
        row.kind = "Review";
        row.stale = true;
        assert_eq!(row.metadata(false), "Review · Source changed");
    }

    #[test]
    fn badge_tracks_unseen_identities_within_the_owning_session() {
        let state = OutputState::default();
        state.observe(["old", "file"].into_iter());
        state.observe(["file", "old"].into_iter());
        assert!(!state.unseen());
        let mirror = state.clone();
        mirror.observe(["old", "new"].into_iter());
        assert!(state.unseen());
        assert!(!OutputState::default().unseen());
        mirror.observe(["old"].into_iter());
        assert!(!state.unseen());
    }

    #[gpui::test]
    fn title_and_history_open_distinct_revisions_with_duplicate_titles(
        cx: &mut gpui::TestAppContext,
    ) {
        #[derive(Default)]
        struct Probe {
            output: OutputState,
            opened: Vec<String>,
        }
        impl Render for Probe {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let row = |id, group| Revision {
                    id,
                    group,
                    title: "Identical title",
                    kind: "Report",
                    updated_at: 0,
                    file: None,
                    stale: false,
                };
                self.output.render(
                    &[
                        row("latest", "a"),
                        row("original", "a"),
                        row("separate", "b"),
                    ],
                    window,
                    cx,
                    |probe, id, _, _| probe.opened.push(id.to_owned()),
                )
            }
        }
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_reduce_motion(true);
            cx.set_global(crate::zoom::ZoomState::new(1.));
        });
        let (probe, cx) = cx.add_window_view(|_, _| Probe::default());
        cx.simulate_resize(gpui::size(gpui::px(280.), gpui::px(560.)));
        let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            let bounds = cx.debug_bounds(selector).unwrap();
            assert!(bounds.size.width > gpui::px(0.) && bounds.right() <= gpui::px(280.));
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            cx.run_until_parked();
        };
        click(cx, "checkout-artifact-toggle-0");
        click(cx, "checkout-artifact-toggle-1");
        assert!(probe.read_with(cx, |probe, _| probe.opened.is_empty()));
        click(cx, "checkout-artifact-version");
        click(cx, "checkout-artifact-title-0");
        click(cx, "checkout-artifact-title-1");
        probe.read_with(cx, |probe, _| {
            assert_eq!(probe.opened, ["original", "latest", "separate"]);
        });
    }
}
