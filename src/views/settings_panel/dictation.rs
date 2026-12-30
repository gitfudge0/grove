//! Local speech packs belong to this computer, independently of the active workspace.
use super::*;
use crate::speech_assets::desktop::{self, Action, Language, Snapshot};

#[derive(Default)]
pub(super) struct State {
    snapshot: Option<Snapshot>,
    busy: Option<&'static str>,
    error: Option<String>,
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
        return "No checks yet. Checking never downloads a model.".into();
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
        let mut body = div().flex().flex_col().gap(rpx(SPACE_LG)).child(
            div()
                .flex()
                .items_center()
                .gap(rpx(SPACE_LG))
                .child(
                    components::project_field_well(false, false).flex_1().child(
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
                )
                .child(
                    components::form_action("language-cancel", "Cancel", false, window, cx)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_dictation_choice(window, cx);
                        })),
                ),
        );
        let mut any = false;
        for lang in s
            .languages
            .iter()
            .filter(|l| l.name.to_lowercase().contains(&query) || l.code.to_lowercase() == query)
        {
            any = true;
            let code = lang.code.clone();
            let current = code == s.selected;
            let label = if current { "Selected" } else { "Select" };
            let status = if lang.installed {
                "Installed".to_string()
            } else {
                format!("{} MiB download", lang.mib)
            };
            body = body.child(Self::setting_row(
                lang.name.clone(),
                status,
                components::form_action(format!("language-{code}"), label, false, window, cx)
                    .disabled(current)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dismiss_dictation_choice(window, cx);
                        this.scroll.set_offset(gpui::Point::default());
                        this.run_dictation_action(Action::Select(code.clone()), cx);
                    })),
            ));
        }
        body.when(!any, |b| b.child(detail("No matching languages.")))
    }

    pub(super) fn dictation_body(&self, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let state = &self.dictation;
        let ready = state.busy.is_none();
        let mut body = div().flex().flex_col().min_w_0().text_color(c::FG());
        if let Some(message) = state.busy {
            body = body.child(
                detail(message)
                    .pb(rpx(SPACE_LG))
                    .text_color(c::STATUS_INFO()),
            );
        }
        if let Some(error) = &state.error {
            body = body.child(
                detail(error.clone())
                    .pb(rpx(SPACE_LG))
                    .text_color(c::FORM_ERROR()),
            );
        }
        let Some(s) = &state.snapshot else {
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
        if let Some(selected) = s.languages.iter().find(|l| l.code == s.selected) {
            let status = if !selected.installed {
                "Not installed"
            } else if selected.update {
                "Update available"
            } else {
                "Ready"
            };
            let mut card = div()
                .flex()
                .flex_col()
                .p(rpx(SPACE_3XL))
                .gap(rpx(SPACE_XL))
                .bg(c::BG_RAIL())
                .rounded(rpx(RADIUS_CHROME))
                .border_1()
                .border_color(c::BORDER_SOFT())
                .child(Self::setting_row(
                    selected.name.clone(),
                    format!("TinyASR · {} MiB · {status}", selected.mib),
                    components::form_action(
                        "dictation-language",
                        "Change language",
                        false,
                        window,
                        cx,
                    )
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_language(window, cx))),
                ));
            if !selected.installed || selected.update {
                let code = selected.code.clone();
                let label = if selected.installed {
                    "Update model"
                } else {
                    "Download model"
                };
                card = card
                    .child(detail(format!("Includes {}", names(s, &selected.pack))))
                    .child(
                        components::form_actions().child(
                            components::form_action("dictation-install", label, true, window, cx)
                                .disabled(!ready)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_dictation_action(Action::Install(code.clone()), cx)
                                })),
                        ),
                    );
            } else {
                card = card.child(detail("Use the microphone in the composer to dictate."));
            }
            body = body.child(card);
        }
        body = body
            .child(Self::setting_row(
                "Model updates",
                last_check(s),
                components::form_action("dictation-check", "Check for updates", false, window, cx)
                    .disabled(!ready)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.run_dictation_action(Action::Check, cx)),
                    ),
            ))
            .child(Self::setting_row(
                "Check automatically",
                "Once a day after installation. Downloads always need your approval.",
                components::boolean_choices(
                    "dictation-auto",
                    "Check automatically",
                    s.auto,
                    ready,
                    cx,
                    |this, enabled, _, cx| this.run_dictation_action(Action::Auto(enabled), cx),
                ),
            ));
        if installed(s).next().is_some() {
            body = body.child(Self::section("Installed models"));
        }
        for pack in installed(s) {
            let code = pack.code.clone();
            let mut actions = div().flex().flex_wrap().gap(rpx(SPACE_LG));
            let confirming = state.confirm.as_ref() == Some(&code);
            let mut status = format!("{} MiB", pack.mib);
            if confirming {
                status =
                    "Remove this model for all listed languages? You can download it again.".into();
                actions = actions.child(
                    components::form_action("dictation-keep", "Cancel", false, window, cx)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.dismiss_dictation_choice(window, cx);
                        })),
                );
            } else if pack.update {
                status.push_str(" · Update available");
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
                components::form_action(
                    format!("dictation-remove-{code}"),
                    if confirming {
                        "Remove"
                    } else {
                        "Remove model…"
                    },
                    false,
                    window,
                    cx,
                )
                .disabled(!ready)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if confirming {
                        this.run_dictation_action(Action::Remove(code.clone()), cx);
                    } else {
                        this.dictation.confirm = Some(code.clone());
                        cx.notify();
                    }
                })),
            );
            body = body.child(Self::setting_row(names(s, &pack.pack), status, actions));
        }
        body.child(detail("Source · dkaraush/tinyasr on GitHub. Grove verifies model files before installation.").pt(rpx(SPACE_XL)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{draw, setup};
    use super::*;

    fn fixture() -> Snapshot {
        Snapshot {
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
                        if kind == "first" {
                            panel.dictation.snapshot = Some(desktop::snapshot().unwrap());
                        } else if kind == "languages" {
                            panel.choose_language(window, cx);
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
