//! Retained, snapshot-bound analyses run independently of the requesting window.
use super::*;
use artifacts::plan::{ChangeAction, Command};
use grove_core::{
    change_artifacts::ResultDocument as Document,
    change_description::{self as description, Scope},
    change_description_store::Store as Descriptions,
    change_result_store::{PendingRequest, Source, Store},
    change_review::Review,
    conversation_result::{self, Workflow},
    provider::Status,
};
type Reviews = Store<Review>;

#[derive(Default)]
pub(super) struct Analyses(BTreeMap<u64, Analysis>);

struct Analysis {
    source: Source,
    review: bool,
    connection: Connection,
    capture: Option<thread::JoinHandle<Result<PendingRequest, String>>>,
    pending: Option<PendingRequest>,
    sent: Option<usize>,
    deadline: Instant,
}

fn prepare(key: &str, source: &Source, review: bool) -> Result<PendingRequest, String> {
    let snapshot = description::prepare(std::path::Path::new(&source.checkout), &source.scope)?;
    let input = String::new();
    if review {
        let store = Reviews::open()?;
        let generation = grove_core::identity::random_id()?;
        let target = match &snapshot.scope {
            Scope::Local => "local",
            Scope::PullRequest { url } => url,
        };
        let prompt = conversation_result::compose_request(
            Review::NAME,
            &format!("/review {target}"),
            &generation,
            &Review::prompt(&snapshot, "")?,
        );
        let request = PendingRequest {
            snapshot,
            input,
            prompt,
            generation,
        };
        store.bind(key, source)?;
        store.save_pending(key, &request)?;
        Ok(request)
    } else {
        let store = Descriptions::open()?;
        let body = description::conversation_prompt(&snapshot)?;
        store.bind(key, source)?;
        store.save_pending(key, &snapshot)?;
        let generation = store.pending_generation(key)?.ok_or("Missing generation")?;
        let prompt=format!("{body}\n\nGrove request identity: {generation}. This identifies this generation attempt; do not include it in the result.");
        Ok(PendingRequest {
            snapshot,
            input,
            prompt,
            generation,
        })
    }
}

fn publish(
    saved: &SavedSession,
    request: &PendingRequest,
    review: bool,
    text: &str,
) -> Result<grove_core::visuals::Reference, String> {
    let key = &saved.key;
    let generation = &request.generation;
    if review {
        let result = Review::parse(request.snapshot.clone(), "", text)?;
        let doc = result.document();
        Ok(Reviews::open()?
            .save_generation_with(key, &result, generation, || {
                doc.publish(key, &doc.anchor(saved))
            })?
            .1)
    } else {
        let result = description::from_conversation(request.snapshot.clone(), text)?;
        let doc = Document::Description(Arc::new(result.clone()));
        Ok(Descriptions::open()?
            .save_generation_with(key, &result, generation, || {
                doc.publish(key, &doc.anchor(saved))
            })?
            .1)
    }
}

impl Analysis {
    fn step(
        &mut self,
        agent: &mut grove_runtime::Agent,
        args: Vec<String>,
    ) -> Result<bool, String> {
        if let Some(capture) = &self.capture {
            if !capture.is_finished() {
                return Ok(false);
            }
            self.pending = Some(
                self.capture
                    .take()
                    .ok_or("Capture unavailable")?
                    .join()
                    .map_err(|_| "Capture failed")??,
            );
        }
        let request = self.pending.as_ref().ok_or("Missing analysis request")?;
        if let Some(start) = self.sent {
            let Some(text) =
                conversation_result::completed_text(&agent.state, request, start, false)
            else {
                return Ok(false);
            };
            let reference = publish(&agent.state.saved, request, self.review, &text?)?;
            agent
                .activate(args)
                .send(Action::AttachChangeArtifact(reference))?;
            return Ok(true);
        }
        if !self.connection.active() || Instant::now() >= self.deadline {
            return Err("Analysis expired or access changed".into());
        }
        if let Some(e) = &agent.state.error {
            return Err(e.clone());
        }
        match agent.state.status {
            Status::Starting => return Ok(false),
            Status::Idle | Status::Done if agent.state.turn_id.is_none() => {}
            _ => return Err("Analysis session unavailable".into()),
        }
        self.sent = Some(agent.state.saved.items.len());
        agent
            .activate(args)
            .send(Action::SnapshotPrompt(request.prompt.clone()))?;
        Ok(false)
    }
}

// Resolve the attached PR and read canonical snapshots off the runtime thread.
pub(super) fn menu(
    c: &Connection,
    scope: artifacts::Scope,
    checkout: String,
    pull_request: bool,
    running: Vec<(u64, Source, bool)>,
) -> Result<Response> {
    ensure!(c.active(), "Disconnected");
    let source = Source {
        scope: if pull_request {
            session::attached(&checkout).map_err(anyhow::Error::msg)?
        } else {
            Scope::Local
        },
        checkout,
    }
    .normalized()
    .map_err(anyhow::Error::msg)?;
    let mut rows = Vec::new();
    let mut documents = Vec::new();
    for review in [true, false] {
        if let Some((id, _, _)) = running
            .iter()
            .find(|(_, s, r)| *s == source && *r == review)
        {
            rows.push(serde_json::json!({"session":id}));
            continue;
        }
        let document = if review {
            Reviews::open()
                .and_then(|s| s.load(&source))
                .map(|v| v.map(|r| Document::Review(Arc::new(r))))
        } else {
            Descriptions::open()
                .and_then(|s| s.load(&source))
                .map(|v| v.map(|d| Document::Description(Arc::new(d))))
        }
        .map_err(anyhow::Error::msg)?;
        if let Some(doc) = document {
            let id = grove_core::identity::random_id().map_err(anyhow::Error::msg)?;
            rows.push(serde_json::json!({"id":id,"title":doc.title()}));
            documents.push((id, doc));
        } else {
            rows.push(serde_json::Value::Null);
        }
    }
    ensure!(c.active(), "Disconnected");
    c.artifacts
        .lock()
        .map_err(|_| anyhow::anyhow!("Transfer unavailable"))?
        .set_changes(scope, documents);
    Ok(Response::Done(serde_json::to_string(&rows)?))
}

impl Analyses {
    pub(super) fn running(&self, rt: &Runtime, workspace: u64) -> Vec<(u64, Source, bool)> {
        self.0
            .iter()
            .filter(|(id, _)| {
                rt.sessions
                    .get(id)
                    .is_some_and(|s| rt.visible(workspace, s))
            })
            .map(|(&id, a)| (id, a.source.clone(), a.review))
            .collect()
    }

    pub(super) fn active(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn poll(&mut self, rt: &mut Runtime) {
        let mut changed = false;
        self.0.retain(|id, analysis| {
            let Some(Process::Agent(agent)) = rt.sessions.get_mut(id).map(|s| &mut s.process)
            else {
                return false;
            };
            let result = sessions::args(&rt.store, &agent.state.saved)
                .map_err(|e| e.to_string())
                .and_then(|args| analysis.step(agent, args));
            if matches!(result, Ok(false)) {
                return true;
            }
            if let Err(error) = result {
                if let Some(request) = &analysis.pending {
                    let key = &agent.state.saved.key;
                    let generation = &request.generation;
                    let _ = if analysis.review {
                        Reviews::open().and_then(|s| s.retire_generation(key, generation))
                    } else {
                        Descriptions::open().and_then(|s| s.retire_generation(key, generation))
                    };
                }
                agent.state.error = Some(error);
            }
            changed = true;
            false
        });
        if changed {
            rt.changed();
        }
    }
    pub fn handle(
        &mut self,
        host: &Host,
        rt: &mut Runtime,
        g: &Grant,
        c: &Connection,
        r: &Request,
    ) -> Result<Option<Response>> {
        let t = &r.target;
        if self.0.contains_key(&t.session) && !r.op.passive() {
            if matches!(r.op, Op::Stop) {
                if let Some(a) = self.0.get_mut(&t.session) {
                    if a.sent.is_none() {
                        a.deadline = Instant::now();
                        return Ok(Some(Response::Done("Canceling".into())));
                    }
                }
            } else {
                bail!("Wait for analysis to finish")
            }
        }
        if !matches!(
            r.op,
            Op::Session(SessionCommand::Changes(_)) | Op::Plan(_, Command::Change(_))
        ) {
            return Ok(None);
        }
        ensure!(g.access == Access::Development, "Full access required");
        let source = rt
            .sessions
            .get(&t.session)
            .filter(|s| s.cwd == t.checkout && rt.visible(g.workspace, s))
            .context("Session unavailable")?;
        let Process::Agent(agent) = &source.process else {
            bail!("Agent required")
        };
        let snap = &agent.state;
        ensure!(snap.turn_id == t.turn, "Session changed");
        let (review, scope) = match &r.op {
            Op::Session(SessionCommand::Changes(text)) => {
                let (review, scope) = session::workflow(text)?;
                (
                    review,
                    match scope {
                        Some(s) => s,
                        None => session::attached(&t.checkout).map_err(anyhow::Error::msg)?,
                    },
                )
            }
            Op::Plan(token, Command::Change(action)) => {
                ensure!(!snap.provider_work_active(), "Session busy");
                let doc = artifacts::plan::resolve(&snap.saved, token)?;
                match action {
                    ChangeAction::Regenerate => (
                        matches!(doc, Document::Review(_)),
                        doc.snapshot().scope.clone(),
                    ),
                    ChangeAction::Publish(body) => {
                        let Document::Description(d) = doc else {
                            bail!("Description required")
                        };
                        ensure!(
                            matches!(d.snapshot.scope, Scope::PullRequest { .. })
                                && !body.trim().is_empty()
                                && body.len() <= 65536
                                && c.active(),
                            "Invalid description"
                        );
                        Descriptions::open()
                            .and_then(|s| {
                                s.publish_current(std::path::Path::new(&t.checkout), &d, body)
                            })
                            .map_err(anyhow::Error::msg)?;
                        return Ok(Some(Response::Done("PR description updated".into())));
                    }
                    ChangeAction::Feedback(text) => {
                        ensure!(
                            !attachments::occupied(&snap.saved)
                                && !text.trim().is_empty()
                                && text.len() <= 65536,
                            "Check feedback and host draft"
                        );
                        let text = format!(
                            "Feedback on {} (snapshot {}):\n\n{}",
                            doc.title(),
                            doc.snapshot().fingerprint,
                            text
                        );
                        let args = sessions::args(&rt.store, &snap.saved)?;
                        let Process::Agent(agent) = &mut rt
                            .sessions
                            .get_mut(&t.session)
                            .context("Session closed")?
                            .process
                        else {
                            bail!("Agent required")
                        };
                        let permission = c.clone();
                        agent.submit(
                            args,
                            text,
                            vec![],
                            provider::SubmissionMode::Send,
                            (&c.peer, &r.id),
                            move || permission.active(),
                        )?;
                        return Ok(Some(Response::Done("Feedback dispatched".into())));
                    }
                }
            }
            _ => unreachable!(),
        };
        let source = Source {
            checkout: t.checkout.clone(),
            scope,
        }
        .normalized()
        .map_err(anyhow::Error::msg)?;
        let started = |id| Some(Response::Started(host.generation.clone(), id, r.id.clone()));
        if let Some((&id, _)) = self
            .0
            .iter()
            .find(|(_, a)| a.source == source && a.review == review)
        {
            return Ok(started(id));
        }
        ensure!(self.0.len() < 8 && c.active(), "Host busy or disconnected");
        let key = grove_core::identity::random_id().map_err(anyhow::Error::msg)?;
        let mut saved = snap.saved.independent_conversation(key.clone());
        saved.roots.clear();
        grove_core::session_title::set_manual_title(
            &mut saved,
            if review {
                "Review changes"
            } else {
                "Describe changes"
            },
        );
        let args = sessions::args(&rt.store, &saved)?;
        saved.persist_recovery().map_err(anyhow::Error::msg)?;
        let target = source.clone();
        let capture = thread::Builder::new().spawn(move || prepare(&key, &target, review))?;
        let mut agent = grove_runtime::Agent::dormant(saved);
        agent.activate(args);
        let id = rt.insert(t.checkout.clone(), Process::Agent(Box::new(agent)));
        self.0.insert(
            id,
            Analysis {
                source,
                review,
                connection: c.clone(),
                capture: Some(capture),
                pending: None,
                sent: None,
                deadline: Instant::now() + Duration::from_secs(120),
            },
        );
        Ok(started(id))
    }
}

#[cfg(not(grove_server))]
#[test]
fn change_rows_survive_the_gap_between_publication_and_provider_attachment() {
    use artifacts::{Reply, Request};
    use grove_core::provider::Provider;
    use serde_json::json;

    let _guard = crate::settings::lock_test_config();
    let dir = tempfile::tempdir().unwrap();
    assert!(std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status()
        .unwrap()
        .success());
    fs_err::write(dir.path().join("sample.txt"), "maple\n").unwrap();
    let source = Source {
        checkout: fs_err::canonicalize(dir.path())
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        scope: Scope::Local,
    };
    let connection = Connection {
        history: Arc::default(),
        artifacts: Arc::default(),
        peer: "controller".into(),
        upload: None,
        id: random(),
        enabled: Arc::new(AtomicBool::new(true)),
        sharing: Arc::new(AtomicBool::new(true)),
    };
    for provider in [Provider::Codex, Provider::Claude] {
        for review in [true, false] {
            let mut saved =
                SavedSession::empty(random(), provider, "trees".into(), source.checkout.clone());
            let request = prepare(&saved.key, &source, review).unwrap();
            let (kind, body) = if review {
                (
                    "grove-review",
                    json!({"summary":"Reviewed maple.","reviewed_files":["sample.txt"],"findings":[]}),
                )
            } else {
                (
                    "grove-description",
                    json!({
                        "title":"Add maple", "types":["Enhancement"], "summary":["Add maple."],
                        "diagram":null, "files":[{"path":"sample.txt","title":"Include maple",
                        "summary":["Add maple."],"category":"Behavior"}]
                    }),
                )
            };
            let answer = format!("```{kind}\n{body}\n```");
            saved.items.push(json!({
                "type":"userMessage", "id":"prompt",
                "content":[{"type":"text","text":request.prompt}]
            }));
            saved.items.push(
                json!({"type":"agentMessage","id":"answer","text":answer,"groveReceivedAt":42}),
            );
            let reference = publish(&saved, &request, review, &answer).unwrap();
            assert_eq!(reference.item_id, "answer");
            let serve = |saved: &SavedSession, access, operation| {
                let scope = artifacts::Scope::new(
                    &Grant {
                        workspace: 1,
                        access,
                    },
                    1,
                    saved,
                );
                let Response::Artifacts(reply) =
                    artifacts::serve(&connection, scope, operation, Some(saved))
                else {
                    panic!("Published change was unavailable");
                };
                reply
            };
            let list = |saved: &SavedSession, access| {
                let Reply::List { rows, .. } = serve(saved, access, Request::List { offset: 0 })
                else {
                    panic!("Expected an artifact list");
                };
                rows
            };
            // The originating conversation can reopen the canonical document
            // without submitting a prompt or receiving the retained session key.
            let origin =
                SavedSession::empty(random(), provider, "trees".into(), source.checkout.clone());
            let lookup = |running| {
                let scope = artifacts::Scope::new(
                    &Grant {
                        workspace: 1,
                        access: Access::Development,
                    },
                    1,
                    &origin,
                );
                let Response::Done(rows) =
                    menu(&connection, scope, source.checkout.clone(), false, running).unwrap()
                else {
                    panic!("Expected menu rows")
                };
                serde_json::from_str::<serde_json::Value>(&rows).unwrap()
            };
            let index = usize::from(!review);
            assert_eq!(
                lookup(vec![(9, source.clone(), review)])[index],
                json!({"session":9})
            );
            let rows = lookup(vec![]);
            let id = rows[index]["id"].as_str().unwrap().to_owned();
            let read = Request::Read { id, offset: 0 };
            assert!(
                matches!(serve(&origin, Access::Development, read.clone()), Reply::Chunk {total, ..} if total > 0)
            );
            let restricted = artifacts::Scope::new(
                &Grant {
                    workspace: 1,
                    access: Access::Agents,
                },
                1,
                &origin,
            );
            assert!(matches!(
                artifacts::serve(&connection, restricted, read, Some(&origin)),
                Response::Error(_)
            ));
            // A read-only grant still requires the provider's attached receipt.
            for access in [Access::View, Access::Agents] {
                assert_eq!(list(&saved, access), [] as [artifacts::Row; 0]);
            }
            let before = list(&saved, Access::Development);
            assert_eq!(before.len(), 1);
            let read = |saved: &SavedSession| {
                serve(
                    saved,
                    Access::Development,
                    Request::Read {
                        id: before[0].id.clone(),
                        offset: 0,
                    },
                )
            };
            let first = read(&saved);
            assert!(
                matches!(&first, Reply::Chunk { plan: Some(plan), .. } if plan.change.is_some() && plan.token.is_some())
            );
            let token = artifacts::plan::artifact_token(&reference);
            let comment = |saved: &SavedSession, access| {
                artifacts::plan::annotation_message(saved, access, &token, "Check the heading")
            };
            assert!(comment(&saved, Access::Agents).is_err());
            let before_attachment = comment(&saved, Access::Development).unwrap();
            grove_core::change_artifacts::attach(&mut saved, reference).unwrap();
            assert_eq!(
                comment(&saved, Access::Development).unwrap(),
                before_attachment
            );
            assert!(comment(&saved, Access::Agents).is_err());
            assert_eq!(list(&saved, Access::Development), before);
            assert_eq!(read(&saved), first);
            assert_eq!(list(&saved, Access::View), before);
            let Reply::Chunk { plan, .. } = serve(
                &saved,
                Access::View,
                Request::Read {
                    id: before[0].id.clone(),
                    offset: 0,
                },
            ) else {
                panic!("Expected an attached read-only publication");
            };
            assert!(plan.is_none());
        }
    }
}
