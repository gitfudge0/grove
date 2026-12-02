//! Saved bot responsibilities, monitoring, and profile edits.
use super::bot_controls::glyph;
use super::*;
use grove_core::bots::Job;

pub(super) mod activity;

pub(super) struct BotProfile {
    back_focus: FocusHandle,
    pub(super) instructions: Entity<InputState>,
    tried_save: bool,
    original: [String; 4],
    _changes: [gpui::Subscription; 4],
    sources: Entity<InputState>,
    rule: Entity<InputState>,
    pub(super) memory: Entity<InputState>,
    error: Option<String>,
}

impl BotProfile {
    fn edits(&self, cx: &App) -> [Option<String>; 4] {
        let fields = [&self.instructions, &self.sources, &self.rule, &self.memory];
        std::array::from_fn(|index| {
            let value = fields[index].read(cx).value();
            (value.trim() != self.original[index].trim()).then(|| value.trim().to_owned())
        })
    }
}

impl CodexView {
    pub(crate) fn toggle_bot_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bot_profile.take().is_none() {
            let Some(job) = &self.session.read(cx).bot else {
                return;
            };
            let original = [
                job.instructions.clone(),
                job.sources.clone(),
                job.standing_rule.clone(),
                job.memory.clone(),
            ];
            self.bot_output = None;
            let mut input = |value: &str, multiline: bool, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    let input = InputState::new(window, cx);
                    let input = if multiline {
                        input.multi_line(true)
                    } else {
                        input
                    };
                    input.default_value(value.to_owned())
                })
            };
            let [initial_instructions, initial_sources, initial_rule, initial_memory] = &original;
            let instructions = input(initial_instructions, true, cx);
            let sources = input(initial_sources, false, cx);
            let rule = input(initial_rule, true, cx);
            let memory = input(initial_memory, true, cx);
            let changes = [&instructions, &sources, &rule, &memory].map(|field| {
                cx.subscribe(field, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            });
            self.bot_profile = Some(BotProfile {
                back_focus: cx.focus_handle().tab_stop(true),
                tried_save: false,
                original,
                _changes: changes,
                instructions,
                sources,
                rule,
                memory,
                error: None,
            });
            if let Some(profile) = &self.bot_profile {
                profile.back_focus.focus(window, cx);
            }
        } else {
            self.input.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn save_bot_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.bot_profile else {
            return;
        };
        let instructions = profile.instructions.read(cx).value().to_string();
        if Job::responsibility_error(&instructions).is_some() {
            profile.tried_save = true;
            profile.instructions.focus_handle(cx).focus(window, cx);
            cx.notify();
            return;
        }
        let [instructions, sources, rule, memory] = profile.edits(cx);
        match self.session.update(cx, |s, cx| {
            s.save_bot_profile(instructions, sources, rule, memory, cx)
        }) {
            Ok(()) => {
                self.bot_profile = None;
                self.input.focus_handle(cx).focus(window, cx);
            }
            Err(error) => profile.error = Some(error),
        }
        cx.notify();
    }

    pub(super) fn profile_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use crate::views::components;
        let session = self.session.read(cx);
        let Some((profile, job)) = self.bot_profile.as_ref().zip(session.bot.as_ref()) else {
            return div().into_any_element();
        };
        let panel = div()
            .debug_selector(|| "bot-profile-panel".into())
            .w_full()
            .min_w_0()
            .max_w(rpx(FORM_CONTENT_MAX_W))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL))
            .child(
                components::form_actions().child(
                    components::back_action("bot-profile-back", "Conversation", window, cx)
                        .debug_selector(|| "bot-profile-back".into())
                        .with_focus_handle(profile.back_focus.clone())
                        .on_click(
                            cx.listener(|view, _, window, cx| view.toggle_bot_profile(window, cx)),
                        ),
                ),
            )
            .child(
                components::content_header_title("Bot profile")
                    .id("bot-profile-title")
                    .role(gpui::Role::Heading)
                    .aria_label("Bot profile"),
            )
            .child(self.profile_activity(job, session, window, cx))
            .child(components::form_textarea(
                "bot-profile-responsibility",
                "Responsibility",
                &profile.instructions,
                if profile.tried_save {
                    Job::responsibility_error(&profile.instructions.read(cx).value())
                } else {
                    None
                },
                window,
                cx,
            ))
            .child(components::form_field(
                "bot-profile-sources",
                "Sources (optional)",
                &profile.sources,
                None,
                window,
                cx,
            ))
            .child(components::form_textarea(
                "bot-profile-rule",
                "Standing rule",
                &profile.rule,
                None,
                window,
                cx,
            ))
            .child(components::form_textarea(
                "bot-profile-memory",
                "Memory",
                &profile.memory,
                None,
                window,
                cx,
            ))
            .when_some(profile.error.clone(), |panel, error| {
                panel.child(
                    div()
                        .id("bot-profile-error")
                        .role(gpui::Role::Alert)
                        .text_color(c::STATUS_ERROR())
                        .child(error),
                )
            })
            .child(
                components::form_actions()
                    .child(
                        form_action("bot-profile-cancel", "Cancel", false, window, cx)
                            .icon(glyph("close"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.toggle_bot_profile(window, cx);
                            })),
                    )
                    .child(
                        form_action("bot-profile-save", "Save changes", true, window, cx)
                            .debug_selector(|| "bot-profile-save".into())
                            .disabled(profile.edits(cx).iter().all(Option::is_none))
                            .icon(glyph("check"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.save_bot_profile(window, cx);
                            })),
                    ),
            );
        div()
            .id("bot-profile-scroll")
            .capture_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    view.toggle_bot_profile(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .p(rpx(SPACE_3XL))
                    .child(panel),
            )
            .into_any_element()
    }
}
