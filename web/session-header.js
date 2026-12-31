// Workspace and checkout names are display data. Keep the host paths on the
// request target, including on clients with a different path separator.
const folder=path=>path.replace(/[\\/]+$/,'').split(/[\\/]/).pop()

export function sessionLocation(state,[id,,checkout,project]){
  if(!project)return null
  const card=state.session_cards[id]
  const name=p=>state.project_details?.[p]?.[0]||folder(p)
  const primary=card?.project||name(project)
  const projects=new Set([primary]),trees=[],branches=[],seen=new Set()
  for(const path of new Set([checkout,...state.session_roots?.[id]||[]])){
    const normalized=path?.replace(/[\\/]+$/,'')
    if(!normalized||seen.has(normalized))continue
    seen.add(normalized)
    const repo=path===checkout?project:state.projects.find(p=>state.checkouts[p]?.some(([root])=>root===path))
    if(repo&&repo!==project)projects.add(name(repo))
    trees.push(path===repo?'Main checkout':folder(path))
    branches.push(state.checkouts[repo]?.find(([root])=>root===path)?.[1]||'')
  }
  const names=[...projects]
  const same=trees.every(tree=>tree===trees[0])
  const count=trees.length+' worktrees'
  const label=trees.length<=1||same&&names.length===2&&trees.length===2?trees[0]:
    trees.length===2&&!same?trees.join(' + '):count
  const shared=branches[0]&&branches.every(branch=>branch===branches[0])?branches[0]:null
  const short=names.length===1?primary:primary+' + '+(names.length-1)
  return {identity:card?.identity||state.project_details?.[project]?.[1],
    name:names.length<=2?names.join(' + '):short,short,label,count,
    pair:trees.length===2&&!same,multiple:trees.length>1&&label!==trees[0],description:names.join(' + ')+' / '+trees.join(', '),
    cardProject:names.length<=3?names.join(' + '):short,
    cardTree:trees.length>1?(same?trees[0]:shared||count):card?.branch||folder(checkout)}
}

export function setupHeader({$,el,icon,projectIcon,statusLine,agents,ready,call,key,target,notice}){
  const edit=$('titleEditor'),input=$('titleInput'),title=$('sessionTitle')
  const location=$('sessionLocation')
  let owner,editing,stamp,canRegenerate=false,locationInfo,historyRevision
  function fitLocation(){
    const info=locationInfo
    if(!info||!location.clientWidth)return
    const project=location.querySelector('.locationProject span'),tree=location.querySelector('.locationTree span')
    const width=$('sessionCanvas').clientWidth
    project.textContent=width<331?info.short:info.name
    if(info.pair){
      tree.textContent=info.label
      if(width<331||width<446&&!$('toggleCheckout').hidden||project.scrollWidth+tree.scrollWidth>184)tree.textContent=info.count
    }
  }
  new ResizeObserver(fitLocation).observe($('sessionCanvas'))
  document.fonts.ready.then(fitLocation)
  function close(restore=false){
    editing=null
    edit.hidden=true
    input.value=''
    $('titleLine').hidden=$('statusLine').hidden=false
    if(restore)title.focus({preventScroll:true})
  }
  const normalize=()=>input.value.trim().replace(/\s+/g,' ')
  function validate(){
    const text=normalize()
    const invalid=!text||Array.from(text).length>80||/[\x00-\x1f\x7f]/.test(text)
    input.setCustomValidity(invalid?'Enter a title of 1–80 characters.':'')
    input.readOnly=!!editing?.pending
    $('saveTitle').disabled=invalid||input.readOnly||!ready()
    $('regenerateTitle').disabled=!canRegenerate||input.readOnly||!ready()
  }
  function open(){
    if(!ready()||title.hidden||!agents()||owner!==key())return
    editing={owner}
    input.value=title.firstChild.textContent
    edit.hidden=false
    $('titleLine').hidden=$('statusLine').hidden=true
    validate()
    input.focus({preventScroll:true})
    input.select()
  }
  async function submit(command){
    const current=editing
    if(!current||current.pending||!ready()||!agents()||current.owner!==key())return
    current.pending=true
    validate()
    try{
      await call({Session:command},true,{...target()})
      if(editing===current)close(true)
    }catch(error){
      if(editing!==current)return
      current.pending=false
      validate()
      notice(error.message)
      input.focus()
    }
  }
  edit.onsubmit=event=>{
    event.preventDefault()
    if(!$('saveTitle').disabled)submit({Rename:normalize()})
  }
  edit.onkeydown=event=>{
    if(event.key==='Escape'&&!event.isComposing){event.preventDefault();close(true)}
  }
  input.oninput=validate
  title.onclick=open
  $('cancelTitle').onclick=()=>close(true)
  $('regenerateTitle').onclick=()=>submit('RegenerateTitle')

  let foreground,running=0
  function paintStatus(){
    const label=foreground==='Interrupted'&&running&&agents()
      ?foreground+' · '+running+(running===1?' agent':' agents')+' working':foreground
    $('sessionStatus').replaceChildren(statusLine({status:foreground,label}))
    $('sessionStatus').setAttribute('aria-label',label||'Idle')
    if(!agents())$('sessionStatus').append(el('span','Shared session','sharedLabel'))
  }
  function activity(count){
    if(running===count)return
    running=count
    if(foreground==='Interrupted')paintStatus()
  }
  function render(s){
    const row=s.sessions.find(([id])=>id===target().session)
    const card=s.session_cards[target().session]
    const editable=!!(row&&s.conversation&&s.parity&&agents())
    if(owner!==key()||!editable)close()
    owner=key()
    $('place').hidden=!row
    $('sessionCanvas').classList.toggle('home',!row)
    $('sessionCanvas').classList.toggle('terminal',!!s.terminal)
    if(!row){stamp=locationInfo=null;return}
    title.disabled=!ready()
    if(!s.parity||!s.conversation||historyRevision!==JSON.stringify(s.conversation.revision))
      canRegenerate=!!s.conversation?.items.some(item=>item?.type==='userMessage')
    if(editing)validate()
    const info=sessionLocation(s,row)
    const label=(card?.title||row[1]).trim().replace(/\s+/g,' ')
    const agent=card?.agent?.toLowerCase()||'terminal'
    const status=card?.status||s.conversation?.status
    const next=JSON.stringify([owner,s.computer,info||row[2],agent,label,status,editable])
    if(stamp===next)return
    stamp=next
    $('providerMark').replaceChildren(icon(agent))
    $('staticTitle').textContent=label
    title.replaceChildren(el('span',label),icon('edit'))
    title.title='Edit session title · '+label
    title.setAttribute('aria-label','Edit session title, '+label)
    title.hidden=!editable
    $('staticTitle').hidden=editable
    foreground=status
    paintStatus()
    $('sessionIntro').lastElementChild.textContent=[info?.name,info?.cardTree].filter(Boolean).join(' · ')
    locationInfo=info
    location.replaceChildren()
    location.hidden=!s.computer&&!info
    location.setAttribute('aria-label',[s.computer,info?.description||row[2]].filter(Boolean).join(' · '))
    if(s.computer){
      const computer=el('span',null,'locationComputer')
      computer.append(icon('laptop'),el('span',s.computer))
      location.append(computer)
      if(info)location.append(el('span',null,'locationDot'))
    }
    if(info){
      const project=el('span',null,'locationProject')
      project.append(projectIcon(info.identity),el('span',info.name))
      location.append(project)
      if(info.label){
        const tree=el('span',null,'locationTree')
        tree.append(icon(info.multiple?'across-worktrees':'git-branch'),el('span',info.label))
        location.append(el('span','/'),tree)
        fitLocation()
      }
    }
  }
  return {render,open,offline(){
    title.disabled=true
    if(editing)validate()
  },activity,history(delta,count){
    activity(count)
    // InspectDelta omits the recent items. Use the full page set for the
    // current session, including the first prompt of a long conversation.
    historyRevision=JSON.stringify(delta.revision)
    canRegenerate=delta.rows.some(item=>item?.type==='userMessage')
    if(editing)validate()
  },reset(){
    close()
    $('place').hidden=true
    $('sessionActions').hidden=true
    running=0
    foreground=owner=stamp=locationInfo=historyRevision=null
  }}
}
