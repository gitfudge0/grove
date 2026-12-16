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
function notice(text = '') { $('notice').textContent = text }
const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0))
const operationId = () => btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32)))).replaceAll('+','-').replaceAll('/','_').slice(0,43)
const filename = path => path.split(/[\\/]/).pop()
const blank = () => ({ generation:'', session:0, project:'', checkout:'', revision:'', turn:null })
let target = blank(), session, ws, state, subscription = 0, sequence = 0, retry = 500
let ready = false, timer, capture = false, currentFrame, currentHistory, sending = false
let pending = new Map(), awaiting = new Map(), uncertain = new Set()
let authorized = false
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
  const r = await fetch('/api/v1/'+path, {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)})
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
  delete $('interact').dataset.stamp
  clearTimeout(timer)
  authorized = false
  ready = false
  ws?.close()
  ws = null
  $('panel').close()
  $('workspace').hidden = true
  $('pair').hidden = false
  for (const id of ['feed','interact','pane','sessions','notice','tools','account','place','fileList']) $(id).replaceChildren()
  $('attachments').value = $('draft').value = $('code').value = ''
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
async function connect() {
  clearTimeout(timer)
  try {
    const account = await handle('session')
    if (account.waiting) {
      pairingBusy(true)
      if (!$('pairState').textContent) $('pairState').textContent = 'Waiting for host approval…'
      timer = setTimeout(connect,1200)
      return
    }
    session = account
    authorized = true
    $('pair').hidden = true
    $('workspace').hidden = false
    offline('Synchronizing…')
    const link = new WebSocket((location.protocol === 'https:'?'wss://':'ws://')+location.host+'/api/v1/ws')
    ws = link
    link.onopen = () => { if(ws===link) subscribe() }
    link.onmessage = e => {
      if(ws!==link) return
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
    link.onclose = () => {
      if(ws!==link) return
      for(const job of pending.values()) {
        if(job.write) uncertain.add(job.id)
        job.reject(new Error(job.write?'Outcome unknown. Check the host before repeating.':'Connection lost.'))
      }
      pending.clear()
      if(authorized) reconnect()
    }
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
  }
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
$('menu').onclick=()=>$('rail').classList.add('open')
$('dismiss').onclick=()=>$('rail').classList.remove('open')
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
  if (!target.generation) {
    const remembered=JSON.parse(storage.getItem('grove:target:'+session.peer)||'null')
    const next=remembered?.generation===s.generation?remembered:{...blank(),generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||''}
    select(next)
    return
  }
  if(target.generation!==s.generation){
    select({...blank(),generation:s.generation,project:s.projects[0]||'',checkout:s.projects[0]||''})
    notice('Host restarted. Choose a session again. Earlier drafts remain separate.')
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
  target.turn=s.turn
  retry=500
  ready=true
  $('network').textContent='Connected'
  $('network').removeAttribute('data-offline')
  $('account').textContent=s.computer+' · '+(full()?'Full access':agents()?'Agents':'View only')
  const branch=s.checkouts[target.project]?.find(([path])=>path===target.checkout)?.[1]
  $('place').textContent=[s.computer,s.workspace,filename(target.project),branch].filter(Boolean).join(' / ')
  $('place').title=target.checkout
  $('destination').textContent=target.project?('On '+s.computer+' · '+target.checkout):'Register a project on the host to get started.'
  const list=$('sessions')
  list.replaceChildren()
  for(const p of s.projects){
    const rows=s.sessions.filter(r=>r[3]===p)
    if(!rows.length)continue
    list.append(el('h3',filename(p)))
    for(const [id,label,cwd,project] of rows){
      const card=s.session_cards[id]
      const row=button('',()=>select({...blank(),generation:s.generation,session:id,checkout:cwd,project}),id===target.session?'selected':'')
      row.append(el('span',card?.title||label),el('small',[card?.status,card?.branch,card?.tasks?.join('/')].filter(Boolean).join(' · ')))
      row.title=label
      list.append(row)
    }
  }
  if(!s.sessions.length)list.append(el('p','No sessions yet'))
  $('intro').hidden=!!target.session
  $('targets').hidden=!!target.session
  $('terminal').hidden=!s.terminal
  $('composer').hidden=!agents()||s.terminal||!target.checkout
  $('provider').hidden=$('model').hidden=!!target.session
  $('stop').hidden=$('mode').hidden=!target.session
  $('stop').disabled=!s.turn
  options('project',s.projects.map(p=>[p,filename(p)]),target.project)
  options('checkout',(s.checkouts[target.project]||[]).map(([p,b])=>[p,b||filename(p)]),target.checkout)
  options('provider',s.agents.map(a=>[a,a]))
  $('send').disabled=sending||(!target.session&&!$('provider').value)
  const tools=$('tools')
  tools.replaceChildren()
  if(full()&&target.checkout)tools.append(button('Files',()=>files('')),button('Checkout',checkout),button('Terminal',()=>mutate({Launch:'Terminal'})))
  if(s.conversation)tools.append(button('Artifacts',()=>artifacts()))
  if(s.conversation&&agents())tools.append(button('Side chat',sideChat),button('Session',sessionActions))
  if(s.finishable_sessions.includes(target.session))tools.append(button('Finish',()=>{if(confirm('End this session on '+s.computer+'?'))return mutate('FinishSession')}))
  if(s.terminal) terminal(s.terminal_frame)
  if(s.conversation){
    if(first||previous?.conversation?.revision!==s.conversation.revision||previous?.conversation?.items?.length!==s.conversation.items.length)conversation(s.conversation)
    interactions(s.conversation,controls)
    for(const [id,accepted] of Object.entries(s.prompt_receipts)){
      const item=awaiting.get(id)
      if(!item)continue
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
function conversation(c,items=c.items) {
  const parent=$('content')
  const bottom=parent.scrollHeight-parent.scrollTop-parent.clientHeight<60
  const feed=$('feed')
  const rows=[]
  if(c.revision&&items===c.items)rows.push(button('Load earlier messages',loadHistory))
  for(const row of items){
    if(!row||row.type==='agentMessage'&&!itemText(row))continue
    const node=el('article',null,row.type==='userMessage'?'user':'')
    if(['agentMessage','userMessage','providerNotice'].includes(row.type)){
      node.append(el('strong',row.type==='userMessage'?'You':row.type==='providerNotice'?'Notice':c.provider))
      for(const [i,part] of itemText(row).split('```').entries())node.append(i%2?el('pre',part):document.createTextNode(part))
    }else if(Array.isArray(row.plan)){
      for(const task of row.plan)node.append(el('div',(task.status==='completed'?'✓ ':'○ ')+(task.step||task.text||'')))
    }else{
      const details=el('details')
      details.append(el('summary',row.type||'Activity'),el('pre',JSON.stringify(row,null,2)))
      node.append(details)
    }
    rows.push(node)
  }
  if(c.error)rows.push(el('p',c.error))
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
      const text=itemText(row)
      if(!text&&row.type==='agentMessage')continue
      $('pane').append(el('strong',row.type),el('pre',text||JSON.stringify(row)))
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
  const stamp=JSON.stringify([key(),c.epoch,approval,group,controls,c.requests,c.queued,c.queue,target.turn])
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
  if(group){
    const form=el('form')
    const inputs=[]
    for(const q of group.questions){
      form.append(el('strong',q.text))
      const choices=[]
      let custom
      for(const option of q.options){
        const input=el('input')
        input.type=q.multiple?'checkbox':'radio'
        input.name=q.id;input.value=option.label
        choices.push(input)
        if(!q.multiple)input.onchange=()=>{if(custom)custom.value=''}
        const label=el('label');label.append(input,document.createTextNode(option.label))
        form.append(label)
      }
      if(q.allow_custom||!q.options.length){
        const input=el('input'); input.name=q.id;input.placeholder=q.placeholder||'Your answer'
        custom=input
        input.setAttribute('aria-label',q.text)
        if(!q.multiple)input.oninput=()=>{if(input.value)for(const choice of choices)choice.checked=false}
        form.append(input)
      }
      inputs.push(q.id)
    }
    form.append(button('Send answers',()=>{
      const data=new FormData(form)
      const answers=Object.fromEntries(inputs.map(id=>[id,data.getAll(id).filter(Boolean)]))
      return mutate({ReplyQuestion:[c.epoch,group.instance,group.id,answers]},t)
    }))
    form.onsubmit=e=>e.preventDefault()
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
$('attachments').onchange=()=>{$('fileList').textContent=Array.from($('attachments').files,f=>f.name).join(' · ')}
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
    awaiting.set(id,{key:draftKey(t),text})
    const result=await call(op,true,t,id,files.length?batch:null)
    if(result.Started&&key(t)===key())select({...t,session:result.Started[1],turn:null})
    if(awaiting.has(id))notice('Waiting for the provider to confirm the message…')
  }catch(error){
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
function show(title,back){
  cleanup()
  capture=false
  $('panelTitle').textContent=title
  $('back').hidden=!back
  $('back').onclick=back?safely(back):null
  $('pane').replaceChildren()
  if(!$('panel').open)$('panel').showModal()
  return paneVersion
}
$('close').onclick=()=>$('panel').close()
$('panel').onclose=()=>{cleanup();$('pane').replaceChildren()}
async function browse(query,offset=0) {
  const r=await call({Repository:{Browse:[query,offset]}})
  return JSON.parse(r.Repository[0])
}
async function files(path,file=false,offset=0){
  const version=show(path||target.checkout,path?()=>files(path.split(/[\\/]/).slice(0,-1).join('/')):null)
  const page=await browse(file?{File:path}:{Directory:path},offset)
  if(version!==paneVersion)return
  for(const [name,type] of page.rows)$('pane').append(button((type==='folder'?'▸ ':'')+filename(name),()=>files(name,type!=='folder')))
  if(page.preview){
    const img=el('img');img.alt=path;img.src='data:image/png;base64,'+page.preview;$('pane').append(img)
  }
  if(page.text)$('pane').append(el('pre',page.text))
  if(page.next!=null)$('pane').append(button('Next page',()=>files(path,file,page.next)))
}
async function checkout(){
  const version=show('Checkout · '+target.checkout)
  const t={...target}
  const {Repository:[summary,revision]}=await call({Repository:'Status'})
  if(version!==paneVersion)return
  t.revision=revision
  const actions=el('div',null,'actions')
  actions.append(button('Refresh',checkout),button('Diff',async()=>{
    const n=show('Working changes',checkout)
    const r=await call({Repository:'Diff'})
    if(n===paneVersion)$('pane').append(el('pre',r.Repository[0]||'No changes'))
  }),button('History',()=>commits()))
  for(const name of ['Stage','Unstage','Commit','Fetch','Pull','Push','Create','Remove']){
    actions.append(button(({Stage:'Stage all',Unstage:'Unstage all',Create:'New worktree',Remove:'Remove worktree'})[name]||name,async()=>{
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
  for(const [id,name] of state.project_scripts[t.project]||[])actions.append(button('Run '+name,()=>{if(confirm('Run '+name+' in '+t.checkout+'?'))return mutate({Script:id},t)}))
  $('pane').append(actions,el('pre',summary))
  const changes=await browse('Changes')
  if(version!==paneVersion)return
  for(const [path,kind] of changes.rows){
    const row=el('div',null,'actions')
    const action=kind==='staged'?'Unstage':'Stage'
    row.append(button(action,async()=>{
      await mutate({Repository:{Edit:{[action]:path}}},t)
      if(version===paneVersion)await checkout()
    }),button(path,async()=>{
      const n=show(path,checkout)
      const page=await browse({Diff:path})
      if(n===paneVersion)$('pane').append(el('pre',page.text))
    }))
    $('pane').append(row)
  }
}
async function commits(offset=0){
  const n=show('Commit history',checkout)
  const page=await browse('History',offset)
  if(n!==paneVersion)return
  for(const [sha,subject] of page.rows)$('pane').append(button(sha.slice(0,8)+' · '+subject,async()=>{
    const v=show(sha,()=>commits(offset))
    const detail=await browse({Commit:sha})
    if(v===paneVersion)$('pane').append(el('pre',detail.text))
  }))
  if(page.next!=null)$('pane').append(button('Older commits',()=>commits(page.next)))
}
function sessionActions(){
  const t={...target}
  const run=command=>mutate({Session:command},t).then(()=>$('panel').close())
  show('Session')
  $('pane').append(button('Rename',()=>{
    const title=prompt('New session name')
    if(title?.trim())return run({Rename:title})
  }),button('Compact',()=>run('Compact')),button('Refresh context',()=>run('RefreshContext')),
  button('Refresh models',()=>mutate('RefreshModels',t)))
  if(full())for(const [title,command] of [['Review changes','/review'],['Describe changes','/describe-changes']]){
    for(const scope of ['local','pr'])$('pane').append(button(title+' · '+(scope==='pr'?'Pull request':'Local'),()=>{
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
  for(const row of rows)$('pane').append(button(row.group+' · '+row.title,()=>openArtifact(row)))
  if(next!=null)$('pane').append(button('More',()=>artifacts(next)))
}
async function openArtifact(row){
  const n=show(row.title,()=>artifacts())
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
    actions.append(button('Send feedback',()=>{
      const text=prompt('Feedback for this result')
      if(text?.trim())return change({Feedback:text})
    }),button('Regenerate',()=>{
      if(confirm('Capture the latest changes and regenerate?'))return change('Regenerate')
    }))
    if(plan.change.preview){
      const [url,body]=plan.change.preview
      const editor=el('textarea')
      editor.value=body
      actions.append(editor,button('Update PR description',()=>{
        if(confirm('Replace the description of '+url+' with the edited text?'))return change({Publish:editor.value})
      }))
    }
    $('pane').append(actions)
  }else if(!plan?.change&&agents()&&plan?.token){
    const t={...target}
    const actions=el('div',null,'actions')
    actions.append(button('Send feedback',()=>{
      const response=prompt('Feedback for this plan revision')
      if(response)return mutate({Plan:[plan.token,{Feedback:{answers:{},response}}]},t)
    }),button('Approve & implement',()=>{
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
  const n=show('Side chat')
  const list=el('div'),input=el('textarea')
  input.placeholder='Ask about this session'
  const t={...target}
  $('pane').append(list,input,button('Ask',async()=>{
    if(!input.value.trim())return
    await mutate({SideQuestion:input.value},t)
    input.value=''
  }))
  function update(){
    if(n!==paneVersion)return
    const chat=state.side_chat
    list.replaceChildren()
    for(const [q,a] of chat?.messages||[])list.append(el('strong',q),el('pre',a))
    if(chat?.busy)list.append(button('Stop',()=>mutate({StopSideChat:chat.request},t)))
    if(chat?.error)list.append(el('p',chat.error))
    sideTimer=setTimeout(update,500)
  }
  update()
}
const canvas=document.querySelector('canvas')
const palette=['#18191f','#f77777','#8ed59b','#e8cc7b','#87aafa','#d5a2ee','#72cedd','#d6d7e1','#818694','#ff9494','#b2e6ac','#fff0a6','#aec7ff','#e3bbfb','#b7f5ff','#fff']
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
  let cell=0
  for(let i=0;i<data.length;i+=14){
    const count=view.getUint16(i,true), code=view.getUint32(i+2,true)
    let fg=color(view.getUint32(i+6,true),'#edecf4'),bg=color(view.getUint32(i+10,true),'#15171d')
    if(code&0x40000000)[fg,bg]=[bg,fg]
    ctx.font=(code>>>31?'bold ':'')+'14px monospace'
    for(let j=0;j<count;j++,cell++){
      const x=(cell%frame.cols)*9,y=Math.floor(cell/frame.cols)*18
      ctx.fillStyle=bg;ctx.fillRect(x,y,9,18)
      ctx.fillStyle=fg;ctx.fillText(String.fromCodePoint(code&0x1fffff),x,y+14)
    }
  }
  if(!frame.cursor[2]){ctx.strokeStyle='#eee';ctx.strokeRect(frame.cursor[1]*9,frame.cursor[0]*18,8,17)}
}
function terminal(frame){
  if(!frame)return
  const bar=$('termBar')
  if(!currentFrame){
    const input=el('input')
    input.placeholder='Send a line'
    bar.replaceChildren(button('Type in terminal',()=>{
      if(!ready)return
      capture=true;canvas.focus();notice('Keyboard captured. Shift+Escape releases it.')
    }),button('Fit',()=>mutate({Resize:[Math.max(4,Math.floor(($('content').clientHeight-100)/18)),Math.max(20,Math.floor(($('content').clientWidth-40)/9))]})),
    button('Older',async()=>{
      const t={...target}
      const r=await call({TerminalPage:Math.min(state.terminal_frame.history,(currentFrame.offset||0)+currentFrame.rows)})
      if(key(t)===key()){currentFrame=r.TerminalPage;paint(currentFrame)}
    }),button('Live',()=>{currentFrame=state.terminal_frame;paint(currentFrame)}),
    input,button('Send line',async()=>{await type(input.value+'\r');input.value=''}))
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
