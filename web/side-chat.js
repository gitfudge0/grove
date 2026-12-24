import {copyButton,renderRow} from './conversation.js'

// Side chat is a separate, peer-private conversation. A successful transport
// response alone cannot confirm which question the provider received.
export function setupSideChat({$,el,button,icon,key,operationId,call,target,ready,subscribe,filename}){
  const panel=$('chatPage'),messages=el('div',null,'sideMessages'),history=el('div',null,'sideHistory')
  const older=button('Earlier messages',loadOlder),progress=el('p'),warning=el('p')
  const form=el('form'),input=el('textarea'),context=el('small'),actions=el('div'),send=el('button')
  input.placeholder='Ask a question…'
  input.setAttribute('aria-label','Ask in Side chat')
  input.rows=2
  send.className='primary'
  warning.setAttribute('role','alert')
  progress.setAttribute('role','status')
  actions.append(context,send)
  form.append(input,actions)
  history.append(older,messages,progress,warning)
  const picker=el('select')
  picker.setAttribute('aria-label','Side chat worktree')
  panel.append(picker,history,form)
  const chats=new Map(),choices=new Map()
  let current,stamp,inventory,waiting,dirty
  function destination(){
    const path=choices.get(key())
    return path?{...target(),side_checkout:path}:{...target()}
  }
  function clearView(){
    current=stamp=null
    dirty=false
    messages.replaceChildren()
    input.value=context.textContent=progress.textContent=warning.textContent=''
    older.hidden=form.hidden=true
  }
  function change(path){
    if(path)choices.set(key(),path)
    else choices.delete(key())
    clearView()
    waiting=picker.disabled=true
    progress.textContent='Opening Side chat…'
    subscribe()
  }
  picker.onchange=()=>{
    if(!ready()||waiting)return
    change(picker.value)
  }
  function scope(s){
    const t=target(),choice=choices.get(key())
    const roots=[...new Set([t.checkout,...s.session_roots?.[t.session]||[]])]
    const multiple=roots.length>1
    if(choice&&(!multiple||!roots.includes(choice))){
      change()
      return
    }
    picker.hidden=!multiple
    picker.disabled=waiting=false
    if(!multiple)return s.draft_identity||''
    const labels=roots.map(path=>{
      const project=s.projects.find(p=>p===path||s.checkouts[p]?.some(([child])=>child===path))
      const name=project&&(s.project_details?.[project]?.[0]||filename(project))
      return [path,(name?name+' / ':'')+(path===project?'Main checkout':filename(path))]
    })
    const next=JSON.stringify(labels)
    if(inventory!==next){
      inventory=next
      picker.replaceChildren(new Option('Choose a worktree…',''))
      picker.firstChild.disabled=true
      for(const [path,label] of labels){
        const option=new Option(label,path)
        option.title=path
        picker.append(option)
      }
    }
    picker.value=choice||''
    // Wait for the host to echo this exact checkout. A missing or stale
    // acknowledgement must never attach a question to the primary checkout.
    if(choice&&s.side_scope?.[0]===choice&&s.side_scope[1])return s.side_scope[1]
    clearView()
    if(choice){
      choices.delete(key())
      picker.value=''
      warning.textContent=s.side_chat.error||'This worktree is unavailable. Choose another worktree.'
    }
  }
  function controls(){
    if(!current)return
    const {snapshot:s,pending,stopping,error,loading}=current
    const stop=s.busy&&s.request
    if(send.dataset.action!==(stop?'stop':'ask')){
      send.dataset.action=stop?'stop':'ask'
      send.replaceChildren(icon(stop?'stop':'arrow-up'))
      send.setAttribute('aria-label',stop?'Stop Side chat':'Send question')
    }
    send.disabled=!ready()||!!(stopping||pending)||(stop?false:s.busy||!input.value.trim())
    older.hidden=!(s.before>current.earlier.length)
    older.disabled=!!loading
    progress.textContent=stopping?'Stopping response…':pending?
      pending.sent?'Waiting for question confirmation…':'Sending question…':s.busy?'Responding…':''
    warning.textContent=error||s.error||''
  }
  input.oninput=()=>{
    if(!current)return
    current.draft=input.value
    current.edits++
    controls()
  }
  input.onkeydown=e=>{
    if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){
      e.preventDefault()
      if(!e.repeat&&!send.disabled&&send.dataset.action==='ask')form.requestSubmit()
    }
  }
  form.onsubmit=async event=>{
    event.preventDefault()
    const chat=current
    if(!chat||send.disabled||!ready())return
    const t=destination(),id=operationId(),text=chat.draft
    chat.error=''
    if(chat.snapshot.busy){
      chat.stopping=true
      controls()
      try{await call({StopSideChat:chat.snapshot.request},true,t,id)}
      catch(error){chat.error=error.message}
      finally{chat.stopping=false;if(chat===current)controls()}
      return
    }
    const pending=chat.pending={id,edits:chat.edits}
    function fail(message){
      if(chat.pending!==pending)return
      clearTimeout(pending.timer)
      chat.error=message
      chat.pending=null
      if(chat===current)controls()
    }
    pending.timer=setTimeout(()=>fail('Question not confirmed. Check Side chat before retrying.'),15000)
    controls()
    try{
      await call({SideQuestion:text},true,t,id)
      pending.sent=true
      if(current===chat)controls()
    }catch(error){fail(error.message)}
  }
  async function loadOlder(){
    const chat=current,before=chat.snapshot.before-chat.earlier.length
    if(chat.loading||!before)return
    chat.loading=true
    controls()
    try{
      const {SideHistory:[identity,offset,page]}=await call({OlderSide:before},false,destination())
      if(current!==chat||identity!==chat.identity||offset!==chat.snapshot.before-chat.earlier.length||
        offset!==before||page.length>before)return
      chat.earlier=page.concat(chat.earlier)
      chat.error=''
      const oldHeight=history.scrollHeight,top=history.scrollTop
      paint()
      history.scrollTop=top+history.scrollHeight-oldHeight
    }catch(error){chat.error=error.message}
    finally{chat.loading=false;if(current===chat)controls()}
  }
  document.addEventListener('selectionchange',()=>{
    if(dirty&&current&&!panel.hidden&&getSelection().isCollapsed)paint()
  })
  function paint(){
    if(!current)return
    controls()
    const {snapshot,earlier,provider}=current
    const rows=earlier.concat(snapshot.messages||[])
    const next=JSON.stringify(rows)
    if(next===stamp)return
    const selection=getSelection()
    dirty=!selection.isCollapsed&&messages.contains(selection.anchorNode)
    if(dirty)return
    const follow=!stamp||current.follow||history.scrollHeight-history.clientHeight-history.scrollTop<=8
    const fresh=!stamp
    stamp=next
    current.follow=false
    let i=0
    for(const [role,text] of rows){
      const existing=messages.children[i++]
      if(existing?.roleName===role&&existing.source===text)continue
      const row=el('div',null,'sideRow')
      if(!fresh&&!existing)row.classList.add('incoming')
      row.roleName=role
      row.source=text
      const message=renderRow({type:role==='user'?'userMessage':'agentMessage',text},provider)
      if(message)row.append(message,copyButton('Copy message',text))
      if(existing)existing.replaceWith(row)
      else messages.append(row)
    }
    while(messages.children.length>i)messages.lastChild.remove()
    // A second stream update can arrive before a smooth scroll reaches the bottom.
    if(follow)history.scrollTop=history.scrollHeight
  }
  function observe(s){
    const snapshot=s.side_chat
    if(!snapshot||!s.conversation){clearView();return}
    if(!['codex','claude'].includes(s.conversation.provider?.toLowerCase())){
      clearView()
      picker.hidden=true
      warning.textContent='Read-only Side chat is unavailable for this provider.'
      return
    }
    const identity=scope(s)
    if(identity==null)return
    form.hidden=false
    const owner=JSON.stringify([key(),identity])
    const chat=chats.get(owner)||{identity,draft:'',edits:0,earlier:[]}
    if(chat.snapshot?.before!==snapshot.before)chat.earlier=[]
    chat.snapshot=snapshot
    chat.provider=s.conversation.provider
    if(chat.pending&&snapshot.request===chat.pending.id){
      if(chat.edits===chat.pending.edits)chat.draft=''
      clearTimeout(chat.pending.timer)
      chat.pending=null
      chat.error=''
      chat.follow=true
    }
    chats.set(owner,chat)
    if(current!==chat){
      current=chat
      stamp=null
      messages.replaceChildren()
      context.textContent=chat.provider.toLowerCase()==='claude'?
        'Haiku · Read tools only · Startup hooks may run':'Read-only · Luna'
    }
    if(input.value!==chat.draft)input.value=chat.draft
  }
  function reset(clear){
    clearView()
    waiting=false
    picker.replaceChildren()
    inventory=null
    if(clear){
      for(const chat of chats.values())clearTimeout(chat.pending?.timer)
      chats.clear()
      choices.clear()
    }
  }
  return {observe,sync:paint,reset,destination}
}
