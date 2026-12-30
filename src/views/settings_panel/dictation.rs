//! Local speech packs belong to this computer, independently of the active workspace.
use super::*;
use crate::speech_assets::desktop::{self, Action, Language, Snapshot};

#[derive(Clone, Copy, Default, PartialEq)]
enum Feedback {
    #[default]
    Model,
    Updates,
    Storage,
}

#[derive(Default)]
pub(super) struct State {
    snapshot: Option<Snapshot>,
    busy: Option<&'static str>,
    error: Option<String>,
    feedback: Feedback,
    confirm: Option<String>,
    search: Option<(Entity<InputState>, Subscription)>,
}

fn installed(s: &Snapshot) -> impl Iterator<Item = &Language> {
    let mut seen = HashSet::new();
    s.languages
        .iter()
        .filter(move |l| l.installed && seen.insert(&l.pack))
}

fn names(s: &Snapshot, pack: &str) -> String {
    s.languages
        .iter()
        .filter(|l| l.pack == pack)
        .map(|l| l.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn last_check(s: &Snapshot) -> String {
    let Some(time) = s
        .checked
        .and_then(|n| i64::try_from(n).ok())
        .and_then(|n| jiff::Timestamp::from_second(n).ok())
    else {
        return "Last checked · Never".into();
    };
    let time = time
        .to_zoned(jiff::tz::TimeZone::system())
        .strftime("%b %d at %H:%M")
        .to_string();
    let updates = installed(s).filter(|l| l.update).count();
    let status = match updates {
        0 if installed(s).next().is_none() => "No installed models".into(),
        0 => "All models up to date".into(),
        1 => "1 update available".into(),
        n => format!("{n} updates available"),
    };
    format!("{status} · Checked {time}")
}

fn detail(label: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_color(c::FG_DIM())
        .text_size(rpx(TEXT_SMALL))
        .child(label.into())
}

fn model_status(lang: &Language) -> (&'static str, StatusKind) {
    if !lang.installed {
        ("Download required", StatusKind::Idle)
    } else if lang.update {
        ("Update available", StatusKind::Warning)
    } else {
        ("Ready", StatusKind::Success)
    }
}

impl State {
    fn message(&self, section: Feedback, cx: &App) -> Option<gpui::Div> {
        if self.snapshot.is_some() && section != self.feedback {
            return None;
        }
        let (kind, label) = if let Some(error) = &self.error {
            (StatusKind::Failed, error.as_str())
        } else {
            (StatusKind::Working, self.busy?)
        };
        Some(
            status::label("dictation-progress", kind, label.to_owned(), ICON_SM, cx)
                .text_size(rpx(TEXT_SMALL))
                .py(rpx(SPACE_LG)),
        )
    }

    pub(super) fn summary(&self) -> String {
        self.snapshot
            .as_ref()
            .and_then(|s| s.languages.iter().find(|l| l.code == s.selected))
            .map(|l| format!("{} · {} on this device", l.name, model_status(l).0))
            .unwrap_or_else(|| "Choose a language and manage local speech models.".into())
    }
}

fn matching_languages<'a>(s: &'a Snapshot, query: &str) -> Vec<&'a Language> {
    let mut matches: Vec<_> = s
        .languages
        .iter()
        .filter(|l| l.name.to_lowercase().contains(query) || l.code.to_lowercase().contains(query))
        .collect();
    matches.sort_by_key(|l| (l.code != s.selected, !l.installed));
    matches
}

fn heading(title: &'static str, info: String) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .justify_between()
        .gap(rpx(SPACE_LG))
        .pt(rpx(SPACE_20))
        .pb(rpx(SPACE_LG))
        .border_b_1()
        .border_color(c::BORDER_SOFT())
        .child(
            div()
                .text_size(rpx(TEXT_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .when(!info.is_empty(), |row| row.child(detail(info)))
}

fn model_card(
    s: &Snapshot,
    lang: &Language,
    ready: bool,
    compact: bool,
    window: &Window,
    cx: &Context<SettingsPanel>,
) -> gpui::Div {
    const MIC_TILE: f32 = 36.;
    const LANGUAGE_SIZE: f32 = 18.;
    let (label, kind) = model_status(lang);
    let others = s
        .languages
        .iter()
        .filter(|l| l.pack == lang.pack && l.code != lang.code)
        .map(|l| l.name.as_str())
        .collect::<Vec<_>>();
    let scope = if others.is_empty() {
        format!("For {} only.", lang.name)
    } else {
        format!("Also supports {}.", others.join(", "))
    };
    let gap = if compact { SPACE_LG } else { SPACE_2XL };
    let row = || {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(rpx(gap))
    };
    let column = || {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(rpx(FIELD_LABEL_COL_W))
            .max_w_full()
    };
    div()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_2XL))
        .p(rpx(if compact { SPACE_2XL } else { SPACE_3XL }))
        .bg(c::BG_RAIL())
        .rounded(rpx(RADIUS_CHROME))
        .border_1()
        .border_color(c::BORDER_SOFT())
        .child(
            row()
                .when(!compact, |r| {
                    r.child(
                        div()
                            .size(rpx(MIC_TILE))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(c::STATUS_INFO().opacity(0.13))
                            .rounded(rpx(RADIUS_CHROME))
                            .child(crate::icons::icon("mic", ICON_LG, c::STATUS_INFO())),
                    )
                })
                .child(
                    column().child(detail("Spoken language")).child(
                        div()
                            .text_size(rpx(LANGUAGE_SIZE))
                            .line_height(rpx(CONTROL_H))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(lang.name.clone()),
                    ),
                )
                .child(
                    components::form_action(
                        "dictation-language",
                        "Change language",
                        false,
                        window,
                        cx,
                    )
                    .icon(gpui_component::Icon::default().path("icons/chev-down.svg"))
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_language(window, cx))),
                ),
        )
        .child(
            row()
                .border_t_1()
                .border_color(c::BORDER_SOFT())
                .pt(rpx(SPACE_2XL))
                .child(
                    column()
                        .child(
                            status::label("dictation-pack", kind, label, ICON_SM, cx)
                                .text_size(rpx(TEXT_SMALL)),
                        )
                        .child(detail(format!("TinyASR · {} MiB · {scope}", lang.mib))),
                )
                .when(!lang.installed || lang.update, |row| {
                    let code = lang.code.clone();
                    let label = if lang.installed {
                        "Update model"
                    } else {
                        "Download model"
                    };
                    row.child(
                        components::form_action("dictation-install", label, true, window, cx)
                            .icon(gpui_component::Icon::default().path("icons/download.svg"))
                            .disabled(!ready)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_dictation_action(Action::Install(code.clone()), cx)
                            })),
                    )
                }),
        )
}

impl SettingsPanel {
    pub(crate) fn open_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open(window, cx);
        self.select_category(Category::General, cx);
        self.open_nested(Page::Dictation, window, cx);
    }

    #[cfg(not(test))]
    pub(super) fn schedule_dictation_checks(cx: &mut Context<Self>) {
        // The persisted last check gates network traffic even across restarts.
        cx.spawn(async move |this, cx| {
            while this
                .update(cx, |this, cx| {
                    if !this.open
                        || this.page != Page::Dictation
                        || (this.dictation.search.is_none() && this.dictation.confirm.is_none())
                    {
                        this.run_dictation_action(Action::CheckIfDue, cx);
                    }
                })
                .is_ok()
            {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3600))
                    .await;
            }
        })
        .detach();
    }

    pub(super) fn load_dictation(&mut self, cx: &mut Context<Self>) {
        self.dictation.search = None;
        self.dictation.confirm = None;
        self.run_dictation_action(Action::CheckIfDue, cx);
    }

    fn run_dictation_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.dictation.busy.is_some() {
            return;
        }
        self.dictation.confirm = None;
        self.dictation.error = None;
        self.dictation.feedback = match &action {
            Action::Check | Action::CheckIfDue | Action::Auto(_) => Feedback::Updates,
            Action::Remove(_) => Feedback::Storage,
            Action::Install(code)
                if self
                    .dictation
                    .snapshot
                    .as_ref()
                    .is_some_and(|s| &s.selected != code) =>
            {
                Feedback::Storage
            }
            _ => Feedback::Model,
        };
        self.dictation.busy = Some(match action {
            Action::Check => "Checking for updates…",
            Action::CheckIfDue => "Loading model status…",
            Action::Select(_) | Action::Auto(_) => "Saving settings…",
            Action::Install(_) => "Downloading and verifying model…",
            Action::Remove(_) => "Removing model…",
        });
        cx.notify();
        let work = cx.background_spawn(async move {
            match desktop::apply(action) {
                Ok(s) => (Some(s), None),
                Err(e) => (desktop::snapshot().ok(), Some(format!("{e:#}"))),
            }
        });
        cx.spawn(async move |this, cx| {
            let (snapshot, error) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.dictation.busy = None;
                this.dictation.snapshot = snapshot;
                this.dictation.error = error;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn dismiss_dictation_choice(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.dictation.search.take().is_none() && self.dictation.confirm.take().is_none() {
            return false;
        }
        self.focus.focus(window, cx);
        cx.notify();
        true
    }

    fn choose_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dictation.confirm = None;
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search languages"));
        let subscription = cx.subscribe(&input, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.scroll.set_offset(gpui::Point::default());
                cx.notify();
            }
        });
        input.focus_handle(cx).focus(window, cx);
        self.scroll.set_offset(gpui::Point::default());
        self.dictation.search = Some((input, subscription));
        cx.notify();
    }

    fn languages(
        &self,
        input: &Entity<InputState>,
        s: &Snapshot,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let query = input.read(cx).value().trim().to_lowercase();
        let mut body = div().flex().flex_col().child(
            div()
                .flex()
                .items_center()
                .gap(rpx(SPACE_LG))
                .child(
                    components::project_field_well(
                        input.focus_handle(cx).is_focused(window),
                        false,
                    )
                    .flex_1()
                    .flex_row()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .child(crate::icons::icon("search", ICON_LG, c::FG_DIM()))
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(input)
                                .file_drop_overlay(components::file_drop_overlay())
                                .aria_label("Search languages")
                                .appearance(false)
                                .bordered(false)
                                .focus_bordered(false)
                                .p_0()
                                .text_size(rpx(FORM_VALUE_SIZE))
                                .text_color(c::FG()),
                        ),
                    ),
                )
                .child(
                    components::form_action("language-cancel", "Cancel", false, window, cx)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_dictation_choice(window, cx);
                        })),
                ),
        );
        let matches = matching_languages(s, &query);
        let summary = if query.is_empty() {
            format!("Installed first · {}", s.languages.len())
        } else {
            format!("{} of {}", matches.len(), s.languages.len())
        };
        body = body
            .child(detail("Selecting a language won’t download a model.").pt(rpx(SPACE_XL)))
            .child(heading("Languages", summary));
        if matches.is_empty() {
            let input = input.clone();
            return body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py(rpx(SPACE_20))
                    .gap(rpx(SPACE_SM))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("No matching languages"),
                    )
                    .child(detail("Try another name or a language code."))
                    .child(
                        components::form_action(
                            "language-clear",
                            "Clear search",
                            false,
                            window,
                            cx,
                        )
                        .on_click(cx.listener(move |_, _, window, cx| {
                            input.update(cx, |i, cx| i.set_value("", window, cx));
                            input.focus_handle(cx).focus(window, cx);
                        })),
                    ),
            );
        }
        let selected = s.languages.iter().find(|l| l.code == s.selected);
        for lang in matches {
            let code = lang.code.clone();
            let current = code == s.selected;
            let status = if lang.installed {
                let shared = selected.filter(|other| !current && other.pack == lang.pack);
                div()
                    .flex()
                    .flex_wrap()
                    .child(detail("Installed").text_color(c::STATUS_SUCCESS()))
                    .when_some(shared, |row, other| {
                        row.child(detail(format!(" · Included with {}", other.name)))
                    })
            } else {
                detail(format!("{} MiB download", lang.mib))
            };
            let control = if current {
                status::label(
                    "dictation-selected",
                    StatusKind::Success,
                    "Selected",
                    ICON_SM,
                    cx,
                )
                .text_color(c::STATUS_INFO())
                .text_size(rpx(TEXT_SMALL))
                .into_any_element()
            } else {
                components::form_action(format!("language-{code}"), "Select", false, window, cx)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dismiss_dictation_choice(window, cx);
                        this.scroll.set_offset(gpui::Point::default());
                        this.run_dictation_action(Action::Select(code.clone()), cx);
                    }))
                    .into_any_element()
            };
            body = body.child(
                Self::setting_row_content(lang.name.clone(), status, control).py(rpx(SPACE_LG)),
            );
        }
        body
    }

    pub(super) fn dictation_body(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let state = &self.dictation;
        let ready = state.busy.is_none() && state.confirm.is_none();
        let mut body = div().flex().flex_col().min_w_0().text_color(c::FG());
        let Some(s) = &state.snapshot else {
            body = body.children(state.message(Feedback::Model, cx));
            return body.when(ready, |b| {
                b.child(
                    components::form_actions().child(
                        components::form_action("dictation-retry", "Retry", false, window, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.load_dictation(cx))),
                    ),
                )
            });
        };
        if let Some((input, _)) = &state.search {
            return self.languages(input, s, window, cx);
        }
        let selected = s.languages.iter().find(|l| l.code == s.selected);
        if let Some(lang) = selected {
            body = body.child(model_card(
                s,
                lang,
                ready,
                self.compact_layout(window),
                window,
                cx,
            ));
        }
        body = body
            .children(state.message(Feedback::Model, cx))
            .child(heading("Updates", String::new()))
            .child(Self::setting_row(
                "Model updates",
                last_check(s),
                components::form_action("dictation-check", "Check for updates", false, window, cx)
                    .icon(gpui_component::Icon::default().path("icons/refresh.svg"))
                    .disabled(!ready)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.run_dictation_action(Action::Check, cx)),
                    ),
            ))
            .children(state.message(Feedback::Updates, cx))
            .child(Self::setting_row(
                "Check automatically",
                "Check daily. Downloads always need your approval.",
                components::boolean_choices(
                    "dictation-auto",
                    "Check automatically",
                    s.auto,
                    ready,
                    cx,
                    |this, enabled, _, cx| this.run_dictation_action(Action::Auto(enabled), cx),
                ),
            ));
        body = body.child(heading(
            "Installed models",
            if s.storage_mib > 0 {
                format!("{} MiB on this device", s.storage_mib)
            } else {
                String::new()
            },
        ));
        body = body.children(state.message(Feedback::Storage, cx));
        if s.storage_mib == 0 {
            body = body.child(
                detail("No models installed. Download a language model above to get started.")
                    .pt(rpx(SPACE_XL)),
            );
        }
        for pack in installed(s) {
            let code = pack.code.clone();
            let mut actions = div().flex().flex_wrap().gap(rpx(SPACE_LG));
            let confirming = state.confirm.as_ref() == Some(&code);
            let current = selected.is_some_and(|l| l.pack == pack.pack);
            let mut status = div()
                .flex()
                .flex_wrap()
                .child(detail(format!("{} MiB", pack.installed_pack_mib)))
                .when(current, |row| {
                    row.child(detail(" · Selected").text_color(c::STATUS_INFO()))
                })
                .when(pack.update, |row| {
                    row.child(detail(" · Update available").text_color(c::STATUS_WARNING()))
                });
            if confirming {
                let consequence = if current {
                    "You’ll need another model to dictate."
                } else {
                    "You can download it again."
                };
                status = detail(format!(
                    "Remove this model for all listed languages? {consequence}"
                ))
                .text_color(c::FORM_ERROR());
                actions = actions.child(
                    components::form_action("dictation-keep", "Cancel", false, window, cx)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_dictation_choice(window, cx);
                        })),
                );
            } else if pack.update && !current {
                let update = code.clone();
                actions = actions.child(
                    components::form_action(
                        format!("dictation-update-{code}"),
                        "Update",
                        true,
                        window,
                        cx,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_dictation_action(Action::Install(update.clone()), cx)
                    })),
                );
            }
            actions = actions.child(
                components::dense_action_with_colors(
                    format!("dictation-remove-{code}"),
                    if confirming { "Remove" } else { "Remove…" },
                    if confirming {
                        c::FIELD_FILL()
                    } else {
                        c::BG().opacity(0.)
                    },
                    if confirming {
                        c::FORM_ERROR()
                    } else {
                        c::FG_DIM()
                    },
                    c::BG_HOVER(),
                    window,
                    cx,
                )
                .when(!confirming, |b| {
                    b.icon(gpui_component::Icon::default().path("icons/trash.svg"))
                })
                .disabled(!ready && !confirming)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if confirming {
                        this.run_dictation_action(Action::Remove(code.clone()), cx);
                    } else {
                        this.dictation.confirm = Some(code.clone());
                        cx.notify();
                    }
                })),
            );
            body = body.child(Self::setting_row_content(
                names(s, &pack.pack),
                status,
                actions,
            ));
        }
        if s.detector_mib > 0 {
            body = body.child(
                detail(format!(
                    "Total includes {} MiB of shared speech detection data.",
                    s.detector_mib
                ))
                .pt(rpx(SPACE_XL)),
            );
        }
        let source =
            "Grove verifies each model from dkaraush/tinyasr on GitHub before installing it.";
        body.child(
            div()
                .flex()
                .items_start()
                .gap(rpx(SPACE_MD))
                .pt(rpx(SPACE_3XL))
                .child(div().pt(rpx(SPACE_SM)).child(crate::icons::icon(
                    "lock",
                    ICON_SM,
                    c::FG_DIM(),
                )))
                .child(detail(source).min_w_0()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{draw, setup};
    use super::*;

    fn fixture() -> Snapshot {
        Snapshot {
            storage_mib: 66,
            detector_mib: 2,
            languages: [
                ("en", "English", "en-ru-uk"),
                ("hi", "Hindi", "hi"),
                ("ru", "Russian", "en-ru-uk"),
                ("es", "Spanish", "es"),
                ("uk", "Ukrainian", "en-ru-uk"),
            ]
            .into_iter()
            .map(|(code, name, pack)| Language {
                code: code.into(),
                name: name.into(),
                pack: pack.into(),
                installed: code != "es",
                update: pack == "en-ru-uk",
                mib: 34,
                installed_pack_mib: 32,
            })
            .collect(),
            selected: "en".into(),
            auto: false,
            checked: Some(1780824492),
        }
    }

    #[test]
    fn dictation_shared_pack_updates_count_once() {
        let s = fixture();
        assert_eq!(installed(&s).count(), 2);
        assert_eq!(names(&s, "en-ru-uk"), "English, Russian, Ukrainian");
        assert!(last_check(&s).starts_with("1 update available"));
    }

    #[test]
    fn dictation_search_prioritizes_selected_then_installed() {
        let mut s = fixture();
        s.selected = "ru".into();
        let codes: Vec<_> = matching_languages(&s, "")
            .into_iter()
            .map(|l| l.code.as_str())
            .collect();
        assert_eq!(codes, ["ru", "en", "hi", "uk", "es"]);
        assert_eq!(matching_languages(&s, "hi")[0].name, "Hindi");
        assert!(matching_languages(&s, "missing").is_empty());
    }

    fn open(panel: &mut SettingsPanel, window: &mut Window, cx: &mut Context<SettingsPanel>) {
        // Prevent a real settings read or network check while navigating.
        panel.dictation.busy = Some("Loading");
        panel.open_dictation(window, cx);
        panel.dictation.busy = None;
        panel.dictation.snapshot = Some(fixture());
    }

    #[gpui::test]
    fn dictation_navigation_and_escape_keep_installed_models(cx: &mut gpui::TestAppContext) {
        cx.update(setup);
        let (panel, cx) = cx.add_window_view(|_, cx| {
            let runtime = cx.new(Runtime::new);
            SettingsPanel::new(runtime, cx)
        });
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                panel.category = Category::Agents;
                open(panel, window, cx);
                panel.dictation.confirm = Some("en".into());
            })
        });
        draw(cx);
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| {
            panel.update(cx, |panel, cx| {
                assert_eq!(panel.category, Category::General);
                assert_eq!(panel.page, Page::Dictation);
                assert!(panel.dictation.confirm.is_none());
                assert_eq!(
                    installed(panel.dictation.snapshot.as_ref().unwrap()).count(),
                    2
                );
                panel.choose_language(window, cx);
            })
        });
        draw(cx);
        cx.simulate_keystrokes("escape");
        cx.update(|_, cx| {
            assert!(panel.read(cx).dictation.search.is_none());
            assert_eq!(panel.read(cx).page, Page::Dictation);
        });
        draw(cx);
        cx.simulate_keystrokes("escape");
        cx.update(|_, cx| assert_eq!(panel.read(cx).page, Page::Settings));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    #[ignore = "requires an isolated config and headless GPU renderer"]
    fn native_dictation_settings_snapshots() {
        use std::{path::PathBuf, sync::Arc, time::Duration};
        assert!(!std::env::var_os("GROVE_CONFIG_DIR").unwrap().is_empty());
        let out = PathBuf::from(std::env::var_os("GROVE_DICTATION_CAPTURE_DIR").unwrap());
        assert!(out.is_absolute());
        fs_err::create_dir_all(&out).unwrap();
        let previous = grove_core::theme::current();
        let mut cx = gpui::HeadlessAppContext::with_platform(
            crate::platform::test_text_system(),
            Arc::new(crate::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|cx| {
            setup(cx);
            crate::fonts::register(cx).unwrap();
        });
        for (theme, width, kind) in [
            ("grove-dark", 900., "update"),
            ("grove-light", 420., "first"),
            ("grove-dark", 900., "languages"),
            ("grove-dark", 900., "remove"),
        ] {
            cx.update(|cx| {
                assert!(grove_core::theme::set_by_name(theme));
                c::sync_component_theme(cx);
            });
            let window = cx
                .open_window(gpui::size(gpui::px(width), gpui::px(860.)), |window, cx| {
                    window.set_rem_size(gpui::px(16.));
                    let runtime = cx.new(Runtime::new);
                    let panel = cx.new(|cx| SettingsPanel::new(runtime, cx));
                    panel.update(cx, |panel, cx| {
                        open(panel, window, cx);
                        let mut snapshot = desktop::snapshot().unwrap();
                        let first = kind == "first";
                        snapshot.selected = if first { "hi" } else { "en" }.into();
                        snapshot.auto = false;
                        snapshot.checked = (kind == "update").then_some(1780824492);
                        snapshot.storage_mib = if first { 0 } else { 65 };
                        snapshot.detector_mib = if first { 0 } else { 2 };
                        for l in &mut snapshot.languages {
                            l.installed_pack_mib = match l.code.as_str() {
                                "en" | "ru" | "uk" if !first => 32,
                                "fr" | "de" if !first => 31,
                                _ => 0,
                            };
                            l.installed = l.installed_pack_mib > 0;
                            l.update = kind == "update" && l.installed_pack_mib == 32;
                        }
                        panel.dictation.snapshot = Some(snapshot);
                        if kind == "languages" {
                            panel.choose_language(window, cx);
                        } else if kind == "remove" {
                            panel.dictation.confirm = Some("en".into());
                        }
                    });
                    cx.new(|cx| {
                        gpui_component::Root::new(panel, window, cx)
                            .bordered(false)
                            .bg(c::BG())
                    })
                })
                .unwrap();
            for _ in 0..4 {
                cx.advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                cx.update_window(window.into(), |_, w, cx| {
                    w.simulate_next_frame(cx);
                    let _ = w.draw(cx);
                })
                .unwrap();
            }
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(out.join(format!("settings-{kind}.png")))
                .unwrap();
            cx.update_window(window.into(), |_, w, _| w.remove_window())
                .unwrap();
        }
        cx.update(|cx| {
            grove_core::theme::set(previous);
            c::sync_component_theme(cx);
        });
    }
}
