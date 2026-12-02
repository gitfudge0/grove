//! Transcript-owned draft, brief, and evidence readers.
use super::bot_controls::glyph;
use super::*;
use crate::views::components;

pub(super) struct OpenBotOutput {
    back_focus: FocusHandle,
    copy_key: String,
    pub(super) attachment: Rc<grove_core::bots::output::Attachment>,
    pub(super) received: Option<u64>,
}

impl CodexView {
    fn close_bot_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bot_output = None;
        self.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(super) fn bot_output_reader(
        &self,
        output: &OpenBotOutput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let attachment = &output.attachment;
        let copy_key = output.copy_key.clone();
        let copied = self
            .copied_message
            .as_ref()
            .is_some_and(|(key, _)| key == &copy_key);
        let content = output.attachment.clone();
        let mut reader = div()
            .w_full()
            .max_w(rpx(FORM_CONTENT_MAX_W))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL))
            .child(
                components::form_actions()
                    .child(
                        components::back_action("bot-back-to-chat", "Conversation", window, cx)
                            .debug_selector(|| "bot-back-to-chat".into())
                            .with_focus_handle(output.back_focus.clone())
                            .on_click(
                                cx.listener(|v, _, window, cx| v.close_bot_output(window, cx)),
                            ),
                    )
                    .child(
                        transcript_action(
                            "bot-output-copy",
                            if copied { "Copied" } else { "Copy text" },
                            false,
                            window,
                            cx,
                        )
                        .debug_selector(|| "bot-output-copy".into())
                        .icon(glyph(if copied { "check" } else { "copy" }))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.copy_message(copy_key.clone(), content.content.clone(), cx);
                        })),
                    ),
            )
            .child(
                components::content_header_title(attachment.title.clone())
                    .id("bot-output-title")
                    .role(gpui::Role::Heading)
                    .aria_label(attachment.title.clone()),
            )
            .child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(output.received.map_or_else(
                        || String::from(bot_output_type(&attachment.kind)),
                        |at| {
                            format!(
                                "{} · {}",
                                bot_output_type(&attachment.kind),
                                super::minimap::relative_message_time(at)
                            )
                        },
                    )),
            )
            .child(
                div()
                    .id("bot-output-content")
                    .role(gpui::Role::Document)
                    .aria_label(attachment.title.clone())
                    .aria_description(attachment.content.clone())
                    .child(
                        TextView::markdown("bot-output-body", attachment.content.clone())
                            .style(markdown_style(window))
                            .selectable(true),
                    ),
            );
        if let Some(source) = &attachment.source {
            reader = reader.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_SM))
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child("Source"),
                    )
                    .child(components::readonly_value(
                        "bot-source-value",
                        source.clone(),
                    ))
                    .when(
                        (source.starts_with("https://") || source.starts_with("http://"))
                            && !source.chars().any(char::is_whitespace),
                        |row| {
                            let address = source.clone();
                            row.child(
                                div().child(
                                    transcript_action(
                                        "open-bot-source",
                                        "Open source",
                                        false,
                                        window,
                                        cx,
                                    )
                                    .debug_selector(|| "open-bot-source".into())
                                    .icon(glyph("external-link"))
                                    .on_click(move |_, _, cx| cx.open_url(&address)),
                                ),
                            )
                        },
                    ),
            );
        }
        div()
            .id("bot-output-reader")
            .debug_selector(|| "bot-output-reader".into())
            .capture_key_down(cx.listener(|v, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    v.close_bot_output(window, cx);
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
                    .child(reader),
            )
            .into_any_element()
    }
}

fn bot_output_type(kind: &grove_core::bots::output::Kind) -> &'static str {
    use grove_core::bots::output::Kind;
    match kind {
        Kind::Draft => "Draft",
        Kind::Brief => "Brief",
        Kind::Evidence => "Evidence",
    }
}

impl CodexView {
    pub(crate) fn open_bot_output(
        &mut self,
        attachment: Rc<grove_core::bots::output::Attachment>,
        copy_key: String,
        received: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let back_focus = cx.focus_handle().tab_stop(true);
        back_focus.focus(window, cx);
        self.bot_output = Some(OpenBotOutput {
            attachment,
            back_focus,
            copy_key,
            received,
        });
        cx.notify();
    }

    pub(super) fn bot_output_links(
        &self,
        text: &str,
        index: usize,
        received: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let output = grove_core::bots::output::from_message(text)?;
        let mut links = crate::views::components::form_actions();
        for (ordinal, attachment) in output.attachments.into_iter().enumerate() {
            let attachment = Rc::new(attachment);
            let title = format!(
                "{} · {}",
                bot_output_type(&attachment.kind),
                attachment.title
            );
            links = links.child(
                div()
                    .debug_selector(move || format!("bot-output-{index}-{ordinal}"))
                    .child(
                        form_action(
                            format!("bot-output-{index}-{ordinal}"),
                            title,
                            false,
                            window,
                            cx,
                        )
                        .icon(glyph(match attachment.kind {
                            grove_core::bots::output::Kind::Evidence => "eye",
                            _ => "file",
                        }))
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.open_bot_output(
                                attachment.clone(),
                                format!("bot-output-{index}-{ordinal}"),
                                received,
                                window,
                                cx,
                            );
                        })),
                    ),
            );
        }
        Some(links.into_any_element())
    }
}
