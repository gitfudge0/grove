use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};
use serde::Deserialize;

pub(crate) fn secondary_enter_binding(
    action: impl Action,
    context: Option<&str>,
    cx: &App,
) -> KeyBinding {
    let context = context.map(|context| {
        KeyBindingContextPredicate::parse(context)
            .expect("valid built-in keybinding context")
            .into()
    });
    // Static bindings accept explicit modifiers only. Resolve this alias from
    // the active platform so Enter remains Command+Enter on Mac and Ctrl+Enter elsewhere.
    KeyBinding::load(
        "secondary-enter",
        Box::new(action),
        context,
        false,
        None,
        cx,
    )
    .expect("valid built-in secondary Enter binding")
}

#[derive(Clone, Action, PartialEq, Eq, Deserialize)]
#[action(namespace = ui, no_json)]
pub struct Confirm {
    /// Is confirm with secondary.
    pub secondary: bool,
}

actions!(
    ui,
    [
        Cancel,
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        SelectFirst,
        SelectLast,
        SelectPrevColumn,
        SelectNextColumn,
        SelectPageUp,
        SelectPageDown
    ]
);
