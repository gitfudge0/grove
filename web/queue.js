import {formatDraft} from './draft-markdown.js'

// Host IDs and revisions can exceed Number.MAX_SAFE_INTEGER. Keep the original
// JSON values on commands and compare their lossless wire representations.
export function setupQueue({$,el,icon,tool,mutate,splitReference,withReference,queueReferences,safely,available,target,closeMenus}){
  const tray=$('queueTray'),editor=$('queueEditor'),draft=$('draft')
  const save=$('saveQueue'),cancel=$('cancelQueue'),warning=$('queueWarning')
  const paintEditor=formatDraft(editor)
  let snapshot,stamp,selected,edit,collapsed=false
  const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b)
  const has=(ids,id)=>ids?.some(value=>same(value,id))
  function control(label,glyph,run){
    const button=tool(label,glyph,run)
    button.replaceChildren(icon(glyph))
    return button
  }
  function updateEditor(){
    paintEditor()
    const pending=edit?.pending!=null
    editor.readOnly=pending
    cancel.disabled=pending
    save.disabled=pending||!!edit?.stale||(!editor.value.trim()&&!edit?.reference&&!edit?.attached)
    warning.hidden=!edit?.warning
    warning.textContent=edit?.warning||''
    queueReferences(edit,updateEditor)
  }
  function finish(focus){
    clearTimeout(edit?.timeout)
    edit=selected=null
    editor.value=''
    editor.hidden=cancel.hidden=save.hidden=true
    $('composer').classList.remove('editing-queue')
    updateEditor()
    if(focus)draft.focus({preventScroll:true})
  }
  function reset(){
    finish(false)
    collapsed=false
    snapshot=stamp=null
    tray.replaceChildren()
    tray.hidden=true
  }
  function begin(id,message){
    if(edit||!available())return
    closeMenus()
    const q=snapshot.queue
    edit={id,revision:q.revision,attached:has(q.attached,id),reference:message.reference}
    selected=id
    editor.value=message.text
    editor.hidden=cancel.hidden=save.hidden=false
    $('composer').classList.add('editing-queue')
    updateEditor()
    paint()
    editor.focus()
    editor.setSelectionRange(editor.value.length,editor.value.length)
  }
  cancel.onclick=()=>{finish(true);paint()}
  save.onclick=safely(async()=>{
    if(!edit||save.disabled||!available())return
    const active=edit
    active.pending=withReference(editor.value,active.reference)
    active.warning=''
    updateEditor()
    try{
      await mutate({Queue:[active.revision,{Edit:[active.id,active.pending]}]})
      if(edit!==active||active.pending==null)return
      // Dispatch is not confirmation. Wait for the host's queue projection.
      active.timeout=setTimeout(()=>{
        if(edit!==active)return
        active.pending=null
        active.warning='Queue update unconfirmed. Check the host before retrying.'
        updateEditor()
      },10000)
    }catch(error){
      if(edit!==active)return
      active.pending=null
      updateEditor()
      throw error
    }
  })
  editor.oninput=updateEditor
  editor.onkeydown=e=>{
    if(e.isComposing||e.defaultPrevented)return
    if(e.key==='Escape'||e.key==='Enter'&&!e.shiftKey){
      e.preventDefault()
      e.stopPropagation()
      if(!e.repeat)(e.key==='Escape'?cancel:save).click()
    }
  }
  function render(c){
    if(!c){reset();return}
    snapshot=c
    const next=JSON.stringify([c.queued,c.queue,c.status,c.error,target().turn])
    if(stamp===next)return
    stamp=next
    if(edit){
      const row=c.queued.find(([id])=>same(edit.id,id))
      if(edit.pending!=null&&row?.[1]===edit.pending)finish(editor===document.activeElement||save===document.activeElement)
      else if(!same(edit.revision,c.queue.revision)||!has(c.queue.editable,edit.id)){
        clearTimeout(edit.timeout)
        edit.stale=true
        edit.pending=null
        edit.warning='Queue changed. Copy your edits before reopening the message.'
        updateEditor()
      }
    }
    if(!has(c.queue.editable,selected))selected=null
    paint()
  }
  function paint(){
    const {queue:q,queued,status}=snapshot
    const t=target()
    const dispatch=command=>mutate({Queue:[q.revision,command]},t)
    const focus=tray.contains(document.activeElement)?document.activeElement:null
    const index=focus?.closest('.queued')?.dataset.id
    tray.replaceChildren()
    tray.hidden=!queued.length
    if(tray.hidden)return
    const head=el('div',null,'queue-head')
    head.append(icon('queue'),el('span','Queued'),el('span',String(queued.length)))
    if(q.resume&&!t.turn&&!['Working','Waiting','Starting'].includes(status)){
      const resume=control('Send next queued message','arrow-up',()=>dispatch('Resume'))
      resume.disabled=!!edit||status==='Disconnected'||!!q.uncertain?.length
      head.append(resume)
    }
    const toggle=control((collapsed?'Expand':'Collapse')+' queued messages',collapsed?'chev-right':'chev-down',()=>{
      collapsed=!collapsed
      selected=null
      paint()
      tray.querySelector('[aria-expanded]').focus({preventScroll:true})
    })
    toggle.setAttribute('aria-expanded',String(!collapsed))
    head.append(toggle)
    tray.append(head)
    if(!collapsed)queued.forEach(([id,text],i)=>{
      const row=el('div',null,'queued')
      row.dataset.id=JSON.stringify(id)
      row.classList.toggle('selected',same(selected,id))
      const message=splitReference(text)
      const label=message.text||message.reference?.text||''
      const summary=el('span',label.replace(/\n[\s\S]*/,'…')+(has(q.attached,id)?' [Attachment]':''))
      summary.title=label
      row.append(el('small',String(i+1)),summary)
      if(same(id,edit?.id)||same(id,q.held))row.append(el('small','Editing'))
      else if(has(q.uncertain,id)){
        row.append(el('small','Delivery unconfirmed · Dismiss will not resend','uncertain'))
        const dismiss=tool('Dismiss','close',()=>dispatch({Dismiss:id}))
        dismiss.disabled=!!edit
        row.append(dismiss)
      }else if(has(q.steering,id)||has(q.sending,id)){
        row.append(el('small',has(q.steering,id)?'Steering…':'Sending…'))
      }else{
        const locked=!!edit||!has(q.editable,id)
        const change=control('Edit queued message','edit',()=>begin(id,message))
        const steer=control('Steer into the current turn','steer',()=>dispatch({Steer:id}))
        const remove=control('Remove queued message','close',()=>dispatch({Remove:id}))
        change.disabled=remove.disabled=locked
        steer.disabled=locked||!q.can_steer
        row.append(change,steer,remove)
      }
      tray.append(row)
    })
    if(focus){
      const match=Array.from(tray.querySelectorAll('button')).find(b=>b.title===focus.title&&b.closest('.queued')?.dataset.id===index)
      ;(match&&!match.disabled?match:toggle).focus({preventScroll:true})
    }
  }
  draft.addEventListener('input',()=>{
    if(selected!=null&&!edit){selected=null;paint()}
  })
  draft.addEventListener('keydown',e=>{
    if(!snapshot||edit||draft.value||e.defaultPrevented||e.isComposing||e.altKey||e.shiftKey||e.ctrlKey||e.metaKey)return
    const rows=snapshot.queued.filter(([id])=>has(snapshot.queue.editable,id))
    if(!rows.length)return
    const i=rows.findIndex(([id])=>same(id,selected))
    if(e.key==='ArrowUp')selected=rows[i<0?rows.length-1:Math.max(0,i-1)][0]
    else if(i>=0&&e.key==='ArrowDown')selected=rows[i+1]?.[0]
    else if(i>=0&&e.key==='Escape')selected=null
    else if(i>=0&&e.key==='Enter'){
      e.preventDefault()
      e.stopImmediatePropagation()
      begin(selected,splitReference(rows[i][1]))
      return
    }else return
    e.preventDefault()
    e.stopImmediatePropagation()
    collapsed=false
    paint()
    tray.querySelector('.selected')?.scrollIntoView({block:'nearest'})
  })
  return {reset,render,editing:()=>!!edit}
}
