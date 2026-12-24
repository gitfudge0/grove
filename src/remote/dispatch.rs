use super::*;
impl Host {
    pub(super) fn finish(&mut self, peer: &str, id: &str, success: bool) {
        if let Some(r) = self
            .receipts
            .iter_mut()
            .find(|r| r.peer == peer && r.id == id)
        {
            r.outcome = if success { "Dispatched" } else { "Rejected" }.into();
        }
    }
    pub fn persist_activity(records: &std::collections::VecDeque<Receipt>) -> Result<()> {
        write_atomic_private(
            &config_dir()?.join("machine-activity.json"),
            &serde_json::to_vec(records)?,
        )?;
        Ok(())
    }
    /// A scoped grant is supplied only by an authenticated local or web adapter.
    /// Native connections always resolve the current persisted grant.
    pub(super) fn route(
        &mut self,
        event: Event,
        scoped: Option<&Grant>,
        dispatch: impl FnOnce(
            &Host,
            &Grant,
            Connection,
            Request,
            mpsc::Sender<Response>,
        ) -> Result<Option<Response>>,
    ) {
        match event {
            Event::CodeAttempt(_, _) => {}
            Event::Nearby(request) => {
                let _ = request.reply.send(false);
            }
            Event::Finished(peer, id, ok) => self.finish(&peer, &id, ok),
            Event::Join(peer, code, connection, reply) => {
                let grant = if connection.active() {
                    scoped.cloned().or_else(|| self.join(&peer, &code))
                } else {
                    None
                };
                if grant.is_some() {
                    let flags = self.connections.entry(peer).or_default();
                    flags.retain(|flag| flag.strong_count() > 0);
                    flags.push(Arc::downgrade(&connection.enabled));
                }
                let _ = reply.send(grant);
            }
            Event::Call(peer, connection, req, reply) => {
                let req = *req;
                if !connection.active()
                    || (scoped.is_none()
                        && (!self.book.grants.contains_key(&peer) || self.listener.is_none()))
                    || peer != connection.peer
                {
                    let _ = reply.send(Response::Denied);
                    return;
                }
                let authorized = match scoped {
                    Some(grant) => self.authorize_grant(&peer, &connection.id, &req, grant.clone()),
                    None => self.authorize(&peer, &connection.id, &req),
                };
                let grant = match authorized {
                    Ok(g) => g,
                    Err(e) => {
                        let _ = reply.send(Response::Error(e.to_string()));
                        return;
                    }
                };
                if let Op::Receipt(id) = &req.op {
                    if let Some(sid) = self.launches.get(&(peer.clone(), id.clone())) {
                        let _ = reply.send(Response::Started(
                            self.generation.clone(),
                            *sid,
                            id.clone(),
                        ));
                        return;
                    }
                    let outcome = self
                        .receipts
                        .iter()
                        .find(|r| r.peer == peer && r.id == *id)
                        .map_or("Outcome unknown", |r| r.outcome.as_str());
                    let _ = reply.send(Response::Done(format!(
                        "Previous action · {outcome}. Check host state before repeating."
                    )));
                    return;
                }
                let id = if req.op.passive() {
                    String::new()
                } else {
                    req.id.clone()
                };
                let response = dispatch(self, &grant, connection, req, reply.clone());
                if !id.is_empty() && !matches!(response, Ok(None)) {
                    if let Ok(Some(Response::Started(_, sid, _))) = &response {
                        self.launches.insert((peer.clone(), id.clone()), *sid);
                        if self.launches.len() > 512 {
                            self.launches.retain(|(p, i), _| {
                                self.receipts.iter().any(|r| r.peer == *p && r.id == *i)
                            });
                        }
                    }
                    self.finish(&peer, &id, response.is_ok());
                }
                match response {
                    Ok(None) => (),
                    Ok(Some(value)) => {
                        let _ = reply.send(value);
                    }
                    Err(e) => {
                        let _ = reply.send(Response::Error(e.to_string()));
                    }
                }
            }
        }
    }
}

use grove_core::provider::{Action, Snapshot};
impl Host {
    pub(super) fn project_conversation(
        &self,
        s: &mut State,
        grant: &Grant,
        connection: &Connection,
        t: &Target,
        snap: &Snapshot,
        delta: bool,
    ) -> ConversationState {
        if grant.access >= Access::Agents {
            let key = side_chat::Key::new(&connection.peer, grant.workspace, t, &snap.saved);
            s.draft_identity = key.identity();
            let selected = key.selected(t, &snap.saved).ok().filter(|_| {
                t.side_checkout.as_ref().is_none_or(|path| {
                    path == &t.checkout
                        || s.checkouts.values().flatten().any(|(root, _)| root == path)
                })
            });
            if let Some(side) = selected {
                if t.side_checkout.is_some() || !snap.saved.roots.is_empty() {
                    let path = t.side_checkout.as_ref().unwrap_or(&t.checkout);
                    s.side_scope = Some((path.clone(), side.identity()));
                }
                s.side_chat = Some(self.side_chats.borrow_mut().snapshot(&side));
            } else {
                // Keep the parent transcript usable while the reader chooses
                // another worktree. Never substitute a different private chat.
                s.side_chat = Some(SideChatState {
                    error: Some("Side chat checkout changed. Choose a worktree again.".into()),
                    ..Default::default()
                });
            }
            s.prompt_receipts = self.submissions.observe(&connection.peer, t.session, snap);
        }
        s.artifact_revision = artifacts::revision(snap);
        s.turn.clone_from(&snap.turn_id);
        let mut conversation = if delta {
            ConversationState::capture_for_poll(snap, grant.access, false)
        } else {
            ConversationState::capture(snap, grant.access)
        };
        if grant.access >= Access::Agents {
            conversation.queued = self.submissions.queued(&connection.peer, t.session, snap);
            conversation.queue = self.submissions.queue_state(
                &connection.peer,
                t.session,
                snap,
                &mut conversation.queued,
            );
        }
        conversation
    }
    pub(super) fn interaction(op: Op, snap: &Snapshot) -> Result<Action> {
        Ok(match op {
            Op::Approve(epoch, id, allow) => {
                let request = snap
                    .approvals
                    .first()
                    .context("Approval already resolved")?;
                ensure!(
                    epoch == snap.interaction_epoch && request["id"] == id,
                    "Approval changed"
                );
                let choice = if allow { "allow_once" } else { "deny" };
                ensure!(
                    grove_core::controls::approval_choices(request)
                        .iter()
                        .any(|c| c.id == choice),
                    "Review on host"
                );
                Action::Interaction {
                    epoch,
                    action: Box::new(Action::RespondApproval {
                        id,
                        choice: choice.into(),
                        input: None,
                        feedback: None,
                    }),
                }
            }
            Op::ReplyQuestion(epoch, instance, id, answers) => {
                interactions::validate_question(snap, epoch, instance, &id, answers.as_ref())?;
                Action::Interaction {
                    epoch,
                    action: Box::new(Action::AnswerQuestions(id, answers)),
                }
            }
            Op::Answer(epoch, id, text) => {
                let q = snap
                    .questions
                    .first()
                    .context("Question already resolved")?;
                ensure!(
                    epoch == snap.interaction_epoch
                        && q.id == id
                        && q.questions.len() == 1
                        && !q.questions[0].secret,
                    "Question changed"
                );
                let item = &q.questions[0];
                let values = vec![text];
                item.validate_answer(Some(&values))
                    .map_err(anyhow::Error::msg)?;
                Action::Interaction {
                    epoch,
                    action: Box::new(Action::AnswerQuestions(
                        id,
                        Some([(item.id.clone(), values)].into()),
                    )),
                }
            }
            _ => bail!("Unsupported action"),
        })
    }
}
