//! One editor owns the whole pairing code, including keyboard selection and paste.
//! The visible slots project its value and selection into two groups of three.
use super::*;

const COUNT: usize = 6;
const SLOT_W: f32 = 46.;
const DIGIT_SIZE: f32 = 30.;
const CODE_W: f32 = SLOT_W * COUNT as f32 + SPACE_MD * (COUNT - 1) as f32 + SPACE_XL;

pub(in crate::views::shell::machines) fn state(
    w: &mut Window,
    cx: &mut Context<InputState>,
) -> InputState {
    InputState::new(w, cx).validate(|text, _| valid_edit(text))
}

// Accept the host's "123 456" format but never silently truncate an invalid code.
fn valid_edit(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit() || b == b' ')
        && text.bytes().filter(u8::is_ascii_digit).count() <= COUNT
}

pub(in crate::views::shell::machines) fn normalize(
    input: &Entity<InputState>,
    w: &mut Window,
    cx: &mut Context<Machines>,
) {
    let state = input.read(cx);
    let value = state.value();
    if value.contains(' ') {
        let cursor = value[..state.cursor()]
            .bytes()
            .filter(u8::is_ascii_digit)
            .count();
        input.update(cx, |state, cx| {
            state.set_value(value.replace(' ', ""), w, cx);
            state.set_selected_range(cursor..cursor, cx);
        });
    }
}

// Programmatic values (including restored values) bypass InputEvent::Change.
fn visible_digits(value: &str) -> impl Iterator<Item = u8> + '_ {
    value.bytes().filter(u8::is_ascii_digit).take(COUNT)
}

fn row() -> Div {
    div()
        .mx_auto()
        .w_full()
        .max_w(rpx(CODE_W))
        .min_w_0()
        .flex()
        .gap(rpx(SPACE_MD))
}

fn slot(index: usize, value: Option<u8>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h(rpx(FIELD_H))
        .when(index == COUNT / 2, |d| d.ml(rpx(SPACE_XL)))
        .rounded(rpx(RADIUS_CHROME))
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .text_size(rpx(DIGIT_SIZE))
        .line_height(rpx(TEXT_DISPLAY_LG))
        .font_weight(FontWeight::SEMIBOLD)
        .when_some(value, |d, byte| d.child(char::from(byte).to_string()))
}

pub(super) fn display(code: &str) -> Div {
    row().children(visible_digits(code).enumerate().map(|(index, byte)| {
        slot(index, Some(byte))
            .bg(c::SURFACE_RAISED())
            .border_color(c::alpha(c::MAGENTA(), 0.28))
            .text_color(c::FG().blend(c::alpha(c::MAGENTA(), 0.32)))
    }))
}

pub(super) fn input(this: &Machines, w: &Window, cx: &Context<Machines>) -> Div {
    let input = &this.code_input;
    let state = input.read(cx);
    let value = visible_digits(&state.value()).collect::<Vec<_>>();
    let selection = state.selected_range();
    let focused = state.focus_handle(cx).is_focused(w);
    let error = this.code_error.as_deref();
    let editor = Input::new(input)
        .aria_label("Pairing code")
        .when_some(error, |i, text| i.aria_description(text.to_owned()))
        .appearance(false)
        .bordered(false)
        .focus_bordered(false)
        .p_0();
    let well = row()
        .id("pair-digits")
        .debug_selector(|| "pair-digits".into())
        .relative()
        .child(div().absolute().inset_0().opacity(0.).child(editor))
        .children((0..COUNT).map(|index| {
            let selected = focused && selection.contains(&index);
            let active = focused && selection.is_empty() && selection.start.min(COUNT - 1) == index;
            let digit = value.get(index).copied();
            let input = input.clone();
            slot(index, digit)
                .occlude()
                .cursor_text()
                .bg(if selected {
                    c::BG().blend(c::TEXT_SELECTION())
                } else if focused && digit.is_some() {
                    c::BORDER()
                } else {
                    c::FIELD_FILL()
                })
                .border_color(if error.is_some() {
                    c::FORM_ERROR()
                } else if active || selected {
                    c::FG()
                } else if focused {
                    c::FG_MUTE()
                } else {
                    c::BORDER()
                })
                .on_mouse_down(MouseButton::Left, move |event, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    input.update(cx, |state, cx| {
                        let len = state.value().len();
                        let range =
                            if event.click_count > 1 || !state.focus_handle(cx).is_focused(w) {
                                0..len
                            } else {
                                index.min(len)..(index + 1).min(len)
                            };
                        state.focus(w, cx);
                        state.set_selected_range(range, cx);
                    });
                })
        }));
    div()
        .w_full()
        .min_w_0()
        .child(well)
        .when_some(error, |d, text| {
            d.child(
                div()
                    .id("pair-digits-error")
                    .role(gpui::Role::Alert)
                    .mt(rpx(SPACE_2XL))
                    .flex()
                    .justify_center()
                    .items_start()
                    .gap(rpx(SPACE_SM))
                    .text_size(rpx(TEXT_BODY))
                    .text_color(c::FORM_ERROR())
                    .child(icon("status-failed", ICON_MD, c::FORM_ERROR()))
                    .child(div().min_w_0().child(text.to_owned())),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_edits_accept_grouped_paste_without_truncating_bad_codes() {
        assert_eq!(visible_digits("012 345").collect::<Vec<_>>(), b"012345");
        for valid in ["", "01", "012345", "012 345"] {
            assert!(valid_edit(valid));
        }
        for invalid in ["1a2", "1234567", "123 456 7", "123-456", "１２３４５６"] {
            assert!(!valid_edit(invalid));
        }
    }
}
