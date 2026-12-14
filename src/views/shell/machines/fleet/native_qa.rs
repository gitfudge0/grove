//! Exercise the actual shell and remote projection in an isolated desktop.
//! This fixture does not run a provider or create a network connection.
use super::*;
use grove_core::provider::{Provider, SavedSession, Snapshot, Status};
use serde_json::json;

#[test]
#[ignore = "requires a fresh isolated Grove configuration and private X11 display"]
fn remote_composer_native_qa() {
    use crate::{
        settings::SettingsState,
        theme::{DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME},
        zoom::ZoomState,
    };
    let out = std::path::PathBuf::from(std::env::var_os("GROVE_REMOTE_CAPTURE").unwrap());
    let config = out.join("config");
    assert_eq!(
        std::env::var_os("GROVE_CONFIG_DIR").unwrap(),
        config.as_os_str()
    );
    assert_eq!(
        std::env::var_os("GROVE_TEST_CONFIG_DIR").unwrap(),
        config.as_os_str()
    );
    assert!(!config.exists());
    let title = "Grove session comparison QA";
    gpui_platform::application().with_assets(crate::assets::Assets).run(move |cx|{
        gpui_component::init(cx);
        cx.set_global(SettingsState::new(Default::default()));
        cx.set_global(ZoomState::new(1.0));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_global(ThemeState::new(false,DEFAULT_DARK_THEME.into(),DEFAULT_LIGHT_THEME.into()));
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
        let mut retained=None;
        let win=cx.open_window(gpui::WindowOptions{
            app_id:Some("dev.grove.remote-qa".into()),kind:gpui::WindowKind::PopUp,
            window_bounds:Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.),gpui::px(0.)),gpui::size(gpui::px(1080.),gpui::px(738.))))),..Default::default()
        },|w,cx|{
            w.set_window_title(title);
            let shell=cx.new(|cx|Shell::new(w,cx));
            let hub=fleet(cx).unwrap();
            let service=hub.read(cx).service.clone();
            let panel=cx.new(|cx|Machines::new(service.clone(),false,w,cx));
            let key="qa".to_owned();
            service.update(cx,|s,_|s.host.book.names.insert(key.clone(),"Office Mac".into()));
            let target=Target{project:"/Grove".into(),checkout:"/Grove/drafts".into(),generation:"g".into(),session:1,..Default::default()};
            let mut snap=Snapshot::new(SavedSession::empty("qa".into(),Provider::Codex,"Grove".into(),target.checkout.clone()));
            snap.status=Status::Done;
            snap.saved.title=Some("Restore unsent messages".into());
            snap.model=Some("gpt-5.4".into());
            snap.effort=Some("high".into());
            snap.access=Some("workspace-write".into());
            snap.models=vec![json!({"model":"gpt-5.4","displayName":"GPT-5.4","supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"},{"reasoningEffort":"high"}]}),json!({"model":"gpt-5.3-codex","displayName":"GPT-5.3-Codex"})].into();
            snap.saved.context=Some(grove_core::provider::ContextUsage{used:32000,window:100000});
            snap.saved.items.push(json!({"type":"userMessage","id":"u","content":[{"type":"text","text":"If I switch sessions while typing, my draft disappears. Can you fix that and add a regression test?"}]}));
            snap.saved.items.push(json!({"type":"agentMessage","id":"a","text":"I traced the reset to the session switch. The composer was clearing its input before saving the previous draft."}));
            snap.saved.items.push(json!({"type":"agentMessage","id":"b","text":"I fixed the draft loss. Each session now keeps its own text, cursor position and attachments when you switch away.\n\n**All 12 tests passed.** The new test switches from one session to another and back, then checks that the original draft is intact."}));
            snap.saved.work_periods.push(grove_core::provider::WorkPeriod{start_item:0,end_item:Some(3),duration_ms:Some(84000),subagents:vec![]});
            panel.update(cx,|p,cx|{
                p.key=key.clone();p.managed=true;p.online=true;p.access=Access::Development;p.target=target.clone();
                p.state=State{detailed_catalogs:true,attachment_support:true,side_chat:Some(Default::default()),selected:1,computer:"Office Mac".into(),generation:"g".into(),projects:vec![target.project.clone()],agents:vec!["Codex".into(),"Claude".into()],checkouts:[(target.project.clone(),vec![(target.checkout.clone(),"drafts".into())])].into(),conversation:Some(Box::new(ConversationState::capture(&snap,p.access))),..Default::default()};
                for (id,title,agent,branch) in [(1,"Restore unsent messages",Agent::Codex,"drafts"),(2,"Filter archived sessions",Agent::Claude,"search")]{
                    p.state.sessions.push((id,title.into(),format!("/Grove/{branch}"),target.project.clone()));
                    p.state.session_cards.insert(id,SessionCard{project:"Grove".into(),title:title.into(),branch:branch.into(),agent,status:"Done".into(),identity:grove_core::storage::identity::ProjectIdentity::for_path("/Grove"),tasks:None});
                }
                p.sync_conversation(w,cx);
            });
            hub.update(cx,|f,cx|{
                f.clients.insert(key.clone(),panel.clone());
                f.choices.insert(key.clone(),Choice{checked:[("Codex".into(), Instant::now())].into(),target:Target{session:0,..target},agent:"Codex".into(),catalogs:[("Codex".into(),Ok(std::rc::Rc::new(ModelCatalog::from_snapshot(&snap))))].into(),..Default::default()});
                f.selected=Some(key);
                cx.emit(Navigate::Open(panel.clone()));
                cx.notify();
            });
            let sidebar=shell.read(cx).sidebar.clone();
            retained=Some((panel,snap,hub,sidebar));
            cx.new(|cx|gpui_component::Root::new(shell,w,cx))
        }).unwrap();
        let (panel,mut snap,hub,sidebar)=retained.unwrap();
        cx.spawn(async move|cx|{
            for name in ["remote","files","side-chat","working","attachments","interrupted","picker","home","home-picker","local"]{
                cx.update_window(win.into(),|_,w,cx|{
                    if name=="local"{
                        sidebar.update(cx,|s,cx|s.remote_comparison_local(snap.clone(),w,cx));
                    }else if name=="home-picker"{
                        sidebar.update(cx,|s,cx|s.remote_comparison_picker(w,cx));
                    }else if name=="home"{hub.update(cx,|_,cx|cx.emit(Navigate::Home));}
                    else if name=="files" {panel.update(cx,|p,cx|{p.files_open=true;p.result=Some("src\nCargo.toml\nREADME.md".into());cx.notify();});}
                    else if name=="side-chat" {
                        panel.update(cx,|p,cx|{p.action(Ui::SideChat,w,cx).unwrap();p.result=None;cx.notify();});
                    }else if name=="working" {
                        snap.status=Status::Working;
                        snap.saved.items.push(json!({"type":"plan","id":"tasks","plan":[{"step":"Save the outgoing draft","status":"completed"},{"step":"Restore attachments and cursor","status":"completed"},{"step":"Run the regression suite","status":"in_progress"}]}));
                        panel.update(cx,|p,cx|{
                            p.state.conversation=Some(Box::new(ConversationState::capture(&snap,p.access)));
                            p.side_chat_open=false;p.state.session_cards.get_mut(&1).unwrap().status="Working".into();
                            p.state.turn=Some("t".into());
                            p.sync_conversation(w,cx);
                            cx.notify();
                        });
                    }else if name!="remote"{
                        if name=="attachments"{
                            snap.status=Status::Done;
                            snap.saved.items.pop();
                            panel.update(cx,|p,cx|{
                                p.state.conversation=Some(Box::new(ConversationState::capture(&snap,p.access)));
                                p.state.session_cards.get_mut(&1).unwrap().status="Done".into();
                                p.state.turn=None;
                                p.sync_conversation(w,cx);
                                cx.notify();
                            });
                        }
                        let view=panel.read(cx).conversation_view().unwrap();
                        view.update(cx,|v,cx|v.remote_qa_state(name,w,cx));
                    }
                    w.refresh();
                }).unwrap();
                cx.background_executor().timer(std::time::Duration::from_millis(750)).await;
                assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join(format!("{name}.png"))).status().unwrap().success());
            }
            cx.update(|cx|cx.quit());
        }).detach();
    });
}
