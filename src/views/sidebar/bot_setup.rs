//! Independent drafts for creating a bot in the current workspace.
use super::*;
use crate::entities::codex_session::CodexSession;
use crate::views::{
    codex_view::CodexView,
    components::{self, form_action},
};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use grove_core::{
    bots,
    codex::{Provider, SavedSession},
};

mod model;
use model::BotModelSettings;

pub(super) struct BotForm {
    name: Entity<InputState>,
    brief: Entity<InputState>,
    sources: Entity<InputState>,
    project_path: Option<String>,
    settings: Entity<BotModelSettings>,
    error: Option<String>,
    show_validation: bool,
    _input_changes: Vec<gpui::Subscription>,
}

impl Sidebar {
    pub(super) fn open_bot_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fallback = self.bot_default_provider(cx);
        let form = self
            .bot_setups
            .entry(self.active_workspace)
            .or_insert_with(|| {
                let name =
                    cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Morning briefing"));
                let brief = cx.new(|cx| {
                    InputState::new(window, cx)
                        .multi_line(true)
                        .placeholder("e.g. Check release notes every hour and tell me when a change affects our rollout.")
                });
                let changes = [&name, &brief]
                    .into_iter()
                    .map(|input| {
                        cx.subscribe(input, |_, _, event, cx| {
                            if matches!(event, gpui_component::input::InputEvent::Change) {
                                cx.notify();
                            }
                        })
                    })
                    .collect();
                BotForm {
                    name,
                    brief,
                    sources: cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder("Links, publications, files, or notes")
                    }),
                    project_path: None,
                    settings: cx.new(|cx| BotModelSettings::new(fallback, cx)),
                    error: None,
                    show_validation: false,
                    _input_changes: changes,
                }
            });
        form.name.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(super) fn seed_bot_responsibility(
        &mut self,
        brief: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = self.bot_setups.get(&self.active_workspace) {
            if !brief.is_empty() && form.brief.read(cx).value().is_empty() {
                form.brief.update(cx, |input, cx| {
                    input.set_value(brief.to_owned(), window, cx);
                });
            }
        }
    }

    pub(super) fn bot_setup_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.bot_setups.contains_key(&self.active_workspace) {
            self.open_bot_setup(window, cx);
        }
        let workspace = self.active_workspace;
        let form = &self.bot_setups[&workspace];
        let (name_error, brief_error) = if form.show_validation {
            (
                bots::Job::name_error(&form.name.read(cx).value()),
                bots::Job::responsibility_error(&form.brief.read(cx).value()),
            )
        } else {
            (None, None)
        };
        let projects = cx
            .global::<SettingsState>()
            .store
            .workspace_projects(workspace)
            .map(|(_, p)| (p.name.clone(), p.path.clone(), p.dashboard_model.clone()))
            .collect::<Vec<_>>();
        let selected = form.project_path.clone();
        let label = selected.as_ref().map_or("No project", |path| {
            projects
                .iter()
                .find(|(_, p, _)| p == path)
                .map_or("Project unavailable", |(name, _, _)| name.as_str())
        });
        let owner = cx.entity().downgrade();
        let project_picker =
            form_action("bot-project-selector", label.to_owned(), false, window, cx)
                .icon(
                    gpui_component::Icon::default()
                        .path("icons/folder.svg")
                        .size(rpx(ICON_SM)),
                )
                .dropdown_menu(move |menu, window, _| {
                    let mut menu = components::dropdown_menu(menu, window);
                    for (name, path, preference) in
                        std::iter::once(("No project".to_owned(), None, None)).chain(
                            projects
                                .iter()
                                .map(|(n, p, m)| (n.clone(), Some(p.clone()), m.clone())),
                        )
                    {
                        let owner = owner.clone();
                        menu =
                            menu.item(PopupMenuItem::new(name).checked(path == selected).on_click(
                                move |_, _, cx| {
                                    let _ = owner.update(cx, |sidebar, cx| {
                                        let fallback = sidebar.bot_default_provider(cx);
                                        if let Some(form) = sidebar.bot_setups.get_mut(&workspace) {
                                            if form.project_path == path {
                                                return;
                                            }
                                            form.project_path.clone_from(&path);
                                            form.settings.update(cx, |settings, cx| {
                                                settings.update_scope(
                                                    path.as_deref(),
                                                    fallback,
                                                    preference.as_ref(),
                                                    cx,
                                                );
                                            });
                                            form.error = None;
                                            cx.notify();
                                        }
                                    });
                                },
                            ));
                    }
                    menu
                });
        let form_body = div()
            .w_full()
            .max_w(rpx(FORM_CONTENT_MAX_W))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL))
            .child(components::content_header_title("What should your bot do?"))
            .child(components::form_field(
                "bot-name", "Bot name", &form.name, name_error, window, cx,
            ))
            .child(components::form_textarea(
                "bot-responsibility",
                "Responsibility",
                &form.brief,
                brief_error,
                window,
                cx,
            ))
            .child(components::form_field(
                "bot-sources",
                "Sources (optional)",
                &form.sources,
                None,
                window,
                cx,
            ))
            .child(
                components::project_field_well(false, false)
                    .items_start()
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child("Project (optional)"),
                    )
                    .child(project_picker),
            )
            .child(form.settings.clone())
            .when_some(form.error.clone(), |el, error| {
                el.child(
                    div()
                        .id("bot-setup-error")
                        .role(gpui::Role::Alert)
                        .text_color(c::STATUS_ERROR())
                        .child(error),
                )
            })
            .child(
                components::form_actions()
                    .child(
                        form_action("cancel-new-bot", "Cancel", false, window, cx)
                            .icon(
                                gpui_component::Icon::default()
                                    .path("icons/close.svg")
                                    .size(rpx(ICON_SM)),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_bot_setup(window, cx);
                            })),
                    )
                    .child(
                        form_action("create-new-bot", "Create bot", true, window, cx)
                            .icon(
                                gpui_component::Icon::default()
                                    .path("icons/plus.svg")
                                    .size(rpx(ICON_SM)),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_bot_setup(window, cx);
                            })),
                    ),
            );
        div()
            .id("bot-setup")
            .debug_selector(|| "bot-setup".into())
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                    && !this
                        .bot_setups
                        .get(&this.active_workspace)
                        .is_some_and(|f| f.settings.read(cx).picker_open())
                {
                    this.cancel_bot_setup(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                components::content_header()
                    .px(rpx(SPACE_3XL))
                    .py(rpx(SPACE_2XL))
                    .border_b_1()
                    .border_color(c::BORDER_SOFT())
                    .child(components::content_header_title("New bot")),
            )
            .child(
                div()
                    .id("bot-form-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .p(rpx(SPACE_3XL))
                            .child(form_body),
                    ),
            )
            .into_any_element()
    }

    fn submit_bot_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.bot_setups.get_mut(&self.active_workspace) else {
            return;
        };
        form.show_validation = true;
        form.error = None;
        for (field, error) in [
            (
                &form.name,
                bots::Job::name_error(&form.name.read(cx).value()),
            ),
            (
                &form.brief,
                bots::Job::responsibility_error(&form.brief.read(cx).value()),
            ),
        ] {
            if error.is_some() {
                field.focus_handle(cx).focus(window, cx);
                cx.notify();
                return;
            }
        }
        if let Err(error) = self.create_workspace_bot(window, cx) {
            if let Some(form) = self.bot_setups.get_mut(&self.active_workspace) {
                form.error = Some(error);
            }
            cx.notify();
        }
    }

    fn create_workspace_bot(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (job, saved) = self.prepare_bot(cx)?;
        let args = saved.config_args.clone();
        let session = cx.new(|cx| CodexSession::new(saved, args, cx));
        self.adopt_bot(job, session, window, cx);
        Ok(())
    }

    fn bot_default_provider(&self, cx: &App) -> Provider {
        self.dashboard
            .as_ref()
            .map_or_else(dashboard::detect_dashboard_provider, |d| {
                d.session.read(cx).state.saved.provider
            })
    }

    fn prepare_bot(&self, cx: &App) -> Result<(bots::Job, SavedSession), String> {
        if cfg!(windows) {
            return Err("Native bot conversations are unavailable on Windows.".into());
        }
        let workspace = self.active_workspace;
        let form = self
            .bot_setups
            .get(&workspace)
            .ok_or("Bot setup is closed.")?;
        let mut job = bots::Job::from_brief(
            &form.name.read(cx).value(),
            &form.brief.read(cx).value(),
            &form.sources.read(cx).value(),
        )?;
        job.workspace_id = Some(workspace);
        let store = &cx.global::<SettingsState>().store;
        let key = grove_core::identity::random_id()?;
        let (project, cwd) = if let Some(path) = &form.project_path {
            let (idx, project) = store
                .workspace_projects(workspace)
                .find(|(_, project)| &project.path == path)
                .ok_or("Choose an available project.")?;
            let projects = self.runtime.read(cx).projects.read(cx);
            if !std::path::Path::new(path).is_dir()
                || projects.is_removing(path)
                || projects.is_worktree_removing(path)
            {
                return Err("The project checkout is unavailable.".into());
            }
            self.launch_project_name(idx, path, cx)
                .ok_or("The project checkout is unavailable.")?;
            (project.name.clone(), project.path.clone())
        } else {
            (
                String::new(),
                bots::workspace_path(&key)?.to_string_lossy().into_owned(),
            )
        };
        form.settings.read(cx).validate()?;
        let settings = &form.settings.read(cx).state;
        let provider = settings.saved.provider;
        provider
            .agent()
            .check_executable()
            .map_err(|error| error.to_string())?;
        if self
            .runtime
            .read(cx)
            .provider_updates
            .read(cx)
            .is_updating(provider.agent())
            || grove_core::connections::credentials_busy(provider.agent())
        {
            return Err(
                "Wait for the provider update or sign-in to finish, then create your bot.".into(),
            );
        }
        let mut saved = SavedSession::empty(key, provider, project, cwd);
        saved.composer.access = Some(
            match provider {
                Provider::Claude => "plan",
                Provider::Codex => "read-only",
            }
            .into(),
        );
        saved.composer.model.clone_from(&settings.model);
        saved.composer.effort.clone_from(&settings.effort);
        let args = provider.agent().launch_args_for_backend(
            true,
            false,
            store.chrome_enabled.unwrap_or(false),
        );
        saved.config_args = provider.launch_options(&args)?.0;
        saved.draft.clone_from(&job.instructions);
        grove_core::session_title::set_manual_title(&mut saved, &job.name);
        job.create_for_session(&saved)?;
        Ok((job, saved))
    }

    fn adopt_bot(
        &mut self,
        job: bots::Job,
        session: Entity<CodexSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if session.read(cx).bot.is_none() {
            session.update(cx, |s, cx| s.attach_bot(job, cx));
        }
        let id = self.runtime.update(cx, |runtime, cx| {
            runtime.adopt_dashboard_session(session.clone(), cx)
        });
        let view = cx.new(|cx| CodexView::new(session, window, cx));
        view.update(cx, |v, cx| v.launch_bot(window, cx));
        self.observe_session_view_events(id, &view, window, cx);
        self.codex_views.insert(id, view);
        self.bot_setups.remove(&self.active_workspace);
        self.show_created_bot(id, window, cx);
    }
}

#[cfg(test)]
mod tests;
