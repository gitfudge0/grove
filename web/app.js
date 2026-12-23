import {sessionPlacement,sections,animateMoves} from './session-placement.js'
import {setupAttachments} from './attachments.js'
import {formatDraft} from './draft-markdown.js'
import {continueMarkdown} from './newline.js'
import {across,setupScope} from './scope.js'
import {checkoutChanges} from './changes.js'
import {setupHistory} from './history.js'
import {setupQueue} from './queue.js'
import {setupComposer,setupInterrupt} from './composer.js'
import {workspaceSwitcher} from './workspaces.js'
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
  if(control.closest('#composer,#sendHint'))continue
  control.title=control.getAttribute('aria-label')||control.title||control.textContent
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
function statusLine(card){
  const status=card.status||'Idle'
  const glyph=statusIcons.get(status)||'unknown'
  const line=el('span',null,'status')
  line.append(icon(glyph==='pending'?'task-pending':'status-'+glyph),el('span',status))
  if(card.tasks){
    const [done,total]=card.tasks
    const progress=el('small',done+'/'+total,'sessionTasks')
    progress.setAttribute('aria-label',done+' of '+total+' tasks completed')
    const meter=el('span')
    const fill=el('span')
    fill.style.width=(total?Math.min(1,done/total)*100:0)+'%'
    if(total&&done>=total)fill.style.background='var(--success)'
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
function sessionCard(s,[id,label,cwd,project]){
  const card=s.session_cards[id]||{}
  const destination={...blank(),generation:s.generation,session:id,checkout:cwd,project}
  const container=el('div',null,'sessionCard')
  const row=button('',()=>select({...destination}),'session')
  row.dataset.session=id
  row.setAttribute('aria-current',String(id===target.session))
  const meta=el('span',null,'meta')
  const symbol=icon(project?symbols[card.identity?.symbol]||'folder':'home')
  if(project)symbol.dataset.color=card.identity?.color
  meta.append(icon('laptop'),el('span',s.computer),symbol,el('span',card.project||filename(project)),icon('git-branch'),
    el('span',card.branch||filename(cwd)),icon(card.agent?.toLowerCase()||'terminal'))
  const closing=closingSessions.has(id)
  row.append(meta,el('span',card.title||label,'title'),statusLine(closing?{...card,status:'Closing'}:card))
  row.title=[label,cwd,s.computer].join(' · ')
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
function navigation(s,branch=$('checkout').selectedOptions[0]?.text){
  $('workspaceName').textContent=s.workspace||'Grove'
  $('workspaceButton').setAttribute('aria-label','Switch workspace or session, '+$('workspaceName').textContent)
  $('account').replaceChildren(icon('laptop'),el('span',s.computer+' · '+(full()?'Full access':agents()?'Agents':'View only')))
  $('host').replaceChildren(icon('laptop'),el('span',s.computer))
  const card=s.session_cards[target.session]
  const place=$('placeInfo')
  $('sessionIntro').lastElementChild.textContent=card?[card.project,card.branch].filter(Boolean).join(' · '):''
  place.replaceChildren(el('span',[card?.project||s.project_details?.[target.project]?.[0]||filename(target.project),card?.branch||branch].filter(Boolean).join('  /  ')))
  if(card)place.append(icon(card.agent?.toLowerCase()||'terminal'),el('strong',card.title),statusLine(card))
  place.title=target.checkout
  $('place').hidden=!target.session
  $('destination').textContent=target.checkout?s.computer+' is selected for your next session.':'Register a project on the host to get started.'
  $('destination').hidden=!!target.checkout&&agents()
  $('home').setAttribute('aria-current',String(!target.session))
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
      if(cards.length)list.append(el('small',label),...cards)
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
    if(ready)navigation(state,$('checkout').selectedOptions[0]?.text)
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
  const tools=$('tools'),shortcuts=$('shortcuts'),panel=$('checkoutPanel')
  const development=full()&&!!target.project&&!!target.checkout
  const finish=s.finishable_sessions.includes(target.session)
  const branch=s.session_cards[target.session]?.branch||$('checkout').selectedOptions[0]?.text
  const stamp=JSON.stringify([key(),development,agents(),!!s.conversation,finish,s.history_support,branch])
  const details=s.conversation&&agents()
  if(details)agentPanel.sync(s.conversation)
  if(tools.dataset.stamp===stamp)return
  tools.dataset.stamp=stamp
  tools.replaceChildren()
  shortcuts.replaceChildren()
  panel.replaceChildren()
  panel.hidden=!development&&!details
  if(agents()){
    const history=tool('History','history',()=>archive.toggle())
    history.id='historyButton'
    history.setAttribute('aria-pressed',String(!$('historyRail').hidden))
    shortcuts.append(history)
  }
  if(s.conversation)shortcuts.append(tool('Artifacts','gallery',()=>artifacts()))
  if(s.conversation&&agents())tools.append(tool('Side chat','message-circle',sideChat),tool('Session','more',sessionActions))
  if(development){
    const launch=()=>mutate({Launch:'Terminal'})
    const terminals=tool('Terminals','terminal',launch)
    terminals.append(icon('plus'))
    shortcuts.append(terminals)
    const toggle=tool('Toggle checkout panel','panel-right',()=>{
      $('workspace').classList.toggle('hideCheckout')
      toggle.setAttribute('aria-pressed',String(!$('workspace').classList.contains('hideCheckout')))
    })
    toggle.id='toggleCheckout'
    toggle.setAttribute('aria-pressed',String(!$('workspace').classList.contains('hideCheckout')))
    tools.append(toggle,tool('Files','folder',()=>files('')),tool('Checkout','diff',checkout),tool('Terminal','terminal',launch))
    const block=el('div',null,'checkoutGroup')
    const {summary,categories,refresh}=checkoutChanges({el,button,tool,icon,browse,panelAction,show,diffView,current:v=>v===paneVersion,checkout})
    block.append(el('small','Local changes'),summary,categories,el('hr'),
      el('small','Pull request'),tool('View pull request','git-pull-request',pullRequest),el('hr'),
      el('small','Git'),tool(branch||'Commits','git-branch',()=>commits()),tool('Refresh status','refresh',refresh),tool('Git actions','chev-right',checkout),el('hr'),
      el('small','Checkout'),tool('Files','folder',()=>files('')),tool('Open terminal','terminal',launch),tool('Worktrees','folder',worktrees))
    panel.append(block)
    refresh()
  }
  if(details)agentPanel.mount(panel,tools)
  for(const [index,node] of [$('home'),...shortcuts.children].entries()){
    if(node.textContent==='Terminals')continue
    node.dataset.shortcut=index+1
  }
  if(finish)tools.append(tool('Finish','check',()=>{if(confirm('End this session on '+s.computer+'?'))return mutate('FinishSession')}))
}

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
const showSwitcher=workspaceSwitcher({button,el,icon,statusLine,filename,handle,socket,blank,current:()=>({...session,state}),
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
  delete $('interact').dataset.stamp
  clearTimeout(timer)
  authorized = false
  ready = false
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
  for (const id of ['feed','interact','pane','sessions','notice','tools','account','placeInfo']) $(id).replaceChildren()
  $('draft').value = $('code').value = ''
  paintDraft()
  syncDigits()
  delete $('sessions').dataset.stamp
  delete $('tools').dataset.stamp
  $('checkoutPanel').replaceChildren()
  $('shortcuts').replaceChildren()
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
function subscribe() {subscription=transmit('Inspect',target,'',true)}
function call(op,write=false,t={...target},id=operationId(),attachments=null) {
  return new Promise((resolve,reject)=>{
    const n=transmit(op,t,id,false,attachments)
    pending.set(n,{resolve,reject,write,id})
  })
}
async function mutate(op,t={...target},current) {
  const result=await call(op,true,t)
  if(current&&!current())return result
  if(result.Started && key(t)===key()) select({...t,session:result.Started[1],turn:null})
  if(result.Done) notice(result.Done)
  return result
}
function select(next) {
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
  $('interact').replaceChildren();delete $('interact').dataset.stamp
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
  $('tools').popover=narrow.matches?'auto':null
  $('menu').setAttribute('aria-expanded','false')
  $('rail').classList.remove('open')
  document.querySelector('main').inert=false
  $('workspace').classList.remove('collapsed')
}
narrow.addEventListener('change',resetRail)
resetRail()
$('tools').addEventListener('click',e=>{
  if(e.target.closest('button')&&$('tools').matches(':popover-open'))$('tools').hidePopover()
})
$('scrim').onclick=()=>rail(false)
function rail(open){
  document.querySelector('main').inert=open&&narrow.matches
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
  if(project===across){
    $('project').value=worktreeScope.count()?across:target.project
    worktreeScope.open()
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
        const draft=storage.getItem(draftKey(remembered))
        if(draft && !storage.getItem(draftKey(next)))storage.setItem(draftKey(next),draft)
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
  const branch=s.checkouts[target.project]?.find(([path])=>path===target.checkout)?.[1]
  navigation(s,branch)
  $('intro').hidden=!!target.session
  $('targets').hidden=!!target.session
  $('terminal').hidden=!s.terminal
  if(missingHome){
    $('destination').hidden=false
    $('destination').textContent='No project is unavailable on this computer. Choose a destination.'
  }
  $('composer').hidden=missingHome||!agents()||s.terminal||!target.checkout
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
    interactions(s.conversation,controls)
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
const agentPanel=setupAgents({$,el,tool,icon,mutate,readOnlyTranscript,key})
const {syncCards,skills,conversation,loadHistory,currentReference,clearReference,showReference,withReference,resetTranscript}=setupTranscript({
  $,el,button,tool,icon,call,mutate,agents,notice,key,draftKey,storage,operationId,updateSend,bytes,openArtifact,show,
  state:()=>state,target:()=>target,awaiting:()=>awaiting,agentPanel,attachmentTray
})
const queueTray=setupQueue({$,el,icon,tool,mutate,splitReference,withReference,safely,
  available:()=>ready&&agents()&&!sending,target:()=>({...target}),closeMenus:()=>composer.close()})
function interactions(c,controls){
  queueTray.render(agents()?c:null)
  const box=$('interact')
  // The host keeps the first request in the original protocol fields.
  // The arrays contain only additional requests.
  const approval=c.approval??c.requests.approvals[0]
  const stamp=JSON.stringify([key(),c.provider,c.epoch,approval,controls,c.requests,target.turn])
  if(box.dataset.stamp===stamp&&box.childElementCount)return
  box.dataset.stamp=stamp
  box.replaceChildren()
  if(!agents())return
  const t={...target}
  if(approval&&controls?.approval){
    const {title,details,choices,fingerprint}=controls.approval
    box.append(el('strong',title),el('pre',details||JSON.stringify(approval.claudeRequest||approval.params||approval,null,2),'requestDetails'))
    const actions=el('div',null,'actions')
    box.append(actions)
    for(const [choice,label,extended] of choices)actions.append(button(label,()=>{
      if(extended&&!confirm(label+' on '+state.computer+'?\n\n'+details))return
      return mutate({Respond:{Approval:{epoch:c.epoch,id:approval.id,choice,input:null,feedback:null,fingerprint}}},t)
    }))
    if(!choices.length)box.append(el('p','Review this request on the host computer.'))
  }
  if(full()&&controls?.form&&c.requests.forms.length){
    const request=c.requests.forms[0]
    const reply=(action,content=null)=>mutate({Respond:{Form:{
      epoch:c.epoch,id:request.id,action,content,fingerprint:controls.form
    }}},t)
    box.append(elicitation(request,reply))
  }

}
const interruption=setupInterrupt({
  available:()=>ready&&agents()&&!$('composer').hidden,
  send:()=>mutate('Stop'),safely
})
function updateSend(){
  paintDraft()
  const disabled=!ready||sending||(!target.session&&worktreeScope.invalid())||(!target.session&&!$('provider').value)||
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
  if(queueTray.editing())return
  if(!ready||sending||!agents()||$('composer').hidden||(!target.session&&worktreeScope.invalid()))return
  const text=$('draft').value, fileList=attachmentTray.current()
  const reference=currentReference(),files=fileList.map(entry=>entry.file)
  const promptText=withReference(text,reference)
  if(!promptText.trim()&&!files.length)return
  if(files.length>256||files.reduce((n,f)=>n+f.size,0)>20*1024*1024)throw new Error('Attach at most 256 files and 20 MiB.')
  const t={...target}, id=operationId()
  if(!reference&&!files.length&&/^[/$]/.test(text.trim())&&await composer.command(text,t,state.conversation))return
  if(key(t)!==key())return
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
      item.bubble=renderRow(outgoing)
      $('feed').append(item.bubble)
      $('content').scrollTop=$('content').scrollHeight
    }
    const result=await call(op,true,t,id,files.length?batch:null)
    if(result.Started&&key(t)===key()){
      const next={...t,session:result.Started[1],turn:null}
      item.destination=key(next)
      select(next)
      if(awaiting.has(id)&&visible){
        item.bubble=renderRow(outgoing)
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

let paneVersion=0, artifactUrl, sideTimer
function cleanup(){
  ++paneVersion
  clearTimeout(sideTimer)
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
async function files(path,file=false,offset=0){
  const parent=path.split(/[\\/]/).slice(0,-1).join('/')
  const version=show(path||target.checkout,path?()=>files(parent):null,'viewer',parent||target.checkout)
  const page=await browse(file?{File:path}:{Directory:path},offset)
  if(version!==paneVersion)return
  for(const [name,type] of page.rows){
    $('pane').append(panelAction(type==='folder'?'folder':'file',filename(name),()=>files(name,type!=='folder'),'file'))
  }
  if(!page.rows.length&&!page.preview&&!page.text)$('pane').append(el('p',file?'Empty file':'Empty folder'))
  if(page.preview){
    const img=el('img');img.alt=path;img.src='data:image/png;base64,'+page.preview;$('pane').append(img)
  }
  if(page.text)$('pane').append(el('pre',page.text,'source'))
  if(page.next!=null)$('pane').append(panelAction('arrow-right','Next page',()=>files(path,file,page.next)))
}
function worktrees(){
  show('Worktrees',null,'session')
  for(const [checkout,branch] of state.checkouts[target.project]||[]){
    const row=panelAction('git-branch',branch||filename(checkout),()=>{
      worktreeScope.clear()
      select({...target,session:0,checkout,turn:null,revision:''})
    })
    if(target.checkout===checkout)row.append(icon('check'))
    $('pane').append(row)
  }
  $('pane').append(panelAction('folder','Manage checkout and worktrees…',checkout))
}
async function pullRequest(){
  const version=show('Pull request',null,'viewer')
  const pane=$('pane')
  pane.append(el('p','Checking this branch…'))
  try{
    const page=await browse('PullRequest')
    if(version===paneVersion)pane.replaceChildren(el('pre',page.text,'source'))
  }catch(error){
    if(version===paneVersion)pane.replaceChildren(el('p',error.message))
  }
}
async function checkout(){
  const version=show('Checkout · '+target.checkout)
  const t={...target}
  const {Repository:[summary,revision]}=await call({Repository:'Status'})
  if(version!==paneVersion)return
  t.revision=revision
  const actions=el('div',null,'actions')
  actions.append(panelAction('refresh','Refresh',checkout),panelAction('diff','Diff',async()=>{
    const n=show('Working changes',checkout,'viewer','Checkout')
    const r=await call({Repository:'Diff'})
    if(n===paneVersion)$('pane').append(diffView(r.Repository[0]||'No changes'))
  }),panelAction('history','History',()=>commits()))
  const commands={Stage:'plus',Unstage:'minus',Commit:'git',Fetch:'download',Pull:'download',Push:'git-push',Create:'git-branch',Remove:'trash'}
  for(const [name,glyph] of Object.entries(commands)){
    actions.append(panelAction(glyph,({Stage:'Stage all',Unstage:'Unstage all',Create:'New worktree',Remove:'Remove worktree'})[name]||name,async()=>{
      let op=name
      if(name==='Commit'||name==='Create'){
        const value=prompt(name==='Commit'?'Commit message':'Worktree name')
        if(!value)return
        op={[name]:value}
      }
      if(!confirm(name+' on '+state.computer+' · '+t.checkout+'?'))return
      await mutate({Repository:op},t)
      if(version===paneVersion)await checkout()
    }))
  }
  for(const [id,name] of state.project_scripts[t.project]||[])actions.append(panelAction('play','Run '+name,()=>{if(confirm('Run '+name+' in '+t.checkout+'?'))return mutate({Script:id},t)}))
  $('pane').append(actions,el('pre',summary))
  $('pane').append(panelAction('git-pull-request','View pull request',pullRequest))
  const changes=await browse('Changes')
  if(version!==paneVersion)return
  for(const [path,kind] of changes.rows){
    const row=el('div',null,'actions')
    const action=kind==='staged'?'Unstage':'Stage'
    row.append(panelAction(commands[action],action,async()=>{
      await mutate({Repository:{Edit:{[action]:path}}},t)
      if(version===paneVersion)await checkout()
    }),panelAction('file',path,async()=>{
      const n=show(path,checkout,'viewer','Checkout')
      const page=await browse({Diff:path})
      if(n===paneVersion)$('pane').append(diffView(page.text||'No changes'))
    },'file'))
    $('pane').append(row)
  }
}
async function commits(offset=0){
  const n=show('Commit history',checkout,'viewer','Checkout')
  const page=await browse('History',offset)
  if(n!==paneVersion)return
  for(const [sha,subject] of page.rows){
    const row=panelAction('git',subject,async()=>{
      const v=show(sha,()=>commits(offset),'viewer','commit history')
      const detail=await browse({Commit:sha})
      if(v===paneVersion)$('pane').append(diffView(detail.text||'No changes'))
    })
    row.append(el('code',sha.slice(0,8),'sha'))
    $('pane').append(row)
  }
  if(!page.rows.length)$('pane').append(el('p','No commits'))
  if(page.next!=null)$('pane').append(panelAction('history','Older commits',()=>commits(page.next)))
}
function sessionActions(){
  const t={...target}
  const run=command=>mutate({Session:command},t).then(()=>$('panel').close())
  show('Session',null,'session')
  $('pane').append(panelAction('rename','Rename',()=>{
    const title=prompt('New session name')
    if(title?.trim())return run({Rename:title})
  }),panelAction('collapse-all','Compact',()=>run('Compact')),panelAction('refresh','Refresh context',()=>run('RefreshContext')),
  panelAction('refresh','Refresh models',()=>mutate('RefreshModels',t)))
  if(state.history_support)$('pane').append(panelAction('history','Current transcript',loadHistory))
  if(full()&&target.project)for(const [title,command] of [['Review changes','/review'],['Describe changes','/describe-changes']]){
    for(const scope of ['local','pr'])$('pane').append(panelAction(command==='/review'?'eye':'edit',title+' · '+(scope==='pr'?'Pull request':'Local'),()=>{
      if(confirm('Send the captured changes to the provider on '+state.computer+'?'))return run({Changes:command+' '+scope})
    }))
  }
}
async function artifacts(offset=0){
  const n=show('Artifacts')
  const r=await call({Artifacts:{List:{offset}}})
  if(n!==paneVersion)return
  const {rows,next}=r.Artifacts.List
  if(!rows.length)$('pane').append(el('p','No published artifacts in this session.'))
  for(const row of rows)$('pane').append(panelAction('gallery',row.group+' · '+row.title,()=>openArtifact(row)))
  if(next!=null)$('pane').append(panelAction('arrow-right','More',()=>artifacts(next)))
}
async function openArtifact(row){
  const n=show(row.title,()=>artifacts(),'viewer','artifacts')
  const parts=[]
  let offset=0,chunk
  do{
    const r=await call({Artifacts:{Read:{id:row.id,offset}}})
    if(n!==paneVersion)return
    chunk=r.Artifacts.Chunk
    if(chunk.id!==row.id||chunk.offset!==offset||chunk.total>64*1024*1024)throw new Error('Invalid artifact transfer')
    const data=bytes(chunk.data.replaceAll('-','+').replaceAll('_','/'))
    if(!data.length&&offset<chunk.total)throw new Error('Incomplete artifact')
    parts.push(data);offset+=data.length
  }while(offset<chunk.total)
  const data=await new Blob(parts).arrayBuffer()
  const digest=new Uint8Array(await crypto.subtle.digest('SHA-256',data))
  if(n!==paneVersion)return
  if(!digest.every((b,i)=>b===chunk.sha256[i]))throw new Error('Artifact verification failed')
  const plan=chunk.plan
  const t={...target}
  const actions=el('div',null,'actions')
  const error=el('small')
  error.setAttribute('role','alert')
  // A late regeneration can navigate to a new session. Guard that navigation
  // and the close against switching viewers, even when reopening this revision.
  const current=()=>n===paneVersion&&$('panel').open&&key(t)===key()
  async function handoff(command){
    if(!current())return
    const controls=actions.querySelectorAll('button')
    for(const control of controls)control.disabled=true
    error.remove()
    try{
      const result=await mutate({Plan:[plan.token,command]},t,current)
      if(result.Done!=null&&current())$('panel').close()
    }catch(e){
      if(current()){
        error.textContent=e.message
        actions.append(error)
      }
    }finally{
      for(const control of controls)control.disabled=false
    }
  }
  if(full()&&target.project&&plan?.change&&plan.token){
    actions.append(panelAction('message-circle','Send feedback',()=>{
      const text=prompt('Feedback for this result')
      if(text?.trim())return handoff({Change:{Feedback:text}})
    }),panelAction('refresh','Regenerate',()=>{
      if(confirm('Capture the latest changes and regenerate?'))return handoff({Change:'Regenerate'})
    }))
    if(plan.change.preview){
      const [url,body]=plan.change.preview
      const editor=el('textarea')
      editor.value=body
      actions.append(editor,panelAction('edit','Update PR description',()=>{
        if(confirm('Replace the description of '+url+' with the edited text?'))return mutate({Plan:[plan.token,{Change:{Publish:editor.value}}]},t)
      }))
    }
  }else if(!plan?.change&&agents()&&plan?.token){
    actions.append(panelAction('message-circle','Send feedback',()=>{
      const response=prompt('Feedback for this plan revision')
      if(response?.trim())return handoff({Feedback:{answers:{},response}})
    }),panelAction('check','Approve & implement',()=>{
      if(confirm('Approve '+row.title+' on '+state.computer+'?'))return handoff('Approve')
    }))
  }
  if(actions.childElementCount)$('pane').append(actions)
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
function sideChat(){
  const n=show('Side chat',null,'chat')
  const list=el('div'),input=el('textarea')
  input.placeholder='Ask about this session'
  input.setAttribute('aria-label',input.placeholder)
  const t={...target}
  $('pane').append(list,input,panelAction('send','Ask',async()=>{
    if(!input.value.trim())return
    await mutate({SideQuestion:input.value},t)
    input.value=''
  }))
  function update(){
    if(n!==paneVersion)return
    const chat=state.side_chat
    list.replaceChildren()
    for(const [q,a] of chat?.messages||[])list.append(el('div',q,'question'),el('div',a,'answer'))
    if(chat?.busy)list.append(panelAction('stop','Stop',()=>mutate({StopSideChat:chat.request},t)))
    if(chat?.error)list.append(el('p',chat.error))
    sideTimer=setTimeout(update,500)
  }
  update()
}
const canvas=document.querySelector('canvas')
const screen=el('div',null,'screen')
canvas.replaceWith(screen)
screen.append(canvas)
// Default native terminal theme (Tokyo Night), independent of the chrome.
const palette=['#1a1b26','#f7768e','#9ece6a','#e0af68','#7aa2f7','#bb9af7','#7dcfff','#c0caf5',
  '#565f89','#f7768e','#9ece6a','#e0af68','#7aa2f7','#bb9af7','#7dcfff','#c0caf5']
function color(n,fallback){
  if(!n)return fallback
  const i=n&255
  if(n>>>24===2)return '#'+(n&0xffffff).toString(16).padStart(6,'0')
  if(i<16)return palette[i]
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
    let fg=color(view.getUint32(i+6,true),'#c0caf5'),bg=color(view.getUint32(i+10,true),'#1a1b26')
    if(code&0x40000000)[fg,bg]=[bg,fg]
    ctx.font=(code>>>31?'bold ':'')+'14px '+face
    for(let j=0;j<count;j++,cell++){
      const x=(cell%frame.cols)*9,y=Math.floor(cell/frame.cols)*18
      ctx.fillStyle=bg;ctx.fillRect(x,y,9,18)
      ctx.fillStyle=fg;ctx.fillText(String.fromCodePoint(code&0x1fffff),x,y+14)
    }
  }
  if(!frame.cursor[2]){ctx.strokeStyle='#c0caf5';ctx.strokeRect(frame.cursor[1]*9,frame.cursor[0]*18,8,17)}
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
$('workspaceButton').append(icon('chev-down'))
setupPickers(icon)
const worktreeScope=setupScope({$,el,icon,storage,select,target:()=>target,state:()=>state,available,ready:()=>ready&&!sending})
const archive=setupHistory({$,el,button,call,select,bytes,rail,narrow,ready:()=>ready})
const composer=setupComposer({icon,el,button,catalogs,call,key,full,notice,skills,interrupt:interruption.interrupt,hasProject:()=>!!target.project})
startBrowser()

// The host validates the original schema again at dispatch. Never open a
// provider URL or persist an answer in browser storage.
function elicitation(request,reply) {
  const form=el('form')
  form.autocomplete='off'
  form.append(el('strong',request.server_name),el('p',request.message))
  const entries=[]
  for(const field of request.mode.Form.fields){
    const kind=field.kind
    const label=el('label',field.title+(field.required?' * ':' '))
    let input, read
    if(kind==='Boolean'||kind.Select||kind.MultiSelect){
      input=el('select')
      input.multiple=!!kind.MultiSelect
      if(!input.multiple)input.append(new Option('Choose…',''))
      const choices=kind==='Boolean'?[{title:'Yes',value:'true'},{title:'No',value:'false'}]:(kind.Select||kind.MultiSelect).options
      for(const {title,value} of choices){
        const option=new Option(title,value)
        option.selected=input.multiple?!!field.default?.includes(value):String(field.default??'')===value
        input.append(option)
      }
      read=()=>input.multiple?Array.from(input.selectedOptions,o=>o.value)
        :kind==='Boolean'?input.value==='true':input.value
    }else{
      input=el('input')
      if(kind.Number){
        input.type='number'
        input.step=kind.Number.integer?'1':'any'
        if(kind.Number.minimum!=null)input.min=kind.Number.minimum
        if(kind.Number.maximum!=null)input.max=kind.Number.maximum
      }else{
        input.type=kind.String.format==='email'?'email':'text'
        if(kind.String.min_length!=null)input.minLength=kind.String.min_length
        if(kind.String.max_length!=null)input.maxLength=kind.String.max_length
      }
      input.value=field.default??''
      read=()=>kind.Number?input.valueAsNumber:input.value
    }
    input.required=field.required
    label.append(input)
    if(field.description)label.append(el('small',field.description))
    form.append(label)
    entries.push({field,input,read})
  }
  form.onsubmit=e=>e.preventDefault()
  form.append(button('Decline',()=>reply('decline')),button('Cancel',()=>reply('cancel')),
    button('Submit form',()=>{
      if(!form.reportValidity())return
      const values=entries.filter(({input,field})=>input.value!==''||field.required)
      return reply('accept',Object.fromEntries(values.map(({field,read})=>[field.name,read()])))
    }))
  return form
}
