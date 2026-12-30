//! Session metadata only. Selection belongs to the Home composer.
use super::*;
use grove_core::storage::identity::ProjectIdentity;

// Collapse long worktree pairs to a count. Cap the inline group so activity
// and progress keep space even with a long computer name.
const PAIR_TEXT_LIMIT: f32 = 184.;
const LOCATION_SHARE: f32 = 0.62;
const COMPUTER_COMPACT_WIDTH: f32 = 366.;
const COMPUTER_MAX: f32 = 150.;
const COMPUTER_COMPACT_MAX: f32 = 90.;
const LOCATION_DOT: f32 = 3.;

#[derive(Debug, PartialEq)]
enum Checkout {
    Single(String),
    Pair(String),
    Count(usize),
}

pub(crate) struct Location {
    identity: ProjectIdentity,
    projects: Vec<String>,
    checkouts: Vec<String>,
}

impl Location {
    /// The primary checkout may also appear in the provider's context roots.
    /// Count directories, not distinct names or branches.
    pub(crate) fn new<'a>(
        identity: ProjectIdentity,
        project: &str,
        roots: impl IntoIterator<Item = (&'a str, &'a str, bool)>,
    ) -> Self {
        let mut projects = vec![project.to_owned()];
        let mut checkouts = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (name, path, main) in roots {
            let path = path.trim_end_matches(['/', '\\']);
            if path.is_empty() || !seen.insert(path) {
                continue;
            }
            if !name.is_empty() && !projects.iter().any(|p| p == name) {
                projects.push(name.to_owned());
            }
            checkouts.push(if main {
                "Main checkout".to_owned()
            } else {
                // The host and the display can use different path separators.
                path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
            });
        }
        Self {
            identity,
            projects,
            checkouts,
        }
    }

    fn project_name(&self, narrow: bool) -> String {
        match self.projects.len() {
            1 => self.projects[0].clone(),
            2 if !narrow => self.projects.join(" + "),
            n => format!("{} + {}", self.projects[0], n - 1),
        }
    }

    fn checkout(&self, fits: impl FnOnce(&str) -> bool) -> Option<Checkout> {
        match self.checkouts.as_slice() {
            [] => None,
            [one] => Some(Checkout::Single(one.clone())),
            [a, b] if a == b && self.projects.len() == 2 => Some(Checkout::Single(a.clone())),
            [a, b] if a != b => {
                let names = format!("{a} + {b}");
                if fits(&names) {
                    return Some(Checkout::Pair(names));
                }
                Some(Checkout::Count(2))
            }
            many => Some(Checkout::Count(many.len())),
        }
    }

    pub(crate) fn render(
        self,
        computer: String,
        header: &Header,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Stateful<Div> {
        let width = header.width;
        let inline = width >= INLINE_MIN;
        let tiny = width < STATUS_MIN_WIDTH;
        let compact = width < COMPUTER_COMPACT_WIDTH;
        let project = self.project_name(tiny);
        let measure = |label: &str, window: &Window| {
            let mut run = window.text_style().to_run(label.len());
            run.font.family = crate::fonts::UI_FAMILY.into();
            run.font.weight = METADATA_WEIGHT;
            components::truncation_safe_label_width(
                label,
                rpx(TEXT_SMALL).to_pixels(window.rem_size()),
                &run,
                window.text_system(),
            )
        };
        let project_width = measure(&project, window);
        let computer_width = measure(&computer, window).min(
            rpx(if compact {
                COMPUTER_COMPACT_MAX
            } else {
                COMPUTER_MAX
            })
            .to_pixels(window.rem_size()),
        );
        let checkout = self.checkout(|pair| {
            !tiny
                && (header.shown || !header.compact())
                && project_width + measure(pair, window)
                    <= rpx(PAIR_TEXT_LIMIT).to_pixels(window.rem_size())
        });
        let has_project = !project.is_empty();
        let mut description = computer.clone();
        if has_project {
            description.push_str(" · ");
            description.push_str(&self.projects.join(" + "));
        }
        if has_project && !self.checkouts.is_empty() {
            description.push_str(" / ");
            description.push_str(&self.checkouts.join(", "));
        }
        let gap = if compact { SPACE_SM } else { SPACE_LG };
        let row = div()
            .id("session-location")
            .debug_selector(|| "session-location".into())
            .role(gpui::Role::Group)
            .aria_label(description)
            .flex()
            .items_center()
            .min_w_0()
            .h(rpx(TASK_LINE_HEIGHT))
            .gap(rpx(gap))
            .text_size(rpx(TEXT_SMALL))
            .font_weight(METADATA_WEIGHT)
            .text_color(c::FG_DIM())
            .overflow_hidden()
            .when(inline, |d| {
                d.flex_shrink_0()
                    .max_w(gpui::relative(LOCATION_SHARE))
                    .child(
                        div()
                            .flex_shrink_0()
                            .w(gpui::px(1.))
                            .h(rpx(ICON_SM))
                            .bg(c::BORDER())
                            .mx(rpx(SPACE_SM)),
                    )
            })
            .child(
                div()
                    .debug_selector(|| "session-location-computer".into())
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .min_w_0()
                    .text_color(c::FG())
                    .child(icon("laptop", ICON_SM, c::FG_DIM()).flex_shrink_0())
                    .child(div().min_w_0().w(computer_width).truncate().child(computer)),
            );
        if !has_project {
            return row;
        }
        row.child(
            div()
                .flex_shrink_0()
                .size(rpx(LOCATION_DOT))
                .rounded_full()
                .mx(rpx(if compact { SPACE_XS / 2. } else { SPACE_XS }))
                .bg(c::FG_MUTE()),
        )
        .child(
            div()
                .debug_selector(|| "session-location-project".into())
                .flex()
                .items_center()
                .gap(rpx(SPACE_SM))
                .min_w_0()
                .when(!tiny, |p| {
                    p.child(components::project_symbol(self.identity, ICON_MD))
                })
                .child(div().min_w_0().w(project_width).truncate().child(project)),
        )
        .when_some(checkout, |row, checkout| {
            let single = matches!(checkout, Checkout::Single(_));
            let glyph = if single {
                "git-branch"
            } else {
                "across-worktrees"
            };
            let text = match checkout {
                Checkout::Count(n) => count_label::render(
                    &count_label::Bindings {
                        count: format!("{n} worktrees").into(),
                    },
                    window,
                    cx,
                ),
                Checkout::Single(name) | Checkout::Pair(name) => div()
                    .w(measure(&name, window))
                    .min_w_0()
                    .truncate()
                    .child(name)
                    .into_any_element(),
            };
            row.child(div().flex_shrink_0().text_color(c::FG_MUTE()).child("/"))
                .child(
                    div()
                        .debug_selector(|| "session-location-worktree".into())
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(rpx(SPACE_SM))
                        .when(!single, gpui::Styled::flex_shrink_0)
                        .when(!tiny, |d| {
                            d.child(icon(glyph, ICON_MD, c::FG_DIM()).flex_shrink_0())
                        })
                        .child(text),
                )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_counts_follow_session_paths() {
        let location = |roots: &[(&str, &str, bool)]| {
            Location::new(
                ProjectIdentity::for_path("/server"),
                "server",
                roots.iter().copied(),
            )
        };
        assert_eq!(location(&[]).checkout(|_| true), None);
        let main = location(&[("server", "/server", true)]);
        assert_eq!(
            main.checkout(|_| true),
            Some(Checkout::Single("Main checkout".into()))
        );
        let mut roots = vec![
            ("server", "/tree/sip-451", false),
            ("server", "/tree/sip-451/", false),
        ];
        assert_eq!(
            location(&roots).checkout(|_| true),
            Some(Checkout::Single("sip-451".into()))
        );
        roots.push(("server", "/tree/sip-468", false));
        assert_eq!(
            location(&roots).checkout(|_| true),
            Some(Checkout::Pair("sip-451 + sip-468".into()))
        );
        assert_eq!(
            location(&roots).checkout(|_| false),
            Some(Checkout::Count(2))
        );
        roots.push(("web", r"C:\web\sip-451", false));
        assert_eq!(
            location(&roots).checkout(|_| true),
            Some(Checkout::Count(3))
        );
        roots.remove(2);
        let shared = location(&roots);
        assert_eq!(shared.project_name(false), "server + web");
        assert_eq!(shared.project_name(true), "server + 1");
        assert_eq!(
            shared.checkout(|_| true),
            Some(Checkout::Single("sip-451".into()))
        );
    }
}
