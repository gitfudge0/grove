//! Management commands are accepted only on the authenticated local socket.
use super::*;

pub(super) const USAGE: &str = "grove server [serve] [--share | --ssh-only [--ssh-port PORT]]
grove server status | stop | list | refresh-environment | add PATH | share | ssh-only | unshare
grove server pair | pending | approve NUMBER view|agents|full | deny | revoke KEY
grove server web-start --web ADDRESS [--origin HTTPS_URL --cert PEM --key PEM]
grove server web-code | web-status | web-url | web-stop | web-deny
grove server web-approve NUMBER view|agents|full | web-revoke BROWSER_ID
grove server request   # read a single typed JSON request from stdin";

pub(super) fn client(args: Vec<String>) -> Result<()> {
    let path = config_dir()?.join("machine-key.json");
    let id: Identity =
        serde_json::from_slice(&fs_err::read(path).context("Grove server is not initialized")?)?;
    match args[0].as_str() {
        "list" | "request" => {
            let mut client = local::connect(&id)?;
            let request = if args[0] == "list" {
                Request {
                    op: Op::Inspect,
                    target: Target::default(),
                    id: String::new(),
                }
            } else {
                serde_json::from_reader(std::io::stdin().lock())?
            };
            let response = client.call(&request)?;
            println!("{}", serde_json::to_string(&response)?);
            ensure!(
                !matches!(response, Response::Denied | Response::Error(_)),
                "Request rejected"
            );
        }
        _ => println!("{}", local::admin(&id, args)?),
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Control {
    pub direct: bool,
    pub desktop_managed: bool,
    code: Option<pair_code::Window>,
    beacon: Option<nearby::Beacon>,
    pub pending: Option<nearby::Request>,
}
impl Control {
    fn valid(&self, r: &nearby::Request) -> bool {
        r.created.elapsed() < Duration::from_secs(90)
            && !r
                .canceled
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire))
            && r.generation.as_ref().map_or_else(
                || self.beacon.as_ref().is_some_and(nearby::Beacon::live),
                |id| self.code.as_ref().is_some_and(|c| c.matches(id)),
            )
    }

    pub fn pairing(&mut self, event: &Event, host: &Host) -> bool {
        match event {
            Event::CodeAttempt(alias, reply) => {
                let attempt = self
                    .code
                    .as_mut()
                    .and_then(|c| c.attempt(alias.as_deref(), &host.identity));
                let _ = reply.send(attempt);
                true
            }
            Event::Nearby(r) => {
                self.valid(r)
                    && self.pending.as_ref().is_none_or(|p| !self.valid(p))
                    && (r.generation.is_none()
                        || self.code.as_mut().is_some_and(pair_code::Window::claim))
            }
            _ => false,
        }
    }

    pub fn run(
        &mut self,
        args: &[String],
        host: &mut Host,
        rt: &mut Runtime,
        network: &channel::Sender<Event>,
        live: &AtomicBool,
    ) -> Result<String> {
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        match args.as_slice(){
            ["routes",json]=>{
                let mut book=host.book.clone();
                (book.hosts,book.names)=serde_json::from_str(json)?;
                book.aliases.retain(|key,_| book.hosts.contains_key(key));
                book.save()?;
                host.book=book;
            }
            ["rename-computer",key,value]=>{
                let mut book=host.book.clone();
                book.rename(key,value)?;
                book.save()?;
                host.book=book;
            }
            ["sharing"]=>{
                let mut book=Book::saved()?;
                book.grants=host.book.grants.clone();
                host.book=book.clone();
                return Ok(serde_json::to_string(&local::Sharing{
                    enabled:host.listener.is_some(),direct:self.direct,nearby:self.beacon.as_ref().is_some_and(nearby::Beacon::live),
                    code:self.code.as_ref().map(Into::into),
                    request:self.pending.as_ref().filter(|r|self.valid(r)).map(|r|local::Pending{name:r.name.clone(),number:r.number.clone(),generation:r.generation.clone()}),
                    invitation:host.invitation.as_ref().filter(|(_,_,t)|t.elapsed().as_secs()<300).map(|(token,g,t)|(token.clone(),g.clone(),t.elapsed().as_secs())),
                    book
                })?)
            }
            ["nearby"]=>{
                ensure!(host.listener.is_some()&&self.direct,"Enable sharing first");
                self.code=None;
                self.beacon=Some(nearby::Beacon::start(host.identity.public.clone())?);
            }
            ["invite"|"copy-invite",level,scope @ ..]=>{
                let access=access(level)?;
                let workspace=grant_workspace(rt,scope)?;
                if host.listener.is_none(){
                    host.listener=Some(Listener::start(host.identity.clone(),true,network.clone())?);
                    self.direct=true;
                }
                let code=if args[0]=="invite"{random()}else{
                    host.invitation.as_ref().filter(|(_,g,t)|g.access==access&&g.workspace==workspace&&t.elapsed().as_secs()<300).context("Create a new invitation")?.0.clone()
                };
                let link=if self.direct{invitation::create(&host.identity,&code)?}else{format!("{}.{}",host.identity.public,code)};
                if args[0]=="invite"{host.invitation=Some((code,Grant{workspace,access},Instant::now()));}
                return Ok(link)
            }
            ["change",key,level]=>{
                let mut book=Book::saved()?;
                book.grants.get_mut(*key).context("Unknown peer")?.access=access(level)?;
                book.save()?;host.invalidate(key);host.book=book;
            }
            ["status"]=>return Ok(serde_json::json!({"pid":std::process::id(),"build":local::BUILD,"managed":self.desktop_managed,"package_update":true,"generation":host.generation,"revision":rt.revision(),"sessions":rt.sessions.len(),"sharing":host.listener.is_some(),"native_port":host.listener.as_ref().map(|listener|listener.1),"peers":host.book.grants.keys().collect::<Vec<_>>()}).to_string()),
            ["stop"]=>{live.store(false,Ordering::Release);return Ok("Stopping Grove server".into())}
            ["settings",before,after]=>{
                // Merge only fields touched by this desktop. A stale client cannot
                // silently undo another client's project or workspace edits.
                let before:serde_json::Value=serde_json::from_str(before)?;
                let after:serde_json::Value=serde_json::from_str(after)?;
                let mut current=serde_json::to_value(&rt.store)?;
                let map=current.as_object_mut().context("Invalid store")?;
                let previous=before.as_object().context("Invalid settings baseline")?;
                let next=after.as_object().context("Invalid settings update")?;
                for key in previous.keys().chain(next.keys()){
                    if previous.get(key)==next.get(key){continue}
                    ensure!(map.get(key)==previous.get(key)||map.get(key)==next.get(key),"Settings changed in another window. Reopen Grove.");
                    if let Some(value)=next.get(key){map.insert(key.clone(),value.clone());}else{map.remove(key);}
                }
                let mut store:grove_core::storage::Store=serde_json::from_value(current)?;
                store.normalize_workspaces();
                let changed=serde_json::to_value(&rt.store.projects)?!=serde_json::to_value(&store.projects)?;
                rt.check_registration_change(&store)?;
                grove_core::storage::save(&store)?;
                rt.store=store;
                if changed {rt.refresh();} else {rt.changed();}
            }
            ["add",path]=>{
                let root=fs_err::canonicalize(path)?.into_os_string().into_string().map_err(|_|anyhow::anyhow!("Invalid project path"))?;
                ensure!(grove_core::git::list_worktrees_checked(&root)?.iter().any(|w|w.path==root),"Expected a Git checkout root");
                ensure!(!rt.store.projects.iter().any(|p|p.path==root),"Already registered");
                let name=std::path::Path::new(&root).file_name().context("Invalid project")?.to_string_lossy();
                let mut store=rt.store.clone();
                store.projects.push(serde_json::from_value(serde_json::json!({"name":name,"path":root}))?);
                store.assign_project_to_active_workspace(&root);
                rt.check_registration_change(&store)?;
                grove_core::storage::save(&store)?;
                rt.store=store;
                rt.refresh();
            }
            [mode @ ("share"|"ssh-only")]=>{
                ensure!(host.listener.is_none(),"Already sharing");
                self.direct=*mode=="share";
                host.listener=Some(Listener::start(host.identity.clone(),self.direct,network.clone())?);
            }
            ["unshare"]=>{
                host.listener=None;self.beacon=None;self.direct=false;
                host.invitation=None;
                self.code=None;
                self.pending=None;
                for key in host.book.grants.keys().cloned().collect::<Vec<_>>(){host.invalidate(&key);}
            }
            ["pair"]=>{
                if host.listener.is_none(){
                    host.listener=Some(Listener::start(host.identity.clone(),true,network.clone())?);
                    self.direct=true;
                }
                ensure!(self.direct,"Stop SSH sharing first");
                self.beacon=None;
                self.pending=None;
                let code=pair_code::Window::open(&host.identity,network.clone())?;
                let display=code.display();self.code=Some(code);return Ok(display)
            }
            ["pending"]=>{
                let r=self.pending.as_ref().filter(|r|self.valid(r)).context("No pending pairing request")?;
                return Ok(format!("{} · {} · {}",r.name,r.peer,r.number))
            }
            ["deny"]=>{if let Some(r)=self.pending.take(){let _=r.reply.send(false);}self.code=None;}
            ["approve",number,level,scope @ ..]=>{
                let access=access(level)?;
                let workspace=grant_workspace(rt,scope)?;
                let r=self.pending.as_ref().filter(|r|self.valid(r)&&r.number==*number).context("Pairing request changed")?;
                let mut book=Book::saved()?;
                book.grants.insert(r.peer.clone(),Grant{workspace,access});
                book.names.insert(r.peer.clone(),r.name.clone());
                book.save()?;host.invalidate(&r.peer);host.book=book;
                let _=r.reply.send(true);self.pending=None;self.code=None;self.beacon=None;
            }
            ["revoke",key]=>{
                let mut book=Book::saved()?;
                book.grants.remove(*key).context("Unknown peer")?;
                book.save()?;host.invalidate(key);host.book=book;
            }
            _=>bail!(USAGE)
        }
        Ok("OK".into())
    }
}

fn grant_workspace(rt: &Runtime, scope: &[&str]) -> Result<u64> {
    let workspaces = &rt.store.workspaces;
    let id = match scope {
        [] => workspaces.active,
        [id] => id.parse()?,
        _ => bail!("Expected one workspace"),
    };
    ensure!(
        workspaces.rows.iter().any(|w| w.id == id),
        "Workspace removed"
    );
    Ok(id)
}

#[test]
fn sharing_uses_the_selected_workspace_before_the_default_is_saved() {
    let mut store = grove_core::storage::Store::default();
    store.workspaces.create("Second").unwrap();
    store.workspaces.select(1);
    let rt = Runtime::new(store);
    assert_eq!(grant_workspace(&rt, &[]).unwrap(), 1);
    assert_eq!(grant_workspace(&rt, &["2"]).unwrap(), 2);
    assert!(grant_workspace(&rt, &["3"]).is_err());
    assert!(grant_workspace(&rt, &["1", "2"]).is_err());
    assert!(grant_workspace(&rt, &["invalid"]).is_err());
    assert_eq!(rt.store.workspaces.active, 1);
}

pub(super) fn access(level: &str) -> Result<Access> {
    Ok(match level {
        "view" => Access::View,
        "agents" => Access::Agents,
        "full" => Access::Development,
        _ => bail!("Choose view, agents or full"),
    })
}
