//! Native workspace collection, search controls, and artifact actions.
use super::*;
use crate::views::{components, sidebar::session_history::highlighted_match_text};
use gpui_component::{
    input::Input,
    menu::{DropdownMenu, PopupMenuItem},
    Sizable,
};

const COLLECTION_MAX_W: f32 = 1000.;
const SEARCH_MIN_W: f32 = 150.;
const AGE_W: f32 = 78.;
const VERSION_W: f32 = 30.;

fn age(item: &Artifact) -> Div {
    div()
        .w(rpx(AGE_W))
        .flex_shrink_0()
        .text_right()
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .when(item.updated_at > 0, |d| {
            d.child(crate::views::codex_view::relative_message_time(
                item.updated_at,
            ))
        })
}

fn with_excerpt(identity: Div, result: &ResultRow, query: &str) -> Div {
    identity.when_some(result.excerpt.as_ref(), |d, excerpt| {
        d.child(
            div()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(highlighted_match_text(excerpt, query, 2)),
        )
    })
}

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
        for (index, versions) in state.results.iter().enumerate() {
            let result = &versions[0];
            let count = versions.len();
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
            let key = item.group_id();
            let expanded = count > 1 && state.is_expanded(key);
            if count == 1 {
                identity = with_excerpt(identity, result, &query);
            }
            let primary = self
                .control(
                    format!("workspace-artifact-{}", item.id),
                    format!("Open {} · {context}", item.title),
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
                .child(crate::views::components::description_icon(icon(
                    "file",
                    ICON_MD,
                    c::FG_DIM(),
                )))
                .child(identity)
                .when(count == 1, |d| d.child(age(item)));
            let header = div()
                .w_full()
                .flex()
                .items_center()
                .child(primary)
                .when(count > 1, |d| {
                    let verb = if expanded { "Collapse" } else { "Expand" };
                    d.child(
                        self.control(
                            format!("workspace-versions-{key}"),
                            format!("{verb} {count} versions of {}", item.title),
                            Action::ExpandWorkspaceArtifacts(Some(key.to_owned()), !expanded),
                            cx,
                        )
                        .debug_selector(move || format!("workspace-artifact-toggle-{index}"))
                        .w_auto()
                        .px(rpx(SPACE_LG))
                        .text_size(rpx(TEXT_SMALL))
                        .child(format!("{count} versions"))
                        .child(icon(
                            if expanded { "chev-down" } else { "chev-right" },
                            ICON_SM,
                            c::FG_DIM(),
                        )),
                    )
                    .child(div().px(rpx(SPACE_LG)).child(age(item)))
                });
            let mut group = div()
                .w_full()
                .border_b_1()
                .border_color(c::BORDER_SOFT())
                .child(header);
            if expanded {
                let mut history = div().relative().pb(rpx(SPACE_LG)).child(
                    div()
                        .absolute()
                        .left(rpx(SPACE_LG + CONTROL_H / 2.))
                        .top_0()
                        .bottom(rpx(SPACE_LG))
                        .border_l_1()
                        .border_color(c::BORDER_SOFT()),
                );
                for (offset, version) in versions.iter().enumerate() {
                    let revision = &state.rows[version.index].artifact;
                    let number = count - offset;
                    let latest = offset == 0;
                    let label = if latest { "Latest, " } else { "" };
                    let title = div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .text_color(c::FG())
                        .text_size(rpx(TEXT_BODY))
                        .child(highlighted_match_text(&revision.title, &query, 2));
                    history = history.child(
                        self.control(
                            format!("workspace-revision-{}", revision.id),
                            format!(
                                "{label}version {number} of {}, {}",
                                item.title, revision.title
                            ),
                            Action::OpenWorkspaceArtifact(revision.id.clone()),
                            cx,
                        )
                        .debug_selector(move || {
                            format!("workspace-artifact-version-{index}-{number}")
                        })
                        .w_full()
                        .h_auto()
                        .min_h(rpx(ROW_H))
                        .pl(rpx(SPACE_LG + (CONTROL_H - DOT_MD) / 2.))
                        .pr(rpx(SPACE_LG))
                        .py(rpx(SPACE_MD))
                        .gap(rpx(SPACE_2XL))
                        .text_size(rpx(TEXT_SMALL))
                        .child(
                            div()
                                .size(rpx(DOT_MD))
                                .flex_shrink_0()
                                .rounded_full()
                                .border_1()
                                .border_color(if latest { c::BLUE() } else { c::FG_DIM() })
                                .bg(if latest { c::BLUE() } else { c::BG() }),
                        )
                        .child(
                            div()
                                .w(rpx(VERSION_W))
                                .flex_shrink_0()
                                .child(format!("v{number}")),
                        )
                        .child(with_excerpt(title, version, &query))
                        .when(latest, |d| {
                            d.child(div().flex_shrink_0().text_color(c::BLUE()).child("Latest"))
                        })
                        .child(age(revision)),
                    );
                }
                group = group.child(history);
            }
            list = list.child(group);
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
                    .when(state.versioned_ids().next().is_some(), |d| {
                        let all_open = state.versioned_ids().all(|key| state.is_expanded(key));
                        let label = if all_open {
                            "Collapse all"
                        } else {
                            "Expand all"
                        };
                        d.child(
                            self.control(
                                "workspace-artifact-toggle-all",
                                label,
                                Action::ExpandWorkspaceArtifacts(None, !all_open),
                                cx,
                            )
                            .debug_selector(|| "workspace-artifact-toggle-all".into())
                            .w_auto()
                            .px(rpx(SPACE_LG))
                            .text_size(rpx(TEXT_SMALL))
                            .child(label),
                        )
                    }),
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
                    .child(components::content_header_title("Artifacts")),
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
