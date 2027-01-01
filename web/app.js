import {setupCampfire} from './campfire.js'
import {themes} from './themes.js'
import {sessionLocation,setupHeader} from './session-header.js'
import {setupSessionPane} from './session-pane.js'
import {sessionPlacement,sections,animateMoves} from './session-placement.js'
import {setupAttachments} from './attachments.js'
import {setupSpeechSettings} from './speech-settings.js'
import {setupDictation} from './dictation.js'
import {formatDraft} from './draft-markdown.js'
import {continueMarkdown} from './newline.js'
import {across,addProject,setupScope} from './scope.js'
import {setupWorkflow} from './workflow.js'
import {setupArtifacts} from './artifacts.js'
import {setupSideChat} from './side-chat.js'
import {setupPreviews} from './previews.js'
import {setupFiles} from './files.js'
import {setupGit} from './git.js'
import {checkoutChanges} from './changes.js'
import {setupHistory} from './history.js'
import {setupRequests} from './requests.js'
import {setupQueue} from './queue.js'
import {setupComposer,setupInterrupt} from './composer.js'
import {workspaceSwitcher,markSessionSeen} from './workspaces.js'
import {icons,symbols} from './icons.js'
import {setupAgents} from "./agents.js"
import {readOnlyTranscript,setupTranscript,preserveInteger,splitReference} from './transcript.js'
import {renderRow} from './conversation.js'
import {modelCatalogs} from './model-picker.js'
import {setupPickers} from './pickers.js'

// Grove Web v1. Each socket has an independent selection and ordered requests.
const $ = id => document.getElementById(id)
function el(tag, text, cls) {
  const n = document.createElement(tag)
  if (text != null) n.textContent = text
  if (cls) n.className = cls
  return n
}
function button(label, action, cls) {
  const n = el('button', label, cls)
  n.type = 'button'
  n.onclick = safely(action)
  return n
}
const safely = fn => async (...args) => {
  try { await fn(...args) } catch (error) { notice(error.message) }
}
// Only the compiled Grove sprite is parsed. Session data is inserted as text.
const templates=new Map()
function icon(name){
  if(!Object.hasOwn(icons,name))name='terminal'
  if(!templates.has(name)){
    const template=document.createElement('template')
    template.innerHTML=icons[name]
    const glyph=template.content.firstElementChild
    glyph.setAttribute('aria-hidden','true')
    glyph.classList.add('icon',name)
    templates.set(name,glyph)
  }
  return templates.get(name).cloneNode(true)
}
for(const control of document.querySelectorAll('[data-icon]')){
  control.prepend(icon(control.dataset.icon))
  if(!control.closest('#composer,#sendHint')&&control.hasAttribute('aria-label'))control.title=control.getAttribute('aria-label')
}

function tool(label,glyph,action){
  const control=button(label,action)
  control.prepend(icon(glyph))
  control.title=label
  control.setAttribute('aria-label',label)
  return control
}
const statusIcons=new Map([
  ['success',['Done','Review','Review · unread','Plan ready']],
  ['working',['Working','Starting','Closing','Reconnecting','Running']],
  ['stopped',['Stopped','Interrupted','Exited']],['canceled',['Canceled','Cancelled']],
  ['attention',['Needs you']],['approval',['Approval needed','Approval']],
  ['answer',['Answer needed','Question']],['limited',['Usage limit']],
  ['disconnected',['Disconnected']],['failed',['Failed']],['idle',['Idle','Ready']],
  ['pending',['Pending','Waiting']]
].flatMap(([glyph,labels])=>labels.map(label=>[label,glyph])))
function statusLine(card,unread=false){
  const status=card.status||'Idle'
  const glyph=statusIcons.get(status)||'unknown'
  const line=el('span',null,'status')
  if(unread)line.append(icon('status-dot'),el('span',status==='Plan ready'?'Unread · Plan ready':'Unread'))
  else line.append(icon(glyph==='pending'?'task-pending':'status-'+glyph),el('span',card.label||status))
  if(card.tasks){
    const [done,total]=card.tasks
    const progress=el('small',done+'/'+total,'sessionTasks')
    progress.setAttribute('aria-label',done+' of '+total+' tasks completed')
    const meter=el('span')
    if(total>=1&&total<=8){
      meter.className='segmented'
      meter.style.setProperty('--tasks',total)
    }
    const fill=el('span')
    fill.style.width=(total?Math.min(1,done/total)*100:0)+'%'
    if(total&&done>=total)fill.className='complete'
    meter.append(fill)
    progress.append(meter)
    line.append(progress)
  }
  return line
}
const closingSessions=new Set()
async function finishCard(destination){
  const id=destination.session
  if(!ready||state.generation!==destination.generation||!state.finishable_sessions.includes(id)||closingSessions.has(id))return
  closingSessions.add(id)
  navigation(state)
  try{
    await call('FinishSession',true,destination)
  }catch(error){
    closingSessions.delete(id)
    if(ready)navigation(state)
    throw error
  }
}
const placement=sessionPlacement(()=>{
  if(ready)navigation(state)
})
function projectIcon(identity){
  const glyph=icon(symbols[identity?.symbol]||'folder')
  if(identity)glyph.dataset.color=identity.color
  return glyph
}
function sessionCard(s,rowData){
  const [id,label,cwd,project]=rowData
  const card=s.session_cards[id]||{}
  const destination={...blank(),generation:s.generation,session:id,checkout:cwd,project}
  const container=el('div',null,'sessionCard')
  const row=button('',()=>select({...destination}),'session')
  row.dataset.session=id
  row.setAttribute('aria-current',String(id===target.session))
  const meta=el('span',null,'meta')
  const info=sessionLocation(s,rowData)
  meta.append(icon('laptop'),el('span',s.computer))
  if(info)meta.append(projectIcon(info.identity),el('span',info.cardProject),icon(info.multiple?'across-worktrees':'git-branch'),el('span',info.cardTree))
  else meta.append(icon('home'),el('span','No project'))
  meta.append(icon(card.agent?.toLowerCase()||'terminal'))
  const closing=closingSessions.has(id)
  row.append(meta,el('span',card.title||label,'title'),statusLine(closing?{...card,status:'Closing'}:card))
  row.setAttribute('aria-label',[card.title||label,card.agent,s.computer,info?.description||'No project',
    closing?'Closing':card.status,card.tasks&&card.tasks.join(' of ')+' tasks completed'].filter(Boolean).join(' · '))
  container.append(row)
  if(s.finishable_sessions.includes(id)){
    const done=button('',()=>finishCard({...destination,turn:target.session===id?target.turn:null}),'sessionDone')
    done.dataset.finish=id
    done.setAttribute('aria-label','Done · '+(card.title||label))
    done.disabled=closing
    done.append(icon('check'))
    container.append(done)
  }
  return container
}
function restoreCardFocus(container,focused){
  if(!focused)return
  const {session,finish}=focused.dataset
  if(session||finish)container.querySelector(session?'[data-session="'+session+'"]':'[data-finish="'+finish+'"]')?.focus({preventScroll:true})
}
function navigation(s){
  $('workspaceName').textContent=s.workspace||'Grove'
  $('workspaceButton').setAttribute('aria-label','Switch workspace or session, '+$('workspaceName').textContent)
  $('account').replaceChildren(icon('laptop'),el('span',s.computer+' · '+(full()?'Full access':agents()?'Agents':'View only')))
  $('host').replaceChildren(icon('laptop'),el('span',s.computer))
  header.render(s)
  $('destination').textContent=target.checkout?s.computer+' is selected for your next session.':'Register a project on the host to get started.'
  $('destination').hidden=!!target.checkout&&agents()
  $('home').setAttribute('aria-current',String(!target.session))
  $('home').hidden=!agents()
  $('historyButton').hidden=!agents()
  $('workspaceArtifacts').hidden=!s.artifact_support
  $('launchTerminal').hidden=!full()||!target.project||!target.checkout
  let number=0
  for(const node of [$('home'),$('historyButton'),$('workspaceArtifacts')]){
    if(node.hidden)delete node.dataset.shortcut
    else node.dataset.shortcut=++number
  }
  const list=$('sessions')
  const grouped=storage.getItem('grove:group')==='worktrees'
  $('byActivity').setAttribute('aria-pressed',String(!grouped))
  $('byWorktree').setAttribute('aria-pressed',String(grouped))
  for(const id of closingSessions)if(!s.sessions.some(row=>row[0]===id))closingSessions.delete(id)
  const workspace=JSON.stringify([session.peer,s.workspace_identity,s.generation])
  const activity=placement.observe(workspace,s.sessions,id=>closingSessions.has(id)?'Closing':s.session_cards[id]?.status)
  const stamp=JSON.stringify([workspace,grouped,grouped?null:activity.groups,target.session,s.finishable_sessions,[...closingSessions],s.computer,s.sessions,s.session_cards,s.session_roots,grouped?s.checkouts:null])
  if(list.dataset.stamp!==stamp){
    const old=new Map()
    if(!grouped&&activity.moves.size){
      for(const row of list.querySelectorAll('[data-session]')){
        const node=row.parentElement
        old.set(row.dataset.session,{node,top:node.offsetTop-list.offsetTop})
      }
    }
    const focused=list.contains(document.activeElement)?document.activeElement:null
    list.dataset.stamp=stamp
    const groups=new Map(grouped?[]:sections.map(([label])=>[label,{label,cards:[]}]))
    for(const [index,row] of (grouped?s.sessions:activity.rows).entries()){
      const [id,,checkout,project]=row,card=s.session_cards[id]
      const group=grouped?JSON.stringify([project,checkout]):activity.groups[index]
      if(!groups.has(group)){
        const label=[card?.project||filename(project),card?.branch||filename(checkout)].join(' / ')
        groups.set(group,{label,project,cards:[]})
      }
      groups.get(group).cards.push(sessionCard(s,row))
    }
    if(grouped){
      // Secondary rows point to the primary session and never consume a
      // keyboard number. Group by both project and checkout, not branch name.
      const directories=new Map()
      for(const project of s.projects)for(const [path,branch] of s.checkouts[project]||[]){
        directories.set(path,{project,label:(s.project_details?.[project]?.[0]||filename(project))+' / '+(branch||filename(path))})
      }
      for(const [id,label,checkout,project] of s.sessions){
        const card=s.session_cards[id]
        for(const path of new Set(s.session_roots?.[id]||[])){
          const dest=directories.get(path)
          if(!dest||path===checkout)continue
          const group=JSON.stringify([dest.project,path])
          if(!groups.has(group))groups.set(group,{...dest,cards:[]})
          const title=card?.title||label
          const ref=button('',()=>select({...blank(),generation:s.generation,session:id,project,checkout}),'sessionLink')
          ref.tabIndex=-1
          ref.title=title+' · '+(directories.get(checkout)?.label||filename(checkout))
          ref.setAttribute('aria-label',ref.title)
          ref.setAttribute('aria-current',String(target.session===id))
          ref.append(icon('link'),el('span',title,'title'),statusLine(card||{}).firstElementChild)
          groups.get(group).cards.push(ref)
        }
      }
    }
    list.replaceChildren()
    const ordered=[...groups.values()]
    if(grouped){
      const projects=new Set(ordered.map(group=>group.project))
      ordered.splice(0,ordered.length,...Array.from(projects).flatMap(project=>ordered.filter(group=>group.project===project)))
    }
    for(const {label,cards} of ordered){
      if(!cards.length)continue
      const heading=el('small')
      if(grouped)heading.append(icon('git-branch'))
      else heading.dataset.activity=statusIcons.get(label)
      heading.append(el('span',label))
      list.append(heading,...cards)
    }
    if(!s.sessions.length)list.append(el('p','No sessions yet'))
    restoreCardFocus(list,focused)
    if(old.size)animateMoves(list,old,activity.moves)
    const grid=$('pane').querySelector('.sessionGrid')
    if(grid)renderGrid(grid,s)
  }
}
for(const [id,mode] of [['byActivity','activity'],['byWorktree','worktrees']]){
  $(id).onclick=()=>{
    storage.setItem('grove:group',mode)
    if(ready)navigation(state)
  }
}
$('grid').onclick=()=>{
  if(!ready)return
  show('Sessions',null,'grid')
  const grid=el('div',null,'sessionGrid')
  $('pane').append(grid)
  renderGrid(grid,state)
}
function renderGrid(grid,s){
  const focused=grid.contains(document.activeElement)?document.activeElement:null
  grid.replaceChildren(...s.sessions.map(row=>sessionCard(s,row)))
  if(!grid.children.length)grid.append(el('p','No sessions yet'))
  restoreCardFocus(grid,focused)
}

function actions(s){
  const conversation=s.conversation&&agents()
  $('sessionActions').hidden=!conversation&&!s.finishable_sessions.includes(target.session)
  if(conversation)agentPanel.sync(s.conversation)
  if(conversation)sideChat.observe(s)
  artifacts.observe(s)
  sessionPane.sync(s)
}
$('historyButton').onclick=()=>archive.toggle()
function launch(){
  if(ready&&full()&&target.project&&target.checkout)return mutate({Launch:'Terminal'})
}
$('launchTerminal').onclick=safely(launch)
$('sessionActions').onclick=sessionActions
$('workspaceArtifacts').onclick=safely(()=>artifacts.workspace())

function notice(text = '') { $('notice').textContent = text }
const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0))
const operationId = () => btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32)))).replaceAll('+','-').replaceAll('/','_').slice(0,43)
const filename = path => path.split(/[\\/]/).pop()
const blank = () => ({ generation:'', session:0, project:'', checkout:'', revision:'', turn:null })
let target = blank(), session, ws, state, subscription = 0, sequence = 0, retry = 500
let ready = false, timer, capture = false, currentFrame, sending = false
let pending = new Map(), awaiting = new Map(), uncertain = new Set()
let authorized = false, watchdog, connecting = false
const full = () => session?.access === 'Development'
const agents = () => full() || session?.access === 'Agents'
const key = (t = target) => JSON.stringify([session.peer,t.generation,t.project,t.checkout,t.session])
// Home has one draft per connection. Changing its destination keeps text and attachments.
const draftKey = (t=target) => 'grove:draft:' + key(t.session?t:{...t,project:'',checkout:''})
const storage = sessionStorage
const paintDraft=formatDraft($('draft'))
function saveDraft() {
  if (target.generation) storage.setItem(draftKey(), $('draft').value)
}
function restoreDraft() {
  $('draft').value=storage.getItem(draftKey())??storage.getItem('grove:draft:'+key())??''
}
$('draft').oninput = saveDraft
const handle = async (path, data = {}) => {
  const r = await fetch('/api/v1/'+path, {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data),signal:path==='session'?AbortSignal.timeout(12000):undefined})
  if (!r.ok) throw Object.assign(new Error('Access denied. Request a new code on the host.'), {denied:r.status===403})
  return r.json()
}
function pairingBusy(busy) {
  for (const field of $('pairForm').querySelectorAll('p:not(#pairState), input, button:not(#backWorkspace)')) {
    field.hidden = busy
  }
  $('pairForm').querySelector('button').disabled = busy
  $('backWorkspace').disabled=busy
}
const socket=peer=>new WebSocket((location.protocol==='https:'?'wss://':'ws://')+location.host+'/api/v1/ws/'+peer)
let pairing=false
function switchWorkspace(peer,next){
  if(!ready||sending||[...pending.values()].some(job=>job.write)){
    $('switcher').close()
    return notice('Wait for the pending action before switching workspaces.')
  }
  if(peer===session.peer){
    $('switcher').close()
    if(next)select(next)
    return
  }
  saveDraft()
  if(next)storage.setItem('grove:target:'+peer,JSON.stringify(next))
  storage.setItem('grove:peer',peer)
  reset(true)
  connect()
}
const showSwitcher=workspaceSwitcher({button,el,icon,statusLine,projectIcon,handle,socket,blank,current:()=>({...session,state}),
  create:({peer,state:s})=>{
    const remembered=peer===session.peer?target:JSON.parse(storage.getItem('grove:target:'+peer)||'null')
    const destination=remembered?.generation===s.generation?remembered:
      {generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||s.projectless_home||''}
    switchWorkspace(peer,{...destination,session:0,turn:null,revision:''})
  },
  open:switchWorkspace,add:()=>{
    if(!ready||sending||[...pending.values()].some(job=>job.write))return notice('Wait for the pending action before connecting.')
    saveDraft()
    reset(true)
    $('backWorkspace').hidden=false
    $('code').focus()
  }})
$('backWorkspace').onclick=()=>{pairing=false;connect()}
function reset(switching=false) {
  dictation.reset()
  showCampfire(false)
  closingSessions.clear()
  placement.reset()
  worktreeScope.close()
  archive.close()
  composer.close()
  attachmentTray.reset(switching)
  catalogs.clear()
  for(const job of pending.values())job.reject(new Error('Connection closed.'))
  pending.clear()
  capture=false
  catalogStamp=''
  $('switcher').close()
  pairing=false
  clearTimeout(watchdog)
  requests.reset()
  clearTimeout(timer)
  authorized = false
  ready = false
  speechSettings.sync()
  ws?.close()
  ws = null
  $('panel').close()
  $('workspace').hidden = true
  $('terminal').hidden=true
  $('composer').hidden=true
  $('sendHint').hidden=true
  $('targets').hidden=true
  resetRail()
  $('pair').hidden = false
  for (const id of ['feed','pane','sessions','notice','account','sessionLocation','sessionStatus','staticTitle','sessionTitle','host']) $(id).replaceChildren()
  $('draft').value = $('code').value = ''
  paintDraft()
  syncDigits()
  delete $('sessions').dataset.stamp
  header.reset()
  sessionPane.reset(!switching)
  if(!switching)workflow.reset()
  pairingBusy(false)
  $('pairState').textContent = ''
  session = state = currentFrame = null
  interruption.sync(null)
  queueTray.reset()
  resetTranscript()
  target = blank()
  if(!switching){
    awaiting.clear()
    uncertain.clear()
  }
}
$('pairForm').onsubmit = e => {
  e.preventDefault()
  pair($('code').value.replace(/\s/g,''))
}
async function pair(code) {
  pairingBusy(true)
  try {
    const result = await handle('pair',{code,add:!$('backWorkspace').hidden})
    pairing=true
    $('pairState').textContent = 'Confirm '+result.number+' on the host.\nWaiting for approval…'
    await connect()
  } catch (error) { reset(); $('pairState').textContent = error.message }
}
$('logout').onclick = safely(async () => {
  await handle('logout')
  for (const name of Object.keys(storage)) if(name.startsWith('grove:')||name.startsWith('quote:grove:')) storage.removeItem(name)
  reset()
})
function offline(message) {
  ready = false
  speechSettings.sync()
  dictation.reset()
  header.offline()
  capture = false
  $('workspaceButton').disabled=true
  $('network').textContent = message
  $('network').setAttribute('data-offline','')
  $('send').disabled = true
  interruption.disarm()
  $('stop').disabled = true
}
function reconnect() {
  offline('Reconnecting…')
  clearTimeout(timer)
  timer = setTimeout(connect,retry)
  retry = Math.min(15000, retry * 2)
}
// The host sends snapshots at least every 15s. A sleeping laptop or broken
// route can leave a socket apparently open without delivering a close event.
function watch(link) {
  clearTimeout(watchdog)
  watchdog=setTimeout(()=>{
    if(ws!==link)return
    link.close()
    lost(link)
  },45000)
}
function lost(link) {
  if(ws!==link)return
  clearTimeout(watchdog)
  ws=null
  for(const job of pending.values()) {
    if(job.write) uncertain.add(job.id)
    job.reject(new Error(job.write?'Outcome unknown. Check the host before repeating.':'Connection lost.'))
  }
  pending.clear()
  if(authorized) reconnect()
}
window.addEventListener('online',()=>{if(authorized&&!ws)connect()})
async function connect() {
  if(connecting)return
  connecting=true
  clearTimeout(timer)
  try {
    const account = await handle('session',pairing?{pairing:true}:{peer:storage.getItem('grove:peer')})
    if (account.waiting) {
      pairingBusy(true)
      if (!$('pairState').textContent) $('pairState').textContent = 'Waiting for host approval…'
      timer = setTimeout(connect,1200)
      return
    }
    if(session && account.peer!==session.peer) reset()
    else if(session && account.access!==session.access){
      // Rebuild the publication inventory and discard any image from the
      // previous grant before restoring this conversation on reconnect.
      saveDraft()
      reset(true)
    }
    pairing=false
    $('backWorkspace').hidden=true
    storage.setItem('grove:peer',account.peer)
    session = account
    authorized = true
    $('pair').hidden = true
    $('workspace').hidden = false
    offline('Synchronizing…')
    const link = socket(account.peer)
    ws = link
    watch(link)
    link.onopen = () => { if(ws===link) subscribe() }
    link.onmessage = e => {
      if(ws!==link) return
      watch(link)
      // Preserve integer request identities that exceed JavaScript's 53-bit range.
      const message = JSON.parse(e.data, preserveInteger)
      if (message.version!==1) return link.close()
      const {sequence:id,response:r} = message
      if (id === subscription) {
        if(r.State) render(r.State,message.controls)
        else if (r.Error) notice(r.Error)
        return
      }
      const job = pending.get(id)
      if (!job) return
      pending.delete(id)
      if (r.Error || r==='Denied') job.reject(new Error(r.Error || 'Access denied'))
      else job.resolve(r)
    }
    link.onclose = () => lost(link)
  } catch(error) {
    if(error.denied) {
      const revoked = authorized
      if(!pairing)storage.removeItem('grove:peer')
      const waiting = !revoked && $('pairForm').querySelector('button').disabled
      reset()
      if (revoked) $('pairState').textContent = 'Access revoked or expired. Reconnect from Grove.'
      if (waiting) $('pairState').textContent = 'Request declined or expired. Start again from Grove.'
      return
    }
    reconnect()
  } finally { connecting=false }
}
function transmit(op,t,id,subscribe=false,attachments=null) {
  if(ws?.readyState!==WebSocket.OPEN || (!subscribe&&!ready)) throw new Error('Wait for the host to reconnect.')
  if(ws.bufferedAmount>1024*1024) throw new Error('Waiting for the network.')
  const n=++sequence
  ws.send(JSON.stringify({version:1,sequence:n,subscribe,request:{target:t,op,id},attachments}))
  return n
}
function subscribe() {subscription=transmit('Inspect',sideChat.destination(),'',true)}
function call(op,write=false,t={...target},id=operationId(),attachments=null) {
  return new Promise((resolve,reject)=>{
    const n=transmit(op,t,id,false,attachments)
    pending.set(n,{resolve,reject,write,id})
  }).catch(error=>{
    if(write&&key(t)===key()&&error.message==='Turn changed. Refresh first.'){
      // Re-subscribe for a fresh snapshot. Never replay a decision or prompt.
      subscribe()
      throw new Error('The turn changed. Review the current request before trying again.')
    }
    if(error.message==='Unsent draft on host'||error.message==='The host has an unsent draft. Finish it on that computer before sending.')
      throw new Error('Your message is still here. Open this session on the host computer to continue.')
    throw error
  })
}
async function mutate(op,t={...target},current) {
  const result=await call(op,true,t)
  if(current&&!current())return result
  if(result.Started && key(t)===key()) select({...t,session:result.Started[1],turn:null})
  if(result.Done) notice(result.Done)
  if(op.Repository&&session&&key()===key(t))changes.refresh()
  return result
}
function select(next) {
  dictation.reset()
  if(next.session)showCampfire(false)
  sessionPane.reset()
  header.reset()
  worktreeScope.close()
  archive.close()
  composer.close()
  catalogStamp=''
  saveDraft()
  capture=false
  $('panel').close()
  $('rail').classList.remove('open')
  document.querySelector('main').inert=false
  $('menu').setAttribute('aria-expanded','false')
  $('feed').replaceChildren()
  requests.reset()
  $('terminal').hidden=true
  currentFrame=null
  interruption.sync(null)
  queueTray.reset()
  resetTranscript()
  if(!next.session&&worktreeScope.current())next={...next,...worktreeScope.current()}
  target=next
  storage.setItem('grove:target:'+session.peer,JSON.stringify(next))
  restoreDraft()
  attachmentTray.restore()
  paintDraft()
  showReference()
  notice()
  offline('Synchronizing…')
  if(ws?.readyState===WebSocket.OPEN) subscribe()
}
const narrow=matchMedia('(max-width:819px)')
const resize=$('railResize')
function sidebarWidth(width){
  const max=Math.floor(Math.min(innerWidth/2,innerWidth-400))
  const value=Math.max(220,Math.min(max,Math.round(width)))
  resize.setAttribute('aria-valuemax',String(Math.max(220,max)))
  resize.setAttribute('aria-valuenow',String(value))
  $('workspace').style.setProperty('--sidebar',value+'px')
}
function resizeSidebar(width){
  sidebarWidth(width)
  storage.setItem('grove:sidebar',resize.getAttribute('aria-valuenow'))
}
function restoreSidebar(){sidebarWidth(Number(storage.getItem('grove:sidebar'))||260)}
restoreSidebar()
window.addEventListener('resize',restoreSidebar)
resize.onpointerdown=e=>{if(e.button===0)resize.setPointerCapture(e.pointerId)}
resize.onpointermove=e=>{if(resize.hasPointerCapture(e.pointerId))resizeSidebar(e.clientX)}
resize.ondblclick=()=>resizeSidebar(260)
resize.onkeydown=e=>{
  if(e.key==='ArrowRight'||e.key==='ArrowLeft'){
    e.preventDefault()
    resizeSidebar(Number(resize.getAttribute('aria-valuenow'))+(e.key==='ArrowRight'?8:-8))
  }else if(e.key==='Home')resizeSidebar(260)
}
// Some mobile browsers shrink only the visual viewport for the keyboard.
function fitKeyboard(){
  const viewport=window.visualViewport
  if(!viewport)return
  const style=document.documentElement.style
  document.documentElement.classList.toggle('keyboard',viewport.scale===1&&viewport.height<innerHeight-1)
  if(viewport.scale===1&&viewport.height<innerHeight-1){
    style.setProperty('--visible-height',viewport.height+'px')
    style.setProperty('--visible-top',viewport.offsetTop+'px')
  }else{
    style.removeProperty('--visible-height')
    style.removeProperty('--visible-top')
  }
}
window.visualViewport?.addEventListener('resize',fitKeyboard)
window.visualViewport?.addEventListener('scroll',fitKeyboard)
fitKeyboard()
function resetRail(){
  $('menu').setAttribute('aria-expanded','false')
  $('rail').classList.remove('open')
  document.querySelector('main').inert=false
  $('workspace').classList.toggle('collapsed',!narrow.matches&&storage.getItem('grove:sidebarHidden')==='true')
}
narrow.addEventListener('change',resetRail)
resetRail()
$('scrim').onclick=()=>rail(false)
function rail(open){
  document.querySelector('main').inert=open&&narrow.matches
  if(!narrow.matches)storage.setItem('grove:sidebarHidden',String(!open))
  $('workspace').classList.toggle('collapsed',!open)
  $('rail').classList.toggle('open',open&&narrow.matches)
  $('menu').setAttribute('aria-expanded',String(open))
  $(open?'dismiss':'menu').focus()
}
document.addEventListener('keydown',e=>{
  if(!ready||e.isComposing||e.defaultPrevented||document.querySelector('dialog[open],:popover-open'))return
  const digit=/^Digit([1-9])$/.exec(e.code)?.[1]
  if(!(mac?e.metaKey&&!e.ctrlKey:e.ctrlKey&&!e.metaKey))return
  if(e.code==='KeyS'&&!e.altKey&&e.shiftKey!==mac){
    e.preventDefault()
    showSwitcher(document.activeElement)
    return
  }
  if(!digit)return
  if(e.altKey&&!e.shiftKey){
    const row=$('sessions').querySelectorAll('[data-session]')[Number(digit)-1]
    if(row){e.preventDefault();row.click()}
    return
  }
  if(e.altKey||e.shiftKey===mac)return
  const action=digit&&document.querySelector('[data-shortcut="'+digit+'"]')
  if(action){e.preventDefault();action.click()}
})
$('menu').onclick=()=>rail(true)
$('dismiss').onclick=()=>rail(false)
document.addEventListener('keydown',e=>{
  if(e.key==='Escape'&&!e.defaultPrevented&&!document.querySelector('dialog[open]')&&$('rail').classList.contains('open')&&narrow.matches)rail(false)
})
$('home').onclick=()=>select({...target,session:0,turn:null,revision:''})
$('project').onchange=()=>{
  const project=$('project').value
  if(project===across||project===addProject){
    $('project').value=worktreeScope.count()?across:target.project
    $('project').dispatchEvent(new Event('picker-sync'))
    if(project===addProject)registerProject()
    else worktreeScope.open()
    return
  }
  worktreeScope.clear()
  select({...target,session:0,project,checkout:project||state.projectless_home,turn:null,revision:''})
}
$('checkout').addEventListener('scope-open',()=>worktreeScope.open())
$('checkout').onchange=safely(async()=>{
  const choice=$('checkout')
  if(choice.value)return select({...target,session:0,checkout:choice.value,turn:null,revision:''})
  // The management shortcut leaves the selected checkout and draft intact.
  choice.value=target.checkout
  choice.dispatchEvent(new Event('picker-sync'))
  if(ready&&full()&&target.project&&target.checkout)await checkout()
})
function options(id,rows,value){
  const select=$(id)
  const stamp=JSON.stringify(rows)
  if(stamp!==select.dataset.stamp){
    select.dataset.stamp=stamp
    select.replaceChildren(...rows.map(([id,text,identity])=>{
      const option=new Option(text,id)
      if(identity){
        option.dataset.symbol=symbols[identity.symbol]||'folder'
        option.dataset.color=identity.color
      }
      return option
    }))
  }
  if(value!=null)select.value=value
  select.dispatchEvent(new Event("picker-sync"))
}
const catalogs=modelCatalogs({key,request:(agent,refresh)=>{
  const {project,checkout}=target
  return call({Catalog:{agent,project,checkout,detailed:true,refresh}})
}})
let catalogStamp=''
async function catalog(){
  const agent=$('provider').value
  const stamp=key()+agent
  if(!agent||!available(state,target.project,target.checkout)||!agents()||catalogStamp===stamp||target.session)return
  catalogStamp=stamp
  composer.setCatalog(catalogs.entry(agent).data||null)
  const item=await catalogs.load(agent)
  if(session&&stamp===catalogStamp&&catalogs.entry(agent)===item)composer.setCatalog(item.data||{})
}
$('provider').onchange=()=>{
  dictation.reset()
  composer.render(null,0)
  catalog()
}
function available(s,project,checkout){
  return project?s.checkouts[project]?.some(([path])=>path===checkout):
    !!checkout&&checkout===s.projectless_home
}
function render(s,controls) {
  const first=!ready
  const previous=state
  state=s
  worktreeScope.restore()
  const savedKey='grove:target:'+session.peer
  if (!target.generation || target.generation!==s.generation) {
    const remembered=JSON.parse(storage.getItem(savedKey)||'null')
    const fallback={...blank(),generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||s.projectless_home||''}
    if(!remembered || remembered.generation===s.generation){
      select(remembered||fallback)
      return
    }
    // Only remap a uniquely identified conversation in the original workspace.
    // A terminal has no durable identity, even if its numeric ID is reused.
    const scope=JSON.parse(storage.getItem('grove:scope:'+key(remembered))||'null')
    const {project,checkout}=remembered
    if(scope?.workspace && scope.workspace===s.workspace_identity &&
       available(s,project,checkout)){
      const matches=s.sessions.filter(([id,,cwd,p])=>cwd===checkout && p===project &&
        scope.identity && s.session_identities?.[id]===scope.identity)
      if(!remembered.session || matches.length===1){
        const next={...blank(),generation:s.generation,project,checkout,session:remembered.session?matches[0][0]:0}
        if(target.generation)saveDraft()
        for(const prefix of ['', 'quote:']){
          const draft=storage.getItem(prefix+draftKey(remembered))
          if(draft && storage.getItem(prefix+draftKey(next))==null)storage.setItem(prefix+draftKey(next),draft)
        }
        select(next)
        if(uncertain.size)notice('Reconnected. Check the conversation before repeating the last action.')
        return
      }
    }
    // A changed host home requires an explicit choice before sending again.
    if(!project&&checkout&&!available(s,project,checkout)){
      select({...fallback,project,checkout})
      return
    }
    select(fallback)
    notice('Reconnected. The previous session is unavailable.')
    return
  }
  if(target.session&&s.selected!==target.session){
    const closed=closingSessions.delete(target.session)
    select({...target,session:0,turn:null})
    if(!closed)notice('The selected session is no longer available.')
    return
  }
  const missingHome=!target.project&&!!target.checkout&&!available(s,'',target.checkout)
  const scoped=!target.session&&worktreeScope.count()>0
  if(!scoped&&!missingHome&&(target.checkout||s.projects.length||s.projectless_home)&&!available(s,target.project,target.checkout)){
    select({...blank(),generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||s.projectless_home||''})
    return
  }
  if(first)storage.setItem('grove:scope:'+key(),JSON.stringify({
    workspace:s.workspace_identity,identity:s.session_identities?.[target.session]
  }))
  target.turn=s.turn
  retry=500
  ready=true
  worktreeScope.sync()
  $('workspaceButton').disabled=false
  $('network').textContent='Connected'
  $('network').removeAttribute('data-offline')
  if(target.session&&!document.hidden&&!$('switcher').open)markSessionSeen(session.peer,s)
  speechSettings.sync()
  navigation(s)
  $('intro').hidden=!!target.session
  $('targets').hidden=!!target.session
  $('terminal').hidden=!s.terminal
  if(missingHome){
    $('destination').hidden=false
    $('destination').textContent='No project is unavailable on this computer. Choose a destination.'
  }
  $('composer').hidden=missingHome||!agents()||s.terminal||!target.checkout
  showCampfire(!target.session&&!$('composer').hidden)
  $('provider').hidden=!!target.session
  $('send').hidden=!!s.turn
  $('sendHint').hidden=!s.turn||$('composer').hidden
  $('steerPrompt').hidden=!(s.conversation?.provider==='codex'||s.conversation?.requests?.can_redirect)
  $('stop').hidden=!target.session||!s.turn
  const active=target.session&&s.turn&&s.conversation&&!$('composer').hidden
  interruption.sync(active?JSON.stringify([key(),s.turn,s.conversation.provider]):null,s.conversation)
  const projects=s.projects.map(path=>{
    const [name,identity]=s.project_details?.[path]||[]
    return [path,name||filename(path),identity]
  })
  if(s.projectless_home)projects.unshift(['','No project'])
  if(s.scoped_start||scoped)projects.push([across,'Across worktrees…'])
  if(full()&&s.project_registration)projects.push([addProject,'Add project'])
  $('project').disabled=!agents()
  $('checkout').disabled=!agents()
  $('project').dataset.count=scoped?String(worktreeScope.count()):''
  options('project',projects,scoped?across:missingHome?null:target.project)
  if(scoped&&worktreeScope.invalid()){
    $('destination').hidden=false
    $('destination').textContent='A selected worktree is unavailable. Review the selection before sending.'
  }
  if(missingHome){$('project').selectedIndex=-1;$('project').dispatchEvent(new Event('picker-sync'))}
  $('checkout').hidden=!target.project||scoped
  $('checkout').dataset.scoped=String(scoped)
  const trees=(s.checkouts[target.project]||[]).map(([p,b])=>[p,b||filename(p)])
  if(full()&&target.project&&target.checkout)trees.push(['','Manage checkout and worktrees…'])
  options('checkout',trees,target.checkout)
  const preferred=!target.session&&s.dashboard_models?.[target.project]
  const agent=preferred&&s.agents.find(a=>a.toLowerCase()===preferred.provider.toLowerCase())
  options('provider',s.agents.map(a=>[a,a]),first&&!target.session?(agent||s.agents[0]):null)
  if(!$('composer').hidden)composer.render(s.conversation,target.session,agent?preferred.model:null)
  updateSend()
  actions(s)
  if(s.terminal) terminal(s.terminal_frame)
  if(s.conversation){
    if(first||previous?.conversation?.status!==s.conversation.status||JSON.stringify(previous?.conversation?.revision)!==JSON.stringify(s.conversation.revision)||
       JSON.stringify(previous?.artifact_revision)!==JSON.stringify(s.artifact_revision)||previous?.conversation?.error!==s.conversation.error||
       previous?.conversation?.items?.length!==s.conversation.items.length||
       JSON.stringify(previous?.conversation?.periods)!==JSON.stringify(s.conversation.periods))conversation(s.conversation)
    syncCards(s.conversation)
    queueTray.render(agents()?s.conversation:null)
    requests.update(s.conversation,controls)
    for(const [id,accepted] of Object.entries(s.prompt_receipts)){
      const item=awaiting.get(id)
      if(!item)continue
      item.bubble?.remove()
      if(accepted)clearDraft(item)
      else notice('The provider rejected this message. Your draft is still here.')
      awaiting.delete(id)
    }
  } else if(!target.session) catalog()
  if(first)for(const id of uncertain){
    if(awaiting.has(id)&&awaiting.get(id).destination!==key())continue
    call({Receipt:id}).then(r=>{
      uncertain.delete(id)
      notice(r.Done||'Launch recorded. Check the conversation before retrying.')
    }).catch(()=>{})
  }
}
function clearDraft(item){
  clearReference(item)
  attachmentTray.confirm(item)
  if(storage.getItem(item.key)!==item.text)return
  storage.removeItem(item.key)
  if(item.key===draftKey()&&$('draft').value===item.text){$('draft').value='';updateSend()}
  notice()
}
const attachmentTray=setupAttachments({$,el,button,icon,draftKey,notice,updateSend,attachmentData,storage,bytes,editing:()=>queueTray.editing()})
const header=setupHeader({$,el,icon,projectIcon,statusLine,agents,ready:()=>ready,call,key,target:()=>target,notice})
const agentPanel=setupAgents({$,el,tool,icon,mutate,readOnlyTranscript,key})
const sideChat=setupSideChat({$,el,button,icon,key,operationId,call,target:()=>target,ready:()=>ready,subscribe,filename})
const views=new Map([['chat',sideChat]])
const {checkout,commits,pullRequest,worktrees}=setupGit({$,el,button,panelAction,icon,call,mutate,show,diffView,filename,
  state:()=>state,target:()=>({...target}),
  current:(n,t)=>n===paneVersion&&$('panel').open&&session&&full()&&key(t)===key(),
  selectCheckout(path){
    worktreeScope.clear()
    select({...target,session:0,checkout:path,turn:null,revision:''})
  }
})
const changes=checkoutChanges({$,el,button,tool,icon,browse,panelAction,show,diffView,current:v=>v===paneVersion,
  checkout,worktrees,commits,pullRequest,launch,script:runScript,changeAction,
  changeMenu:async scope=>{
    const t={...target}
    const result=await artifacts.transfer(()=>call({Session:{ChangeMenu:{pull_request:scope==='pr'}}},false,t))
    if(!session||key(t)!==key()||!full())throw Error('Checkout changed')
    return JSON.parse(result.Done)
  },target:()=>target})
views.set('changes',changes)
const sessionPane=setupSessionPane({$,el,icon,agents,full,storage,key,target:()=>target,agentPanel,views})
const workflow=setupWorkflow({$,el,button,panelAction,agents,full,key,mutate,returnToConversation:sessionPane.revealConversation})
const artifacts=setupArtifacts({$,el,button,tool,icon,call,show,openArtifact,key,state:()=>state,target:()=>target,
  ready:()=>ready,current:n=>n===paneVersion&&$('panel').open})
views.set('artifacts',artifacts)
views.set('files',setupFiles({$,el,icon,button,tool,key,target:()=>target,browse,filename,pane:sessionPane,ready:()=>ready}))
const previews=setupPreviews({el,button,icon,full,key,filename,target:()=>target,
  openFile:(source,row)=>views.get('files').preview(source,row),
  read:(id,t,valid)=>artifacts.transfer(()=>readArtifact(id,t,valid,8*1024*1024))})
const {syncCards,skills,conversation,loadHistory,queueReferences,currentReference,clearReference,showReference,withReference,resetTranscript}=setupTranscript({
  $,el,button,tool,icon,call,mutate,agents,notice,previews,key,draftKey,storage,operationId,updateSend,bytes,artifacts,openArtifact,show,
  state:()=>state,target:()=>target,awaiting:()=>awaiting,agentPanel,attachmentTray,sessionPane,header
})
const queueTray=setupQueue({$,el,icon,tool,mutate,splitReference,withReference,queueReferences,safely,
  available:()=>ready&&agents()&&!sending,target:()=>({...target}),closeMenus:()=>{dictation.reset();composer.close()}})
const requests=setupRequests({box:$('interact'),el,button,icon,agents,full,key,mutate,preserveInteger,
  host:()=>state.computer,ready:()=>ready&&agents()})
const interruption=setupInterrupt({
  available:()=>ready&&agents()&&!$('composer').hidden,
  send:()=>mutate('Stop'),safely
})
function updateSend(){
  dictation.sync()
  paintDraft()
  const disabled=!ready||sending||dictation.busy()||(!target.session&&worktreeScope.invalid())||(!target.session&&!$('provider').value)||
    (!$('draft').value.trim()&&!attachmentTray.current().length&&!currentReference())
  $('send').disabled=$('queuePrompt').disabled=$('steerPrompt').disabled=disabled
}
$('draft').addEventListener('input',updateSend)
function attachmentData(file){
  return new Promise((resolve,reject)=>{
    const reader=new FileReader()
    reader.onload=()=>resolve(reader.result)
    reader.onerror=()=>reject(reader.error)
    reader.readAsDataURL(file)
  })
}
const mac=/Mac|iPad|iPhone/.test(navigator.platform)
if(mac)$('steerPrompt').querySelector('span span').textContent='Cmd+Enter to '
for(const field of [$('draft'),$('queueEditor')])field.addEventListener('keydown',continueMarkdown)
$('draft').onkeydown=e=>{
  if(e.key!=='Enter'||e.isComposing)return
  const steer=target.turn&&(mac?e.metaKey:e.shiftKey&&e.ctrlKey)
  if(e.shiftKey&&!steer)return
  e.preventDefault()
  if(steer&&$('steerPrompt').hidden)return
  $('composer').requestSubmit(steer?$('steerPrompt'):undefined)
}
$('composer').onsubmit=safely(async e=>{
  e.preventDefault()
  if(queueTray.editing()||dictation.busy())return
  if(!ready||sending||!agents()||$('composer').hidden||(!target.session&&worktreeScope.invalid()))return
  const text=$('draft').value, fileList=attachmentTray.current()
  const reference=currentReference(),files=fileList.map(entry=>entry.file)
  const promptText=withReference(text,reference)
  if(!promptText.trim()&&!files.length)return
  if(files.length>256||files.reduce((n,f)=>n+f.size,0)>20*1024*1024)throw new Error('Attach at most 256 files and 20 MiB.')
  const t={...target}, id=operationId()
  if(!reference&&!files.length&&/^[/$]/.test(text.trim())&&await composer.command(text,t,state.conversation))return
  if(key(t)!==key()||dictation.busy())return
  const mode=!t.turn?'send':e.submitter===$('steerPrompt')?'steer':'queue'
  const op=t.session?(mode==='send'?{Prompt:promptText}:{Continue:[promptText,mode==='steer']}):
    {Start:{agent:$('provider').value,...composer.start(),prompt:text,roots:worktreeScope.roots()}}
  saveDraft()
  sending=true
  updateSend()
  try {
    const batch={files:[],images:[]}
    for(const f of files){
      const data=await attachmentData(f)
      if(f.type.startsWith('image/'))batch.images.push(data)
      else batch.files.push({name:[f.name],data:data.split(',')[1]})
    }
    if(key(t)!==key()||(!t.session&&JSON.stringify(op.Start.roots)!==JSON.stringify(worktreeScope.roots())))throw new Error('Destination changed. Reattach files before sending.')
    const item={key:draftKey(t),text,destination:key(t),reference,files:fileList}
    awaiting.set(id,item)
    const outgoing={type:'userMessage',text,reference,localPending:true,
      content:batch.images.map(url=>({type:'image',url}))}
    const visible=text.trim()||reference||batch.images.length
    if(t.session&&mode==='send'&&visible){
      item.bubble=renderRow(outgoing,state.conversation?.provider)
      $('feed').append(item.bubble)
      $('content').scrollTop=$('content').scrollHeight
    }
    const result=await call(op,true,t,id,files.length?batch:null)
    if(result.Started&&key(t)===key()){
      const next={...t,session:result.Started[1],turn:null}
      item.destination=key(next)
      select(next)
      if(awaiting.has(id)&&visible){
        item.bubble=renderRow(outgoing,state.conversation?.provider)
        $('intro').hidden=true
        $('feed').append(item.bubble)
      }
    }
  }catch(error){
    awaiting.get(id)?.bubble?.remove()
    if(!uncertain.has(id))awaiting.delete(id)
    throw error
  }finally{sending=false;updateSend()}
})

let paneVersion=0, artifactUrl
function cleanup(){
  ++paneVersion
  if(artifactUrl)URL.revokeObjectURL(artifactUrl)
  artifactUrl=null
}
// One editable field owns selection, keyboard input, autofill and grouped paste.
const codeInput=$('code')
const slots=Array.from({length:6},()=>{
  const slot=el('span')
  slot.setAttribute('aria-hidden','true')
  $('digits').append(slot)
  return slot
})
function syncDigits(){
  const start=codeInput.selectionStart,end=codeInput.selectionEnd
  slots.forEach((slot,i)=>{
    slot.textContent=codeInput.value[i]||''
    const selected=i>=start&&i<end
    slot.classList.toggle('chosen',selected)
    slot.classList.toggle('current',selected||(start===end&&i===Math.min(start,5)))
  })
}
codeInput.oninput=()=>{
  const digits=codeInput.value.replaceAll(' ','')
  if(!/^[0-9]{0,6}$/.test(digits)){
    codeInput.value=slots.map(slot=>slot.textContent).join('')
  }else if(digits!==codeInput.value){
    const cursor=codeInput.value.slice(0,codeInput.selectionStart).replaceAll(' ','').length
    codeInput.value=digits
    codeInput.setSelectionRange(cursor,cursor)
  }
  syncDigits()
}
codeInput.onclick=e=>{
  if(e.detail>1)return codeInput.select()
  if(!e.detail||codeInput.selectionStart!==codeInput.selectionEnd)return
  const i=slots.findIndex(slot=>slot.getBoundingClientRect().right>e.clientX)
  const pos=i<0?6:i
  codeInput.setSelectionRange(pos,pos)
  syncDigits()
}
codeInput.onselectionchange=codeInput.onfocus=syncDigits
syncDigits()

function panelAction(glyph,label,action,cls){
  const control=button('',action,cls)
  control.append(icon(glyph),el('span',label))
  control.title=label
  return control
}
function diffView(text){
  const view=el('pre',null,'source diff')
  // Keep large patches selectable without creating an element per line.
  if(text.length>512000){view.textContent=text;return view}
  for(const line of text.split(/(?<=\n)/)){
    const cls=line.startsWith('@@')?'hunk':line.startsWith('+')?'added':line.startsWith('-')?'removed':''
    view.append(cls?el('span',line,cls):document.createTextNode(line))
  }
  return view
}
function show(title,back,kind='viewer',destination=''){
  $('panel').dataset.kind=kind
  $('panelTitle').title=title
  $('back').setAttribute('aria-label',destination?'Back to '+destination:'Back')
  cleanup()
  capture=false
  $('panelTitle').textContent=title
  $('back').hidden=!back
  $('back').onclick=back?safely(back):null
  $('pane').replaceChildren()
  $('pane').scrollTop=0
  if(!$('panel').open)$('panel').showModal()
  else (back?$('back'):$('close')).focus()
  return paneVersion
}
$('close').onclick=()=>$('panel').close()
$('panel').onclose=()=>{if($('panel').open)return;cleanup();$('pane').replaceChildren()}
async function browse(query,offset=0) {
  const r=await call({Repository:{Browse:[query,offset]}})
  return JSON.parse(r.Repository[0])
}
function runScript(id,name){
  const t={...target}
  if(ready&&full()&&confirm('Run '+name+' in '+t.checkout+'?'))return mutate({Script:id},t)
}
function changeAction(command,existing){
  if(!ready||!full()||!state.conversation||!target.project)return
  const t={...target}
  if(existing?.session)return select({...t,session:existing.session,turn:null})
  if(existing?.id)return openArtifact(existing,t)
  if(confirm('Send the captured changes to the provider on '+state.computer+'?'))return mutate({Session:{Changes:command}},t)
}
function registerProject(){
  if(!ready||!full()||!state.project_registration||target.session||sending)return
  const workspace=state.workspace_identity,destination={...target}
  const version=show('Add project',null,'session')
  const form=el('form',null,'registration')
  form.append(el('p','Share an existing Git checkout on '+state.computer+' and its linked worktrees with '+state.workspace+'.'))
  function field(label,maxLength){
    const row=el('label',label),input=el('input')
    input.maxLength=maxLength
    input.autocomplete='off'
    input.spellcheck=false
    row.append(input)
    form.append(row)
    return input
  }
  const path=field('Checkout folder',4096),name=field('Project name (optional)',256)
  path.required=true
  const error=el('div',null,'warning'),buttons=el('div',null,'actions')
  error.setAttribute('role','alert')
  const cancel=button('Cancel',()=>$('panel').close()),submit=el('button','Add project','primary')
  buttons.append(cancel,submit)
  form.append(error,buttons)
  $('pane').append(form)
  path.focus()
  const current=()=>version===paneVersion&&$('panel').open&&workspace===state?.workspace_identity&&key(destination)===key()
  form.onsubmit=async event=>{
    event.preventDefault()
    if(submit.disabled||!current()||!full()||!state.project_registration)return
    error.textContent=''
    submit.disabled=path.readOnly=name.readOnly=true
    submit.textContent='Adding…'
    cancel.textContent='Close'
    try{
      const {Done:root}=await call({RegisterProject:{workspace,path:path.value.trim(),name:name.value.trim()}},true,destination)
      if(!current())return
      if(!root||root.startsWith('Previous action'))throw Error('Registration not confirmed. Check the project list before retrying.')
      worktreeScope.clear()
      select({...destination,project:root,checkout:root,turn:null,revision:''})
    }catch(e){
      if(!current())return
      error.textContent=e.message
      submit.disabled=path.readOnly=name.readOnly=false
      submit.textContent='Add project'
      cancel.textContent='Cancel'
      path.focus()
    }
  }
}
function sessionActions(){
  if(!ready||!target.session)return
  const t={...target}
  const run=command=>mutate({Session:command},t).then(()=>$('panel').close())
  show('Session',null,'session')
  if(state.finishable_sessions.includes(t.session))$('pane').append(panelAction('check','Finish',async()=>{
    if(!confirm('End this session on '+state.computer+'?'))return
    $('panel').close()
    await finishCard(t)
  }))
  if(!state.conversation||!agents())return
  if(state.parity)$('pane').prepend(panelAction('rename','Rename',()=>{
    $('panel').close()
    header.open()
  }),panelAction('collapse-all','Compact',()=>run('Compact')),panelAction('refresh','Refresh context',()=>run('RefreshContext')),
  panelAction('refresh','Refresh models',()=>mutate('RefreshModels',t)))
  if(state.history_support)$('pane').append(panelAction('history','Current transcript',loadHistory))
  if(full()&&target.project)for(const [title,command] of [['Review changes','/review'],['Describe changes','/describe-changes']]){
    for(const scope of ['local','pr'])$('pane').append(panelAction(command==='/review'?'eye':'edit',title+' · '+(scope==='pr'?'Pull request':'Local'),()=>{
      if(existing?.session)return select({...t,session:existing.session,turn:null})
  if(existing?.id)return openArtifact(existing,t)
  if(confirm('Send the captured changes to the provider on '+state.computer+'?'))return run({Changes:command+' '+scope})
    }))
  }
}
async function readArtifact(id,t,valid,limit=64*1024*1024){
  const parts=[]
  let offset=0,chunk
  do{
    if(!valid())return
    const r=await call({Artifacts:{Read:{id,offset}}},false,t)
    if(!valid())return
    chunk=r.Artifacts.Chunk
    if(chunk.id!==id||chunk.offset!==offset||!Number.isSafeInteger(chunk.total)||
      chunk.total<0||chunk.total>limit)throw Error('Invalid artifact transfer')
    const data=bytes(chunk.data.replaceAll('-','+').replaceAll('_','/'))
    if(!data.length&&offset<chunk.total||data.length+offset>chunk.total)throw Error('Incomplete artifact')
    parts.push(data);offset+=data.length
  }while(offset<chunk.total)
  const data=await new Blob(parts).arrayBuffer()
  const digest=new Uint8Array(await crypto.subtle.digest('SHA-256',data))
  if(!digest.every((b,i)=>b===chunk.sha256[i]))throw new Error('Artifact verification failed')
  return {data,plan:chunk.plan}
}
async function openArtifact(row,destination={...target},back){
  const t={...destination}
  const n=show(row.title,back||(()=>$('panel').close()),'viewer','artifacts')
  const valid=()=>n===paneVersion&&$('panel').open
  const pane=$('pane')
  pane.append(el('p','Opening artifact…'))
  let received
  try{
    received=await artifacts.transfer(()=>readArtifact(row.id,t,valid))
  }catch(error){
    if(valid())pane.replaceChildren(el('p',error.message),button('Retry',()=>openArtifact(row,t,back)))
    return
  }
  if(!valid()||!received)return
  pane.replaceChildren()
  const {data,plan}=received
  const selected=key(t)===key()&&!!state.conversation
  if(selected)t.turn=target.turn
  if(selected)workflow.mount({row,t,plan,valid,computer:state.computer})
  else pane.append(panelAction('message-circle','Open conversation',()=>select({...t,turn:null})))
  if(['png','jpg','jpeg','webp','gif'].includes(row.extension)){
    const img=el('img')
    img.src=artifactUrl=URL.createObjectURL(new Blob([data],{type:'image/'+row.extension}))
    img.alt=row.title;$('pane').append(img)
  }else if(!row.extension||['html','htm'].includes(row.extension)){
    const frame=el('iframe')
    frame.title=row.title
    frame.setAttribute('sandbox','')
    frame.referrerPolicy='no-referrer'
    frame.src=artifactUrl=URL.createObjectURL(new Blob([data],{type:'text/html;charset=utf-8'}))
    $('pane').append(frame)
  }else $('pane').append(el('pre',new TextDecoder().decode(data)))
}
const canvas=document.querySelector('canvas')
const screen=el('div',null,'screen')
canvas.replaceWith(screen)
screen.append(canvas)
const appearance=$('theme')
const systemLight=matchMedia('(prefers-color-scheme: light)')
let theme
for(const item of themes)appearance.add(new Option(item.label,item.id))
function applyTheme(){
  const preferred=localStorage.getItem('grove:theme')
  theme=themes.find(t=>t.id===preferred)??themes.find(t=>t.id===(systemLight.matches?'grove-light':'grove-dark'))
  appearance.value=theme.id
  const style=document.documentElement.style
  style.colorScheme=theme.scheme
  for(const [name,value] of Object.entries(theme.colors))style.setProperty('--'+name,value)
  if(currentFrame)paint(currentFrame)
}
appearance.onchange=()=>{
  localStorage.setItem('grove:theme',appearance.value)
  applyTheme()
}
systemLight.onchange=applyTheme
window.addEventListener('storage',e=>{if(e.key==='grove:theme'||e.key===null)applyTheme()})
applyTheme()
function color(n,fallback){
  if(!n)return fallback
  const i=n&255
  if(n>>>24===2)return '#'+(n&0xffffff).toString(16).padStart(6,'0')
  if(i<16)return theme.ansi[i]
  const c=i<232?[Math.floor((i-16)/36),Math.floor((i-16)/6)%6,(i-16)%6].map(v=>v?55+40*v:0):Array(3).fill(8+(i-232)*10)
  return 'rgb('+c.join(',')+')'
}
function paint(frame){
  const data=bytes(frame.cells),view=new DataView(data.buffer),ctx=canvas.getContext('2d')
  canvas.width=frame.cols*9;canvas.height=frame.rows*18
  const face=getComputedStyle(canvas).fontFamily
  let cell=0
  for(let i=0;i<data.length;i+=14){
    const count=view.getUint16(i,true), code=view.getUint32(i+2,true)
    let fg=color(view.getUint32(i+6,true),theme.fg),bg=color(view.getUint32(i+10,true),theme.colors.bg)
    if(code&0x40000000)[fg,bg]=[bg,fg]
    ctx.font=(code>>>31?'bold ':'')+'14px '+face
    for(let j=0;j<count;j++,cell++){
      const x=(cell%frame.cols)*9,y=Math.floor(cell/frame.cols)*18
      ctx.fillStyle=bg;ctx.fillRect(x,y,9,18)
      ctx.fillStyle=fg;ctx.fillText(String.fromCodePoint(code&0x1fffff),x,y+14)
    }
  }
  if(!frame.cursor[2]){ctx.strokeStyle=theme.fg;ctx.strokeRect(frame.cursor[1]*9,frame.cursor[0]*18,8,17)}
}
function terminal(frame){
  if(!frame)return
  const bar=$('termBar')
  if(!currentFrame){
    const input=el('input')
    input.setAttribute('aria-label','Send a line')
    input.placeholder='Send a line'
    bar.replaceChildren(panelAction('terminal','Type in terminal',()=>{
      if(!ready)return
      capture=true;canvas.focus();notice('Keyboard captured. Shift+Escape releases it.')
    }),panelAction('expand-all','Fit',()=>mutate({Resize:[Math.max(4,Math.floor(($('content').clientHeight-bar.offsetHeight-28)/18)),Math.max(20,Math.floor((screen.clientWidth-4)/9))]})),
    panelAction('history','Older',async()=>{
      const t={...target}
      const r=await call({TerminalPage:Math.min(state.terminal_frame.history,(currentFrame.offset||0)+currentFrame.rows)})
      if(key(t)===key()){currentFrame=r.TerminalPage;paint(currentFrame)}
    }),panelAction('play','Live',()=>{currentFrame=state.terminal_frame;paint(currentFrame)}),
    input,panelAction('send','Send line',async()=>{await type(input.value+'\r');input.value=''}))
  }
  if(!currentFrame?.offset){currentFrame=frame;paint(frame)}
}
function type(text){return call({Input:Array.from(new TextEncoder().encode(text))},true)}
canvas.onblur=()=>{if(capture){capture=false;notice()}}
canvas.onkeydown=safely(async e=>{
  if(!capture||!ready||!state.terminal)return
  if(e.shiftKey&&e.key==='Escape'){canvas.blur();return}
  const prefix=state.app_cursor?'\x1bO':'\x1b['
  const specials={Enter:'\r',Backspace:'\x7f',Tab:'\t',Escape:'\x1b',ArrowUp:prefix+'A',ArrowDown:prefix+'B',ArrowRight:prefix+'C',ArrowLeft:prefix+'D'}
  let value=specials[e.key]||(e.key.length===1?e.key:'')
  if(e.ctrlKey&&e.key.length===1)value=String.fromCharCode(e.key.toUpperCase().charCodeAt(0)&31)
  if(!value||e.metaKey)return
  e.preventDefault()
  await type(value)
})
canvas.onpaste=safely(async e=>{
  if(!capture||!ready)return
  e.preventDefault()
  const text=e.clipboardData.getData('text')
  if(!/[\r\n]/.test(text)||confirm('Paste multiple lines into the host terminal?'))await type(text)
})
setInterval(()=>{if(ready)call('Inspect').catch(()=>ws?.close())},30000)
async function startBrowser() {
  const fragment = new URLSearchParams(location.hash.slice(1))
  if (!fragment.has('open') && !fragment.has('pair')) return connect()
  // Remove single-use credentials before making any requests or navigating.
  window.history.replaceState(null, '', location.pathname)
  if (fragment.has('pair')) return pair(fragment.get('pair'))
  pairingBusy(true)
  $('pairState').textContent = 'Opening Grove…'
  try {
    await handle('open', {secret:fragment.get('open')})
    storage.removeItem('grove:peer')
    await connect()
  } catch (error) {
    reset()
    $('pairState').textContent = error.denied
      ? 'This link is no longer valid. Open the browser again from Grove.'
      : error.message
  }
}
$('workspace').classList.toggle('mac',mac)
// A scroll container clips the composer shadow even when everything fits.
// Only turn on scrolling while the composer and its trays exceed the budget.
const footer=document.querySelector('#center footer')
const fitFooter=new ResizeObserver(()=>footer.classList.toggle('overflowing',footer.scrollHeight>footer.clientHeight))
fitFooter.observe(footer)
for(const child of footer.children)fitFooter.observe(child)
setupPickers(icon)
const worktreeScope=setupScope({$,el,icon,projectIcon,storage,select,target:()=>target,state:()=>state,available,ready:()=>ready&&!sending})
const archive=setupHistory({$,el,button,call,select,bytes,rail,narrow,ready:()=>ready})
const showCampfire=setupCampfire($('sessionCanvas'),$('campfire'))
const composer=setupComposer({icon,el,button,catalogs,call,key,full,notice,skills,interrupt:interruption.interrupt,hasProject:()=>!!target.project})
const speechSettings=setupSpeechSettings({$,el,icon,allowed:()=>ready&&agents(),reset:()=>dictation.reset()})
const dictation=setupDictation({$,icon,updateSend,speechSettings,owner:()=>{
  if(!ready||sending||!agents()||$('composer').hidden||queueTray.editing())return null
  return JSON.stringify([key(),target.session?state.conversation?.provider:$('provider').value,worktreeScope.roots()])
}})
startBrowser()
