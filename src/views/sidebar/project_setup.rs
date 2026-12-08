//! Retained two-step project setup, scoped to the workspace that opened it.
use crate::add_project::remote;
use crate::{
    add_project::{self, ChooseOutcome, GitProbe, SubmitOutcome},
    icons::icon,
    modal::{AddProjectState, AddProjectStep},
    project_service::ProjectService,
    settings::SettingsState,
    theme as c,
    views::{
        components::{form_action, form_actions, project_form_field},
        motion, rpx,
        tokens::*,
    },
};
use gpui::{
    div, prelude::*, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription,
    Window,
};
use gpui_component::{
    input::{InputEvent, InputState},
    scroll::ScrollableElement,
    Disableable,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use grove_core::storage::identity::{ProjectAppearance, ProjectIdentity, COLOR_COUNT, SYMBOLS};

const ICON_CHOICE_SIZE: f32 = 28.;
const COLOR_SWATCH_SIZE: f32 = 12.;

const SUGGESTION_PATH_MAX_W: f32 = 210.;
const SUGGESTION_H: f32 = 38.;
const MAX_SUGGESTIONS: usize = 8;

/// Browse is a dense field action, sharing the complete compact recipe.
pub(super) fn browse_action(window: &Window, cx: &App) -> gpui_component::button::Button {
    crate::views::components::dense_action_with_colors(
        "project-browse",
        "Browse",
        c::FIELD_FILL(),
        c::FG(),
        c::BG_HOVER(),
        window,
        cx,
    )
    .icon(gpui_component::Icon::default().path("icons/folder.svg"))
}

fn readonly_project_field(id: &'static str, label: &'static str, value: String) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .h(rpx(FIELD_H))
        .px(rpx(FIELD_INSET_X))
        .rounded(rpx(RADIUS_PANEL))
        .bg(c::FIELD_FILL())
        .border_1()
        .border_color(c::BORDER_SOFT())
        .flex()
        .flex_col()
        .justify_center()
        .child(
            div()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(label),
        )
        .child(crate::views::components::readonly_value(id, value))
}

pub(in crate::views) enum ProjectSetupEvent {
    Completed { path: String, workspace: u64 },
    Cancelled,
}
pub(in crate::views) struct ProjectSetup {
    workspace: u64,
    service: Entity<ProjectService>,
    state: AddProjectState,
    probe: GitProbe,
    path_input: Entity<InputState>,
    name_input: Entity<InputState>,
    url_input: Entity<InputState>,
    destination_input: Entity<InputState>,
    remote: bool,
    suggested_destination: String,
    other_name: String,
    other_appearance: Option<ProjectAppearance>,
    destination_error: bool,
    cancel_clone: Option<Arc<AtomicBool>>,
    checkout_ready: bool,
    suggestions: Vec<String>,
    suggestions_dismissed: bool,
    focus: FocusHandle,
    busy: bool,
    settings_compact: bool,
    appearance: Option<ProjectAppearance>,
    appearance_focus: Vec<FocusHandle>,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<ProjectSetupEvent> for ProjectSetup {}
impl Focusable for ProjectSetup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.state.step == AddProjectStep::PickSource {
            if self.remote {
                self.url_input.focus_handle(cx)
            } else {
                self.path_input.focus_handle(cx)
            }
        } else {
            self.name_input.focus_handle(cx)
        }
    }
}
impl ProjectSetup {
    pub(in crate::views) fn update_settings_layout(
        &mut self,
        compact: bool,
        cx: &mut Context<Self>,
    ) {
        if self.settings_compact != compact {
            self.settings_compact = compact;
            cx.notify();
        }
    }

    pub(in crate::views) fn owns_settings_key(
        &self,
        stroke: &gpui::Keystroke,
        window: &Window,
        cx: &App,
    ) -> bool {
        self.focus.contains_focused(window, cx)
            && (stroke.key == "escape"
                || stroke.key == "tab"
                    && !stroke.modifiers.shift
                    && self.state.step == AddProjectStep::PickSource
                    && self.path_input.focus_handle(cx).is_focused(window)
                    && !self.suggestions_dismissed
                    && !self.suggestions.is_empty())
    }

    pub(in crate::views) fn is_pending(&self) -> bool {
        self.busy
    }

    pub(in crate::views) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        workspace: u64,
        service: Entity<ProjectService>,
        compact: bool,
    ) -> Self {
        let mut state = add_project::opened();
        state.path.clear();
        state.init_git = false;
        let path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("~/Projects/my-project"));
        path_input.update(cx, |input, cx| {
            input.set_value(state.path.clone(), window, cx);
        });
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("my-project"));
        let url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://example.com/team/project.git")
        });
        let destination_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("~/Projects/my-project"));
        let subscriptions = vec![
            cx.subscribe_in(
                &url_input,
                window,
                |this: &mut Self, _, event, window, cx| {
                    if this.busy || !this.remote {
                        return;
                    }
                    match event {
                        InputEvent::Change => {
                            this.state.note = None;
                            let current = this.destination_input.read(cx).value();
                            if current.is_empty() || current.as_ref() == this.suggested_destination
                            {
                                if let Ok(name) =
                                    remote::repository_name(this.url_input.read(cx).value().trim())
                                {
                                    let parent = if std::path::Path::new(
                                        &add_project::shellexpand_tilde("~/Projects"),
                                    )
                                    .is_dir()
                                    {
                                        "~/Projects"
                                    } else {
                                        "~"
                                    };
                                    this.suggested_destination = format!("{parent}/{name}");
                                    this.destination_input.update(cx, |input, cx| {
                                        input.set_value(
                                            this.suggested_destination.clone(),
                                            window,
                                            cx,
                                        );
                                    });
                                }
                            }
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } => this.choose(window, cx),
                        _ => {}
                    }
                },
            ),
            cx.subscribe_in(
                &destination_input,
                window,
                |this: &mut Self, _, event, window, cx| {
                    if this.busy || !this.remote {
                        return;
                    }
                    match event {
                        InputEvent::Change => {
                            this.state.note = None;
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } => this.choose(window, cx),
                        _ => {}
                    }
                },
            ),
            cx.subscribe_in(
                &path_input,
                window,
                |this: &mut Self, _, event, window, cx| match event {
                    InputEvent::Change if !this.busy => {
                        this.state.path = this.path_input.read(cx).value().to_string();
                        this.state.note = None;
                        this.state.dir_sel = 0;
                        this.refresh_suggestions();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if !this.busy => {
                        let path = this.path_input.read(cx).value().to_string();
                        if std::path::Path::new(&add_project::shellexpand_tilde(&path)).is_dir() {
                            this.choose(window, cx);
                        } else if !this.suggestions_dismissed && !this.suggestions.is_empty() {
                            this.pick_suggestion(this.state.dir_sel, window, cx);
                        } else {
                            this.choose(window, cx);
                        }
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &name_input,
                window,
                |this: &mut Self, _, event, window, cx| match event {
                    InputEvent::Change if !this.busy => {
                        this.state.name = this.name_input.read(cx).value().to_string();
                        this.state.note = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if !this.busy => this.submit(window, cx),
                    _ => {}
                },
            ),
        ];
        path_input.update(cx, |input, cx| input.focus(window, cx));
        let mut result = Self {
            workspace,
            service,
            state,
            probe: GitProbe::NotRepo,
            path_input,
            name_input,
            url_input,
            destination_input,
            remote: false,
            suggested_destination: String::new(),
            other_name: String::new(),
            other_appearance: None,
            destination_error: false,
            cancel_clone: None,
            checkout_ready: false,
            suggestions: Vec::new(),
            suggestions_dismissed: false,
            focus: cx.focus_handle(),
            busy: false,
            settings_compact: compact,
            appearance: None,
            appearance_focus: (0..SYMBOLS.len() + usize::from(COLOR_COUNT))
                .map(|_| cx.focus_handle())
                .collect(),
            _subscriptions: subscriptions,
        };
        result.refresh_suggestions();
        result
    }
    fn render_icon_choices(&self, current: ProjectIdentity, cx: &mut Context<Self>) -> gpui::Div {
        let mut section = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG));
        for (is_color, label) in [(false, "Symbol"), (true, "Color")] {
            let mut row = div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(rpx(SPACE_SM))
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(label),
                );
            let count = if is_color {
                usize::from(COLOR_COUNT)
            } else {
                SYMBOLS.len()
            };
            for index in 0..count {
                let names = ["Teal", "Copper", "Slate", "Rose", "Olive", "Neutral"];
                let name = if is_color {
                    names[index]
                } else {
                    SYMBOLS[index].1
                };
                let selected = index
                    == usize::from(if is_color {
                        current.color
                    } else {
                        current.symbol
                    });
                let focus_index = if is_color {
                    SYMBOLS.len() + index
                } else {
                    index
                };
                row = row.child(
                    crate::views::components::settings_control(
                        (
                            if is_color {
                                "setup-color"
                            } else {
                                "setup-symbol"
                            },
                            index,
                        ),
                        name,
                        selected,
                        !self.busy,
                    )
                    .p_0()
                    .size(rpx(ICON_CHOICE_SIZE))
                    .justify_center()
                    .bg(if selected {
                        c::BG_HOVER()
                    } else {
                        gpui::transparent_black()
                    })
                    .border_color(if selected {
                        c::BORDER_STRONG()
                    } else {
                        gpui::transparent_black()
                    })
                    .focus_visible(|style| style.border_color(c::FG_DIM()))
                    .track_focus(&self.appearance_focus[focus_index])
                    .tooltip(move |window, cx| {
                        crate::views::components::tooltip(name, window).build(window, cx)
                    })
                    .child(if is_color {
                        div()
                            .size(rpx(COLOR_SWATCH_SIZE))
                            .rounded_full()
                            .bg(c::PROJECT_IDENTITY(index as u8))
                            .into_any_element()
                    } else {
                        icon(
                            SYMBOLS[index].0,
                            ICON_SM,
                            c::PROJECT_IDENTITY(current.color),
                        )
                        .into_any_element()
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.busy {
                            return;
                        }
                        this.appearance_focus[focus_index].focus(window, cx);
                        this.select_appearance(is_color, index, cx);
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if !this.busy
                                && !event.is_held
                                && matches!(event.keystroke.key.as_str(), "enter" | "space")
                            {
                                this.select_appearance(is_color, index, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        },
                    )),
                );
            }
            if is_color {
                row = row.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(
                            ["Teal", "Copper", "Slate", "Rose", "Olive", "Neutral"]
                                [usize::from(current.color)],
                        ),
                );
            }
            section = section.child(row);
        }
        section
    }
    fn select_appearance(&mut self, color: bool, index: usize, cx: &mut Context<Self>) {
        if let Some(appearance) = &mut self.appearance {
            let mut current = appearance.current();
            if color {
                current.color = index as u8;
            } else {
                current.symbol = index as u8;
            }
            appearance.custom = Some(current);
        }
        cx.notify();
    }
    fn refresh_suggestions(&mut self) {
        self.suggestions = if self.remote || self.state.path.trim().is_empty() {
            Vec::new()
        } else {
            add_project::list_dirs(&self.state.path)
                .into_iter()
                .take(MAX_SUGGESTIONS)
                .collect()
        };
        self.suggestions_dismissed = false;
    }
    fn set_remote(&mut self, remote: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.state.step != AddProjectStep::PickSource {
            return;
        }
        if self.remote != remote {
            std::mem::swap(&mut self.state.name, &mut self.other_name);
            std::mem::swap(&mut self.appearance, &mut self.other_appearance);
        }
        self.remote = remote;
        self.state.note = None;
        if remote {
            self.suggestions.clear();
            self.url_input
                .update(cx, |input, cx| input.focus(window, cx));
        } else {
            self.state.path = self.path_input.read(cx).value().to_string();
            self.refresh_suggestions();
            self.path_input
                .update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.state.step != AddProjectStep::PickSource {
            return;
        }
        if self.remote {
            let url = self.url_input.read(cx).value();
            self.destination_error = false;
            let result = remote::repository_name(url.trim()).and_then(|name| {
                self.destination_error = true;
                let path = remote::destination(self.destination_input.read(cx).value().trim())?;
                self.state.path = path;
                self.state.step = AddProjectStep::Details;
                self.state.note = None;
                self.state.init_git = false;
                if self.state.name.trim().is_empty() {
                    self.state.name = name;
                }
                self.name_input.update(cx, |input, cx| {
                    input.set_value(self.state.name.clone(), window, cx);
                    input.focus(window, cx);
                });
                Ok(())
            });
            if let Err(error) = result {
                self.state.note = Some(error);
            }
            cx.notify();
            return;
        }
        self.state.path = self.path_input.read(cx).value().to_string();
        match add_project::choose_typed(&mut self.state) {
            ChooseOutcome::Advanced(probe) => {
                self.probe = probe;
                self.state.init_git = matches!(self.probe, GitProbe::NotRepo);
                if self.state.name.trim().is_empty() {
                    self.state.name = add_project::path_basename(&self.state.path);
                }
                self.name_input.update(cx, |input, cx| {
                    input.set_value(self.state.name.clone(), window, cx);
                    input.focus(window, cx);
                });
            }
            ChooseOutcome::Rejected => {}
        }
        cx.notify();
    }
    fn pick_suggestion(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.suggestions.get(index).cloned() else {
            return;
        };
        self.path_input.update(cx, |input, cx| {
            input.set_value(format!("{path}/"), window, cx);
            input.focus(window, cx);
        });
        self.state.path = format!("{path}/");
        self.state.dir_sel = 0;
        self.refresh_suggestions();
        cx.notify();
    }
    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let remote = self.remote;
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if remote {
                    "Choose parent folder"
                } else {
                    "Choose project folder"
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.first() else {
                return;
            };
            let path = path.to_string_lossy().to_string();
            let _ = this.update_in(cx, |this, window, cx| {
                if this.busy
                    || this.remote != remote
                    || this.state.step != AddProjectStep::PickSource
                {
                    return;
                }
                if remote {
                    let leaf = remote::repository_name(this.url_input.read(cx).value().trim())
                        .unwrap_or_else(|_| "my-project".into());
                    let dest = std::path::Path::new(&path).join(leaf);
                    this.destination_input.update(cx, |input, cx| {
                        input.set_value(dest.to_string_lossy().to_string(), window, cx);
                        input.focus(window, cx);
                    });
                    this.state.note = None;
                    cx.notify();
                    return;
                }
                this.path_input
                    .update(cx, |input, cx| input.set_value(path, window, cx));
                this.choose(window, cx);
            });
        })
        .detach();
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.state.name = self.name_input.read(cx).value().to_string();
        if self.checkout_ready {
            return;
        }
        add_project::change_source(&mut self.state);
        if self.remote {
            self.set_remote(true, window, cx);
            return;
        }
        self.path_input.update(cx, |input, cx| {
            input.set_value(self.state.path.clone(), window, cx);
            input.focus(window, cx);
        });
        self.refresh_suggestions();
        cx.notify();
    }
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.state.step != AddProjectStep::Details {
            return;
        }
        self.state.name = self.name_input.read(cx).value().to_string();
        let store = &cx.global::<SettingsState>().store;
        if !store
            .workspaces
            .rows
            .iter()
            .any(|workspace| workspace.id == self.workspace)
        {
            self.state.note = Some(
                "The destination workspace no longer exists. Cancel and choose a workspace.".into(),
            );
            cx.notify();
            return;
        }
        if (!self.remote || self.checkout_ready) && !std::path::Path::new(&self.state.path).is_dir()
        {
            if self.checkout_ready {
                self.checkout_ready = false;
                self.state.step = AddProjectStep::PickSource;
                self.destination_error = true;
                self.destination_input
                    .update(cx, |input, cx| input.focus(window, cx));
                self.state.note = Some(
                    "The checkout folder is missing. Choose a destination to clone again.".into(),
                );
            } else {
                self.state.note = Some(
                    "The selected folder no longer exists. Go back and choose another folder."
                        .into(),
                );
            }
            cx.notify();
            return;
        }
        let existing = store
            .projects
            .iter()
            .map(|project| {
                (
                    project.name.clone(),
                    fs_err::canonicalize(&project.path).map_or_else(
                        |_| project.path.clone(),
                        |path| path.to_string_lossy().into_owned(),
                    ),
                )
            })
            .collect::<Vec<_>>();
        let SubmitOutcome::Register {
            name,
            path,
            init_git,
        } = add_project::validate_submit(&mut self.state, &self.probe, &existing)
        else {
            cx.notify();
            return;
        };
        if !grove_core::git::valid_project_name(&name) {
            self.state.note =
                Some("Enter a valid project name without slashes or consecutive dots.".into());
            cx.notify();
            return;
        }
        let clone_request = (self.remote && !self.checkout_ready).then(|| {
            let cancel = Arc::new(AtomicBool::new(false));
            self.cancel_clone = Some(cancel.clone());
            (self.url_input.read(cx).value().trim().to_owned(), cancel)
        });
        let cloning = clone_request.is_some();
        self.busy = true;
        self.state.note = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let init_path = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some((url, cancel)) = clone_request {
                        remote::clone_repository(&url, &init_path, &cancel)
                    } else if init_git {
                        grove_core::git::init_if_needed(&init_path)
                            .map_err(|error| error.to_string())
                    } else {
                        Ok(())
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                if let Err(error) = result {
                    this.cancel_clone = None;
                    let cancelled = cloning && error == remote::CANCELLED;
                    if cloning && !cancelled {
                        this.state.step = AddProjectStep::PickSource;
                        this.destination_error = remote::destination(&path).is_err();
                        let target = if this.destination_error {
                            &this.destination_input
                        } else {
                            &this.url_input
                        };
                        target.update(cx, |input, cx| input.focus(window, cx));
                    } else {
                        this.name_input
                            .update(cx, |input, cx| input.focus(window, cx));
                    }
                    this.state.note = if cloning {
                        (!cancelled).then_some(error)
                    } else {
                        Some(format!("Could not initialize Git: {error}"))
                    };
                    cx.notify();
                    return;
                }
                this.cancel_clone = None;
                this.checkout_ready |= cloning;
                let result = this.service.update(cx, |service, cx| {
                    service.register_project_with_appearance(
                        name,
                        path.clone(),
                        this.workspace,
                        this.appearance,
                        cx,
                    )
                });
                match result {
                    Ok(_) => cx.emit(ProjectSetupEvent::Completed {
                        path,
                        workspace: this.workspace,
                    }),
                    Err(error) => {
                        this.state.note = Some(if this.checkout_ready {
                            format!(
                                "The checkout is ready at {path}. Could not add project: {error}"
                            )
                        } else {
                            error
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Drop for ProjectSetup {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel_clone {
            cancel.store(true, Ordering::Release);
        }
    }
}
impl Render for ProjectSetup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui::FontWeight;
        use gpui_component::input::Input;
        let source = self.state.step == AddProjectStep::PickSource;
        let error = self.state.note.clone();
        let body_heading = if source {
            "Add project"
        } else {
            "Project details"
        };
        let body_description = if self.remote && source {
            "Choose a repository and where to clone it."
        } else if self.remote {
            "Confirm the name and checkout location."
        } else if source {
            "Choose the folder Grove should manage."
        } else {
            "Confirm the name and repository state before adding it."
        };
        let mut fields = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL));
        if source {
            let mut sources = div().flex().gap(rpx(SPACE_SM));
            for (remote, label, id) in [
                (false, "Local folder", "setup-source-local"),
                (true, "Repository URL", "setup-source-url"),
            ] {
                sources = sources.child(
                    crate::views::components::settings_control(
                        id,
                        label,
                        self.remote == remote,
                        true,
                    )
                    .child(label)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_remote(remote, window, cx)),
                    )
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if !event.is_held
                                && matches!(event.keystroke.key.as_str(), "enter" | "space")
                            {
                                this.set_remote(remote, window, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        },
                    )),
                );
            }
            fields = fields.child(sources);
            let mut path_error = error.as_deref();
            if self.remote {
                let url_error = if self.destination_error {
                    None
                } else {
                    path_error.take()
                };
                fields = fields.child(project_form_field(
                    "setup-repo-url",
                    "Repository URL",
                    &self.url_input,
                    url_error,
                    window,
                    cx,
                ));
            }
            let (path_label, path_input) = if self.remote {
                ("Clone into", &self.destination_input)
            } else {
                ("Project folder", &self.path_input)
            };
            let path_focused = path_input.read(cx).focus_handle(cx).is_focused(window);
            let path_fill = if path_focused {
                c::BG_HOVER()
            } else {
                c::FIELD_FILL()
            };
            let path_field = div()
                .id("setup-path")
                .debug_selector(|| "setup-path".into())
                .role(gpui::Role::Group)
                .aria_label(path_label)
                .when_some(path_error, |row, message| {
                    row.aria_description(message.to_string())
                })
                .min_w_0()
                .w_full()
                .h(rpx(FIELD_H))
                .px(rpx(FIELD_INSET_X))
                .rounded(rpx(RADIUS_PANEL))
                .border_1()
                .border_color(if path_error.is_some() {
                    c::FORM_ERROR()
                } else {
                    c::BORDER_SOFT()
                })
                .bg(path_fill)
                .flex()
                .items_center()
                .gap(rpx(SPACE_LG))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .child(
                            div()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(path_label),
                        )
                        .child(
                            Input::new(path_input)
                                .file_drop_overlay(crate::views::components::file_drop_overlay())
                                .aria_label(path_label)
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .text_size(rpx(FORM_VALUE_SIZE))
                                .text_color(c::FG())
                                .p_0(),
                        ),
                )
                .child(browse_action(window, cx).on_click(cx.listener(Self::browse_click)));
            fields = fields.child(crate::views::components::attached_validation(
                "setup-path-validation",
                path_field,
                path_error,
            ));
            if self.remote && path_error.is_some() {
                let target =
                    add_project::shellexpand_tilde(self.destination_input.read(cx).value().trim());
                if std::path::Path::new(&target).is_dir() {
                    fields = fields.child(
                        form_action(
                            "use-existing-project",
                            "Use local folder",
                            false,
                            window,
                            cx,
                        )
                        .icon(gpui_component::Icon::default().path("icons/folder.svg"))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.set_remote(false, window, cx);
                                this.path_input.update(cx, |input, cx| {
                                    input.set_value(target.clone(), window, cx);
                                });
                                this.choose(window, cx);
                            },
                        )),
                    );
                }
            }
            if error.is_none() && !self.remote {
                fields = fields.child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child("Grove uses this folder as the project root. Nothing is moved."),
                );
            }
            if !self.remote && !self.suggestions_dismissed && !self.suggestions.is_empty() {
                let mut suggestions = div()
                    .id("project-folder-suggestions")
                    .role(gpui::Role::ListBox)
                    .aria_label("Matching folders")
                    .w_full()
                    .max_h(rpx(SUGGESTION_H * MAX_SUGGESTIONS as f32))
                    .p(rpx(SPACE_SM))
                    .rounded(rpx(RADIUS_PANEL))
                    .border_1()
                    .border_color(c::BORDER_SOFT())
                    .bg(c::FIELD_FILL())
                    .overflow_y_scrollbar();
                for (index, path) in self.suggestions.iter().enumerate() {
                    let path = path.clone();
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map_or_else(|| path.clone(), |part| part.to_string_lossy().into_owned());
                    suggestions = suggestions.child(
                        div()
                            .id(("project-folder", index))
                            .role(gpui::Role::ListBoxOption)
                            .aria_label(path.clone())
                            .aria_selected(index == self.state.dir_sel)
                            .tab_index(if index == self.state.dir_sel { 0 } else { -1 })
                            .h(rpx(SUGGESTION_H))
                            .px(rpx(SPACE_LG))
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_LG))
                            .rounded(rpx(RADIUS_CONTROL))
                            .when(index == self.state.dir_sel, |row| row.bg(c::BG_HOVER()))
                            .hover(|row| row.bg(c::BG_HOVER()).text_color(c::FG()))
                            .child(icon("folder", ICON_SM, c::FG_DIM()))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_size(rpx(TEXT_BODY))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .max_w(rpx(SUGGESTION_PATH_MAX_W))
                                    .truncate()
                                    .font_family(crate::fonts::UI_FAMILY)
                                    .text_size(rpx(TEXT_MICRO))
                                    .text_color(c::FG_DIM())
                                    .child(path),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_suggestion(index, window, cx);
                            }))
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        && !event.is_held
                                    {
                                        this.pick_suggestion(index, window, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                    );
                }
                fields = fields.child(suggestions).child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_MUTE())
                        .child("↑ ↓ choose · Tab accept · Esc dismiss"),
                );
            }
        } else {
            let appearance = self
                .appearance
                .get_or_insert_with(|| {
                    let store = &cx.global::<SettingsState>().store;
                    let occupied = store
                        .projects
                        .iter()
                        .filter(|p| store.project_workspace_id(&p.path) == self.workspace)
                        .map(|p| store.project_appearance(&p.path).current())
                        .collect::<Vec<_>>();
                    ProjectAppearance {
                        automatic: ProjectIdentity::assign(&self.state.path, &occupied),
                        custom: None,
                    }
                })
                .current();
            let name_field = if self.remote && self.busy {
                readonly_project_field("setup-name-busy", "Project name", self.state.name.clone())
                    .into_any_element()
            } else {
                project_form_field(
                    "setup-name",
                    "Project name",
                    &self.name_input,
                    error.as_deref(),
                    window,
                    cx,
                )
                .into_any_element()
            };
            fields = fields
                .child(name_field)
                .child(self.render_icon_choices(appearance, cx));
            if self.remote {
                fields = fields.child(readonly_project_field(
                    "setup-repository-value",
                    "Repository URL",
                    self.url_input.read(cx).value().trim().to_owned(),
                ));
            }
            fields = fields.child(readonly_project_field(
                "setup-folder-value",
                "Project folder",
                self.state.path.clone(),
            ));
            if !self.remote {
                match &self.probe {
                    GitProbe::Repo { branch } => {
                        fields = fields.child(
                            div()
                                .min_w_0()
                                .py(rpx(SPACE_2XL))
                                .border_b_1()
                                .border_color(c::BORDER_SOFT())
                                .flex()
                                .items_center()
                                .gap(rpx(SPACE_2XL))
                                .child(crate::views::status::mark(
                                    "setup-git-detected",
                                    crate::views::status::StatusKind::Success,
                                    ICON_SM,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(rpx(SPACE_SM))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(
                                                    crate::views::status::StatusKind::Success
                                                        .color(),
                                                )
                                                .child("Git repository detected"),
                                        )
                                        .child(
                                            div()
                                                .text_size(rpx(TEXT_SMALL))
                                                .text_color(c::FG_DIM())
                                                .child(format!(
                                                "{branch} · working tree at the selected folder"
                                            )),
                                        ),
                                ),
                        );
                    }
                    GitProbe::NotRepo => {
                        fields = fields.child(div()
                        .w_full().min_h(rpx(FIELD_H)).py(rpx(SPACE_2XL))
                        .border_b_1().border_color(c::BORDER_SOFT())
                        .flex().items_center().gap(rpx(SPACE_2XL))
                        .child(div().flex_1().min_w_0().flex().flex_col().gap(rpx(SPACE_SM))
                            .child(div().font_weight(FontWeight::MEDIUM).child("Initialize Git repository"))
                            .child(div().text_size(rpx(TEXT_SMALL)).text_color(c::FG_DIM())
                                .child("Start sessions in the main checkout now. Make the first commit before adding another worktree.")))
                        .child(crate::views::components::boolean_choices(
                            "initialize-project-git", "Initialize Git repository", self.state.init_git, !self.busy, cx,
                            |this, enabled, _, cx| {
                                if !this.busy { this.state.init_git = enabled; cx.notify(); }
                            },
                        )))
                    .child(div().text_size(rpx(TEXT_SMALL)).text_color(c::FG_MUTE())
                        .child("Leave this off to start sessions in the folder without Git. Worktrees need Git."));
                    }
                }
            }
            if self.busy {
                fields = fields.child(motion::fast(
                    div()
                        .id("setup-name-pending")
                        .role(gpui::Role::Status)
                        .aria_label("Adding project")
                        .text_color(c::FG_DIM())
                        .child(crate::views::status::label(
                            "setup-saving",
                            crate::views::status::StatusKind::Working,
                            if self.cancel_clone.is_some() {
                                "Cloning repository…"
                            } else {
                                "Checking the folder and saving to Grove…"
                            },
                            ICON_SM,
                            cx,
                        )),
                    "project-setup-pending",
                    cx,
                ));
            }
        }
        let secondary = if source {
            form_action("project-cancel", "Cancel", false, window, cx)
                .icon(gpui_component::Icon::default().path("icons/close.svg"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ProjectSetupEvent::Cancelled)))
                .into_any_element()
        } else if let Some(cancel) = self.cancel_clone.clone() {
            form_action("cancel-clone", "Cancel clone", false, window, cx)
                .icon(gpui_component::Icon::default().path("icons/close.svg"))
                .disabled(cancel.load(Ordering::Acquire))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cancel.store(true, Ordering::Release);
                    cx.notify();
                }))
                .into_any_element()
        } else if self.checkout_ready {
            form_action("close-project-setup", "Close", false, window, cx)
                .icon(gpui_component::Icon::default().path("icons/close.svg"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(ProjectSetupEvent::Cancelled)))
                .into_any_element()
        } else {
            form_action("project-back", "Back", false, window, cx)
                .icon(gpui_component::Icon::default().path("icons/arrow-left.svg"))
                .disabled(self.busy)
                .on_click(cx.listener(|this, _, window, cx| this.back(window, cx)))
                .into_any_element()
        };
        let primary = if source {
            form_action("project-choose", "Continue", true, window, cx)
                .icon(gpui_component::Icon::default().path("icons/arrow-right.svg"))
                .disabled(if self.remote {
                    self.url_input.read(cx).value().trim().is_empty()
                } else {
                    self.path_input.read(cx).value().trim().is_empty()
                })
                .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx)))
                .into_any_element()
        } else {
            form_action(
                "project-submit",
                if self.busy {
                    if self.cancel_clone.is_some() {
                        "Cloning…"
                    } else {
                        "Adding project…"
                    }
                } else if self.checkout_ready {
                    "Retry adding project"
                } else if self.remote {
                    "Clone and add"
                } else {
                    "Add project"
                },
                true,
                window,
                cx,
            )
            .icon(gpui_component::Icon::default().path("icons/plus.svg"))
            .disabled(self.busy)
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
            .into_any_element()
        };
        div()
            .id("project-setup")
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.busy {
                    return;
                }
                let key = event.keystroke.key.as_str();
                if key == "escape" {
                    if this.checkout_ready {
                        cx.emit(ProjectSetupEvent::Cancelled);
                    } else if this.state.step == AddProjectStep::Details {
                        this.back(window, cx);
                    } else if !this.suggestions_dismissed && !this.suggestions.is_empty() {
                        this.suggestions_dismissed = true;
                        cx.notify();
                    } else {
                        cx.emit(ProjectSetupEvent::Cancelled);
                    }
                    cx.stop_propagation();
                } else if this.state.step == AddProjectStep::PickSource
                    && !this.suggestions.is_empty()
                    && !this.suggestions_dismissed
                    && (this.path_input.focus_handle(cx).is_focused(window)
                        || matches!(key, "up" | "down"))
                {
                    match key {
                        "up" => this.state.dir_sel = this.state.dir_sel.saturating_sub(1),
                        "down" => {
                            this.state.dir_sel =
                                (this.state.dir_sel + 1).min(this.suggestions.len() - 1);
                        }
                        "tab" if !event.keystroke.modifiers.shift => {
                            this.pick_suggestion(this.state.dir_sel, window, cx);
                        }
                        _ => return,
                    }
                    this.path_input
                        .update(cx, |input, cx| input.focus(window, cx));
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id("project-setup-scroll")
                    .debug_selector(|| "project-setup-scroll".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .px(rpx(SPACE_3XL))
                    .py(rpx(FORM_PAGE_PADDING_Y))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(rpx(FORM_CONTENT_MAX_W))
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .mb(rpx(FORM_HEADING_MARGIN))
                                    .child(
                                        div()
                                            .text_size(rpx(
                                                crate::views::settings_panel::settings_page_title_size(
                                                    self.settings_compact,
                                                ),
                                            ))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(body_heading),
                                    )
                                    .child(
                                        div()
                                            .mt(rpx(SPACE_LG))
                                            .text_size(rpx(TEXT_BODY))
                                            .text_color(c::FG_DIM())
                                            .child(body_description),
                                    ),
                            )
                            .child(fields),
                    ),
            )
            .child(
                div()
                    .id("project-setup-footer")
                    .debug_selector(|| "project-setup-footer".into())
                    .w_full()
                    .border_t_1()
                    .border_color(c::BORDER_SOFT())
                    .px(rpx(SPACE_3XL))
                    .py(rpx(SPACE_3XL))
                    .flex()
                    .justify_center()
                    .child(
                        form_actions()
                            .max_w(rpx(FORM_CONTENT_MAX_W))
                            .when(self.settings_compact, gpui::Styled::justify_start)
                            .child(secondary)
                            .child(primary),
                    ),
            )
    }
}
impl ProjectSetup {
    fn browse_click(&mut self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.browse(window, cx);
    }
}

#[cfg(test)]
#[path = "project_setup/remote_tests.rs"]
mod remote_tests;

#[cfg(test)]
mod tests {
    use super::*;
    struct TestDirectory(std::path::PathBuf);
    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "grove-project-setup-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs_err::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs_err::remove_dir_all(&self.0);
        }
    }
    #[gpui::test]
    fn submit_registers_in_captured_workspace(cx: &mut gpui::TestAppContext) {
        const MARKER: &str = "GROVE_PROJECT_SETUP_TEST_CHILD";
        if std::env::var_os(MARKER).is_none() {
            let config = TestDirectory::new();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "views::sidebar::project_setup::tests::submit_registers_in_captured_workspace",
                    "--test-threads=1",
                ])
                .env(MARKER, "1")
                .env("GROVE_CONFIG_DIR", config.path())
                .env("GROVE_TEST_CONFIG_DIR", config.path())
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        let directory = TestDirectory::new();
        let canonical = fs_err::canonicalize(directory.path())
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let (setup, cx) = fixture(cx);
        cx.update(|window, cx| {
            cx.global_mut::<SettingsState>()
                .store
                .workspaces
                .create("Other")
                .unwrap();
            setup.update(cx, |setup, cx| {
                setup.path_input.update(cx, |input, cx| {
                    input.set_value(format!("{canonical}/."), window, cx);
                });
                setup.choose(window, cx);
                setup.state.init_git = false;
                setup.appearance = Some(ProjectAppearance {
                    automatic: ProjectIdentity::for_path(&canonical),
                    custom: None,
                });
                setup.select_appearance(false, 2, cx);
                setup.select_appearance(true, 3, cx);
                setup.name_input.update(cx, |input, cx| {
                    input.set_value("Captured project", window, cx);
                });
                setup.submit(window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let store = &cx.global::<SettingsState>().store;
            assert_ne!(store.workspaces.active, 1);
            assert_eq!(store.projects.len(), 1);
            assert_eq!(store.projects[0].path, canonical);
            assert_eq!(store.project_workspace_id(&canonical), 1);
            assert_eq!(
                store.project_appearance(&canonical).current(),
                ProjectIdentity {
                    symbol: 2,
                    color: 3
                }
            );
            assert!(!setup.read(cx).busy);
            assert!(setup.read(cx).state.note.is_none());
        });
        assert!(!directory.path().join(".git").exists());
    }
    pub(super) fn fixture(
        cx: &mut gpui::TestAppContext,
    ) -> (Entity<ProjectSetup>, &mut gpui::VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
        });
        cx.add_window_view(|window, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let service = runtime.read(cx).projects.clone();
            ProjectSetup::new(window, cx, 1, service, false)
        })
    }
    #[gpui::test]
    fn choosing_folder_is_read_only_and_back_preserves_name(cx: &mut gpui::TestAppContext) {
        let directory = TestDirectory::new();
        let path = directory.path().to_string_lossy().to_string();
        let (setup, cx) = fixture(cx);
        cx.update(|window, cx| {
            setup.update(cx, |setup, cx| {
                setup
                    .path_input
                    .update(cx, |input, cx| input.set_value(path.clone(), window, cx));
                setup.choose(window, cx);
                assert_eq!(setup.state.step, AddProjectStep::Details);
                assert_eq!(setup.probe, GitProbe::NotRepo);
                assert!(setup.state.init_git);
                setup
                    .name_input
                    .update(cx, |input, cx| input.set_value("retained-name", window, cx));
                setup.back(window, cx);
                assert_eq!(setup.state.step, AddProjectStep::PickSource);
                assert_eq!(setup.state.name, "retained-name");
                setup.choose(window, cx);
                assert_eq!(setup.name_input.read(cx).value().as_ref(), "retained-name");
            });
        });
        assert!(!directory.path().join(".git").exists());
    }
    #[gpui::test]
    fn keyboard_suggestions_and_details_escape_preserve_draft(cx: &mut gpui::TestAppContext) {
        let directory = TestDirectory::new();
        for name in ["alpha", "beta"] {
            fs_err::create_dir(directory.path().join(name)).unwrap();
        }
        let (setup, cx) = fixture(cx);
        cx.update(|window, cx| {
            setup.update(cx, |setup, cx| {
                setup.state.path = format!("{}/", directory.path().display());
                setup.path_input.update(cx, |input, cx| {
                    input.set_value(setup.state.path.clone(), window, cx);
                });
                setup.refresh_suggestions();
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("down tab");
        cx.update(|window, cx| {
            setup.update(cx, |setup, cx| {
                assert!(setup.state.path.trim_end_matches('/').ends_with("beta"));
                setup.choose(window, cx);
                setup
                    .name_input
                    .update(cx, |input, cx| input.set_value("bad/name", window, cx));
                setup.submit(window, cx);
                assert!(setup.state.note.is_some());
                assert_eq!(setup.name_input.read(cx).value().as_ref(), "bad/name");
                assert!(!setup.busy);
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.update(|_, cx| {
            assert_eq!(setup.read(cx).state.step, AddProjectStep::PickSource);
            assert_eq!(setup.read(cx).state.name, "bad/name");
        });
    }
    #[gpui::test]
    fn missing_folder_keeps_source_step_and_inline_error(cx: &mut gpui::TestAppContext) {
        let directory = TestDirectory::new();
        let missing = directory
            .path()
            .join("missing")
            .to_string_lossy()
            .to_string();
        let (setup, cx) = fixture(cx);
        cx.update(|window, cx| {
            setup.update(cx, |setup, cx| {
                setup
                    .path_input
                    .update(cx, |input, cx| input.set_value(missing, window, cx));
                setup.choose(window, cx);
                assert_eq!(setup.state.step, AddProjectStep::PickSource);
                assert!(setup.state.note.is_some());
                assert!(!setup.busy);
            });
        });
    }
    #[gpui::test]
    fn source_and_details_keep_fields_above_pinned_actions_at_narrow_width(
        cx: &mut gpui::TestAppContext,
    ) {
        let directory = TestDirectory::new();
        let (setup, cx) = fixture(cx);
        for width in [768., 1280.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(620.)));
            cx.run_until_parked();
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            let field = cx.debug_bounds("setup-path").unwrap();
            let footer = cx.debug_bounds("project-setup-footer").unwrap();
            assert!(f32::from(field.left()) >= 0.);
            assert!(f32::from(field.right()) <= width);
            assert!(f32::from(field.bottom()) < f32::from(footer.top()));
        }
        cx.update(|window, cx| {
            setup.update(cx, |setup, cx| {
                setup.path_input.update(cx, |input, cx| {
                    input.set_value(directory.path().to_string_lossy().to_string(), window, cx);
                });
                setup.choose(window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let field = cx.debug_bounds("setup-name").unwrap();
        let footer = cx.debug_bounds("project-setup-footer").unwrap();
        assert!(f32::from(field.bottom()) < f32::from(footer.top()));
    }
}
