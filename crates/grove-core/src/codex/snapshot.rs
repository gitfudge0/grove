//! Isolated text-only inference for review and description generation. Native
//! thread/sample returns null on an attempted tool call and never dispatches it.
use super::{Actor, Pending, Process};
use crate::provider::{validate_prompt, Status};
use serde_json::{json, Value};
use std::{
    io::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

pub(super) struct Job {
    id: String,
    prompt: String,
    cancel: Arc<AtomicBool>,
    result: Option<mpsc::Receiver<Result<String, String>>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Actor {
    pub(super) fn start_snapshot(&mut self, prompt: String) -> Result<(), String> {
        validate_prompt(&prompt, &[])?;
        if self.state.status.busy() || self.state.turn_id.is_some() || self.snapshot_job.is_some() {
            return Err("Wait for the current turn before generating a snapshot result.".into());
        }
        if self.process.is_none() || self.state.saved.thread_id.is_none() {
            return Err("Reconnect before generating a snapshot result.".into());
        }
        let lease = crate::connections::ProviderUse::acquire(crate::provider::Provider::Codex)?;
        let id = format!("grove-snapshot-{}", crate::identity::random_id()?);
        let cancel = Arc::new(AtomicBool::new(false));
        let task_cancel = cancel.clone();
        let model = self
            .state
            .model
            .clone()
            .or_else(|| self.state.resolved_model.clone());
        let effort = self
            .state
            .effort
            .clone()
            .or_else(|| self.state.resolved_effort.clone());
        let (tx, rx) = mpsc::channel();
        let wake = std::thread::current();
        let task_prompt = prompt.clone();
        let routing = self.snapshot_routing.clone();
        let worker = std::thread::spawn(move || {
            let _lease = lease;
            let outcome = sample(&task_prompt, model, effort, routing, task_cancel);
            let _ = tx.send(outcome);
            wake.unpark();
        });
        self.state.clear_error();
        self.state.begin_work();
        self.state.saved.items.push(json!({"id":format!("{id}-user"),"type":"userMessage","content":[{"type":"text","text":prompt}],"groveSnapshot":true}));
        self.state.turn_id = Some(id.clone());
        self.state.status = Status::Working;
        self.snapshot_job = Some(Job {
            id,
            prompt,
            cancel,
            result: Some(rx),
            worker: Some(worker),
        });
        self.save();
        Ok(())
    }

    pub(super) fn poll_snapshot(&mut self) {
        let Some(job) = self.snapshot_job.as_mut() else {
            return;
        };
        let Some(rx) = &job.result else { return };
        let outcome = match rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The Codex snapshot worker stopped.".into())
            }
        };
        job.result = None;
        let prompt = std::mem::take(&mut job.prompt);
        let outcome = outcome.and_then(|text| {
            let params = json!({"threadId":self.state.saved.thread_id, "items":[
                {"type":"message","role":"user","content":[{"type":"input_text","text":prompt}]},
                {"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}
            ]});
            self.request(
                "thread/inject_items",
                params,
                Pending::SnapshotHistory(text),
            )
        });
        if let Err(error) = outcome {
            self.finish_snapshot(Err(error));
        }
    }

    pub(super) fn finish_snapshot(&mut self, result: Result<String, String>) {
        let Some(job) = self.snapshot_job.take() else {
            return;
        };
        match result {
            Ok(text) => {
                self.state.saved.items.push(json!({"id":format!("{}-assistant",job.id),"type":"agentMessage","phase":"final_answer","text":text,"groveSnapshot":true}));
                self.state.status = Status::Done;
                self.state.clear_error();
            }
            Err(error) => {
                self.state.status = Status::Idle;
                self.state.error = Some(error);
            }
        }
        self.state.turn_id = None;
        self.state.finish_work();
        self.dirty = true;
        self.save();
    }
}

struct Peer {
    process: Process,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
    id: u64,
    seed_turn: Option<(String, String)>,
}

impl Peer {
    fn send(&mut self, value: &Value) -> Result<(), String> {
        serde_json::to_writer(&mut self.process.input, value).map_err(|e| e.to_string())?;
        self.process
            .input
            .write_all(b"\n")
            .and_then(|()| self.process.input.flush())
            .map_err(|e| e.to_string())?;
        self.process.capture.record(true, value);
        Ok(())
    }
    fn next(&mut self) -> Result<Value, String> {
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return Err("Snapshot generation canceled.".into());
            }
            let left = self.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("Codex snapshot generation timed out.".into());
            }
            match self
                .process
                .lines
                .recv_timeout(left.min(Duration::from_millis(100)))
            {
                Ok(message) => {
                    let message = message?;
                    if message.get("method").is_some() && message.get("id").is_some() {
                        self.send(&json!({"id":message["id"],"error":{"code":-32601,"message":"Snapshot generation does not expose host tools."}}))?;
                    }
                    if message["method"] == "turn/completed"
                        && message["params"]["turn"]["status"] == "completed"
                    {
                        if let (Some(thread), Some(turn)) = (
                            message["params"]["threadId"].as_str(),
                            message["params"]["turn"]["id"].as_str(),
                        ) {
                            self.seed_turn = Some((thread.to_owned(), turn.to_owned()));
                        }
                    }
                    return Ok(message);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Err("Codex snapshot transport disconnected.".into()),
            }
        }
    }
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        self.send(&json!({"id":self.id,"method":method,"params":params}))?;
        loop {
            let msg = self.next()?;
            if msg["id"].as_u64() != Some(self.id) || msg.get("method").is_some() {
                continue;
            }
            if let Some(error) = msg.get("error") {
                return Err(format!(
                    "Codex snapshot request {method} failed: {}",
                    error["message"].as_str().unwrap_or("unsupported request")
                ));
            }
            return msg
                .get("result")
                .cloned()
                .ok_or_else(|| "Invalid Codex snapshot response.".into());
        }
    }
}

fn sample(
    prompt: &str,
    model: Option<String>,
    effort: Option<String>,
    routing: Value,
    cancel: Arc<AtomicBool>,
) -> Result<String, String> {
    let cwd = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = cwd.path().to_str().ok_or("Invalid temporary directory")?;
    let args = [
        "features.hooks=false",
        "features.plugins=false",
        "features.apps=false",
        "web_search=\"disabled\"",
        "project_doc_max_bytes=0",
        "allow_login_shell=false",
    ]
    .into_iter()
    .flat_map(|s| ["-c".to_owned(), s.to_owned()])
    .collect::<Vec<_>>();
    let process = super::transport::spawn_profile(&args, path, true, None)?;
    let mut peer = Peer {
        process,
        cancel,
        deadline: Instant::now() + Duration::from_secs(180),
        id: 0,
        seed_turn: None,
    };
    peer.request("initialize",json!({"clientInfo":{"name":"grove","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":true}}))?;
    peer.send(&json!({"method":"initialized","params":{}}))?;
    let config = peer.request("config/read", json!({"cwd":path}))?;
    let provider = routing["model_provider"]
        .as_str()
        .ok_or("Codex did not identify the active model provider. No snapshot was sent.")?
        .to_owned();
    let mut overrides = routing;
    if let Some(servers) = config["config"]["mcp_servers"].as_object() {
        for name in servers.keys() {
            overrides[format!("mcp_servers.{name}.enabled")] = json!(false);
        }
    }
    // A canceled thread/start still creates a persistent thread. Obtain its ID
    // before honoring cancellation so its private helper can be deleted.
    if peer.cancel.load(Ordering::SeqCst) {
        return Err("Snapshot generation canceled.".into());
    }
    let signal = std::mem::replace(&mut peer.cancel, Arc::new(AtomicBool::new(false)));
    let inference_deadline = peer.deadline;
    peer.deadline = Instant::now() + Duration::from_secs(15);
    let started = peer.request("thread/start",json!({"cwd":path,"sandbox":"read-only","approvalPolicy":"never","model":model,"modelProvider":provider,"config":overrides,"developerInstructions":"Answer from the supplied text only."}))?;
    peer.deadline = inference_deadline;
    peer.cancel = signal;
    let thread = started["thread"]["id"]
        .as_str()
        .ok_or("Codex returned no snapshot thread")?;
    let result = (|| {
        if peer.cancel.load(Ordering::SeqCst) {
            return Err("Snapshot generation canceled.".into());
        }
        if started["modelProvider"] != provider {
            return Err("Codex resolved another model provider. No snapshot was sent.".into());
        }
        // Sampling needs one finished native turn. This fixed host operation takes
        // no user data and creates no files. The checkout is never its cwd.
        peer.request(
            "thread/shellCommand",
            json!({"threadId":thread,"command":"exit 0","timeoutMs":5000}),
        )?;
        let turn = loop {
            if let Some((id, turn)) = peer.seed_turn.take() {
                if id == thread {
                    break turn;
                }
            }
            peer.next()?;
        };
        let result = peer.request("thread/sample",json!({"threadId":thread,"expectedTurnId":turn,"prompt":prompt,"disableMcp":true,"interruptOnCancel":true,"model":model,"effort":effort}))?;
        result["text"].as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "Codex returned no snapshot text or attempted a tool. No requested tool was executed.".into())
    })();
    // Cleanup uses a fresh deadline even after cancellation or timeout. The
    // native sample never appends the supplied diff to the helper's history.
    let request_id = peer.id;
    if result.is_err() {
        let _ = peer.send(&json!({"id":request_id+1,"method":"thread/sample/cancel","params":{"requestId":request_id}}));
        peer.id += 1;
    }
    peer.cancel = Arc::new(AtomicBool::new(false));
    peer.deadline = Instant::now() + Duration::from_secs(5);
    let cleaned = peer.request("thread/delete", json!({"threadId":thread}));
    match (result, cleaned) {
        (Ok(text), Ok(_)) => Ok(text),
        (Err(error), Ok(_)) => Err(error),
        (_, Err(error)) => Err(format!(
            "Could not clean up Codex snapshot thread {thread}: {error}"
        )),
    }
}
