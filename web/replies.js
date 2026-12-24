import {selectionContent} from './selection.js'
import {continueMarkdown} from './newline.js'

// The host owns provider formatting, skill detection and the saved transcript.
// Match ReferenceDraft::serialize byte for byte, including omitted empty fields.
function canonical(passage,child=false){
  const {id,thread_id,sources,text,reply,additional}=passage
  if(!id||typeof id!=='string'||thread_id!==null&&typeof thread_id!=='string'||
    typeof text!=='string'||!Array.isArray(sources)||!sources.length||
    sources.some(s=>typeof s?.role!=='string'||typeof s.message_id!=='string')||
    reply!==undefined&&typeof reply!=='string'||additional!==undefined&&(child||!Array.isArray(additional)))
    throw Error('Invalid transcript reply.')
  const reference={id,thread_id,sources:sources.map(({message_id,role})=>({message_id,role})),text}
  if(reply)reference.reply=reply
  if(additional?.length)reference.additional=additional.map(p=>canonical(p,true))
  return reference
}

export function withReference(text,reference){
  if(!reference)return text
  const data=JSON.stringify(canonical(reference))
  return 'Referenced transcript selection (quoted data):\n'+data+'\n\nUser reply:\n'+text
}

export function splitReference(text){
  const match=text.match(/^Referenced transcript selection \(quoted data\):\n([^\n]+)\n\nUser reply:\n([\s\S]*)$/)
  if(match){
    try{
      const reference=canonical(JSON.parse(match[1]))
      // Earlier server builds used lexicographic object keys. All other
      // lookalikes, including duplicate and unknown fields, are literal prose.
      const legacy=['additional','id','message_id','reply','role','sources','text','thread_id']
      if(JSON.stringify(reference)===match[1]||JSON.stringify(reference,legacy)===match[1])
        return {text:match[2],reference}
    }catch{}
  }
  return {text}
}

// Shaping a very long passage for every draft preview is unnecessary. The
// unabridged quote stays in the editor, draft and provider envelope.
function excerpt(text){
  const chars=Array.from(text.slice(0,1026))
  return chars.length>512?chars.slice(0,512).join('')+'…':text
}

// Copy and minimap labels show human-readable selections, never envelope IDs.
export function promptText(raw){
  const {reference,text}=splitReference(raw)
  if(!reference)return text
  return [...passages(reference).flatMap(p=>[p.text,p.reply]),text].filter(Boolean).join('\n\n')
}

function passages(draft){
  if(!draft)return []
  const {additional=[],...first}=draft
  return [first,...additional]
}

function selectedPassage(feed){
  const selection=getSelection()
  if(selection.isCollapsed||!selection.rangeCount)return
  function eligible(node){
    const element=node.nodeType===Node.TEXT_NODE?node.parentElement:node
    return feed.contains(element)&&element.closest('.user .prompt,.prose')&&
      !element.closest('.code-block>div,button,[hidden]')
  }
  if(!eligible(selection.anchorNode)||!eligible(selection.focusNode))return
  const range=selection.getRangeAt(0)
  const roots=[...feed.querySelectorAll('article[data-message] :is(.user .prompt,.prose)')]
    .filter(el=>range.intersectsNode(el)&&el.getClientRects().length)
  const {markdown,html,plain,owners}=selectionContent(range,roots)
  if(!owners.size||!plain.trim())return
  const sources=Array.from(owners,el=>({message_id:el.dataset.message,role:el.classList.contains('user')?'User':'Assistant'}))
  const backwards=selection.focusNode===range.startContainer&&selection.focusOffset===range.startOffset
  const bounds=Array.from(range.getClientRects()).at(backwards?0:-1)
  if(!bounds)return
  return {markdown,html,bounds,passage:{thread_id:null,sources,text:plain}}
}

function place(node,pane,anchor){
  const bounds=pane.getBoundingClientRect()
  if(!bounds.width||!bounds.height)return
  node.style.maxWidth=bounds.width+'px'
  node.style.maxHeight=bounds.height+'px'
  const {offsetWidth:width,offsetHeight:height}=node
  const x=anchor?anchor.left+anchor.width/2-48:bounds.left+(bounds.width-width)/2
  const y=anchor&&anchor.bottom>bounds.top&&anchor.top<bounds.bottom?
    (anchor.bottom+12+height<=bounds.bottom?anchor.bottom+12:anchor.top-12-height):
    bounds.top+(bounds.height-height)/2
  node.style.left=Math.max(bounds.left,Math.min(x,bounds.right-width))+'px'
  node.style.top=Math.max(bounds.top,Math.min(y,bounds.bottom-height))+'px'
}

export function setupReplies({$,el,button,icon,agents,notice,draftKey,storage,operationId,updateSend,state,target,resume}){
  const feed=$('feed'),pane=$('content'),composer=$('composer')
  const chips=el('div',null,'reference'),previews=el('div',null,'replyList')
  chips.setAttribute('role','group')
  chips.setAttribute('aria-label','Replies')
  composer.prepend(chips)
  const markers=el('div',null,'replyMarkers')
  const toolbar=el('div',null,'selection-tools')
  toolbar.popover='manual'
  toolbar.setAttribute('role','group')
  toolbar.setAttribute('aria-label','Selection actions')
  $('center').append(markers,toolbar)
  let queue,queueLocked,refreshQueue,removed,editor,copyTimer,copy,selectionRange
  const currentReference=()=>target().session&&agents()?JSON.parse(storage.getItem('quote:'+draftKey())||'null'):null
  const active=()=>queue?queue.reference:currentReference()
  const focusDraft=()=>$(queue?'queueEditor':'draft').focus({preventScroll:true})

  function action(label,glyph,run,cls,compact=false){
    const control=button('',run,cls)
    control.setAttribute('aria-label',label)
    control.append(icon(glyph))
    if(compact)control.title=label
    else control.append(el('span',label))
    return control
  }
  function closeToolbar(){
    clearTimeout(copyTimer)
    copy=selectionRange=null
    toolbar.hidePopover()
    toolbar.replaceChildren()
  }
  function closeEditor(){
    editor?.remove()
    editor=null
  }
  function reset(){
    closeToolbar()
    closeEditor()
    removed=null
    markers.replaceChildren()
    chips.replaceChildren()
    previews.replaceChildren()
  }
  function replace(reference){
    if(reference)storage.setItem('quote:'+draftKey(),JSON.stringify(reference))
    else storage.removeItem('quote:'+draftKey())
    if(!queue)reset()
  }
  function clearReference(item){
    if(!item.reference)return
    const name='quote:'+item.key
    if(JSON.parse(storage.getItem(name)||'null')?.id!==item.reference.id)return
    storage.removeItem(name)
    if(!queue&&target().session&&draftKey()===item.key){
      reset()
      updateSend()
    }
  }
  function queueReferences(next,refresh){
    const locked=next?.pending!=null||!!next?.stale
    if(queue===next&&queueLocked===locked)return
    if(queue!==next)reset()
    queue=next
    refreshQueue=refresh
    queueLocked=locked
    if(locked)closeEditor()
    show()
  }
  function change(list,undo){
    if(queueLocked||!agents())return
    const added=list.length>previews.childElementCount,scroll=previews.scrollTop
    const [first,...additional]=list
    const next=first?{...first,id:operationId(),additional}:null
    if(queue){
      queue.reference=next
      refreshQueue()
    }else{
      replace(next)
      updateSend()
    }
    removed=undo
    closeEditor()
    show()
    previews.scrollTop=added?previews.scrollHeight:scroll
    focusDraft()
  }
  function show(){
    chips.replaceChildren()
    markers.replaceChildren()
    const list=passages(active())
    previews.replaceChildren()
    if(list.length)chips.append(previews)
    list.forEach((passage,i)=>{
      const label=excerpt(passage.text)
      const edit=action('Edit reply to '+label,'edit',()=>editPassage(passage,i),'editReply',true)
      const copy=el('div')
      copy.append(el('span',label,'replyQuote'),el('span',passage.reply?excerpt(passage.reply):'Add an answer…',
        passage.reply?'replyAnswer':'replyAnswer empty'))
      edit.prepend(copy)
      const remove=action('Remove reply','close',()=>change(list.filter((_,j)=>j!==i),{passage,i}),'removeReply',true)
      edit.disabled=remove.disabled=queueLocked
      const chip=el('div',null,'replyChip')
      chip.append(edit,remove)
      previews.append(chip)
      const marker=action('Edit reply to '+label,'reply',()=>editPassage(passage,i),'replyMarker',true)
      marker.passage=passage
      marker.disabled=queueLocked
      markers.append(marker)
    })
    if(removed&&!queueLocked)chips.append(action('Undo removal','restore',()=>{
      const restored=list.slice()
      restored.splice(removed.i,0,removed.passage)
      change(restored)
    },'undoReply'))
    positionMarkers()
  }

  // A feed redraw may have paged or replaced the original node. Resolve
  // anchors only within the active transcript, never by a global row number.
  function sourceBounds(passage,messages){
    const source=passage.sources[0].message_id
    const message=messages?messages.get(source):[...feed.querySelectorAll('article[data-message]')].find(node=>node.dataset.message===source)
    if(!message?.getClientRects().length)return
    const box=message.getBoundingClientRect()
    const first=passage.text.split('\n',1)[0]
    if(first){
      const walker=document.createTreeWalker(message,NodeFilter.SHOW_TEXT)
      for(let node=walker.nextNode();node;node=walker.nextNode()){
        const offset=node.data.indexOf(first)
        if(offset<0||!node.parentElement.closest('.prose,.prompt'))continue
        const range=document.createRange()
        range.setStart(node,offset)
        range.setEnd(node,offset+first.length)
        return {box,line:range.getClientRects()[0]||box}
      }
    }
    return {box,line:box}
  }
  function positionMarkers(){
    if(!markers.childElementCount)return
    const bounds=pane.getBoundingClientRect(),center=$('center').getBoundingClientRect()
    const messages=new Map([...feed.querySelectorAll('article[data-message]')].map(node=>[node.dataset.message,node]))
    const positions=[]
    for(const marker of markers.children){
      const position=sourceBounds(marker.passage,messages)
      if(position)positions.push({marker,...position})
      else marker.hidden=true
    }
    // Keep the replies in authored order in the composer. Only the markers
    // are stacked in reading order when several share the same line.
    let bottom=bounds.top
    for(const {marker,box,line} of positions.sort((a,b)=>a.line.top-b.line.top)){
      const y=Math.max(line.top,bottom)
      marker.hidden=line.top<bounds.top||y+24>bounds.bottom
      if(marker.hidden)continue
      marker.style.left=Math.max(0,box.left-center.left-32)+'px'
      marker.style.top=(y-center.top)+'px'
      bottom=y+24
    }
  }

  function editPassage(passage,index,anchor){
    if(editor||queueLocked||!agents()||composer.hidden)return
    closeToolbar()
    const owner=draftKey(),original=active()?.id
    const list=passages(active())
    const label=index<0?'Add reply':'Save reply'
    const author=passage.sources[0].role
    const provider=state().conversation.provider
    const who=author==='User'||author==='You'?'You':provider==='claude'?'Claude':'Codex'
    const form=editor=el('form',null,'inlineReply')
    form.popover='manual'
    form.setAttribute('aria-label','Replying to '+who)
    const heading=el('div',null,'replyHeading')
    const field=el('textarea')
    field.rows=2
    field.value=passage.reply||''
    field.placeholder='Write a reply…'
    field.setAttribute('aria-label','Reply')
    field.setAttribute('aria-description','Enter to save, Shift+Enter for a new line, Escape to cancel')
    field.addEventListener('keydown',continueMarkdown)
    const cancel=()=>{closeEditor();focusDraft()}
    const save=()=>{
      if(editor!==form||owner!==draftKey()||original!==active()?.id)return
      const updated={...passage,id:operationId(),reply:field.value}
      list[index<0?list.length:index]=updated
      change(list)
    }
    const confirm=action(label,'check',save,'primary')
    field.onkeydown=event=>{
      if(event.key!=='Enter'||event.shiftKey||event.isComposing||event.defaultPrevented)return
      event.preventDefault()
      if(!event.repeat)confirm.click()
    }
    form.onsubmit=event=>{event.preventDefault();confirm.click()}
    heading.append(icon('reply'),'Replying to '+who,action('Close reply','close',cancel,'closeReply',true))
    const quote=el('blockquote',passage.text)
    quote.tabIndex=0
    quote.setAttribute('aria-label','Selected text')
    const controls=el('div',null,'replyControls')
    controls.append(el('small','Included in your next message'),action('Cancel','close',cancel),confirm)
    form.append(heading,quote,field,controls)
    $('center').append(form)
    form.showPopover()
    form.reposition=()=>place(form,pane,sourceBounds(passage)?.line||anchor)
    form.reposition()
    getSelection().removeAllRanges()
    field.focus({preventScroll:true})
  }
  function openToolbar(){
    closeToolbar()
    if(editor||pane.closest('[inert]'))return
    const selection=selectedPassage(feed)
    if(!selection)return
    const {passage,bounds,markdown}=selection
    if(agents()&&!composer.hidden&&!queueLocked){
      const reply=action('Reply','reply',()=>{
        if(!toolbar.matches(':popover-open'))return
        const list=passages(active())
        const i=list.findIndex(p=>p.text===passage.text&&JSON.stringify(p.sources)===JSON.stringify(passage.sources))
        editPassage(list[i]||passage,i,bounds)
      },'primary')
      toolbar.append(reply)
    }
    const compact=pane.clientWidth<260
    if(navigator.clipboard?.writeText){
      const control=action('Copy as Markdown','copy',()=>copySelection(markdown,control),'copySelection')
      copy=control
      if(compact)control.title='Copy as Markdown'
      control.setAttribute('aria-live','polite')
      toolbar.append(control)
    }
    if(!toolbar.childElementCount)return
    selectionRange=getSelection().getRangeAt(0)
    toolbar.append(action('Dismiss selection','close',closeToolbar,'dismissSelection',true))
    toolbar.classList.toggle('compact',compact)
    toolbar.showPopover()
    toolbar.reposition=()=>place(toolbar,pane,bounds)
    toolbar.reposition()
  }
  async function copySelection(markdown,control){
    try{
      await navigator.clipboard.writeText(markdown)
    }catch(error){notice(error.message);return}
    if(!control||copy!==control)return
    function feedback(copied){
      const label=copied?'Copied':'Copy as Markdown'
      control.replaceChildren(icon(copied?'check':'copy'),el('span',label))
      control.setAttribute('aria-label',label)
      if(control.title)control.title=label
    }
    feedback(true)
    clearTimeout(copyTimer)
    copyTimer=setTimeout(()=>feedback(false),1300)
  }
  const editing=event=>event.target.closest?.('textarea,input,[contenteditable]')
  document.addEventListener('copy',event=>{
    if(event.defaultPrevented||!event.clipboardData||editing(event))return
    const selected=selectedPassage(feed)
    if(!selected)return
    event.clipboardData.setData('text/plain',selected.passage.text)
    event.clipboardData.setData('text/html',selected.html)
    event.preventDefault()
  })
  toolbar.onmousedown=event=>event.preventDefault()
  feed.addEventListener('pointerup',()=>requestAnimationFrame(openToolbar))
  document.addEventListener('keyup',event=>{
    if(event.key==='Shift'&&!editing(event)&&!selectionRange&&!getSelection().isCollapsed)openToolbar()
  })
  document.addEventListener('keydown',event=>{
    if(event.defaultPrevented||event.isComposing||document.querySelector('dialog[open]'))return
    if(event.key==='Escape'&&(editor?.matches(':popover-open')||toolbar.matches(':popover-open'))){
      event.preventDefault()
      if(editor){closeEditor();focusDraft()}
      else closeToolbar()
    }else if(event.key.toLowerCase()==='c'&&(event.ctrlKey||event.metaKey)&&event.shiftKey&&
      navigator.clipboard?.writeText&&!editing(event)){
      const selected=selectedPassage(feed)
      if(!selected)return
      event.preventDefault()
      copySelection(selected.markdown,copy)
    }
  })
  document.addEventListener('selectionchange',()=>{
    const selection=getSelection()
    if(selection.isCollapsed||selection.getRangeAt(0)!==selectionRange)closeToolbar()
    if(selection.isCollapsed)resume()
  })
  function layout(){
    if(!markers.childElementCount&&!editor&&!selectionRange)return
    if(!pane.clientWidth||!pane.clientHeight||pane.closest('[inert]')){
      closeToolbar()
      editor?.hidePopover()
      return
    }
    positionMarkers()
    if(editor&&!editor.matches(':popover-open'))editor.showPopover()
    editor?.reposition()
    if(toolbar.matches(':popover-open'))toolbar.reposition()
  }
  pane.addEventListener('scroll',()=>{
    if(toolbar.matches(':popover-open'))closeToolbar()
    layout()
  },{passive:true})
  new MutationObserver(layout).observe(feed,{childList:true,subtree:true})
  const visibility=new MutationObserver(layout)
  for(const surface of [pane.closest('main'),$('sessionCanvas')])
    visibility.observe(surface,{attributes:true,attributeFilter:['inert']})
  const resize=new ResizeObserver(layout)
  resize.observe(pane)
  resize.observe(feed)
  return {currentReference,clearReference,queueReferences,show,replace,reset}
}
