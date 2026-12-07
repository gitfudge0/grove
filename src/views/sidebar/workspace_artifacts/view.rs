//! Native workspace collection, search controls, and single-action result rows.
use super::*;
use crate::views::{components, sidebar::session_history::highlighted_match_text};
use gpui_component::{
    input::Input,
    menu::{DropdownMenu, PopupMenuItem},
    Sizable,
};

const COLLECTION_MAX_W: f32 = 1000.;
const SEARCH_MIN_W: f32 = 150.;

impl Sidebar {
    fn artifact_filter_button(
        &self,
        project: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.workspace_artifacts;
        let options = state.choices(project);
        let selected = if project {
            &state.project
        } else {
            &state.checkout
        }
        .clone();
        let (id, all, glyph) = if project {
            (
                "workspace-artifacts-project",
                "All projects",
                "project-diamond",
            )
        } else {
            (
                "workspace-artifacts-worktree",
                "All worktrees",
                "git-branch",
            )
        };
        let label = selected
            .as_ref()
            .and_then(|k| options.get(k))
            .cloned()
            .unwrap_or_else(|| all.into());
        let mut choices = vec![(None, all.to_string())];
        let mut named = options.into_iter().collect::<Vec<_>>();
        named.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        choices.extend(named.into_iter().map(|(k, v)| (Some(k), v)));
        let owner = cx.entity().downgrade();
        let button = components::dense_action_with_colors(
            id,
            label,
            c::FIELD_FILL(),
            c::FG_DIM(),
            c::BG_HOVER(),
            window,
            cx,
        )
        .h(rpx(ROW_MIN_H))
        .dropdown_caret(true)
        .icon(gpui_component::Icon::default().path(format!("icons/{glyph}.svg")))
        .dropdown_menu(move |menu, window, _| {
            let mut menu = components::dropdown_menu(menu, window);
            for (key, label) in &choices {
                let (owner, key) = (owner.clone(), key.clone());
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(key == selected)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                this.workspace_artifacts
                                    .select_filter(project, key.clone(), cx);
                                cx.notify();
                            });
                        }),
                );
            }
            menu.scrollable(true)
        });
        components::compact_field_well(false)
            .px_0()
            .debug_selector(move || id.into())
            .child(button)
            .into_any_element()
    }

    pub(in crate::views::sidebar) fn render_workspace_artifacts(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = &self.workspace_artifacts;
        let query = state.query(cx);
        let mut list = div()
            .id("workspace-artifact-scroll")
            .track_scroll(&state.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (index, result) in state.results.iter().enumerate() {
            let row = &state.rows[result.index];
            let item = &row.artifact;
            let owner = if item.project.is_empty() {
                "No project"
            } else {
                &item.project
            };
            let context = format!(
                "{} · {owner} / {} · {}",
                item.kind, row.checkout_name, item.conversation
            );
            let mut identity = div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_XS))
                .child(
                    div()
                        .text_color(c::FG())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(highlighted_match_text(&item.title, &query, 1)),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(context.clone()),
                );
            if let Some(excerpt) = &result.excerpt {
                identity = identity.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(highlighted_match_text(excerpt, &query, 2)),
                );
            }
            let open = self
                .control(
                    format!("workspace-artifact-{}", item.id),
                    format!("Open {} externally · {context}", item.title),
                    Action::OpenWorkspaceArtifact(item.id.clone()),
                    cx,
                )
                .debug_selector(move || format!("workspace-artifact-row-{index}"))
                .flex_1()
                .min_w_0()
                .h_auto()
                .py(rpx(SPACE_2XL))
                .px(rpx(SPACE_LG))
                .justify_start()
                .gap(rpx(SPACE_LG))
                .text_size(rpx(TEXT_BODY))
                .child(icon("file", ICON_MD, c::FG_DIM()))
                .child(identity)
                .when(item.updated_at > 0, |r| {
                    r.child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(crate::views::codex_view::relative_message_time(
                                item.updated_at,
                            )),
                    )
                });
            let mut controls = div()
                .flex()
                .items_center()
                .w_full()
                .border_b_1()
                .border_color(c::BORDER_SOFT())
                .child(open);
            if let Some(reference) = item.shareable_publication().cloned() {
                controls = controls.child(
                    components::transcript_action(
                        ("share-workspace-artifact", index),
                        "Share",
                        false,
                        window,
                        cx,
                    )
                    .icon(
                        gpui_component::Icon::default()
                            .path("icons/external-link.svg")
                            .size(rpx(ICON_SM)),
                    )
                    .tooltip(format!("Share {}", item.title))
                    .on_click(move |_, _, cx| {
                        crate::views::artifact_sharing::open(Some(reference.clone()), cx);
                    }),
                );
            }
            list = list.child(controls);
        }
        let search =
            components::search_field_well(state.input.read(cx).focus_handle(cx).is_focused(window))
                .debug_selector(|| "workspace-artifacts-search".into())
                .flex_1()
                .min_w(rpx(SEARCH_MIN_W))
                .child(icon("search", ICON_MD, c::FG_DIM()))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&state.input)
                            .small()
                            .text_size(rpx(TEXT_BODY))
                            .file_drop_overlay(components::file_drop_overlay())
                            .aria_label("Search artifact titles and content")
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .p_0(),
                    ),
                );
        let workspace = cx
            .global::<SettingsState>()
            .store
            .workspaces
            .name(self.active_workspace)
            .to_string();
        let filtered = !query.is_empty() || state.project.is_some() || state.checkout.is_some();
        let mut body = div()
            .size_full()
            .max_w(rpx(COLLECTION_MAX_W))
            .px(rpx(SPACE_20))
            .py(rpx(SPACE_3XL))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .child(
                div()
                    .text_size(rpx(TEXT_DISPLAY))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Workspace artifacts"),
            )
            .child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(workspace),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .child(search)
                    .child(self.artifact_filter_button(true, window, cx))
                    .child(self.artifact_filter_button(false, window, cx)),
            );
        if let Some(error) = &state.error {
            body = body
                .child(div().text_color(c::FORM_ERROR()).child(error.clone()))
                .child(
                    self.control(
                        "retry-artifact-catalog",
                        "Retry loading artifacts",
                        Action::RefreshWorkspaceArtifacts,
                        cx,
                    )
                    .w_auto()
                    .child("Retry"),
                );
        } else if state.loading && state.rows.is_empty() {
            body = body.child(div().text_color(c::FG_DIM()).child("Loading artifacts…"));
        } else {
            let count = state.results.len();
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(rpx(SPACE_LG))
                    .border_b_1()
                    .border_color(c::BORDER_SOFT())
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(format!(
                        "{count} artifact{}",
                        if count == 1 { "" } else { "s" }
                    ))
                    .child("Recently updated"),
            );
            if count == 0 {
                body = body.child(
                    div()
                        .py(rpx(SPACE_20))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(rpx(SPACE_LG))
                        .debug_selector(|| "workspace-artifacts-empty".into())
                        .child(if filtered {
                            "No matching artifacts"
                        } else {
                            "No artifacts in this workspace yet"
                        })
                        .when(filtered, |empty| {
                            empty.child(
                                self.control(
                                    "artifact-reset",
                                    "Clear search and filters",
                                    Action::ClearWorkspaceArtifactFilters,
                                    cx,
                                )
                                .debug_selector(|| "workspace-artifacts-reset".into())
                                .w_auto()
                                .px(rpx(SPACE_LG))
                                .child("Clear search and filters"),
                            )
                        }),
                );
            } else {
                body = body.child(list);
            }
        }
        div()
            .debug_selector(|| "workspace-artifacts".into())
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                components::content_header()
                    .h(rpx(HEAD_H))
                    .px(rpx(SPACE_3XL))
                    .gap(rpx(SPACE_LG))
                    .child(icon("gallery", ICON_MD, c::FG_DIM()))
                    .child(components::content_header_title("Artifacts"))
                    .child(
                        components::transcript_action(
                            "manage-artifact-links",
                            "Shared links",
                            false,
                            window,
                            cx,
                        )
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/gallery.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(|_, _, cx| crate::views::artifact_sharing::open(None, cx)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(body),
            )
            .into_any_element()
    }
}
