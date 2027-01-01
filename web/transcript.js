import {questionTrail} from './question-trail.js'
import {sessionReview} from './session-review.js'
import {setupReplies,splitReference,withReference} from './replies.js'
import {renderRow,questionForm,questionReceipt,useIcons,transcript,tasks,checklist} from './conversation.js'
export {splitReference}

// Keep revision and request IDs intact across the JSON round trip.
export function preserveInteger(_,value,context){
  if(typeof value==='number'&&Number.isInteger(value)&&!Number.isSafeInteger(value)
     &&context?.source&&JSON.rawJSON)return JSON.rawJSON(context.source)
  return value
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
export function displayRow(row,provider,running,context,index){
  if(row.type==='userMessage')row={...row,...splitReference(itemText(row))}
  if(row.type==='agentMessage')row={...row,text:itemText(row)}
  return renderRow(row,provider,running,context,index)
}
export function readOnlyTranscript(feed){
  const paint=transcript(feed,null,null,displayRow,itemText)
  return (items,provider,working=false)=>paint({items,provider,status:working?'working':'idle'},{})
}
export function setupTranscript({
  $,el,button,tool,icon,call,mutate,agents,notice,previews,key,draftKey,storage,operationId,updateSend,bytes,artifacts,openArtifact,show,state,target,awaiting,agentPanel,attachmentTray,sessionPane,header
}){
  useIcons(icon)
  const disclosures=new Map()
  let currentHistory
  const rail=el('div',null,'message-map')
  rail.setAttribute('role','navigation')
  rail.setAttribute('aria-label','Conversation messages')
  $('content').after(rail)
  const dock=$('sessionTasks'),alertTray=el('div',null,'provider-alert')
  const requestStatus=el('div',null,'request-status')
  requestStatus.setAttribute('role','status')
  $('requests').before(requestStatus)
  const savedDraft=el('div',null,'saved-draft')
  const tray=el('div',null,'sessionReview')
  tray.setAttribute('role','group')
  tray.setAttribute('aria-label','Ready for review')
  const review=sessionReview({tray,el,icon,button,call,agents,state,target,itemText})
  $('interact').after(alertTray,tray,savedDraft)
  // Only reader input changes browse mode. Layout shifts from streaming and
  // resizing the composer can also scroll the pane, including to its end.
  const pane=$('content')
  new ResizeObserver(()=>currentHistory?.paint.resize()).observe(pane)
  function browse(compact){
    gesture=null
    const view=currentHistory
    if(!view||!!view.compact===compact)return
    view.paint.capture()
    view.compact=compact
    const draft=$('draft')
    $('draftPreview').textContent=compact?draft.value.replace(/\n[\s\S]*/,'…')||draft.placeholder:''
    $('composer').classList.toggle('browsing',compact)
  }
  // Passive wheel and touch handlers can run before or after the browser
  // applies the scroll. Observe actual movement as well as boundary gestures.
  let gesture
  function applyScroll(){
    if(!gesture||gesture.view!==currentHistory||performance.now()>gesture.until)return
    const bottom=pane.scrollHeight-pane.clientHeight-pane.scrollTop<=20
    if(gesture.down!==bottom)return
    const restore=bottom&&currentHistory.compact
    gesture=null
    browse(!bottom)
    if(restore)pane.scrollTop=pane.scrollHeight
  }
  function scrollIntent(down){
    if(!currentHistory)return
    gesture={view:currentHistory,down,until:performance.now()+300}
    requestAnimationFrame(applyScroll)
  }
  pane.addEventListener('scroll',applyScroll,{passive:true})
  pane.addEventListener('wheel',e=>{
    if(e.deltaY&&!e.ctrlKey)scrollIntent(e.deltaY>0)
  },{passive:true})
  let touchY
  pane.addEventListener('touchstart',e=>{touchY=e.touches[0].clientY},{passive:true})
  pane.addEventListener('touchmove',e=>{
    const y=e.touches[0].clientY
    if(e.touches.length===1&&y!==touchY)scrollIntent(y<touchY)
    touchY=y
  },{passive:true})
  for(const event of ['focus','pointerdown','input'])$('draft').addEventListener(event,()=>browse(false))
  $('composer').addEventListener('submit',()=>browse(false))
  $('attachments').addEventListener('change',()=>browse(false))
  function resetTranscript(){
    previews.reset()
    $('questionTray').replaceChildren()
    review()
    gesture=null
    browse(false)
    $('sessionIntro').hidden=true
    for(const element of [rail,dock,alertTray,savedDraft,requestStatus])element.replaceChildren()
    $('content').onscroll=null
    currentHistory?.confirming?.close()
    agentPanel.update()
    currentHistory=null
    replies.reset()
  }
  const replies=setupReplies({$,el,button,icon,agents,notice,draftKey,storage,operationId,updateSend,state,target,
    resume:()=>{if(currentHistory?.deferred)paintConversation(currentHistory)}})
  const {currentReference,clearReference,queueReferences}=replies
  function showReference(){
    updateSend()
    savedDraft.replaceChildren()
    if(target().session&&swaps.has(draftKey()))savedDraft.append(tool('Restore draft','history',()=>swapDraft(swaps.get(draftKey()))))
    replies.show()
  }

  // Transfer pages share a host cursor. Coalesce revisions while paging and
  // reject late replies even when the reader returns to the same session.
  async function syncHistory(view){
    if(view.loading)return view.loading
    view.loading=(async()=>{
      do{
        const requested=view.summary.revision
        const parts=[]
        let offset=0,more
        const base=view.delta?.revision||0
        do{
          const r=await call({History:{base,offset,child_deltas:true}})
          if(currentHistory!==view)return
          const part=bytes(r.History[0])
          parts.push(part)
          offset+=part.length
          more=r.History[1]
          if(offset>128*1024*1024||(!part.length&&more))throw new Error('Invalid history transfer.')
        }while(more)
        const delta=JSON.parse(await new Blob(parts).text(),preserveInteger)
        if(currentHistory!==view)return
        if(delta.prefix){
          if(!view.delta||delta.prefix>view.delta.rows.length)throw new Error('History changed. Reload this session.')
          delta.rows=view.delta.rows.slice(0,delta.prefix).concat(delta.rows)
        }
        // Child metadata can change independently of the transcript items.
        // Reuse only the exact child history named by the current host delta.
        for(const id of delta.activity.reused_items||[]){
          const old=view.delta?.activity.children,children=delta.activity.children
          if(!old||!Object.hasOwn(old,id)||!Object.hasOwn(children,id)||children[id][0].length)
            throw new Error('Child history changed. Reload this session.')
          children[id][0]=old[id][0]
        }
        view.delta=delta
        header.history(delta,agentPanel.update(delta))
        syncCards(view.summary)
        if(JSON.stringify(delta.revision)===JSON.stringify(view.summary.revision))view.resolved=view.summary
        if(view.rewind&&delta.activity.edited>view.rewind.edited&&!delta.rows.some(row=>row?.id===view.rewind.id)){
          swapDraft(view.rewind.draft)
          view.rewind=null
        }else if(view.rewind&&delta.activity.attempts>view.rewind.attempts&&view.summary.error)view.rewind=null
        paintConversation(view)
        if(JSON.stringify(requested)===JSON.stringify(view.summary.revision))break
      }while(currentHistory===view&&JSON.stringify(view.delta.revision)!==JSON.stringify(view.summary.revision))
    })()
    try{await view.loading}finally{view.loading=null}
  }
  async function syncArtifacts(view,revision){
    const publications=(await artifacts.load()).filter(row=>row.anchor)
    if(currentHistory!==view||revision!==view.publications)return
    view.links=new Map()
    if(publications.length)await anchorArtifacts(view,publications,revision)
    if(currentHistory===view&&revision===view.publications)paintConversation(view)
  }
  async function anchorArtifacts(view,publications,revision){
    const encoder=new TextEncoder()
    const links=new Map()
    const ids=(view.delta?.rows||view.summary.items).filter(row=>row?.id).map(row=>row.id)
    for(let i=0;i<ids.length;i+=128){
      if(currentHistory!==view||revision!==view.publications)return
      await Promise.all(ids.slice(i,i+128).map(async id=>{
        const hash=await crypto.subtle.digest('SHA-256',encoder.encode(id))
        const anchor=btoa(String.fromCharCode(...new Uint8Array(hash))).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'')
        const rows=publications.filter(row=>row.anchor===anchor)
        if(rows.length)links.set(id,rows.map(row=>{
          if(!row.screenshot)return ()=>tool(row.title,'gallery',()=>openArtifact(row))
          // Reuse a visible card during streaming repaints so an in-flight
          // capture keeps polling and a loaded screenshot keeps its height.
          let visible
          return ()=>{
            const previous=visible?.deref()
            if(previous?.isConnected&&!previous.dataset.offline)return previous
            const card=previews.publication(row,openArtifact)
            visible=new WeakRef(card)
            return card
          }
        }))
      }))
    }
    if(revision===view.publications)view.links=links
  }
  function conversation(c){
    if(!currentHistory){
      currentHistory={paint:transcript($('feed'),$('content'),rail,displayRow,itemText),
        questions:questionTrail({form:questionForm,receipt:questionReceipt,call,agents,target,text:itemText})}
      showReference()
    }
    const view=currentHistory
    view.summary=c
    if(!view.delta)paintConversation(view)
    if(state().parity&&c.revision){
      syncHistory(view).then(()=>{
        if(currentHistory!==view||!state().artifact_support)return
        const revision=JSON.stringify(state().artifact_revision)
        if(view.publications!==revision){
          view.publications=revision
          return syncArtifacts(view,revision).catch(error=>{
              if(currentHistory===view&&revision===view.publications){
                view.publications=null
                notice(error.message)
              }
            })
        }
      }).catch(error=>{
        if(currentHistory===view){
          view.delta=null
          review()
          header.activity(agentPanel.update())
          paintConversation(view)
          notice(error.message)
        }
      })
    }
  }
  // New questions need not advance the transcript revision.
  function syncCards(c){
    const view=currentHistory
    if(!view)return
    review(view.delta)
    const status=agents()&&(c.question||c.requests?.questions?.length)?'Waiting for your answers…':''
    if(requestStatus.textContent!==status)requestStatus.textContent=status
    view.summary=c
    const stamp=JSON.stringify([c.provider,c.question,c.requests?.questions,c.requests?.acknowledgements,c.epoch,target().turn,agents()])
    if(view.questionsStamp!==stamp){
      view.questionsStamp=stamp
      paintConversation(view)
    }
  }
  function connections(tools){
    // Remote grants expose provider reports, not host credentials or settings.
    const host=state().computer
    show('Connections',null,'chat')
    const panel=el('section',null,'reportedTools')
    panel.append(el('strong','Reported by '+(state().conversation.provider.toLowerCase()==='claude'?'Claude Code':'Codex')+' on '+host))
    for(const [name,auth] of tools){
      const row=el('div')
      row.append(el('span',name),el('small',auth?'Sign-in required':'Unavailable'))
      panel.append(row)
    }
    panel.append(el('p','Open Connections in Grove on '+host+' to check access or sign in. Reconnect the conversation after the agent finishes.'))
    $('pane').append(panel)
  }
  function paintConversation(view){
    const c=view.summary
    const selection=getSelection()
    view.deferred=!!view.confirming||(!selection.isCollapsed&&$('feed').contains(selection.anchorNode))
    const delta=view.delta
    const data=delta?{...c,items:delta.rows,periods:delta.periods.map(p=>[p.start_item,p.end_item,p.duration_ms])}:c
    const paged=state().parity&&c.revision
    const loading=paged&&JSON.stringify(delta?.revision)!==JSON.stringify(c.revision)
    const questionAnchors=view.questions(c,data.items,loading,paged?c.question_anchor:null)
    if(view.deferred)return
    const pending=Array.from(awaiting().values()).filter(item=>item.destination===key()&&item.bubble).map(item=>item.bubble)
    const busy=['Working','Waiting'].includes(c.status)||c.status==='Starting'&&c.provider?.toLowerCase()!=='claude'
    const requested=c.question||c.approval||['approvals','questions','forms'].some(k=>c.requests?.[k]?.length)
    $('sessionIntro').hidden=!!(busy||requested||loading||pending.length||data.items.length)
    const plan=checklist(data.items)
    const stamp=JSON.stringify([plan,c.status])
    if(view.plan!==stamp){
      view.plan=stamp
      sessionPane.progress(plan)
      const focus=dock.contains(document.activeElement)?document.activeElement:null
      dock.replaceChildren()
      if(plan?.plan.length&&agents()){
        const owner=key(),disclosure=disclosures.get(owner)||{}
        disclosures.set(owner,disclosure)
        const list=tasks(plan,c.status,index=>{
          sessionPane.revealConversation()
          view.jumpTask?.(index)
        },disclosure)
        dock.append(list)
        if(focus){
          const next=Array.from(list.querySelectorAll('summary,button')).find(el=>el.dataset.task===focus.dataset.task)
          ;(next||list.firstChild).focus({preventScroll:true})
        }
      }
    }
    alertTray.replaceChildren()
    const warning=delta?.activity.notice
    if(c.error||warning){
      alertTray.setAttribute('role',warning?.[0]===0?'status':'alert')
      alertTray.append(icon('status-warning'),el('span',warning?.[1]||c.error))
      if(agents()&&c.status?.toLowerCase()==='disconnected')alertTray.append(tool('Reconnect','refresh',()=>mutate({Session:'Reconnect'})))
    }
    view.paint(data,{pending,previews,artifacts:view.links,plan:artifacts.plan,browse,connections,questionAnchors,
      onNavigate:jump=>view.jumpTask=jump,edit:(bar,row)=>messageActions(view,bar,row)})
  }
  async function loadHistory(){
    const view=currentHistory
    if(!view)return
    if(!view.delta)await syncHistory(view)
    if(currentHistory!==view)return
    const all=view.delta.rows
    function page(end){
      show('History',()=>page(end))
      if(end>150)$('pane').append(button('Earlier',()=>page(end-150)))
      const feed=el('div')
      $('pane').append(feed)
      readOnlyTranscript(feed)(all.slice(Math.max(0,end-150),end),state().conversation?.provider)
      if(end<all.length)$('pane').append(button('Later',()=>page(Math.min(all.length,end+150))))
    }
    page(all.length)
  }

  // An accepted rewind request is not a completed rewind. Only restore the
  // captured prompt once the host reports an edit and removes its source ID.
  const swaps=new Map()
  function swapDraft(replacement){
    const old={text:$('draft').value,reference:currentReference(),files:attachmentTray.current()}
    if(old.text||old.reference||old.files.length)swaps.set(draftKey(),old)
    else swaps.delete(draftKey())
    replies.replace(replacement.reference)
    $('draft').value=replacement.text
    attachmentTray.replace(replacement.files)
    showReference()
    $('draft').focus()
  }
  function messageDraft(row){
    const files=[]
    for(const item of row.content||[]){
      const image=item?.type==='image'&&item.url?.match(/^data:(image\/(png|jpeg|webp|gif));base64,(.+)$/i)
      if(image)files.push({file:new File([bytes(image[3])],'image.'+image[2],{type:image[1]}),label:'Image '+(files.length+1)})
    }
    return {...splitReference(itemText(row)),files}
  }
  function messageActions(view,bar,row){
    if(!agents()||!row.id||!view.delta||view.summary!==view.resolved||view.rewind)return
    const restore=row.type==='userMessage'
    if(target().turn&&(restore||!view.delta.periods.some(period=>period.end_item!=null&&
       view.delta.rows.slice(period.start_item,period.end_item).includes(row))))return
    const checkpoint=restore&&view.delta.activity.editable.find(([id])=>id===row.id)
    if(checkpoint){
      const edit=tool('','edit',()=>confirmRewind(view,row,checkpoint[1],edit))
      edit.setAttribute('aria-label','Edit message')
      edit.title='Edit'
      bar.append(edit)
    }
    const fork=tool('','git-branch',async()=>{
      if(view!==currentHistory||!confirm('Fork a new session from this message?'))return
      const draft=restore&&messageDraft(row)
      const result=await mutate({Session:{Fork:{id:row.id,restore}}})
      if(draft&&result.Started&&target().session===result.Started[1])swapDraft(draft)
    })
    fork.setAttribute('aria-label','Fork from this message')
    fork.title='Fork from this message'
    bar.append(fork)
  }
  function confirmRewind(view,row,files,trigger){
    if(view!==currentHistory||!view.delta||view.summary!==view.resolved||view.rewind)return
    const original=view.delta
    const dialog=el('dialog',null,'edit-message')
    const cancel=tool('Cancel','close',()=>dialog.close())
    const submit=async restore=>{
      if(currentHistory!==view||view.delta!==original||!view.delta||view.summary!==view.resolved||view.rewind){
        dialog.close()
        throw Error('Conversation changed. Select Edit again.')
      }
      const draft=messageDraft(row)
      view.rewind={id:row.id,draft,edited:original.activity.edited,attempts:original.activity.attempts}
      dialog.close()
      try{await mutate({Session:{Rewind:{id:row.id,files:restore}}})}
      catch(error){
        view.rewind=null
        if(currentHistory===view)paintConversation(view)
        throw error
      }
    }
    const restore=tool('Restore files','history',()=>submit(true))
    restore.disabled=!files
    const actions=el('div',null,'actions')
    actions.append(cancel,tool('Keep files','edit',()=>submit(false)),restore)
    dialog.setAttribute('aria-label','Edit message')
    dialog.append(el('strong','Edit message?'),el('p','Rewind this conversation and return the message to the composer. Later messages will be removed.'))
    if(!files)dialog.append(el('small','No file checkpoint is available for this message.'))
    dialog.append(actions)
    view.confirming=dialog
    $('center').append(dialog)
    dialog.onclose=()=>{
      dialog.remove()
      view.confirming=null
      if(view===currentHistory){
        if(view.deferred||view.rewind)paintConversation(view)
        if(trigger.isConnected)trigger.focus({preventScroll:true})
      }
    }
    dialog.showModal()
    const anchor=trigger.getBoundingClientRect(),pane=$('center').getBoundingClientRect()
    dialog.style.left=Math.max(pane.left+8,anchor.right-dialog.offsetWidth)+'px'
    dialog.style.top=Math.max(pane.top+8,anchor.bottom+dialog.offsetHeight+12<pane.bottom?anchor.bottom+4:anchor.top-dialog.offsetHeight-4)+'px'
  }
  return {syncCards,skills:()=>currentHistory?.delta?.activity?.skills||[],conversation,loadHistory,queueReferences,currentReference,clearReference,showReference,withReference,resetTranscript}
}
