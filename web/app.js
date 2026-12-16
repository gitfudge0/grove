import {icons,symbols} from './icons.js'
import {renderRow,questionForm} from './conversation.js'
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
  control.title=control.getAttribute('aria-label')||control.title||control.textContent
}

function tool(label,glyph,action){
  const control=button(label,action)
  control.prepend(icon(glyph))
  control.title=label
  control.setAttribute('aria-label',label)
  return control
}
function statusLine(card){
  const status=card.status||'Idle'
  const glyph=({done:'success',working:'working',failed:'failed',stopped:'stopped',
    approval:'approval',question:'answer'})[status.toLowerCase()]||'idle'
  const line=el('span',null,'status')
  line.append(icon('status-'+glyph),status)
  if(card.tasks)line.append(el('small',card.tasks.join('/')+' tasks'))
  return line
}
// Keep the activity groups in native session_placement order.
const sections=[
  ['Needs you',['Approval needed','Answer needed','Needs you','Failed','Disconnected','Reconnecting','Usage limit','Unknown']],
  ['Review',['Done','Review','Review · unread','Plan ready']],
  ['Working',['Starting','Closing','Working','Waiting']],
  ['Ready',[]]
]
function sessionCard(s,[id,label,cwd,project]){
  const card=s.session_cards[id]||{}
  const row=button('',()=>select({...blank(),generation:s.generation,session:id,checkout:cwd,project}),'session')
  row.dataset.session=id
  row.setAttribute('aria-current',String(id===target.session))
  const meta=el('span',null,'meta')
  const symbol=icon(symbols[card.identity?.symbol]||'folder')
  symbol.dataset.color=card.identity?.color
  meta.append(icon('laptop'),el('span',s.computer),symbol,el('span',card.project||filename(project)),icon('git-branch'),
    el('span',card.branch||filename(cwd)),icon(card.agent?.toLowerCase()||'terminal'))
  row.append(meta,el('span',card.title||label,'title'),statusLine(card))
  row.title=[label,cwd,s.computer].join(' · ')
  return row
}
function navigation(s,branch){
  $('workspaceName').textContent=s.workspace||'Grove'
  $('account').replaceChildren(icon('laptop'),el('span',s.computer+' · '+(full()?'Full access':agents()?'Agents':'View only')))
  $('host').replaceChildren(icon('laptop'),el('span',s.computer))
  const card=s.session_cards[target.session]
  const place=$('place')
  place.replaceChildren(el('span',[card?.project||filename(target.project),card?.branch||branch].filter(Boolean).join('  /  ')))
  if(card)place.append(icon(card.agent?.toLowerCase()||'terminal'),el('strong',card.title),statusLine(card))
  place.title=target.checkout
  $('destination').textContent=target.project?s.computer+' is selected for your next session.':'Register a project on the host to get started.'
  $('destination').hidden=!!target.project&&agents()
  $('home').setAttribute('aria-current',String(!target.session))
  const catalog=s.conversation?.catalog
  const model=catalog?.model||catalog?.resolved_model
  const selected=catalog?.models.find(m=>m.model===model)
  const info=$('currentModel')
  info.hidden=!model
  info.replaceChildren()
  if(model){
    const effort=catalog.effort||catalog.resolved_effort
    const label=[selected?.displayName||model,effort&&effort[0].toUpperCase()+effort.slice(1),catalog.reported_speed].filter(Boolean).join(' · ')
    info.append(icon(s.conversation.provider.toLowerCase()),el('span',label))
    info.title=label
  }
  const usage=s.conversation?.context
  $('context').textContent=usage?.window?Math.round(100*usage.used/usage.window)+'%':''
  $('context').title='Context used'
  const list=$('sessions')
  const stamp=JSON.stringify([target.session,s.computer,s.sessions,s.session_cards])
  if(list.dataset.stamp!==stamp){
    const focused=document.activeElement.dataset.session
    list.dataset.stamp=stamp
    const groups=sections.map(()=>[])
    for(const row of s.sessions){
      const group=sections.findIndex(([,statuses])=>statuses.includes(s.session_cards[row[0]]?.status))
      groups.at(group).push(sessionCard(s,row))
    }
    list.replaceChildren()
    groups.forEach((cards,i)=>{
      if(cards.length)list.append(el('small',sections[i][0]),...cards)
    })
    if(!s.sessions.length)list.append(el('p','No sessions yet'))
    if(focused)Array.from(list.children).find(row=>row.dataset.session===focused)?.focus({preventScroll:true})
  }
}
function actions(s){
  const tools=$('tools'),shortcuts=$('shortcuts'),panel=$('checkoutPanel')
  const development=full()&&!!target.checkout
  const finish=s.finishable_sessions.includes(target.session)
  const stamp=JSON.stringify([key(),development,agents(),!!s.conversation,finish,s.history_support])
  if(tools.dataset.stamp===stamp)return
  tools.dataset.stamp=stamp
  tools.replaceChildren()
  shortcuts.replaceChildren()
  panel.replaceChildren()
  panel.hidden=!development
  if(s.conversation&&s.history_support)shortcuts.append(tool('History','history',loadHistory))
  if(s.conversation)shortcuts.append(tool('Artifacts','gallery',()=>artifacts()))
  if(s.conversation&&agents())tools.append(tool('Side chat','message-circle',sideChat),tool('Session','more',sessionActions))
  if(development){
    const launch=()=>mutate({Launch:'Terminal'})
    shortcuts.append(tool('Terminal','terminal',launch))
    const toggle=tool('Toggle checkout panel','panel-right',()=>{
      $('workspace').classList.toggle('hideCheckout')
      toggle.setAttribute('aria-pressed',String(!$('workspace').classList.contains('hideCheckout')))
    })
    toggle.id='toggleCheckout'
    toggle.setAttribute('aria-pressed',String(!$('workspace').classList.contains('hideCheckout')))
    tools.append(toggle,tool('Files','folder',()=>files('')),tool('Checkout','diff',checkout),tool('Terminal','terminal',launch))
    const block=el('div',null,'checkoutGroup')
    block.append(el('small','Local changes'),tool('View changes','diff',checkout),el('hr'),
      el('small','Git'),tool('Commits','history',()=>commits()),el('hr'),
      el('small','Checkout'),tool('Files','folder',()=>files('')),tool('Open terminal','terminal',launch))
    panel.append(block)
  }
  if(finish)tools.append(tool('Finish','check',()=>{if(confirm('End this session on '+s.computer+'?'))return mutate('FinishSession')}))
}

function notice(text = '') { $('notice').textContent = text }
const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0))
const operationId = () => btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32)))).replaceAll('+','-').replaceAll('/','_').slice(0,43)
const filename = path => path.split(/[\\/]/).pop()
const blank = () => ({ generation:'', session:0, project:'', checkout:'', revision:'', turn:null })
let target = blank(), session, ws, state, subscription = 0, sequence = 0, retry = 500
let ready = false, timer, capture = false, currentFrame, currentHistory, sending = false
let pending = new Map(), awaiting = new Map(), uncertain = new Set()
let authorized = false, watchdog, connecting = false
const full = () => session?.access === 'Development'
const agents = () => full() || session?.access === 'Agents'
const key = (t = target) => JSON.stringify([session.peer,t.generation,t.project,t.checkout,t.session])
const draftKey = t => 'grove:draft:' + key(t)
const storage = sessionStorage
function saveDraft() {
  if (target.generation) storage.setItem(draftKey(), $('draft').value)
}
function restoreDraft() { $('draft').value = storage.getItem(draftKey()) || '' }
$('draft').oninput = saveDraft
const handle = async (path, data = {}) => {
  const r = await fetch('/api/v1/'+path, {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data),signal:path==='session'?AbortSignal.timeout(12000):undefined})
  if (!r.ok) throw Object.assign(new Error('Access denied. Request a new code on the host.'), {denied:r.status===403})
  return r.json()
}
function pairingBusy(busy) {
  for (const field of $('pairForm').querySelectorAll('p:not(#pairState), input, button')) {
    field.hidden = busy
  }
  $('pairForm').querySelector('button').disabled = busy
}
function reset() {
  clearTimeout(watchdog)
  delete $('interact').dataset.stamp
  clearTimeout(timer)
  authorized = false
  ready = false
  ws?.close()
  ws = null
  $('panel').close()
  $('workspace').hidden = true
  resetRail()
  $('pair').hidden = false
  for (const id of ['feed','interact','pane','sessions','notice','tools','account','place','fileList']) $(id).replaceChildren()
  $('attachments').value = $('draft').value = $('code').value = ''
  syncDigits()
  delete $('sessions').dataset.stamp
  delete $('tools').dataset.stamp
  $('checkoutPanel').replaceChildren()
  $('shortcuts').replaceChildren()
  pairingBusy(false)
  $('pairState').textContent = ''
  session = state = currentHistory = currentFrame = null
  target = blank()
  awaiting.clear()
  uncertain.clear()
}
$('pairForm').onsubmit = e => {
  e.preventDefault()
  pair($('code').value.replace(/\s/g,''))
}
async function pair(code) {
  pairingBusy(true)
  try {
    const result = await handle('pair',{code})
    $('pairState').textContent = 'Confirm '+result.number+' on the host.\nWaiting for approval…'
    await connect()
  } catch (error) { reset(); $('pairState').textContent = error.message }
}
$('logout').onclick = safely(async () => {
  await handle('logout')
  for (const name of Object.keys(storage)) if(name.startsWith('grove:')) storage.removeItem(name)
  reset()
})
function offline(message) {
  ready = false
  capture = false
  $('network').textContent = message
  $('network').setAttribute('data-offline','')
  $('send').disabled = true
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
    const account = await handle('session')
    if (account.waiting) {
      pairingBusy(true)
      if (!$('pairState').textContent) $('pairState').textContent = 'Waiting for host approval…'
      timer = setTimeout(connect,1200)
      return
    }
    if(session && account.peer!==session.peer) reset()
    session = account
    authorized = true
    $('pair').hidden = true
    $('workspace').hidden = false
    offline('Synchronizing…')
    const link = new WebSocket((location.protocol === 'https:'?'wss://':'ws://')+location.host+'/api/v1/ws')
    ws = link
    watch(link)
    link.onopen = () => { if(ws===link) subscribe() }
    link.onmessage = e => {
      if(ws!==link) return
      watch(link)
      // Preserve integer request identities that exceed JavaScript's 53-bit range.
      const message = JSON.parse(e.data, (_,value,context) => {
        if(typeof value==='number' && Number.isInteger(value) && !Number.isSafeInteger(value)
           && context?.source && JSON.rawJSON) return JSON.rawJSON(context.source)
        return value
      })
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
async function mutate(op,t={...target}) {
  const result=await call(op,true,t)
  if(result.Started && key(t)===key()) select({...t,session:result.Started[1],turn:null})
  if(result.Done) notice(result.Done)
  return result
}
function select(next) {
  saveDraft()
  capture=false
  $('panel').close()
  $('rail').classList.remove('open')
  document.querySelector('main').inert=false
  $('menu').setAttribute('aria-expanded','false')
  $('attachments').value=''
  $('fileList').textContent=''
  $('feed').replaceChildren()
  $('interact').replaceChildren();delete $('interact').dataset.stamp
  $('terminal').hidden=true
  currentHistory=currentFrame=null
  target=next
  storage.setItem('grove:target:'+session.peer,JSON.stringify(next))
  restoreDraft()
  notice()
  offline('Synchronizing…')
  if(ws?.readyState===WebSocket.OPEN) subscribe()
}
const narrow=matchMedia('(max-width:800px)')
function resetRail(){
  $('rail').classList.remove('open')
  document.querySelector('main').inert=false
  $('workspace').classList.remove('collapsed')
}
narrow.addEventListener('change',resetRail)
function rail(open){
  document.querySelector('main').inert=open&&narrow.matches
  $('workspace').classList.toggle('collapsed',!open)
  $('rail').classList.toggle('open',open)
  $('menu').setAttribute('aria-expanded',String(open))
  $(open?'dismiss':'menu').focus()
}
$('menu').onclick=()=>rail(true)
$('dismiss').onclick=()=>rail(false)
document.addEventListener('keydown',e=>{
  if(e.key==='Escape'&&!e.defaultPrevented&&!$('panel').open&&$('rail').classList.contains('open')&&matchMedia('(max-width:800px)').matches)rail(false)
})
$('home').onclick=()=>select({...target,session:0,turn:null,revision:''})
$('project').onchange=()=>select({...target,session:0,project:$('project').value,checkout:$('project').value,turn:null,revision:''})
$('checkout').onchange=()=>select({...target,session:0,checkout:$('checkout').value,turn:null,revision:''})
function options(id,rows,value){
  const select=$(id)
  const stamp=JSON.stringify(rows)
  if(stamp!==select.dataset.stamp){
    select.dataset.stamp=stamp
    select.replaceChildren(...rows.map(([id,text])=>new Option(text,id)))
  }
  if(value!=null)select.value=value
  select.dispatchEvent(new Event("picker-sync"))
}
let catalogStamp=''
async function catalog() {
  const agent=$('provider').value
  const stamp=key()+agent
  if(!agent||!target.checkout||!agents()||catalogStamp===stamp||target.session)return
  catalogStamp=stamp
  options('model',[['','Default model']])
  const {project,checkout}=target
  try {
    const {Catalog:c}=await call({Catalog:{agent,project,checkout,detailed:true,refresh:false}})
    if(c&&stamp===key()+$('provider').value){
      const models=c.models.filter(m=>m.model).map(m=>[m.model,m.displayName||m.model])
      options('model',[['','Default model'],...models])
    }
  } catch(error){if(stamp===key()+$('provider').value)notice(error.message)}
}
$('provider').onchange=catalog
function render(s,controls) {
  const first=!ready
  const previous=state
  state=s
  const savedKey='grove:target:'+session.peer
  if (!target.generation || target.generation!==s.generation) {
    const remembered=JSON.parse(storage.getItem(savedKey)||'null')
    const fallback={...blank(),generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||''}
    if(!remembered || remembered.generation===s.generation){
      select(remembered||fallback)
      return
    }
    // Only remap a uniquely identified conversation in the original workspace.
    // A terminal has no durable identity, even if its numeric ID is reused.
    const scope=JSON.parse(storage.getItem('grove:scope:'+key(remembered))||'null')
    const {project,checkout}=remembered
    if(scope?.workspace && scope.workspace===s.workspace_identity &&
       s.checkouts[project]?.some(([path])=>path===checkout)){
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
    select(fallback)
    notice('Reconnected. The previous session is unavailable.')
    return
  }
  if(target.session&&s.selected!==target.session){
    select({...target,session:0,turn:null})
    notice('The selected session is no longer available.')
    return
  }
  if((s.projects.length||target.project)&&!s.checkouts[target.project]?.some(([p])=>p===target.checkout)){
    select({...blank(),generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||''})
    return
  }
  if(first)storage.setItem('grove:scope:'+key(),JSON.stringify({
    workspace:s.workspace_identity,identity:s.session_identities?.[target.session]
  }))
  target.turn=s.turn
  retry=500
  ready=true
  $('network').textContent='Connected'
  $('network').removeAttribute('data-offline')
  const branch=s.checkouts[target.project]?.find(([path])=>path===target.checkout)?.[1]
  navigation(s,branch)
  $('intro').hidden=!!target.session
  $('targets').hidden=!!target.session
  $('terminal').hidden=!s.terminal
  $('composer').hidden=!agents()||s.terminal||!target.checkout
  $('provider').hidden=$('model').hidden=!!target.session
  $('mode').hidden=!target.session
  $('stop').hidden=!target.session||!s.turn
  $('stop').disabled=!s.turn
  options('project',s.projects.map(p=>[p,filename(p)]),target.project)
  options('checkout',(s.checkouts[target.project]||[]).map(([p,b])=>[p,b||filename(p)]),target.checkout)
  options('provider',s.agents.map(a=>[a,a]))
  $('send').disabled=sending||(!target.session&&!$('provider').value)
  actions(s)
  if(s.terminal) terminal(s.terminal_frame)
  if(s.conversation){
    if(first||previous?.conversation?.revision!==s.conversation.revision||
       previous?.conversation?.items?.length!==s.conversation.items.length||
       JSON.stringify(previous?.conversation?.periods)!==JSON.stringify(s.conversation.periods))conversation(s.conversation)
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
    call({Receipt:id}).then(r=>{
      uncertain.delete(id)
      notice(r.Done||'Launch recorded. Check the conversation before retrying.')
    }).catch(()=>{})
  }
}
function clearDraft(item){
  if(storage.getItem(item.key)!==item.text)return
  storage.removeItem(item.key)
  if(item.key===draftKey()&&$('draft').value===item.text){$('draft').value='';$('attachments').value='';$('fileList').textContent=''}
  notice()
}
function itemText(row){
  const text=row.text||row.content?.map?.(c=>c.text).filter(Boolean).join('\n')||row.explanation||row.output||''
  if(row.type!=='agentMessage')return text
  // Match grove_core::review_brief::display_text, including streaming deltas.
  const start='<grove-review-summary>'
  let visible=text.replace(/<grove-review-summary>[\s\S]*?(?:<\/grove-review-summary>|$)/g,'')
  for(let i=start.length-1;i>0;i--){
    if(visible.endsWith(start.slice(0,i))){visible=visible.slice(0,-i);break}
  }
  return visible.trimEnd()
}
function displayRow(row,provider){
  if(['agentMessage','userMessage'].includes(row.type))row={...row,text:itemText(row)}
  return renderRow(row,provider)
}
function conversation(c,items=c.items) {
  const parent=$('content')
  const bottom=parent.scrollHeight-parent.scrollTop-parent.clientHeight<60
  const feed=$('feed')
  const rows=[]
  const periods=new Map()
  for(const [start,end,duration] of c.periods||[]){
    if(end==null||duration==null||end>items.length||items[start]?.type!=='userMessage'||items[end-1]?.type!=='agentMessage')continue
    const seconds=Math.round(duration/1000)
    const label='Worked for '+(seconds>=60?Math.floor(seconds/60)+'m ':'')+seconds%60+'s'
    const group=end-start>2?el('details',null,'work'):el('div',label,'work')
    if(group.localName==='details'){
      group.append(el('summary',label))
      group.open=feed.querySelectorAll('.work')[periods.size]?.open||false
    }
    periods.set(start,{group,end})
  }
  let active
  for(const [index,row] of items.entries()){
    if(!row)continue
    if(active&&(index>=active.end-1||row.type==='userMessage'))active=null
    const node=displayRow(row,c.provider)
    if(node){
      if(active)active.group.append(node)
      else rows.push(node)
    }
    active=periods.get(index)||active
    if(periods.has(index))rows.push(active.group)
  }
  for(const {group} of periods.values()){
    if(group.localName==='details'&&group.childElementCount===1)rows.splice(rows.indexOf(group),1,el('div',group.textContent,'work'))
  }
  if(c.error)rows.push(el('p',c.error))
  for(const item of awaiting.values()){
    if(item.destination===key()&&item.bubble)rows.push(item.bubble)
  }
  feed.replaceChildren(...rows)
  if(bottom)parent.scrollTop=parent.scrollHeight
}
async function loadHistory(){
  const entered=key(), parts=[]
  let offset=0,more
  do{
    const r=await call({History:{base:0,offset}})
    if(key()!==entered)return
    const part=bytes(r.History[0]);parts.push(part);offset+=part.length;more=r.History[1]
    if(offset>128*1024*1024)throw new Error('Conversation exceeds the history limit.')
  }while(more)
  const all=JSON.parse(await new Blob(parts).text()).rows
  if(key()!==entered)return
  currentHistory=all
  function page(end){
    show('History',()=>page(end))
    if(end>150)$('pane').append(button('Earlier',()=>page(end-150)))
    for(const row of all.slice(Math.max(0,end-150),end)){
      const node=displayRow(row,state.conversation?.provider)
      if(node)$('pane').append(node)
    }
    if(end<all.length)$('pane').append(button('Later',()=>page(Math.min(all.length,end+150))))
  }
  page(all.length)
}
function interactions(c,controls){
  const box=$('interact')
  // The host keeps the first request in the original protocol fields.
  // The arrays contain only additional requests.
  const approval=c.approval??c.requests.approvals[0]
  const group=c.question??c.requests.questions[0]
  const stamp=JSON.stringify([key(),c.provider,c.epoch,approval,group,controls,c.requests,c.queued,c.queue,target.turn])
  if(box.dataset.stamp===stamp&&box.childElementCount)return
  box.dataset.stamp=stamp
  const questionKey=JSON.stringify([key(),c.provider,c.epoch,group,target.turn])
  const previous=box.querySelector('.questions')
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
  if(group?.questions?.length){
    const form=previous?.dataset.key===questionKey?previous:questionForm(group,c.provider,answers=>
      mutate({ReplyQuestion:[c.epoch,group.instance,group.id,answers]},t))
    form.dataset.key=questionKey
    box.append(form)
  }
  const queue=command=>mutate({Queue:[c.queue.revision,command]},t)
  for(const [id,text] of c.queued){
    const row=el('div',null,'actions')
    row.append(el('span','Queued · '+text))
    const has=items=>items.some(value=>JSON.stringify(id)===JSON.stringify(value))
    if(has(c.queue.editable)){
      row.append(button('Edit',()=>{
        const next=prompt('Edit queued message',text)
        if(next?.trim())return queue({Edit:[id,next]})
      }),button('Remove',()=>queue({Remove:id})),button('Steer',()=>queue({Steer:id})))
    }
    if(has(c.queue.uncertain))row.append(button('Dismiss',()=>queue({Dismiss:id})))
    box.append(row)
  }
  if(c.queue.resume)box.append(button('Resume queue',()=>queue('Resume')))
}
$('stop').onclick=safely(()=>mutate('Stop'))
$('attachments').onchange=()=>{
  $('fileList').replaceChildren(...Array.from($('attachments').files,(file,index)=>{
    const chip=tool(file.name,'close',()=>{
      const next=new DataTransfer()
      Array.from($('attachments').files).forEach((f,i)=>{if(i!==index)next.items.add(f)})
      $('attachments').files=next.files
      $('attachments').onchange()
    })
    chip.setAttribute('aria-label','Remove '+file.name)
    return chip
  }))
}
function attachmentData(file){
  return new Promise((resolve,reject)=>{
    const reader=new FileReader()
    reader.onload=()=>resolve(reader.result)
    reader.onerror=()=>reject(reader.error)
    reader.readAsDataURL(file)
  })
}
$('draft').onkeydown=e=>{
  if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();$('composer').requestSubmit()}
}
$('composer').onsubmit=safely(async e=>{
  e.preventDefault()
  if(!ready||sending||!agents())return
  const text=$('draft').value, files=Array.from($('attachments').files)
  if(!text.trim()&&!files.length)return
  if(files.length>256||files.reduce((n,f)=>n+f.size,0)>20*1024*1024)throw new Error('Attach at most 256 files and 20 MiB.')
  const t={...target}, id=operationId(), mode=$('mode').value
  const op=t.session?(mode==='send'?{Prompt:text}:{Continue:[text,mode==='steer']}):
    {Start:{agent:$('provider').value,model:$('model').value||null,settings:{effort:null,access:null,speed:null,reset:false,reset_access:false},prompt:text}}
  saveDraft()
  sending=true
  $('send').disabled=true
  try {
    const batch={files:[],images:[]}
    for(const f of files){
      const data=await attachmentData(f)
      if(f.type.startsWith('image/'))batch.images.push(data)
      else batch.files.push({name:[f.name],data:data.split(',')[1]})
    }
    if(key(t)!==key())throw new Error('Destination changed. Reattach files before sending.')
    const item={key:draftKey(t),text,destination:key(t)}
    awaiting.set(id,item)
    if(t.session&&mode==='send'&&text.trim()){
      item.bubble=renderRow({type:'userMessage',text,localPending:true})
      $('feed').append(item.bubble)
      $('content').scrollTop=$('content').scrollHeight
    }
    const result=await call(op,true,t,id,files.length?batch:null)
    if(result.Started&&key(t)===key()){
      const next={...t,session:result.Started[1],turn:null}
      item.destination=key(next)
      select(next)
      if(awaiting.has(id)&&text.trim()){
        item.bubble=renderRow({type:'userMessage',text,localPending:true})
        $('intro').hidden=true
        $('feed').append(item.bubble)
      }
    }
  }catch(error){
    awaiting.get(id)?.bubble?.remove()
    if(!uncertain.has(id))awaiting.delete(id)
    throw error
  }finally{sending=false;$('send').disabled=!ready}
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
$('panel').onclose=()=>{cleanup();$('pane').replaceChildren()}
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
  if(full())for(const [title,command] of [['Review changes','/review'],['Describe changes','/describe-changes']]){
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
  if(full()&&plan?.change&&plan.token){
    const t={...target}
    const change=action=>mutate({Plan:[plan.token,{Change:action}]},t)
    const actions=el('div',null,'actions')
    actions.append(panelAction('message-circle','Send feedback',()=>{
      const text=prompt('Feedback for this result')
      if(text?.trim())return change({Feedback:text})
    }),panelAction('refresh','Regenerate',()=>{
      if(confirm('Capture the latest changes and regenerate?'))return change('Regenerate')
    }))
    if(plan.change.preview){
      const [url,body]=plan.change.preview
      const editor=el('textarea')
      editor.value=body
      actions.append(editor,panelAction('edit','Update PR description',()=>{
        if(confirm('Replace the description of '+url+' with the edited text?'))return change({Publish:editor.value})
      }))
    }
    $('pane').append(actions)
  }else if(!plan?.change&&agents()&&plan?.token){
    const t={...target}
    const actions=el('div',null,'actions')
    actions.append(panelAction('message-circle','Send feedback',()=>{
      const response=prompt('Feedback for this plan revision')
      if(response)return mutate({Plan:[plan.token,{Feedback:{answers:{},response}}]},t)
    }),panelAction('check','Approve & implement',()=>{
      if(confirm('Approve '+row.title+' on '+state.computer+'?'))return mutate({Plan:[plan.token,'Approve']},t)
    }))
    $('pane').append(actions)
  }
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
    await connect()
  } catch (error) {
    reset()
    $('pairState').textContent = error.denied
      ? 'This link is no longer valid. Open the browser again from Grove.'
      : error.message
  }
}
setupPickers(icon)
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
