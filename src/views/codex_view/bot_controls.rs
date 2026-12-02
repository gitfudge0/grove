//! Compact controls for jobs attached to a retained conversation.
use super::*;

pub(super) fn glyph(name: &str) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(rpx(ICON_SM))
}

#[cfg(test)]
mod tests;

impl CodexView {
    pub(crate) fn bot_chat_visible(&self) -> bool {
        self.bot_profile.is_none() && self.bot_output.is_none()
    }

    pub(crate) fn launch_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.first_bot_turn = true;
        self.dashboard_pending = true;
        self.flush_dashboard_submission(window, cx);
        cx.notify();
    }

    pub(super) fn bot_controls(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.dashboard_tray.is_none() {
            let session = self.session.read(cx);
            session.bot.as_ref()?;
            let enabled = !self.dashboard_pending
                && !session.state.status.busy()
                && !matches!(
                    session.state.status,
                    codex::Status::Failed | codex::Status::Disconnected
                );
            let mut actions = crate::views::components::form_actions();
            for (id, question, icon) in [
                ("bot-why", "Why this update?", "list"),
                ("bot-memory", "What do you remember?", "file"),
            ] {
                if id == "bot-why" && !session.latest_is_bot_check_update() {
                    continue;
                }

                actions = actions.child(
                    transcript_action(id, question, false, window, cx)
                        .debug_selector(move || id.into())
                        .icon(glyph(icon))
                        .disabled(!enabled)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.session.update(cx, |s, cx| {
                                let prompt = grove_core::bots::creation::chat_request(
                                    question,
                                    s.bot.as_ref(),
                                    !s.state.saved.project.is_empty(),
                                );
                                match s.activity_prompt(
                                    prompt.clone(),
                                    SubmissionMode::Queue,
                                    None,
                                    cx,
                                ) {
                                    Ok(_) => s.expect_bot_configuration(prompt.clone()),
                                    Err(error) => {
                                        s.state.error = Some(error);
                                        cx.notify();
                                    }
                                }
                            });
                        })),
                );
            }
            return Some(actions.into_any_element());
        }
        Some(
            div()
                .debug_selector(|| "new-bot-button".into())
                .child(
                    transcript_action("new-bot", "New bot", false, window, cx)
                        .icon(glyph("plus"))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(CodexViewEvent::NewBot(String::new()));
                        })),
                )
                .into_any_element(),
        )
    }

    pub(super) fn bot_conversation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use crate::views::components;
        let session = self.session.read(cx);
        let saved = &session.state.saved;
        let name = session
            .bot
            .as_ref()
            .map(|job| job.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| saved.title.clone())
            .unwrap_or_else(|| "Bot".into());
        let project = if saved.project.is_empty() {
            "Bot".to_string()
        } else {
            saved.project.clone()
        };
        let header = components::content_header()
            .px(rpx(SPACE_3XL))
            .py(rpx(SPACE_LG))
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_SM))
                            .text_size(rpx(TEXT_MICRO))
                            .text_color(c::FG_DIM())
                            .child(crate::icons::icon("session-link", ICON_SM, c::FG_DIM()))
                            .child(div().min_w_0().truncate().child(project))
                            .when_some(
                                session.bot.as_ref().filter(|_| self.bot_profile.is_none()),
                                |row, job| {
                                    let (kind, label) = super::bot_activity_status(job, session);
                                    row.child(
                                        status::label(
                                            "bot-header-status",
                                            kind,
                                            label,
                                            ICON_SM,
                                            cx,
                                        )
                                        .id("bot-header-status")
                                        .role(gpui::Role::Status)
                                        .aria_label(label)
                                        .flex_shrink_0(),
                                    )
                                },
                            ),
                    )
                    .child(components::content_header_title(name)),
            )
            .when(
                session.bot.is_some() && self.bot_profile.is_none(),
                |header| {
                    header.child(
                        transcript_action("bot-profile", "Profile", false, window, cx)
                            .debug_selector(|| "bot-profile".into())
                            .icon(glyph("list"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.toggle_bot_profile(window, cx)
                            })),
                    )
                },
            );
        let body = if self.bot_profile.is_some() {
            self.profile_panel(window, cx)
        } else if let Some(output) = &self.bot_output {
            self.bot_output_reader(output, window, cx)
        } else {
            self.chat_surface(window, cx)
        };
        div()
            .debug_selector(|| "bot-conversation".into())
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(header)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
}
