// Mirror session_pane::Frame and Navigation. Keep each page mounted while a
// conversation is open. A tool can return to the last page without replacing it.
const destinations=[
  ['session','Session','list'],['changes','Changes','git-branch'],
  ['artifacts','Artifacts','gallery'],['files','Files','folder'],['chat','Side chat','message-circle']
]
const tool=id=>id==='chat'||id==='files'
const initialWidth=336,minWidth=280,maxWidth=440

export function setupSessionPane({$,el,icon,agents,full,storage,key,target,agentPanel,views}){
  const body=$('body'),panel=$('checkoutPanel'),rail=$('paneRail'),canvas=$('sessionCanvas')
  const divider=$('paneResize'),restore=$('toggleCheckout'),back=$('paneBack'),hide=$('paneHide')
  const header=$('headerTasks'),meter=$('headerMeter'),step=$('currentStep')
  const sessions=new Map(),pages=new Map()
  const landscape=matchMedia('(max-width:819px) and (max-height:480px)')
  let available=[],snapshot,entry,owner,visible,single=false,opened=false,applied
  let width,limit,grab,progressStamp,plan,scrollTarget
  let preferred=Number(storage.getItem('grove:paneWidth'))||initialWidth
  let hidden=storage.getItem('grove:paneHidden')==='true'
  const split=(value)=>Math.max(minWidth,Math.min(limit,Math.round(value)))
  const focus=control=>control?.focus({preventScroll:true})
  const selected=()=>pages.get(entry?.selected)
  function resize(preference){
    preferred=split(preference)
    storage.setItem('grove:paneWidth',String(preferred))
    measure()
  }
  function measure(){
    if(!body.clientWidth)return
    const wasSingle=single
    // Use the same fractional width as the session-body container query.
    single=body.getBoundingClientRect().width<620||landscape.matches
    limit=Math.max(minWidth,Math.min(maxWidth,body.clientWidth-330))
    width=split(preferred)
    panel.style.setProperty('--pane-width',width+'px')
    divider.setAttribute('aria-valuemax',limit)
    divider.setAttribute('aria-valuenow',width)
    if(single!==wasSingle){
      opened=false
      const focused=panel.contains(document.activeElement)||restore===document.activeElement
      paint()
      if(focused)focus(visible?hide:restore)
    }
  }
  new ResizeObserver(measure).observe(body)
  landscape.addEventListener('change',measure)
  divider.onpointerdown=event=>{
    if(event.button||single)return
    divider.setPointerCapture(event.pointerId)
    grab=width+event.clientX
    panel.classList.add('resizing')
  }
  divider.onpointermove=event=>{
    if(divider.hasPointerCapture(event.pointerId))resize(grab-event.clientX)
  }
  divider.onlostpointercapture=()=>panel.classList.remove('resizing')
  divider.ondblclick=()=>resize(initialWidth)
  divider.onkeydown=event=>{
    if(event.altKey||event.metaKey||event.ctrlKey)return
    const by=event.shiftKey?32:16
    const size={ArrowLeft:width+by,ArrowRight:width-by,Home:minWidth,End:limit,Enter:initialWidth}[event.key]
    if(typeof size!=='number')return
    event.preventDefault()
    resize(size)
  }
  function remember(){
    if(!visible)return
    const page=selected()?.page
    if(page?.getClientRects().length&&!scrollTarget)entry.scroll[entry.selected]=page.scrollTop
  }
  function scroll(){
    if(!scrollTarget)return
    const {page,top}=scrollTarget
    page.scrollTop=top
    if(page.clientHeight&&page.scrollTop>=top-1)scrollTarget=null
  }
  // Tasks, files and saved outputs can arrive later than the first Inspect.
  new MutationObserver(scroll).observe($('panePages'),{childList:true,subtree:true})
  for(const event of ['wheel','touchstart','pointerdown','keydown']){
    $('panePages').addEventListener(event,()=>scrollTarget=null,{passive:true})
  }
  function show(open){
    if(single)opened=open
    else{
      hidden=!open
      storage.setItem('grove:paneHidden',String(hidden))
    }
    paint()
    focus(open?(single?back:hide):restore)
  }
  const revealConversation=()=>{if(single&&visible)show(false)}
  function goBack(){
    if(tool(entry.selected)){
      choose(entry.page)
      focus(back)
    }else show(false)
  }
  back.onclick=goBack
  hide.onclick=()=>show(false)
  restore.onclick=()=>show(true)
  function choose(id){
    if(!available.includes(id))return
    if(entry.selected!==id){
      remember()
      entry.selected=id
      if(!tool(id))entry.page=id
    }
    if(!visible)show(true)
    else paint()
  }
  header.onclick=()=>{
    choose('session')
    if(visible){
      selected().page.scrollTop=0
      focus($('sessionTasks').querySelector('summary')||selected().page)
    }
  }
  function navigate(event){
    const index=available.indexOf(entry.selected)
    const offset={ArrowUp:-1,ArrowLeft:-1,ArrowDown:1,ArrowRight:1}[event.key]
    const next=event.key==='Home'?0:event.key==='End'?available.length-1:
      (index+offset+available.length)%available.length
    if(!Number.isInteger(next))return
    event.preventDefault()
    choose(available[next])
    selected().tab.focus()
    selected().tab.scrollIntoView({block:'nearest'})
  }
  document.addEventListener('keydown',event=>{
    if(!visible||event.key!=='Escape'||event.defaultPrevented||event.isComposing||
      event.ctrlKey||event.metaKey||event.altKey||event.shiftKey||body.hidden||
      document.querySelector('dialog[open],:popover-open,#rail.open')||!$('titleEditor').hidden)return
    if(single){event.preventDefault();goBack()}
    else if(tool(entry.selected)&&panel.contains(event.target)){
      event.preventDefault()
      choose(entry.page)
      focus(selected().tab)
    }
  })
  for(const [id,label,glyph] of destinations){
    const tab=el('button'),page=$(id+'Page')
    tab.id=id+'Tab'
    tab.dataset.page=id
    tab.title=label
    tab.setAttribute('role','tab')
    tab.setAttribute('aria-label',label)
    tab.setAttribute('aria-controls',page.id)
    tab.append(icon(glyph))
    tab.onclick=()=>choose(id)
    tab.onkeydown=navigate
    page.setAttribute('role','tabpanel')
    page.setAttribute('aria-labelledby',tab.id)
    page.tabIndex=0
    rail.append(tab)
    pages.set(id,{tab,page,label,glyph})
  }
  agentPanel.mount($('sessionPage'))
  function drawProgress(){
    const tasks=plan?.plan
    const [done,total]=tasks?[tasks.filter(task=>task.status==='completed').length,tasks.length]:
      snapshot?.session_cards[target().session]?.tasks||[0,0]
    const active=tasks?.find(task=>task.active)?.step
    const current=entry?.selected==='session'
    const name=selected()?.label||''
    const stamp=JSON.stringify([visible,current,name,done,total,active,available.includes('session')])
    if(progressStamp===stamp)return
    progressStamp=stamp
    const count=done+'/'+total,label=done+' of '+total+' tasks complete'
    const supported=total>0&&available.includes('session')
    const countInToggle=supported&&current&&!visible
    const text='Show '+name+(countInToggle?', '+label:'')
    restore.setAttribute('aria-label',text)
    restore.title=text
    restore.replaceChildren(icon('panel-right'))
    if(countInToggle)restore.append(el('span',count,'count'))
    header.hidden=!supported||current
    header.replaceChildren(icon('list'),count)
    header.setAttribute('aria-label','Show Session, '+label)
    header.title='Show task list'
    step.textContent=supported?active||'':''
    meter.hidden=!supported||!visible||!current
    meter.replaceChildren()
    if(!supported)return
    meter.classList.toggle('complete',done===total)
    meter.setAttribute('aria-label',label)
    meter.setAttribute('role','img')
    if(total<=10){
      for(let i=0;i<total;i++)meter.append(el('span',null,i<done?'done':i===done&&active?'active':''))
    }else{
      const track=el('span',null,'track'),fill=el('span',null,'done')
      fill.style.width=(100*done/total)+'%'
      track.append(fill)
      meter.append(track)
    }
  }
  function paint(){
    const next=!!(entry&&available.length&&(single?opened:!hidden))
    if(!next)remember()
    const changed=applied!==(next?entry.selected:null)
    if(changed&&applied==='session')agentPanel.close()
    if(changed&&applied)views.get(applied)?.leave?.()
    visible=next
    applied=visible?entry.selected:null
    panel.hidden=!available.length
    panel.inert=!visible
    panel.classList.toggle('closed',!visible)
    panel.classList.toggle('single',single)
    canvas.inert=single&&visible
    canvas.classList.toggle('covered',canvas.inert)
    restore.hidden=visible||!available.length
    restore.setAttribute('aria-expanded',String(visible))
    back.hidden=!single
    hide.hidden=divider.hidden=single
    rail.hidden=available.length<2
    for(const [id,{tab,page}] of pages){
      const active=entry?.selected===id
      tab.hidden=!available.includes(id)
      tab.tabIndex=active?0:-1
      tab.setAttribute('aria-selected',String(active))
      page.hidden=!active
    }
    if(changed){
      const current=selected()
      $('paneHeading').replaceChildren()
      if(visible){
        $('paneHeading').append(icon(current.glyph),current.label)
        back.setAttribute('aria-label',tool(entry.selected)?'Back to '+pages.get(entry.page).label:
          target().session?'Back to conversation':'Back to Home')
      }
      scrollTarget=visible?{page:current.page,top:entry.scroll[entry.selected]||0}:null
    }
    drawProgress()
    if(visible)views.get(entry.selected)?.sync?.(snapshot)
    if(changed)scroll()
  }
  function reset(clear=false){
    remember()
    if(clear)sessions.clear()
    for(const view of views.values())view.reset?.(clear)
    owner=entry=snapshot=plan=scrollTarget=null
    opened=visible=false
    available=[]
    paint()
  }
  function sync(state){
    const canDevelop=full()&&target().project&&target().checkout&&!state.terminal
    const conversation=state.conversation
    const allowed={session:conversation&&agents(),changes:canDevelop,
      artifacts:conversation&&state.artifact_support,files:canDevelop&&state.parity,chat:conversation&&agents()&&state.side_chat}
    const id=key()
    if(owner!==id){
      if(owner)reset()
      owner=id
      entry=sessions.get(owner)||{scroll:{}}
      sessions.set(owner,entry)
      measure()
    }
    snapshot=state
    available=Array.from(pages.keys()).filter(id=>allowed[id])
    if(!available.includes(entry.page))entry.page=available[0]
    if(!available.includes(entry.selected))entry.selected=entry.page
    paint()
  }
  function returnFromTool(){
    if(visible)remember()
    entry.selected=entry.page
    paint()
    focus(visible?selected().tab:restore)
  }
  return {sync,reset,choose,revealConversation,returnFromTool,progress(row){plan=row;drawProgress()}}
}
