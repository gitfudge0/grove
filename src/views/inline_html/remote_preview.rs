//! An HTML response can only request the native editor. Sending an update
//! requires a separate click, bound to the host result that supplied the body.
use super::*;
use crate::{
    remote::artifacts::plan::{ChangeAction, Command},
    views::components::form_action,
};
use gpui::Focusable;
use gpui_component::input::{Input, InputState};
pub(super) type Dispatch =
    Rc<dyn Fn(Command, Option<RemoteHandoff>, &mut App) -> Result<(), String>>;
struct Preview {
    url: String,
    input: Entity<InputState>,
    send: Dispatch,
    status: String,
    sent: bool,
}
pub(super) fn open(url: String, body: String, send: Dispatch, cx: &mut App) -> Result<(), String> {
    cx.open_window(
        gpui::WindowOptions {
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Update PR description".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        move |w, cx| {
            let input = cx.new(|cx| InputState::new(w, cx).multi_line(true).auto_grow(8, 20));
            input.update(cx, |i, cx| i.set_value(body, w, cx));
            input.focus_handle(cx).focus(w, cx);
            let editor = cx.new(|_| Preview {
                url,
                input,
                send,
                status: String::new(),
                sent: false,
            });
            cx.new(|cx| gpui_component::Root::new(editor, w, cx))
        },
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
impl Render for Preview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("remote-description-preview")
            .size_full()
            .overflow_y_scroll()
            .bg(c::BG())
            .text_color(c::FG())
            .p(rpx(SPACE_2XL))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .child("Review PR description")
            .child(self.url.clone())
            .child(
                Input::new(&self.input)
                    .aria_label("New PR description")
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .p_0()
                    .disabled(self.sent),
            )
            .child(self.status.clone())
            .child(
                crate::views::components::form_actions()
                    .child(
                        form_action("close-preview", "Close", false, w, cx)
                            .icon(gpui_component::Icon::default().path("icons/close.svg"))
                            .on_click(|_, w, _| w.remove_window()),
                    )
                    .child(
                        form_action("update-description", "Update PR description", true, w, cx)
                            .icon(gpui_component::Icon::default().path("icons/refresh.svg"))
                            .disabled(self.sent)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.sent {
                                    return;
                                }
                                let body = this.input.read(cx).value().to_string();
                                this.status = match (this.send)(
                                    Command::Change(ChangeAction::Publish(body)),
                                    None,
                                    cx,
                                ) {
                                    Ok(()) => {
                                        this.sent = true;
                                        "Requested · Check the connected session for confirmation"
                                            .into()
                                    }
                                    Err(e) => e,
                                };
                                cx.notify();
                            })),
                    ),
            )
    }
}
