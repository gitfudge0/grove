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
    use grove_core::diff::{Hunk, Line, LineKind, Patch};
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
    let steering = std::env::var_os("GROVE_STEER_QA").is_some();
    let claude = std::env::var("GROVE_STEER_QA").as_deref() == Ok("claude");
    let home_qa = std::env::var_os("GROVE_REMOTE_HOME_QA").is_some();
    let agent_qa = std::env::var_os("GROVE_REMOTE_AGENT_QA").is_some();
    let compact = (home_qa || agent_qa) && std::env::var_os("GROVE_COMPACT_CHECKOUT_QA").is_some();
    let mut store = grove_core::storage::Store::default();
    if home_qa {
        let path = out.join("Grove");
        assert!(std::process::Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        fs_err::write(path.join("local-only.txt"), "local").unwrap();
        store
            .projects
            .push(serde_json::from_value(json!({"name":"Grove","path":path})).unwrap());
    }
    let title = "Grove session comparison QA";
    gpui_platform::application().with_assets(crate::assets::Assets).run(move |cx|{
        gpui_component::init(cx);
        cx.set_global(SettingsState::new(store));
        cx.set_global(ZoomState::new(if compact {1.1} else {1.0}));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_global(ThemeState::new(false,DEFAULT_DARK_THEME.into(),DEFAULT_LIGHT_THEME.into()));
        if compact { ThemeState::set_by_name(cx,DEFAULT_LIGHT_THEME); }
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
        let mut retained=None;
        let win=cx.open_window(gpui::WindowOptions{
            app_id:Some("dev.grove.remote-qa".into()),kind:gpui::WindowKind::PopUp,
            window_bounds:Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.),gpui::px(0.)),gpui::size(gpui::px(if compact {1080.} else if home_qa || agent_qa {1440.} else {1080.}),gpui::px(738.))))),..Default::default()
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
            snap.status=if steering { Status::Working } else { Status::Done };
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
            if agent_qa && compact {snap.saved.provider=Provider::Claude;}
            if steering {
                snap.saved.items.truncate(1);
                snap.saved.work_periods[0].end_item=None;
                snap.saved.work_periods[0].duration_ms=None;
                let mut thought=json!({"type":"reasoning","id":"r","summary":[]});
                if claude {
                    snap.saved.provider=Provider::Claude;
                } else {
                    thought["status"]=json!("inProgress");
                }
                snap.saved.items.push(thought);
            }
            panel.update(cx,|p,cx|{
                p.key=key.clone();p.managed=true;p.online=true;p.access=Access::Development;p.target=target.clone();
                p.state=State{detailed_catalogs:true,attachment_support:true,side_chat:Some(SideChatState::default()),selected:1,computer:"Office Mac".into(),generation:"g".into(),projects:vec![target.project.clone()],agents:vec!["Codex".into(),"Claude".into()],checkouts:[(target.project.clone(),vec![(target.checkout.clone(),"drafts".into())])].into(),conversation:Some(Box::new(ConversationState::capture(&snap,p.access))),..Default::default()};
                for (id,title,agent,branch) in [(1,"Restore unsent messages",Agent::Codex,"drafts"),(2,"Filter archived sessions",Agent::Claude,"search")]{
                    let agent=if id==1 && (claude || agent_qa && compact) {Agent::Claude} else {agent};
                    let status=if id==1 && steering {"Working"} else {"Done"};
                    p.state.finishable_sessions.push(id);
                    p.state.sessions.push((id,title.into(),format!("/Grove/{branch}"),target.project.clone()));
                    p.state.session_cards.insert(id,SessionCard{project:"Grove".into(),title:title.into(),branch:branch.into(),agent,status:status.into(),identity:grove_core::storage::identity::ProjectIdentity::for_path("/Grove"),tasks:None});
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
            if std::env::var_os("GROVE_SWITCHER_QA").is_some() {
                cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                cx.update_window(win.into(), |_, w, cx| {
                    w.dispatch_action(Box::new(crate::keymap::SwitchSession), cx);
                }).unwrap();
                cx.background_executor().timer(std::time::Duration::from_millis(650)).await;
                assert!(std::process::Command::new("import").arg("-window").arg(title)
                    .arg(out.join("remote-switcher.png")).status().unwrap().success());
                cx.update(|cx|cx.quit());
                return;
            }
            if std::env::var_os("GROVE_PICKER_QA").is_some() {
                let (tx,rx)=mpsc::sync_channel(8);
                cx.update_window(win.into(),|_,_,cx|{
                    panel.update(cx,|p,_|{
                        p.worker=Some(tx);
                        p.state.picker_support=true;
                        p.state.history_support=true;
                        p.state.parity=true;
                        p.state.workspace_identity="workspace-qa".into();
                        p.state.checkouts.insert("/Grove".into(),vec![
                            ("/Grove".into(),"main".into()),
                            ("/Grove/drafts".into(),"feat/remote-connections".into()),
                            ("/Grove/test".into(),"(detached)".into()),
                            ("/Grove/tools".into(),"fix/toolbar".into()),
                        ]);
                        p.state.sessions[1].2="/Grove/drafts".into();
                    });
                    hub.update(cx,|_,cx|{cx.emit(Navigate::Home);cx.notify()});
                }).unwrap();
                std::thread::spawn(move || {
                    use crate::remote::picker::{Base,Review};
                    let bases=["feat/remote-connections","main","(detached)","develop","origin/main","v1.4.0","fix/toolbar"].into_iter().zip(["74a312e","8e317ac","2c11fb0","6c43b82","b82ea01","3311d2a","35cb5dd"]).map(|(name,sha)|Base{name:name.into(),sha:sha.into()}).collect::<Vec<_>>();
                    while let Ok((_,job))=rx.recv(){
                        if let client::Job::HomeBrowse(t,Browse::PickerInfo,reply)=job{
                            let _=reply.send(CheckoutPage{text:if t.checkout.ends_with("/test"){"2"}else{"0"}.into(),preview:Some("2c11fb0".into()),..Default::default()});
                            continue;
                        }
                        let client::Job::Picker(req,tx)=job else{continue};
                        let dirty=req.target.checkout.ends_with("/test");
                        let active=req.target.checkout.ends_with("/drafts");
                        let res=match req.op{
                            Op::Repository(Repo::PickerBases)=>Response::PickerBases(bases.clone()),
                            Op::Repository(Repo::PickerInspect)=>Response::PickerReview(Review{
                                branch:bases[if dirty{2}else if active{0}else{6}].name.clone(),revision:"test".into(),changed:if dirty{2}else{0},untracked:usize::from(dirty),ignored:0,
                                bases:vec![bases[if dirty{2}else if active{0}else{6}].clone()],
                                sessions:if active{vec![("1".into(),"Codex · Review reconnect logic".into()),("2".into(),"Claude · Test offline recovery".into())]}else{vec![]}
                            }),
                            _=>Response::Error("Read-only QA fixture".into()),
                        };
                        let _=tx.send(res);
                    }
                });
                for _ in 0..1800 {
                    cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                    if out.join("done").exists(){break}
                }
                cx.update(|cx|cx.quit());
                return;
            }
            if std::env::var_os("GROVE_REMOTE_FILES_QA").is_some() {
                let (tx,rx)=mpsc::sync_channel(8);
                cx.update_window(win.into(),|_,w,cx|{
                    panel.update(cx,|p,cx|{
                        p.worker=Some(tx);
                        p.state.parity=true;
                        p.action(Ui::Files,w,cx).unwrap();
                        cx.notify();
                    });
                }).unwrap();
                std::thread::spawn(move || {
                    while let Ok((_,job))=rx.recv(){
                        if let client::Job::Files(target,query,offset,reply)=job{
                            assert_eq!(target.checkout,"/Grove/drafts");
                            let mut page=CheckoutPage::default();
                            match query {
                                Browse::Directory(path) if path.is_empty()=>page.rows=vec![("src".into(),"folder".into()),("Cargo.toml".into(),"file".into())],
                                Browse::Directory(path) if path=="src"=>page.rows=vec![("src/main.rs".into(),"file".into())],
                                Browse::File(path) if path=="src/main.rs"=>{
                                    if offset==0 { page.text="fn main() {\n".into(); page.next=Some(page.text.len()); }
                                    else {page.text="    println!(\"Hello from the remote worktree\");\n}".into();}
                                }
                                _=>panic!("unexpected remote file request"),
                            }
                            let _=reply.send(Ok(page));
                        }
                    }
                });
                for step in ["session","expanded","viewer","back","home","home-files","revoked"] {
                    cx.update_window(win.into(),|_,w,cx|{
                        if step=="revoked" {
                            panel.update(cx,|p,cx|{p.access=Access::Agents;cx.notify();});
                            hub.update(cx,|_,cx|cx.notify());
                        }
                        if step=="home" {hub.update(cx,|_,cx|cx.emit(Navigate::Home));}
                        if matches!(step, "expanded" | "viewer") {
                            let path = if step == "expanded" { "src" } else { "src/main.rs" };
                            let point = panel.read(cx).remote_files.as_ref().unwrap().browser
                                .read(cx).explorer_row_bounds(path).center();
                            fixture_click(w, cx, point.x.into(), point.y.into());
                        }
                        if step == "back" {
                            let keystroke = gpui::Keystroke::parse("escape").unwrap();
                            w.dispatch_event(gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                                keystroke: keystroke.clone(), is_held: false, prefer_character_input: false,
                            }), cx);
                            w.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
                        }
                        if step == "home-files" {
                            sidebar.update(cx, |s, cx| s.open_home_files_for_qa(w, cx));
                        }
                        w.refresh();
                    }).unwrap();
                    cx.background_executor().timer(std::time::Duration::from_millis(650)).await;
                    cx.update(|cx|match step{
                        "viewer"=>assert_eq!(panel.read(cx).remote_files.as_ref().unwrap().browser.read(cx).loaded_text(),Some("fn main() {\n    println!(\"Hello from the remote worktree\");\n}")),
                        "back"=>assert!(panel.read(cx).remote_files.is_none()),
                        "home-files"=>assert!(sidebar.read(cx).remote_tree_open()),
                        "revoked"=>assert!(!sidebar.read(cx).remote_tree_open()),
                        _=>(),
                    });
                    assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join(format!("{step}.png"))).status().unwrap().success());
                }
                cx.update(|cx|cx.quit());
                return;
            }
            if home_qa {
                let (tx,rx)=mpsc::sync_channel(3);
                cx.update_window(win.into(),|_,_,cx|{
                    panel.update(cx,|p,_|{
                        p.worker=Some(tx);
                        p.state.parity=true;
                        p.state.history_support=true;
                        p.state.scoped_start=true;
                        p.state.project_registration=true;
                        p.state.workspace="Engineering".into();
                        p.state.workspace_identity="workspace-qa".into();
                        p.state.projectless_home=Some("/home/office".into());
                        p.state.project_details.insert("/Grove".into(), ("Grove".into(), ProjectIdentity::for_path("/Grove")));
                        for (path, name) in [("/work/payments-srv", "Payments service"), ("/work/tools", "Developer tools")] {
                            p.state.projects.push(path.into());
                            p.state.project_details.insert(path.into(), (name.into(), ProjectIdentity::for_path(path)));
                            p.state.checkouts.insert(path.into(), vec![(path.into(), "main".into())]);
                        }
                        p.state.checkouts.get_mut("/Grove").unwrap().push(("/Grove/search".into(),"search".into()));
                    });
                    hub.update(cx,|f,cx|{f.selected=None;cx.emit(Navigate::Home);cx.notify()});
                }).unwrap();
                let mut stale=None;
                for name in ["local-home","drafts","search","restricted","offline","back-local","session"] {
                    if compact && name == "drafts" {
                        // At 110% zoom the pane starts collapsed. Open it from the toolbar.
                        cx.update_window(win.into(), |_, w, cx| fixture_click(w, cx, 922., 31.)).unwrap();
                        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                    }
                    cx.update_window(win.into(),|_,w,cx|{
                        hub.update(cx,|f,cx|{
                            match name {
                                "drafts"=>f.selected=Some("qa".into()),
                                "search"=>f.choices.get_mut("qa").unwrap().target.checkout="/Grove/search".into(),
                                "restricted"=>panel.update(cx,|p,_|p.access=Access::Agents),
                                "offline"=>panel.update(cx,|p,_|p.online=false),
                                "back-local"=>f.selected=Some(local::KEY.into()),
                                "session"=>{
                                    panel.update(cx,|p,cx|{
                                        p.access=Access::Development;
                                        p.online=true;
                                        p.checkout_open=true;
                                        cx.notify();
                                    });
                                    cx.emit(Navigate::Open(panel.clone()));
                                }
                                _=>(),
                            }
                            cx.notify();
                        });
                        w.refresh();
                    }).unwrap();
                    cx.background_executor().timer(std::time::Duration::from_millis(850)).await;
                    if matches!(name,"drafts"|"search"|"session") {
                        let (_,client::Job::HomeBrowse(target,Browse::WorkingFiles,reply))=rx.try_recv().expect("Home checkout read") else {panic!("Expected checkout read")};
                        assert_eq!(target.session, u64::from(name == "session"));
                        assert_eq!(target.checkout,if name=="session" {"/Grove/drafts".to_owned()} else {format!("/Grove/{name}")});
                        if name=="drafts" {
                            stale=Some(reply);
                            continue;
                        }
                        if name == "search" {
                            assert!(stale.take().unwrap().is_canceled());
                        }
                        let files = vec![grove_core::diff::FileChange {
                            path: "remote-only.rs".into(),
                            status: grove_core::diff::Status::Modified,
                            added: 1,
                            removed: 1,
                        }];
                        assert!(reply.send(CheckoutPage {
                            text: serde_json::to_string(&files).unwrap(),
                            ..Default::default()
                        }).is_ok());
                        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                    }
                    if name == "restricted" {
                        cx.update(|cx| assert_eq!(sidebar.read(cx).remote_history_count(cx), None,
                            "revoking Development access must remove the history viewer"));
                    }
                    assert!(rx.try_recv().is_err());
                    assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join(format!("{name}.png"))).status().unwrap().success());
                    if name == "search" && !compact {
                        // The Home composer is centered below the Linux caption row.
                        // Its project menu moves with it, while dialogs fill the window.
                        let project_y = 458. + crate::views::tokens::APPBAR_TOTAL_H / 2.;
                        cx.update_window(win.into(), |_, w, cx| fixture_click(w, cx, 510., project_y)).unwrap();
                        cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
                        assert!(std::process::Command::new("import").arg("-window").arg(title)
                            .arg(out.join("project-picker.png")).status().unwrap().success());
                        if std::env::var_os("GROVE_SCOPE_QA").is_some() {
                            cx.update_window(win.into(), |_,w,cx| fixture_click(w,cx,510.,project_y + 166.)).unwrap();
                            cx.background_executor().timer(std::time::Duration::from_millis(450)).await;
                            assert!(std::process::Command::new("import").arg("-window").arg(title)
                                .arg(out.join("worktree-scope.png")).status().unwrap().success());
                            cx.update(|cx|assert!(hub.read(cx).scope_picker.is_some()));
                            for (x,y,file) in [(600.,322., "selected"), (900.,705., "applied"), (510.,project_y, "scoped-menu"), (510.,project_y + 203., "registration")] {
                                cx.update_window(win.into(), |_,w,cx| fixture_click(w,cx,x,y)).unwrap();
                                cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
                                assert!(std::process::Command::new("import").arg("-window").arg(title)
                                    .arg(out.join(format!("{file}.png"))).status().unwrap().success());
                            }
                            cx.update_window(win.into(), |_,w,cx|{
                                let f=hub.read(cx);
                                assert_eq!(f.choices["qa"].roots.len(),2);
                                let path=f.registration.as_ref().unwrap().read(cx).path.clone();
                                path.update(cx,|input,cx|input.set_value("/work/new",w,cx));
                            }).unwrap();
                            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                            cx.update_window(win.into(), |_,w,cx|fixture_click(w,cx,905.,471.)).unwrap();
                            let (_,client::Job::Command(request))=rx.try_recv().expect("registration request") else {panic!("unexpected checkout operation")};
                            assert_eq!(request.target.session,0);
                            assert!(matches!(request.op, Op::RegisterProject{path,workspace,..} if path=="/work/new" && workspace=="workspace-qa"));
                            cx.update_window(win.into(),|_,w,cx|{
                                panel.update(cx,|p,cx|p.receive(Update::Reply(Response::Done("/work/new".into())),w,cx));
                                let f=hub.read(cx);
                                assert!(f.registration.is_none());
                                assert_eq!(f.choices["qa"].roots,Vec::new());
                                assert_eq!(f.choices["qa"].target.checkout,"/work/new");
                            }).unwrap();
                            cx.update(|cx|cx.quit());
                            return;
                        }
                        if std::env::var_os("GROVE_PROJECTLESS_QA").is_some() {
                            let view = cx.update(|cx| sidebar.read(cx).remote_home_view());
                            cx.update_window(win.into(), |_, w, cx| {
                                let draft = RemoteDraft {
                                    destination:None, view:view.downgrade(), text:"Keep this draft".into(),
                                    prompt:"Keep this draft".into(),selection:std::sync::Arc::default(),
                                };
                                view.update(cx, |v, cx| v.recover_home_draft(&draft, w, cx));
                                fixture_click(w, cx, 510., project_y + 36.);
                            }).unwrap();
                            cx.background_executor().timer(std::time::Duration::from_millis(450)).await;
                            let (_,client::Job::Command(req))=rx.try_recv().expect("No project catalog") else {panic!("expected catalog")};
                            assert!(matches!(req.op,Op::Catalog {project, checkout, ..} if project.is_empty() && checkout=="/home/office"));
                            cx.update_window(win.into(), |_,w,cx| {
                                panel.update(cx,|p,cx|p.receive(Update::Reply(Response::Catalog(Box::new(ModelCatalog::from_snapshot(&snap)))),w,cx));
                                assert!(projectless_home(cx));
                                assert!(home_checkout(cx).is_err());
                                assert_eq!(sidebar.read(cx).remote_home_view(),view);
                                assert!(view.read(cx).has_unsent_input(cx));
                            }).unwrap();
                            cx.background_executor().timer(std::time::Duration::from_millis(450)).await;
                            assert!(std::process::Command::new("import").arg("-window").arg(title)
                                .arg(out.join("projectless.png")).status().unwrap().success());
                            assert!(rx.try_recv().is_err());
                            // Reopen a projectless session from the sidebar. Host updates
                            // still include projects and must not select the first one.
                            cx.update_window(win.into(),|_,w,cx| {
                                panel.update(cx, |p,_| {
                                    let mut card=p.state.session_cards[&1].clone();
                                    card.project="No project".into();
                                    card.branch.clear();
                                    card.title="Review draft retention".into();
                                    p.state.sessions.push((3,card.title.clone(),"/home/office".into(),String::new()));
                                    p.state.session_cards.insert(3,card);
                                });
                                let row=session_rows(None,cx).into_iter().find(|row|row.destination.target.session==3).unwrap();
                                row.destination.open(w,cx);
                                let (_,client::Job::Command(req))=rx.try_recv().expect("session selection") else {panic!("expected inspect")};
                                assert!(matches!(req.op,Op::Inspect));
                                assert_eq!(req.target.checkout,"/home/office");
                                assert_eq!(req.target.project, "");
                                panel.update(cx, |p,cx| {
                                    let mut state=p.state.clone();
                                    state.selected=3;
                                    p.receive(Update::Reply(Response::State(Box::new(state))),w,cx);
                                    assert!(p.target == req.target);
                                    assert!(p.conversation_view().is_some());
                                    cx.notify();
                                });
                                assert!(connected_checkout(&panel,cx).is_none());
                            }).unwrap();
                            cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                            assert!(std::process::Command::new("import").arg("-window").arg(title)
                                .arg(out.join("projectless-session.png")).status().unwrap().success());
                            cx.update(|cx|cx.quit());
                            return;
                        }
                        cx.update_window(win.into(), |_, w, cx| fixture_click(w, cx, 510., 315.)).unwrap();
                        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                    }
                    if name == "session" {
                        // Connected sessions start on Session. Branch controls
                        // belong to Changes, unlike the default Home checkout.
                        use crate::views::session_pane::{Action, Page};
                        cx.update_window(win.into(), |_, w, cx| {
                            panel.update(cx, |p, cx| {
                                p.pane_action(&Action::Select(Page::Changes), w, cx);
                                assert_eq!(p.pane_page(), Page::Changes);
                            });
                            w.refresh();
                        }).unwrap();
                        cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                    }
                    if matches!(name, "search" | "session") && std::env::var_os("GROVE_REMOTE_DIFF_QA").is_some() {
                        cx.update_window(win.into(), |_, w, cx| {
                            let point = sidebar.read(cx).changes_bounds().center();
                            fixture_click(w, cx, point.x.into(), point.y.into());
                            w.refresh();
                        }).unwrap();
                        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                        let (_, client::Job::HomeBrowse(target, Browse::WorkingFiles, reply)) =
                            rx.try_recv().expect("native diff file register")
                        else { panic!("expected structured working files") };
                        assert_eq!(target.session, u64::from(name=="session"));
                        let files = vec![grove_core::diff::FileChange {
                            path: "remote-only.rs".into(), status: grove_core::diff::Status::Modified,
                            added: 1, removed: 1,
                        }];
                        assert!(reply.send(CheckoutPage {text: serde_json::to_string(&files).unwrap(), ..Default::default()}).is_ok());
                        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                        let (_, client::Job::HomeBrowse(owner, Browse::WorkingPatch(path), reply)) =
                            rx.try_recv().expect("selected file patch")
                        else { panic!("expected a native file patch") };
                        assert!(owner == target);
                        assert_eq!(path, "remote-only.rs");
                        let patch = Patch::Text {hunks:vec![Hunk {
                            old_start:1, new_start:1, header:"-1 +1".into(),
                            lines:vec![
                                Line {kind:LineKind::Del,old_no:Some(1),new_no:None,text:"let active = false;".into()},
                                Line {kind:LineKind::Add,old_no:None,new_no:Some(1),text:"let active = true;".into()},
                            ],
                        }],no_newline_at_eof:false};
                        assert!(reply.send(CheckoutPage {text:serde_json::to_string(&patch).unwrap(),..Default::default()}).is_ok());
                        cx.background_executor().timer(std::time::Duration::from_millis(450)).await;
                        assert!(std::process::Command::new("import").arg("-window").arg(title)
                            .arg(out.join(format!("{name}-diff.png"))).status().unwrap().success());
                        continue;
                    }
                    if matches!(name,"search"|"session") {
                        let session = name == "session";
                        for (stage, limit) in [("branch-preview", 5), ("branch-history", 100)] {
                            cx.update_window(win.into(), |_, w, cx| {
                                let point = if stage == "branch-preview" {
                                    sidebar.read(cx).remote_branch_bounds().center()
                                } else {
                                    // The preview's pinned footer owns View history.
                                    let peek = crate::views::inline_html::native_exclusion(cx)
                                        .expect("the remote branch must open the native preview");
                                    gpui::point(peek.center().x, peek.bottom() - gpui::px(24.))
                                };
                                fixture_click(w, cx, point.x.into(), point.y.into());
                                w.refresh();
                            }).unwrap();
                            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                            let (_, client::Job::HomeBrowse(target, Browse::BranchHistory(requested), reply)) =
                                rx.try_recv().expect("remote history request")
                            else { panic!("expected a passive branch read, not a workspace change") };
                            assert_eq!(target.checkout, if session {"/Grove/drafts"} else {"/Grove/search"});
                            assert_eq!(target.session, u64::from(session));
                            assert_eq!(requested, limit);
                            assert!(reply.send(history_page(&out, limit, if session {"drafts"} else {"search"})).is_ok());
                            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                            assert!(std::process::Command::new("import").arg("-window").arg(title)
                                .arg(out.join(format!("{name}-{stage}.png"))).status().unwrap().success());
                            cx.update(|cx| {
                                assert_eq!(crate::views::inline_html::native_exclusion(cx).is_some(), limit == 5);
                                assert_eq!(panel.read(cx).target.session, 1);
                                assert_eq!(sidebar.read(cx).connected.is_some(),session);
                                assert_eq!(sidebar.read(cx).remote_history_count(cx), (limit == 100).then_some(6));
                            });
                        }
                    }
                }
                cx.update(|cx|cx.quit());
                return;
            }
            if std::env::var_os("GROVE_REMOTE_FEEDBACK_QA").is_some() {
                let (tx,rx)=mpsc::sync_channel(4);
                if steering {
                    cx.background_executor().timer(std::time::Duration::from_millis(850)).await;
                    assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join("thinking.png")).status().unwrap().success());
                }
                let text="Image 1  Find out why search loses focus after I clear a filter. Include a regression test and explain why the input moved when the results were refreshed.";
                let image="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
                let draft = cx.update(|cx| RemoteDraft {
                    destination:None,view:panel.read(cx).conversation_view().unwrap().downgrade(),
                    prompt:text.into(),text:text.into(),selection:std::sync::Arc::default(),
                });
                cx.update_window(win.into(), |_,_,cx| {
                    panel.update(cx,|p,cx| {
                        p.worker=Some(tx);
                        p.follow_up(&p.target.clone(),draft.clone(),if steering { grove_core::codex::SubmissionMode::Steer } else { grove_core::codex::SubmissionMode::Send },cx).unwrap();
                        assert_eq!(p.pending_prompt(),Some(text));
                        let item=p.pending_message(draft.view.entity_id()).unwrap();
                        assert_eq!(grove_core::provider::item_text(item),text);
                        assert_eq!(item["localSteering"] == true, steering);
                        assert_eq!(item["localPending"],true);
                        assert_eq!(p.conversation_pending_label(),None);
                        assert!(p.fork_message(item["id"].as_str().unwrap(),cx).is_none());
                    });
                }).unwrap();
                let (_,client::Job::Command(req))=rx.try_recv().unwrap() else { panic!("Missing follow-up") };
                assert!(matches!(req.op,Op::Prompt(_)) && !steering || matches!(req.op,Op::Continue(_,true)) && steering);
                for name in ["follow-up","launch","home"] {
                    cx.background_executor().timer(std::time::Duration::from_millis(850)).await;
                    assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join(format!("{name}.png"))).status().unwrap().success());
                    match name {
                        "follow-up" => {
                            cx.update_window(win.into(),|_,w,cx| {
                                panel.update(cx,|p,cx| {
                                    p.receive(Update::Reply(Response::Done("Sent".into())),w,cx);
                                    assert_eq!(p.conversation_pending_label(),None);
                                    let mut state=p.state.clone();
                                    state.prompt_receipts.insert(req.id.clone(),true);
                                    p.receive(Update::Reply(Response::State(Box::new(state.clone()))),w,cx);
                                    assert!(p.pending_message(draft.view.entity_id()).is_some());
                                    assert_eq!(p.conversation_pending_label(),None);
                                    state.prompt_receipts.clear();
                                    state.conversation.as_mut().unwrap().items.push(draft.message("confirmed"));
                                    p.receive(Update::Reply(Response::State(Box::new(state))),w,cx);
                                    assert!(p.pending_prompt().is_none());
                                });
                                hub.update(cx,|_,cx|cx.emit(Navigate::Home));
                            }).unwrap();
                            cx.update_window(win.into(),|_,w,cx| {
                                let mut launch=draft.clone();
                                launch.selection=std::sync::Arc::new(attachments::Selection{images:vec![image.into()],files:vec![]});
                                hub.update(cx,|f,cx|f.submit(launch,true,w,cx));
                            }).unwrap();
                        }
                        "launch" => {
                            let (_,client::Job::Command(start))=rx.try_recv().unwrap() else {panic!("Missing launch")};
                            assert!(matches!(start.op,Op::Outgoing(..)));
                            cx.update_window(win.into(),|_,w,cx| {
                                assert_eq!(sidebar.read(cx).connected.as_ref(),Some(&panel));
                                let rows=session_rows(Some(&panel),cx);
                                assert_eq!(rows.iter().filter(|r|r.selected && r.card.title==launch_title(text) && !r.can_finish).count(),1);
                                hub.update(cx,|f,cx| {
                                    f.submit(draft.clone(),true,w,cx);
                                    cx.emit(Navigate::Home);
                                });
                                assert!(rx.try_recv().is_err(),"duplicate launch");
                            }).unwrap();
                            cx.update_window(win.into(), |_,w,cx| {
                                panel.update(cx, |p,cx| {
                                    let view=p.draft.as_ref().unwrap().launch.as_ref().unwrap().1.view.clone();
                                    assert_eq!(view.read(cx).remote_target.as_ref().unwrap().session,0);
                                    view.update(cx,|v,cx|v.restore_remote_draft(grove_core::provider::SavedComposerDraft{
                                        id:"qa".into(),text:"Follow up".into(),images:vec![image.into()],reference:None
                                    },w,cx));
                                    p.receive(Update::Reply(Response::Started("g".into(),3,String::new())),w,cx);
                                    let mut state=p.state.clone();
                                    state.selected=3;
                                    state.sessions.push((3,text.into(),"/Grove/drafts".into(),"/Grove".into()));
                                    let mut card=state.session_cards[&1].clone();
                                    card.title=text.into();
                                    state.session_cards.insert(3,card);
                                    p.receive(Update::Reply(Response::State(Box::new(state.clone()))),w,cx);
                                    assert!(p.draft.is_some());
                                    state.prompt_receipts.insert(start.id,true);
                                    let mut waiting=state.clone();
                                    waiting.conversation=None;
                                    p.receive(Update::Reply(Response::State(Box::new(waiting))),w,cx);
                                    assert!(p.draft.is_some());
                                    p.receive(Update::Reply(Response::State(Box::new(state))),w,cx);
                                    assert!(p.draft.is_none());
                                    assert_eq!(p.conversation_view().unwrap(),view);
                                    assert_eq!(view.read(cx).remote_target.as_ref().unwrap().session,3);
                                    assert!(p.fork_message("remote-launch",cx).is_none());
                                    assert!(p.fork_message("u",cx).is_some());
                                    cx.notify();
                                });
                                assert_eq!(session_rows(None,cx).iter().filter(|r|r.card.title==text).count(),1);
                            }).unwrap();
                        }
                        _ => cx.update(|cx|assert!(sidebar.read(cx).dashboard_visible(),"late reply stole focus")),
                    }
                }
                cx.update(|cx|cx.quit());
                return;
            }
            if std::env::var_os("GROVE_REMOTE_DONE_QA").is_some() {
                // Fixed fixture sidebar at 1x scale. Hover the background Claude card.
                let (tx,rx)=mpsc::sync_channel(2);
                let done = gpui::point(gpui::px(207.), gpui::px(448.));
                cx.background_executor().timer(std::time::Duration::from_millis(750)).await;
                cx.update_window(win.into(),|_,w,cx|{
                    panel.update(cx,|p,_|p.worker=Some(tx));
                    w.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                        position: done,
                        pressed_button: None, modifiers: gpui::Modifiers::default(),
                    }),cx);
                    w.refresh();
                }).unwrap();
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join("done.png")).status().unwrap().success());
                cx.update_window(win.into(),|_,w,cx|{
                    fixture_click(w, cx, done.x.into(), done.y.into());
                    let (_,client::Job::Command(request))=rx.try_recv().expect("Done must dispatch") else { panic!("Expected command") };
                    assert!(matches!(request.op,Op::FinishSession));
                    assert_eq!(request.target.session,2);
                    assert_eq!(request.target.checkout,"/Grove/search");
                    assert_eq!(panel.read(cx).target.session,1);
                    panel.update(cx,|p,cx|{
                        assert!(!p.can_finish(2));
                        p.receive(Update::Reply(Response::Done("Dispatched".into())),w,cx);
                        assert_eq!(p.state.sessions.len(),2);
                        let mut state=p.state.clone();
                        state.sessions.retain(|row|row.0!=2);
                        state.finishable_sessions.retain(|id|*id!=2);
                        state.session_cards.remove(&2);
                        p.receive(Update::Reply(Response::State(Box::new(state))),w,cx);
                        assert_eq!(p.target.session,1);
                        assert_eq!(p.state.sessions.len(),1);
                    });
                }).unwrap();
                cx.update(|cx|cx.quit());
                return;
            }
            if std::env::var_os("GROVE_REMOTE_ARTIFACT_QA").is_some() {
                let (tx, rx) = mpsc::sync_channel(2);
                cx.update_window(win.into(),|_,w,cx|panel.update(cx,|p,cx|{
                    p.worker=Some(tx);
                    p.access=Access::View;
                    p.state.artifact_support=true;
                    p.sync_conversation(w,cx);
                    // View-only sessions can start with Artifacts visible. Exercise
                    // opening from the transcript before using the pane's history.
                    p.pane_action(&crate::views::session_pane::Action::Hide, w, cx);
                    assert!(!p.checkout_open);
                    assert!(p.pending.is_none());
                    cx.notify();
                })).unwrap();
                let mut opened = false;
                for step in 0..100 {
                    // Switch rows before the first reply. Only the new selection may open.
                    if step == 8 || step == 12 {
                        cx.update_window(win.into(),|_,w,cx| {
                            fixture_click(w,cx,980.,if step == 8 { 485. } else { 344. });
                        }).unwrap();
                    }
                    if step == 11 || step == 15 {
                        let expected = if step == 11 { "2" } else { "1" };
                        cx.update(|cx| {
                            let p = panel.read(cx);
                            let view = p.conversation_view().unwrap().entity_id();
                            assert_eq!(p.transcript_artifacts(view).1.as_deref(), Some(expected));
                        });
                        assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join(format!("artifact-loading-{expected}.png"))).status().unwrap().success());
                    }
                    if (8..15).contains(&step) {
                        cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                        continue;
                    }
                    // Exercise the transcript path with the right panel still closed.
                    if step == 18 {
                        cx.update(|cx| assert_eq!(cx.windows().len(), 2));
                        opened = false;
                        assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join("artifact-transcript.png")).status().unwrap().success());
                        cx.update_window(win.into(),|_,w,cx|panel.update(cx,|p,cx|{
                            assert!(!p.checkout_open);
                            let view=p.conversation_view().unwrap().entity_id();
                            let (rows,pending)=p.transcript_artifacts(view);
                            assert!(pending.is_none());
                            assert_eq!(rows[&crate::remote::artifacts::anchor("a")][0].id,"1");
                            p.action(Ui::Checkout,w,cx).unwrap();
                            cx.notify();
                        })).unwrap();
                    }
                    // Fixed 1080 × 738 window, 1x scale. Expand the history then open v1.
                    if step == 30 || step == 55 {
                        cx.update_window(win.into(),|_,w,cx|{
                            if step == 30 { fixture_click(w,cx,1050.,253.); }
                            else { fixture_click(w,cx,876.,317.); }
                        }).unwrap();
                    }
                    cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                    if let Ok((_,client::Job::Command(request)))=rx.try_recv() {
                        if let Op::Artifacts(crate::remote::artifacts::Request::Read { id,.. }) = &request.op {
                            if step == 15 {
                                assert_eq!(id,"2");
                            } else {
                                assert_eq!(id,"1");
                                opened = true;
                            }
                        }
                        let id=request.id.clone();
                        let response=artifact_fixture(request);
                        cx.update_window(win.into(),|_,w,cx|panel.update(cx,|p,cx|{
                            p.receive(Update::Artifact(id,response),w,cx);
                            cx.notify();
                        })).unwrap();
                    }
                }
                assert!(opened, "expected the older revision to open");
                cx.update(|cx|{
                    assert!(cx.windows().len() >= 2, "expected a separate viewer");
                    cx.quit();
                });
                return;
            }
            if std::env::var_os("GROVE_REMOTE_HISTORY_QA").is_some() {
                let ready = cx.update(|cx| panel.read(cx).state.clone());
                for name in ["loading", "failed", "retry", "recovered"] {
                    let mut state = ready.clone();
                    if name != "recovered" {
                        let data = state.conversation.as_mut().unwrap();
                        data.items.clear();
                        data.periods.clear();
                        data.revision = 0;
                        data.status = Status::Starting;
                        if name != "loading" {
                            data.status = Status::Failed;
                            data.error = Some("Could not load saved history on the host.".into());
                        }
                    }
                    cx.update_window(win.into(), |_, w, cx| {
                        panel.update(cx, |p, cx| p.receive(Update::Reply(Response::State(Box::new(state))), w, cx));
                        w.refresh();
                    }).unwrap();
                    cx.background_executor().timer(std::time::Duration::from_millis(750)).await;
                    assert!(std::process::Command::new("import").arg("-window").arg(title)
                        .arg(out.join(format!("{name}.png"))).status().unwrap().success());
                }
                cx.update(|cx| cx.quit());
                return;
            }
            for name in ["remote","agents","files","side-chat","working","attachments","interrupted","picker","home","home-picker","local"]{
                cx.update_window(win.into(),|_,w,cx|{
                    if name=="local"{
                        sidebar.update(cx,|s,cx|s.remote_comparison_local(snap.clone(),w,cx));
                    }else if name=="home-picker"{
                        sidebar.update(cx,|s,cx|s.remote_comparison_picker(w,cx));
                    }else if name=="home"{hub.update(cx,|_,cx|cx.emit(Navigate::Home));}
                    else if name=="agents" {panel.update(cx,|p,cx|{p.state.parity=true;p.state.artifact_support=true;p.checkout_open=true;p.fixture_child(cx);});}
                    else if name=="files" {panel.update(cx,|p,cx|{p.checkout_open=false;p.state.artifact_support=false;p.files_open=true;p.result=Some("src\nCargo.toml\nREADME.md".into());cx.notify();});}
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
                if name=="agents" {
                    cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
                    cx.update_window(win.into(),|_,w,cx|{
                        let position=panel.read(cx).fixture_child_center();
                        w.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent{
                            position,pressed_button:None,modifiers:gpui::Modifiers::default(),
                        }),cx);
                    }).unwrap();
                }
                cx.background_executor().timer(std::time::Duration::from_millis(750)).await;
                if name=="agents"{assert!(cx.update(|cx| panel.read(cx).fixture_child_hovered()));}
                assert!(std::process::Command::new("import").arg("-window").arg(title).arg(out.join(format!("{name}.png"))).status().unwrap().success());
                if agent_qa && name=="agents"{break;}
            }
            cx.update(|cx|cx.quit());
        }).detach();
    });
}

// Keep fixture Git data outside the controller's project and the requested
// host path. A local fallback cannot supply these commits.
fn history_page(out: &std::path::Path, limit: usize, branch: &str) -> CheckoutPage {
    let path = out.join(format!("host-{branch}"));
    if !path.exists() {
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .current_dir(&path)
                .args([
                    "-c",
                    "user.name=Alex Kim",
                    "-c",
                    "user.email=qa@example.invalid"
                ])
                .args([
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "commit.gpgsign=false"
                ])
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        fs_err::create_dir(&path).unwrap();
        git(&["init", "-q", "-b", branch]);
        for subject in [
            "List shared projects",
            "Align checkout actions",
            "Retry interrupted reads",
            "Restore selected worktree",
            "Show connection status",
            "Keep drafts on reconnect",
        ] {
            git(&["commit", "-q", "--allow-empty", "-m", subject]);
        }
    }
    let history = grove_core::history::load(path.to_str().unwrap(), limit).unwrap();
    assert_eq!(history.commits.len(), limit.min(6));
    CheckoutPage {
        text: serde_json::to_string(&history).unwrap(),
        ..Default::default()
    }
}

// Exercise the real controller and native panel with deterministic wire replies.
// Separate network QA covers host inventory and authorization.
fn artifact_fixture(request: Request) -> Response {
    use crate::remote::artifacts::{Reply, Request as Read, Row};
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::{Digest, Sha256};
    let Op::Artifacts(read) = request.op else {
        panic!("unexpected command from view-only panel")
    };
    let reply = match read {
        Read::List { offset: 0 } => {
            let rows = [
                ("2", "report", "Migration audit"),
                ("1", "report", "Initial audit"),
                ("3", "plan", "Restore unsent messages across all workspaces"),
            ]
            .into_iter()
            .map(|(id, group, title)| Row {
                delivery_links: Vec::new(),
                plan_label: None,
                screenshot: false,
                is_plan: false,
                anchor: Some(crate::remote::artifacts::anchor(if id == "1" {
                    "a"
                } else {
                    "b"
                })),
                id: id.into(),
                group: group.into(),
                title: title.into(),
                kind: "HTML".into(),
                extension: None,
                updated_at: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as u64,
            })
            .collect();
            Reply::List { rows, next: None }
        }
        Read::Read { id, offset: 0 } => {
            let source = format!("<!doctype html><h1>Remote revision {id}</h1>");
            eprintln!("Opening remote revision {id}");
            Reply::Chunk {
                plan: None,
                id,
                offset: 0,
                data: URL_SAFE_NO_PAD.encode(&source),
                total: source.len(),
                sha256: Sha256::digest(source.as_bytes()).into(),
            }
        }
        _ => panic!("unexpected page"),
    };
    Response::Artifacts(reply)
}

fn fixture_click(w: &mut Window, cx: &mut App, x: f32, y: f32) {
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    let position = gpui::point(gpui::px(x), gpui::px(y));
    w.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: gpui::Modifiers::default(),
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
            modifiers: gpui::Modifiers::default(),
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            modifiers: gpui::Modifiers::default(),
        }),
        cx,
    );
}
