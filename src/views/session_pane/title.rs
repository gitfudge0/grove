//! Shared title presentation and input. Each host binds actions to the session
//! that opened the editor and owns the command that changes its title.
use super::*;
use components::{compact_field_well, disabled_header_control, header_control_with_label_tooltip};
use gpui::{Entity, Focusable};
use gpui_component::input::{Input, InputEvent, InputState};

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Save,
    Cancel,
    Regenerate,
}

type Dispatch = Rc<dyn Fn(Action, &mut Window, &mut App)>;

pub(crate) struct Editor {
    input: Entity<InputState>,
    actions: [FocusHandle; 3],
    dispatch: Dispatch,
    _subscription: gpui::Subscription,
}

impl Editor {
    pub(crate) fn new<T: 'static>(
        title: &str,
        window: &mut Window,
        cx: &mut Context<T>,
        action: impl Fn(&mut T, Action, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder("Session title");
            input.set_value(title, window, cx);
            input
        });
        let action = Rc::new(action);
        let submit = action.clone();
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                move |this, _, event, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => submit(this, Action::Save, window, cx),
                    _ => {}
                },
            );
        input.focus_handle(cx).focus(window, cx);
        let owner = cx.weak_entity();
        Self {
            input,
            actions: std::array::from_fn(|_| cx.focus_handle()),
            _subscription: subscription,
            dispatch: Rc::new(move |event, w, cx| {
                let _ = owner.update(cx, |this, cx| action(this, event, w, cx));
            }),
        }
    }

    pub(crate) fn value(&self, cx: &App) -> Option<String> {
        let value = self
            .input
            .read(cx)
            .value()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        (!value.is_empty() && value.chars().count() <= 80 && !value.chars().any(char::is_control))
            .then_some(value)
    }

    fn button(&self, id: u64, action: Action, enabled: bool) -> AnyElement {
        let (name, label, glyph) = match action {
            Action::Save => ("save-session-title", "Save title", "check"),
            Action::Cancel => ("cancel-session-title", "Cancel title edit", "close"),
            Action::Regenerate => ("regenerate-session-title", "Regenerate title", "refresh"),
        };
        if !enabled {
            return disabled_header_control((name, id), label)
                .debug_selector(move || format!("{name}-{id}"))
                .aria_description(match action {
                    Action::Save => "Enter a title of 1–80 characters",
                    _ => "Regeneration requires conversation input and no pending request",
                })
                .child(icon(glyph, ICON_LG, c::FG_DIM()))
                .into_any_element();
        }
        let click = self.dispatch.clone();
        let key = self.dispatch.clone();
        header_control_with_label_tooltip(name, label)
            .id((name, id))
            .debug_selector(move || format!("{name}-{id}"))
            .track_focus(&self.actions[action as usize])
            .tab_index(0)
            .focus_visible(|style| style.bg(c::BG_HOVER()))
            .child(icon(glyph, ICON_LG, c::FG_DIM()))
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                click(action, window, cx);
            })
            .on_key_down(move |event, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.is_held {
                    key(action, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
            .into_any_element()
    }

    pub(crate) fn render(
        &self,
        id: u64,
        regenerate: bool,
        window: &Window,
        cx: &App,
    ) -> gpui::Stateful<Div> {
        let cancel = self.dispatch.clone();
        let focused = self.input.focus_handle(cx).is_focused(window);
        row(id)
            .flex_1()
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" {
                    cancel(Action::Cancel, window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
            .child(
                compact_field_well(focused)
                    .id(("session-title-input-well", id))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .flex_1()
                    .child(
                        Input::new(&self.input)
                            .file_drop_overlay(components::file_drop_overlay())
                            .aria_label("Session title")
                            .aria_description(
                                "Enter a title of 1–80 characters. Enter saves. Escape cancels.",
                            )
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .p_0()
                            .text_size(rpx(TEXT_BODY))
                            .text_color(c::FG()),
                    ),
            )
            .child(self.button(id, Action::Save, self.value(cx).is_some()))
            .child(self.button(id, Action::Cancel, true))
            .child(self.button(id, Action::Regenerate, regenerate))
    }
}

fn row(id: u64) -> gpui::Stateful<Div> {
    div()
        .id(("session-title-row", id))
        .group("session-title")
        .min_w_0()
        .flex()
        .items_center()
        .gap(rpx(SPACE_SM))
}

pub(crate) fn label(
    id: u64,
    text: &str,
    content: impl IntoElement,
    live: bool,
    window: &Window,
) -> Div {
    let weight = if live {
        gpui::FontWeight::SEMIBOLD
    } else {
        gpui::FontWeight::MEDIUM
    };
    let size = if live { TEXT_TITLE } else { TEXT_BODY };
    let mut run = window.text_style().to_run(text.len());
    run.font.family = crate::fonts::UI_FAMILY.into();
    run.font.weight = weight;
    let width = components::truncation_safe_label_width(
        text,
        rpx(size).to_pixels(window.rem_size()),
        &run,
        window.text_system(),
    );
    div()
        .debug_selector(move || format!("session-header-title-{id}"))
        .w(width)
        .min_w_0()
        .truncate()
        .font_family(crate::fonts::UI_FAMILY)
        .font_weight(weight)
        .text_size(rpx(size))
        .text_color(c::FG())
        .child(content)
}

pub(crate) fn editable(
    id: u64,
    label: Div,
    focus: &FocusHandle,
    status: Option<AnyElement>,
    edit: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let live = status.is_none();
    let edit = Rc::new(edit);
    let title = edit.clone();
    let keyboard = edit.clone();
    row(id)
        .child(label.id(("session-title-label", id)).when(live, |label| {
            label.cursor_pointer().on_click(move |_, w, cx| {
                cx.stop_propagation();
                title(w, cx);
            })
        }))
        .when_some(status, gpui::ParentElement::child)
        .child(
            header_control_with_label_tooltip("edit-session-title", "Edit session title")
                .id(("edit-session-title", id))
                .debug_selector(move || format!("edit-session-title-{id}"))
                .track_focus(focus)
                .tab_index(0)
                .opacity(0.)
                .group_hover(
                    if live {
                        "session-title"
                    } else {
                        "session-header"
                    },
                    |style| style.opacity(1.),
                )
                .focus(|style| style.opacity(1.))
                .focus_visible(|style| style.opacity(1.).bg(c::BG_HOVER()))
                .child(icon("edit", ICON_LG, c::FG_DIM()))
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    edit(w, cx);
                })
                .on_key_down(move |event, w, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.is_held {
                        keyboard(w, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                }),
        )
        .into_any_element()
}
