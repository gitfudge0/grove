import {setupModelPicker} from './model-picker.js'
// Catalog fields and accepted settings mirror remote/catalog.rs. The server
// revalidates every selection against the target's current capabilities.
const $ = id => document.getElementById(id)
const label = value => value === 'xhigh' ? 'Extra high' : value[0].toUpperCase()+value.slice(1)
const defaults = () => ({effort:null,access:null,speed:null,reset:false,reset_access:false})
const accessChoices = {
  'read-only':['eye','Read only','Inspect without edits'],
  'workspace-write':['edit','Workspace access','Edit in this worktree'],
  'full-access':['lock-open','Full access','No sandbox or approval prompts'],
  default:['lock','Ask for permission','Provider rules apply'],
  manual:['lock','Ask for permission','Provider rules apply'],
  auto:['lock','Automatic permissions','Provider evaluates tool risk'],
  acceptEdits:['edit','Accept edits','Ask before other tools'],
  plan:['eye','Plan mode','Explore before implementing'],
  dontAsk:['lock','Deny unapproved tools','Deny tools that require permission'],
  bypassPermissions:['lock-open','Bypass approval checks','Provider restrictions still apply'],
  configured:['reset','Restore configured defaults','Use the provider’s configured access rules']
}
function configuredAccess(c) {
  const mode = {dangerFullAccess:'No sandbox',readOnly:'Read only',workspaceWrite:'Workspace access',externalSandbox:'External sandbox'}[c.sandbox]
  const approvals = {never:'never ask','on-request':'ask on request','on-failure':'ask on failure',untrusted:'ask for untrusted commands'}[c.approval]
  return mode ? mode+' · '+(approvals||'configured approvals') : 'Configured access'
}

function position(popup,trigger,right=false) {
  const rect=trigger.getBoundingClientRect()
  if (!rect.width) return popup.hidePopover()
  const viewport=window.visualViewport
  const top=viewport?.offsetTop||0
  const above=rect.top-top
  const below=top+(viewport?.height||innerHeight)-rect.bottom
  const up=above>=below || above>=popup.scrollHeight+16
  popup.style.maxHeight=Math.max(0,(up?above:below)-16)+'px'
  const left=right?rect.right-popup.offsetWidth:rect.left
  popup.style.left=Math.max(8,Math.min(left,innerWidth-popup.offsetWidth-8))+'px'
  popup.style.top=(up?rect.top-popup.offsetHeight-8:rect.bottom+8)+'px'
}

function bindPopup(id) {
  const trigger=$(id), popup=trigger.popoverTargetElement
  const place=()=>position(popup,trigger,id==='addContext')
  const observer=new ResizeObserver(place)
  trigger.setAttribute('aria-expanded','false')
  popup.ontoggle=()=>{
    const open=popup.matches(':popover-open')
    trigger.setAttribute('aria-expanded',String(open))
    if(open){
      place()
      observer.observe(popup)
      observer.observe(trigger)
      window.addEventListener('resize',place)
      window.visualViewport?.addEventListener('resize',place)
      popup.querySelector('[aria-pressed=true],button:not(:disabled,[hidden])')?.focus({preventScroll:true})
    } else {
      observer.disconnect()
      window.removeEventListener('resize',place)
      window.visualViewport?.removeEventListener('resize',place)
    }
  }
  popup.onkeydown=e=>{
    if(e.target.closest('.picker-popup')!==popup || e.target.matches('input,select'))return
    if(e.key==='Escape'){
      e.preventDefault()
      popup.hidePopover()
      trigger.focus()
    }else if(popup.classList.contains('choiceMenu')&&['ArrowUp','ArrowDown'].includes(e.key)){
      e.preventDefault()
      const rows=[...popup.querySelectorAll('button:not(:disabled,[hidden])')]
      rows[(rows.indexOf(e.target)+(e.key==='ArrowUp'?-1:1)+rows.length)%rows.length]?.focus()
    }
  }
}

export function setupComposer({icon,el,button,catalogs,call,key,full,notice,skills,interrupt,hasProject}) {
  for(const id of ['currentModel','access','addContext'])bindPopup(id)
  const draft=$('draft')
  let catalog={}, home={}, inSession=false, owner='', stamp='', efforts=[], loading=false
  let provider='', settings=defaults(), model=null, launchSpeed=null
  function update({model:next=null,...changes}) {
    if(inSession){
      const destination=owner
      call({Configure:{model:next,settings:{...defaults(),...changes}}},true)
        .catch(error=>{if(owner===destination){notice(error.message);paint()}})
      return
    }
    if(changes.reset || changes.reset_access){
      model=null
      settings.effort=null
      if(changes.reset_access)settings.access=null
    } else {
      if(next){model=next;settings.effort=null}
      Object.assign(settings,changes)
    }
    paint()
  }
  const paintModels=setupModelPicker({
    icon,el,button,catalogs,notice,place:position,
    state:()=>({owner,session:inSession,provider,model:model||catalog.model||catalog.resolved_model,catalog}),
    refreshSession:()=>call('RefreshModels',true),
    refreshed(value){
      if(value&&catalog!==value&&!inSession)setCatalog(value)
    },
    choose(agent,id){
      if(!inSession&&provider!==agent){
        const select=$('provider')
        const option=Array.from(select.options).find(o=>o.value.toLowerCase()===agent)
        if(!option)return
        select.value=option.value
        select.dispatchEvent(new Event('change',{bubbles:true}))
      }
      if(agent===provider)update({model:id})
    }
  })
  function setCatalog(value){
    home=catalog=value||{}
    loading=value===null
    stamp=JSON.stringify([owner,provider,home,full()])
    paint()
  }
  $('resetModel').onclick=()=>update({reset:true})
  $('effortLabel').onclick=()=>$('model-picker')?.click()
  function preview() {
    const range=$('effort')
    const value=efforts[range.value]
    if(!value)return
    $('effortLabel').textContent=label(value)
    range.setAttribute('aria-valuetext',label(value))
    $('effortTrack').style.setProperty('--fill',(range.value/Math.max(1,range.max))*100+'%')
  }
  $('effort').oninput=preview
  $('effort').onchange=()=>{if(efforts.length>1)update({effort:efforts[$('effort').value]})}
  function paint(){
    const c=catalog,claude=provider==='claude'
    const name=model||c.model||c.resolved_model
    const rows=(c.models||[]).filter(m=>m.model)
    const active=name&&rows.find(m=>[m.model,m.id,m.resolvedModel].includes(name))
    const selected=active?.displayName||name||'Configured model'
    const effort=settings.effort||(model?active?.defaultReasoningEffort:c.effort||c.resolved_effort)
    const speed=settings.speed||(inSession?c.speed:'standard')
    const caption=el('span',selected)
    caption.append(el('span',' · '+(effort?label(effort):'Default effort'),'effort'))
    const summary=caption.textContent+' · '+(speed?label(speed):'Inherited speed')
    const fast=speed==='fast'
    $('currentModel').replaceChildren(icon(provider),caption,...(fast?[icon('lightning')]:[]),icon('chev-down'))
    $('fastIndicator').replaceChildren(...(fast?[icon('lightning')]:[]))
    $('currentModel').setAttribute('aria-label','Choose model, reasoning effort and speed, '+summary)
    $('model-picker').replaceChildren(el('span',selected),icon('chev-down'))
    $('model-picker').setAttribute('aria-label','Model, '+selected)
    paintModels()
    efforts=(active?.supportedReasoningEfforts||[]).map(e=>e.reasoningEffort).filter(Boolean)
    $('effortTrack').hidden=!efforts.length
    $('effortLabel').textContent='Effort unavailable'
    $('effortDots').replaceChildren(...efforts.map(()=>el('i')))
    $('effort').max=Math.max(0,efforts.length-1)
    $('effort').disabled=efforts.length<2
    $('effort').value=Math.max(0,efforts.indexOf(effort||active?.defaultReasoningEffort))
    preview()
    const tiers=[...(active?.additionalSpeedTiers||[]),...(active?.serviceTiers||[]).map(t=>t.id)]
    const speeds=claude?['standard','fast']:['standard','fast','ultrafast']
    const available=s=>s==='standard'||(claude?active?.supportsFastMode===true:tiers.includes(s)||s==='fast'&&tiers.includes('priority'))
    launchSpeed=available(speed)?speed:'standard'
    $('speed').replaceChildren(...speeds.map(s=>{
      const control=button(label(s),()=>update({speed:s}))
      control.setAttribute('aria-pressed',s===speed)
      control.disabled=!available(s)
      control.setAttribute('aria-describedby','speedNotes')
      return control
    }))
    const notes=[]
    if(!speed)notes.push('Using this conversation’s inherited provider speed. Choose a speed to override it.')
    notes.push(claude?'Fast uses paid usage credits. Account and organization eligibility apply.':
      speed==='ultrafast'?'Ultrafast uses 8× included usage or 6× purchased credits. API pricing varies.':
      'Fast uses 2.5× included usage or 2× purchased credits. API pricing varies.')
    for(const s of speeds)if(!available(s))notes.push(label(s)+' unavailable for this model or account.')
    if(speed&&!available(speed))notes.push('Standard requested for the next turn. '+label(speed)+' preference retained.')
    if(claude&&speed==='fast'&&['off','cooldown'].includes(c.reported_speed)){
      const reason=c.speed_disabled_reason?.replaceAll('_',' ')
      notes.push('Claude last reported Fast '+c.reported_speed+(reason?' ('+reason+')':'')+'. Fast preference retained.')
    }
    $('speedNotes').textContent=notes.join(' ')
    const mode=settings.access||c.access||c.resolved_access
    const [glyph,title]=accessChoices[mode]||['lock','Configured access']
    const accessLabel=!claude&&!settings.access&&!c.access?configuredAccess(c):
      mode==='bypassPermissions'?'Bypass permissions':title
    const fixed=inSession&&c.yolo_access===true
    $('yoloAccess').hidden=!fixed
    $('access').hidden=fixed
    $('access').setAttribute('aria-label','Choose access level, '+accessLabel)
    $('access').replaceChildren(icon(glyph),el('span',accessLabel),...(full()?[icon('chev-down')]:[]))
    $('referenceFile').hidden=!full()||!hasProject()
    $('access').disabled=fixed||!full()||loading
    if($('access').disabled&&$('accessMenu').matches(':popover-open'))$('accessMenu').hidePopover()
    const modes=claude?['default','manual','auto','acceptEdits','plan','dontAsk','bypassPermissions']
      .filter(mode=>c.permission_modes?.includes(mode)):['read-only','workspace-write','full-access']
    modes.push('configured')
    $('accessMenu').replaceChildren(...modes.filter(v=>Object.hasOwn(accessChoices,v)).map(v=>{
      const [glyph,title,description]=accessChoices[v]
      const row=button('',()=>{
        $('accessMenu').hidePopover()
        $('access').focus()
        update(v==='configured'?{reset_access:true}:{access:v})
      })
      const text=el('span',title)
      text.append(el('small',description))
      row.append(icon(glyph),text)
      row.setAttribute('aria-pressed',v===mode)
      if(v===mode)row.append(icon('check'))
      return row
    }))
    const files=full()&&hasProject()?' @tag files/folders,':''
    draft.placeholder='Ask anything,'+files+(claude?' or / for skills and commands':' $use skills, or / for commands')
  }
  function completions(prefix){
    const commands=['model','effort']
    if(full()&&$('yoloAccess').hidden)commands.push('access')
    if(inSession)commands.push('stop','compact','queue','clear','rename','context','reconnect')
    const result=prefix==='/'?commands.map(name=>['/'+name,'command']):[]
    if(inSession&&full()&&hasProject())for(const name of ['describe-changes','review'])result.push([prefix+name,'diff'])
    if(inSession&&(prefix==='$'||provider==='claude')){
      for(const {name,enabled} of skills()){
        if(typeof name!=='string'||!name||enabled===false||commands.includes(name)||['review','describe-changes'].includes(name))continue
        result.push([(provider==='claude'?'/':'$')+name,'lightning'])
      }
    }
    return result
  }
  let runningCommand=false
  const refs=references({draft,call,icon,el,button,notice,full,hasProject,completions})
  $('addFiles').onclick=()=>{$('contextMenu').hidePopover();$('attachments').click()}
  for(const id of ['referenceFile','addSkill','addCommand'])$(id).onclick=()=>{
    $('contextMenu').hidePopover()
    draft.focus()
    const prefix=id==='referenceFile'?'@':id==='addSkill'&&provider!=='claude'?'$':'/'
    const gap=/\S$/.test(draft.value.slice(0,draft.selectionStart))?' ':''
    draft.setRangeText(gap+prefix,draft.selectionStart,draft.selectionEnd,'end')
    draft.dispatchEvent(new Event('input'))
  }
  return {
    async command(text,t,conversation){
      const match=text.trim().match(/^([/$])([a-z-]+)(?:\s+(.+))?$/)
      if(!match)return false
      const [,prefix,name,arg]=match
      const destination=key()
      const clear=()=>{
        if(destination!==key()||draft.value!==text)return
        draft.value=''
        draft.dispatchEvent(new Event('input'))
      }
      if(!arg&&prefix==='/'&&['model','effort','access'].includes(name)){
        const trigger=$(name==='access'?'access':'currentModel')
        if(trigger.disabled)throw Error('This setting is unavailable.')
        clear()
        trigger.click()
        return true
      }
      if(!t.session)return false
      let action
      if(name==='review'||name==='describe-changes'){
        if(!hasProject())throw Error('Select a project for checkout changes.')
        if(!full())throw Error('Full access is required for checkout changes.')
        if(!confirm('Send the captured changes to the provider?'))return true
        action={Session:{Changes:text.trim()}}
      }else if(prefix==='/'&&(!arg||name==='rename')){
        switch(name){
          case 'stop':action='Stop';break
          case 'compact':action={Session:'Compact'};break
          case 'context':action={Session:'RefreshContext'};break
          case 'reconnect':action={Session:'Reconnect'};break
          case 'rename':action={Session:arg?{Rename:arg}:'RegenerateTitle'};break
          case 'queue':
            if(!conversation?.queue?.resume)throw Error('No paused queue to resume.')
            action={Queue:[conversation.queue.revision,'Resume']};break
          case 'clear':
            if(!confirm('Clear this conversation?'))return true
            action={Session:'Clear'};break
        }
      }
      if(!action)return false
      if(runningCommand)return true
      runningCommand=true
      try{
        if(action==='Stop')await interrupt()
        else await call(action,true,t)
        clear()
      }finally{runningCommand=false}
      return true
    },
    render(conversation,session,preferred=null){
      const next=key()
      inSession=!!session
      const agent=(conversation?.provider||$('provider').value).toLowerCase()
      const source=inSession?conversation?.catalog:home
      const fingerprint=JSON.stringify([next,agent,source,full()])
      if(stamp!==fingerprint){
        if(owner!==next||agent!==provider){
          model=preferred;settings=defaults();refs.close()
          if(!inSession)home={}
        }
        owner=next;stamp=fingerprint;provider=agent
        catalog=(inSession?source:home)||{}
        loading=false
        paint()
      }
      const usage=conversation?.context
      const meter=$('context')
      meter.hidden=!usage?.window
      if(usage?.window){
        const percent=Math.min(100,Math.round(100*usage.used/usage.window))
        meter.textContent=percent+'%'
        meter.style.setProperty('--used',percent+'%')
        meter.classList.toggle('warning',percent>=80)
        meter.setAttribute('aria-valuenow',percent)
        meter.setAttribute('aria-valuetext',usage.used+' / '+usage.window+' tokens')
      }
    },
    setCatalog,
    start(){
      const request={...settings}
      if(catalog.models)request.speed=launchSpeed
      return {model,settings:request}
    },
    close(){
      refs.close()
      for(const node of document.querySelectorAll('#composer :popover-open'))node.hidePopover()
    }
  }
}

function references({draft,call,icon,el,button,notice,full,hasProject,completions}){
  const list=$('references')
  let timer,version=0
  function close(){
    clearTimeout(timer)
    ++version
    list.hidePopover()
    list.replaceChildren()
    draft.removeAttribute('aria-activedescendant')
  }
  function highlight(row){
    list.querySelector('[aria-selected=true]')?.setAttribute('aria-selected','false')
    row.setAttribute('aria-selected','true')
    draft.setAttribute('aria-activedescendant',row.id)
    row.scrollIntoView({block:'nearest'})
  }
  draft.addEventListener('input',()=>{
    close()
    const end=draft.selectionStart
    const match=draft.value.slice(0,end).match(/(?:^|\s)([@$/])([^\s@]*)$/)
    if(!match||draft.selectionEnd!==end||document.activeElement!==draft)return
    const [,prefix,query]=match
    if(prefix==='@'&&(!full()||!hasProject()))return
    const request=version
    timer=setTimeout(async()=>{
      try{
        let choices
        if(prefix==='@'){
          const {Suggestions:[source,paths]}=await call({Suggest:query})
          if(source!==query)return
          choices=paths.map(path=>['@'+path,path.endsWith('/')?'folder':'file'])
        }else{
          const needle=query.toLowerCase()
          choices=completions(prefix).filter(([name])=>name.toLowerCase().includes(needle)).slice(0,8)
        }
        if(version!==request||draft.selectionStart!==end||!choices.length)return
        list.setAttribute('aria-label',prefix==='@'?'Files and folders':prefix==='$'?'Skills':'Commands')
        for(const [value,glyph] of choices){
          const row=button('',()=>{
            draft.setRangeText(value+' ',end-query.length-1,end,'end')
            draft.dispatchEvent(new Event('input'))
          })
          row.append(icon(glyph),el('span',value))
          row.id='reference-'+list.childElementCount
          row.setAttribute('role','option')
          row.tabIndex=-1
          row.onmousedown=e=>e.preventDefault()
          list.append(row)
        }
        list.showPopover()
        position(list,$('composer'))
        highlight(list.firstElementChild)
      }catch(error){if(request===version)notice(error.message)}
    },prefix==='@'?150:0)
  })
  // Touch focus changes precede click. Preserve the input while a choice is tapped.
  list.addEventListener('pointerdown',e=>{if(e.target.closest('button'))e.preventDefault()})
  draft.addEventListener('blur',close)
  draft.addEventListener('keydown',e=>{
    if(e.isComposing||!list.matches(':popover-open'))return
    if(e.key==='Enter'&&e.shiftKey){close();return}
    const active=list.querySelector('[aria-selected=true]')
    if(e.key==='ArrowDown')highlight(active.nextElementSibling||list.firstElementChild)
    else if(e.key==='ArrowUp')highlight(active.previousElementSibling||list.lastElementChild)
    else if(e.key==='Enter'||e.key==='Tab')active.click()
    else if(e.key==='Escape'||e.key==='ArrowLeft'||e.key==='ArrowRight'||e.key==='Home'||e.key==='End'){
      close()
      if(e.key!=='Escape')return
    }else return
    e.preventDefault()
    e.stopImmediatePropagation()
  },true)
  return {close}
}

// Like the native conversation view, bind the confirmation and in-flight
// interruption to a specific session and turn, never to the current tab alone.
export function setupInterrupt({available,send,safely}){
  const hint=$('stopHint'),stop=$('stop'),center=$('center')
  let turn,armedUntil=0,timer,blocked=false,pending,lastError
  function paint(){
    const stopping=!!pending&&pending===turn
    stop.disabled=!turn||stopping
    hint.hidden=!stopping&&!armedUntil
    hint.textContent=stopping?'Stopping agent…':armedUntil?'Press Esc again to stop the agent':''
  }
  function clear(){
    clearTimeout(timer)
    armedUntil=0
    paint()
  }
  function sync(id,c){
    if(turn!==id||c?.error&&c.error!==lastError){
      pending=null
      turn=id
      clear()
    }
    lastError=c?.error
    blocked=!!(c?.error||c?.approval||c?.question||['questions','approvals','forms'].some(k=>c?.requests?.[k]?.length))
    if(blocked&&armedUntil)clear()
    paint()
  }
  async function interrupt(){
    if(!turn)throw Error('No active turn to stop.')
    if(pending||!available())return
    const id=turn
    pending=id
    clear()
    try{await send()}
    catch(error){
      if(pending===id){pending=null;paint()}
      throw error
    }
  }
  stop.onclick=safely(interrupt)
  const disarm=()=>{if(armedUntil)clear()}
  window.addEventListener('blur',disarm)
  document.addEventListener('focusin',disarm)
  document.addEventListener('focusout',disarm)
  document.addEventListener('pointerdown',disarm,true)
  document.addEventListener('beforetoggle',disarm,true)
  document.addEventListener('input',disarm,true)
  document.addEventListener('compositionstart',disarm,true)
  document.addEventListener('visibilitychange',disarm)
  document.addEventListener('keydown',event=>{
    if(event.key!=='Escape'||event.altKey||event.ctrlKey||event.metaKey||event.shiftKey||
       event.defaultPrevented||event.isComposing||!turn||blocked||pending||!available()||
       (!center.contains(event.target)&&event.target!==document.body)||
       event.target.closest('input,textarea:not(#draft),select,[contenteditable]')||
       document.querySelector('dialog[open],:popover-open,#rail.open,.editing-queue')||
       !getSelection().isCollapsed||$('draft').selectionStart!==$('draft').selectionEnd){
      disarm()
      return
    }
    event.preventDefault()
    if(event.repeat)return
    if(armedUntil>performance.now())stop.click()
    else{
      clearTimeout(timer)
      armedUntil=performance.now()+3000
      timer=setTimeout(clear,3000)
      paint()
    }
  })
  return {sync,interrupt,disarm}
}
