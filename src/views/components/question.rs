//! Presentation of provider choices. Keep the original label for accessibility and submission.
use super::*;
use crate::icons::icon;
use grove_core::provider::QuestionOption;

const LIST_MAX_WIDTH: f32 = 680.;
const SELECTOR_SIZE: f32 = 15.;
const CHOICE_INSET: f32 = 14.;
const CHOICE_TITLE: f32 = 13.5;
const CHOICE_DETAIL: f32 = 12.5;
const TITLE_LINE: f32 = 19.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    List,
    Cards(u16),
    Compact,
}

fn title(label: &str) -> (&str, bool) {
    label
        .strip_suffix(" (Recommended)")
        .filter(|s| !s.trim().is_empty())
        .map_or((label, false), |s| (s, true))
}

impl Layout {
    pub(crate) fn for_options(width: f32, options: &[QuestionOption]) -> Self {
        if width <= LIST_MAX_WIDTH
            || options.len() < 2
            || options.iter().any(|o| {
                o.preview.is_some()
                    || o.label.contains('\n')
                    || o.description.contains('\n')
                    || title(&o.label).0.chars().count() > 43
                    || o.description.chars().count() > 105
            })
        {
            Self::List
        } else {
            match options.len() {
                2 | 4 => Self::Cards(2),
                3 => Self::Cards(3),
                _ => Self::Compact,
            }
        }
    }

    pub(crate) fn columns(self) -> u16 {
        match self {
            Self::List => 1,
            Self::Cards(n) => n,
            Self::Compact => 3,
        }
    }
}

// Neither provider supplies icon metadata. Only use recognizable action hints.
fn glyph(label: &str) -> &'static str {
    let lower = label.to_lowercase();
    if lower.starts_with("i’ll ") || lower.starts_with("i'll ") {
        return "person";
    }
    if lower.contains('/') && lower.contains('.') {
        return "file";
    }
    if lower.starts_with("fix/") || lower.starts_with("feat/") {
        return "git-branch";
    }
    for word in lower.split(|c: char| !c.is_alphanumeric()) {
        match word {
            "restart" | "retry" => return "restart",
            "copy" | "duplicate" => return "copy",
            "folder" | "checkout" | "directory" => return "folder",
            "run" | "launch" | "start" => return "play",
            "file" | "files" | "summary" => return "file",
            "archive" | "backup" => return "archive",
            "history" | "minutes" | "hours" => return "history",
            "accessibility" | "contrast" => return "contrast",
            "visual" | "preview" | "inspect" => return "eye",
            "local" | "mac" | "windows" | "desktop" => return "monitor",
            "network" | "server" | "reconnection" => return "wifi",
            "download" | "install" | "installation" => return "download",
            "search" => return "search",
            "performance" | "speed" => return "project-bolt",
            "success" | "successful" => return "check",
            _ => {}
        }
    }
    "message-circle"
}

fn indicator(multiple: bool, selected: bool) -> Div {
    div()
        .debug_selector(|| "question-choice-indicator".into())
        .size(rpx(SELECTOR_SIZE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(rpx(if multiple {
            RADIUS_CONTROL
        } else {
            RADIUS_FULL
        }))
        .border_1()
        .border_color(if selected { c::FG() } else { c::FG_DIM() })
        .when(selected, |mark| {
            mark.bg(c::FG()).when_else(
                multiple,
                |mark| mark.child(icon("check", ICON_SM, c::BG_RAIL())),
                |mark| {
                    mark.child(
                        div()
                            .size(rpx(SPACE_MD))
                            .rounded(rpx(RADIUS_FULL))
                            .bg(c::BG_RAIL()),
                    )
                },
            )
        })
}

pub(crate) fn choice(
    id: gpui::SharedString,
    layout: Layout,
    option: Option<&QuestionOption>,
    plain: bool,
    multiple: bool,
    selected: bool,
) -> Stateful<Div> {
    let custom = option.is_none();
    let label = option.map_or(
        if multiple {
            "Add a custom answer"
        } else {
            "Write my own answer"
        },
        |o| o.label.as_str(),
    );
    let (name, recommended) = title(label);
    let card = !plain && !custom && matches!(layout, Layout::Cards(_));
    let dense = layout == Layout::Compact;
    let outlined = layout != Layout::List;
    let mark = indicator(multiple, selected);
    let hint = || {
        div()
            .text_size(rpx(TEXT_MICRO))
            .text_color(c::FG_DIM())
            .child("Recommended")
    };
    let leading = icon(
        if custom { "edit" } else { glyph(name) },
        ICON_LG,
        if selected { c::FG() } else { c::FG_DIM() },
    )
    .flex_shrink_0();
    let copy = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(rpx(if card {
            SPACE_SM
        } else if dense {
            0.
        } else {
            SPACE_XS
        }))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(rpx(SPACE_LG))
                .child(
                    div()
                        .min_w_0()
                        .max_w_full()
                        .text_size(rpx(if dense || custom || plain {
                            TEXT_BODY
                        } else {
                            CHOICE_TITLE
                        }))
                        .line_height(rpx(if dense { SPACE_3XL } else { TITLE_LINE }))
                        .when(!custom && !plain, |title| {
                            title.font_weight(gpui::FontWeight::SEMIBOLD)
                        })
                        .when(custom && !selected, |title| title.text_color(c::FG_DIM()))
                        .child(name.to_owned()),
                )
                .when(!card && recommended, |row| row.child(hint())),
        )
        .when_some(option, |copy, o| {
            let detail = |text: &str| {
                div()
                    .text_size(rpx(if dense { TEXT_SMALL } else { CHOICE_DETAIL }))
                    .line_height(rpx(if dense { SPACE_3XL } else { CARD_LINE_SM_H }))
                    .text_color(c::FG_DIM())
                    .child(text.to_owned())
            };
            copy.when(!o.description.is_empty(), |copy| {
                copy.child(detail(&o.description))
            })
            .when_some(o.preview.as_deref(), |copy, preview| {
                copy.child(detail(preview))
            })
        });
    let item = super::choice_target(id, label.to_owned(), multiple, selected)
        .cursor_pointer()
        .flex_shrink_0()
        .w_full()
        .min_w_0()
        .flex()
        .px(rpx(if dense { SPACE_XL } else { CHOICE_INSET }))
        .py(rpx(if card {
            CHOICE_INSET
        } else if plain && outlined && !dense {
            SPACE_2XL
        } else if dense || !outlined {
            SPACE_LG
        } else {
            SPACE_XL
        }))
        .gap(rpx(if dense { SPACE_LG } else { SPACE_2XL }))
        .rounded(rpx(if dense { RADIUS_GROUP } else { RADIUS_CHROME }))
        .border_1()
        .border_color(if selected {
            c::FG_MUTE()
        } else if outlined {
            c::BORDER()
        } else {
            gpui::transparent_black()
        })
        .bg(if selected {
            c::BG_HL()
        } else if outlined && !custom {
            c::QUESTION_SURFACE()
        } else {
            gpui::transparent_black()
        })
        .text_color(c::FG())
        .hover(|s| s.bg(c::BG_HOVER()))
        .active(|s| s.bg(c::BG_HL()))
        .focus_visible(|s| s.border_color(c::FG()).bg(c::BG_HOVER()));
    if card {
        item.flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .child(leading)
                    .when(recommended, |row| row.child(hint()))
                    .child(div().flex_1())
                    .child(mark),
            )
            .child(copy.flex_none().w_full())
    } else {
        item.items_start()
            .when(plain, gpui::Styled::items_center)
            .when((!plain && !dense) || custom, |row| row.child(leading))
            .child(copy)
            .child(mark)
    }
}

#[test]
fn question_layout_respects_width_count_and_full_provider_details() {
    let mut options = vec![
        QuestionOption {
            label: "Option".to_owned(),
            description: "Detail".to_owned(),
            preview: None
        };
        12
    ];
    assert_eq!(Layout::for_options(680., &options), Layout::List);
    assert_eq!(Layout::for_options(720., &options[..1]), Layout::List);
    assert_eq!(Layout::for_options(720., &options[..2]), Layout::Cards(2));
    assert_eq!(Layout::for_options(720., &options[..3]), Layout::Cards(3));
    assert_eq!(Layout::for_options(720., &options[..4]), Layout::Cards(2));
    assert_eq!(Layout::for_options(720., &options[..5]), Layout::Compact);
    assert_eq!(Layout::for_options(720., &options), Layout::Compact);
    options[0].label = format!("{} (Recommended)", "字".repeat(43));
    assert_eq!(Layout::for_options(720., &options), Layout::Compact);
    options[1].preview = Some("Details".into());
    assert_eq!(Layout::for_options(720., &options), Layout::List);
    options[1].preview = None;
    options[1].description = "d".repeat(106);
    assert_eq!(Layout::for_options(720., &options), Layout::List);
}
