import {sessionLocation} from './session-header.js'
import {sections} from './session-placement.js'

const nameOf=grant=>grant.state?.workspace||'Workspace '+grant.workspace
const needs=status=>sections[0][1].includes(status)
// Read receipts belong to this tab. An Inspect preview must never acknowledge a result.
const seen=new Map()
const sessionKey=(peer,state,id)=>JSON.stringify([peer,state.generation,id])
export function markSessionSeen(peer,state){
  const id=state.selected
  const completion=state.switcher_updates?.[id]?.completion
  if(id&&completion)seen.set(sessionKey(peer,state,id),JSON.stringify(completion))
}
function unread({peer,state},id){
  const completion=state.switcher_updates?.[id]?.completion
  return completion?seen.get(sessionKey(peer,state,id))!==JSON.stringify(completion):
    state.session_cards[id]?.status==='Review · unread'
}
const groupNames=['Needs you','Unread updates','Working','For review','Ready']
const group=({card:{status},fresh})=>needs(status)?0:fresh?1:sections[1][1].includes(status)?3:
  sections[2][1].includes(status)||status==='Running'?2:4

// Each preview uses a read-only Inspect on its own approved socket. It never
// changes the active subscription, selected session or composer destination.
export function workspaceSwitcher({button,el,icon,statusLine,projectIcon,handle,socket,blank,current,open,create,add}){
  const $=id=>document.getElementById(id)
  const dialog=$('switcher'),query=$('switchQuery'),list=$('switchResults'),trigger=$('workspaceButton')
  const filters=[...$('switchFilters').querySelectorAll('button')]
  const direct=$('switchDirect')
  const modifier=/Mac|iPad|iPhone/.test(navigator.platform)?'⌘':'Ctrl'
  const previews=new Set()
  let grants=[],preview,active,origin,version=0,filter=0,history=[],lastQuery=''
  const browsing=()=>query.value.startsWith('@')
  const scope=()=>grants.find(g=>g.peer===preview)
  const destination=()=>grants.find(g=>g.peer===active?.dataset.owner)||scope()
  function highlight(row){
    active?.setAttribute('aria-selected','false')
    active=row
    if(row){
      row.setAttribute('aria-selected','true')
      query.setAttribute('aria-activedescendant',row.id)
      row.scrollIntoView({block:'nearest'})
    }else query.removeAttribute('aria-activedescendant')
    const target=destination()
    direct.hidden=!target
    if(target){
      direct.replaceChildren(icon('arrow-right'),el('span','Open '+nameOf(target)),el('kbd',modifier+' Enter'))
      direct.setAttribute('aria-label','Open workspace '+nameOf(target))
    }
    const enter=$('switchEnter')
    enter.hidden=!row
    enter.replaceChildren(el('kbd','Enter'),row?.dataset.peer?'Preview':'Open session')
    const escape=query.value&&query.value!=='@'?'Clear':preview||filter||history.length||browsing()?'Back':'Close'
    $('switchEscape').replaceChildren(el('kbd','Esc'),escape)
  }
  function refresh(preferred){
    query.focus({preventScroll:true})
    render(preferred)
  }
  function navigate(peer,text){
    history.push({preview,text:query.value,selected:active?.id})
    preview=peer
    query.value=text
    refresh()
    if(!text)list.querySelector('.newSession')?.focus()
  }
  function back(){
    if(query.value&&query.value!=='@')query.value=browsing()?'@':''
    else if(history.length){
      const old=history.pop()
      preview=old.preview
      query.value=old.text
      return refresh(old.selected)
    }else if(browsing())query.value=''
    else if(preview)preview=null
    else if(filter)filter=0
    else return dialog.close()
    refresh()
  }
  function changeFilter(i){
    filter=i
    refresh()
  }
  filters.forEach((b,i)=>b.onclick=()=>changeFilter(i))
  $('switchScope').onclick=()=>{
    if(!browsing())return navigate(preview,'@')
    query.value='@'
    back()
  }
  function option(id,peer,run){
    const row=button('',run)
    row.id=id
    row.dataset.owner=peer
    row.tabIndex=-1
    row.role='option'
    row.setAttribute('aria-selected','false')
    return row
  }
  function workspaceRow(grant){
    const {peer,state,access}=grant
    const row=option('workspace-'+peer,peer,()=>navigate(peer,''))
    row.dataset.peer=peer
    const label=el('span',null,'switchLabel')
    const count=state?.sessions.length
    const attention=state?.sessions.filter(([id])=>needs(state.session_cards[id]?.status)).length
    const updates=state?.sessions.filter(([id])=>unread(grant,id)).length
    const sessions=state?count+(count===1?' session':' sessions'):grant.failed?'Could not load sessions':'Loading…'
    const permission=({Development:'Full access',Agents:'Agents',View:'View only'})[access]
    const here=peer===current().peer
    if(here)row.setAttribute('aria-current','true')
    const details=el('small',null,'switchSummary')
    details.append(el('span',sessions))
    function append(glyph,text){
      const item=el('span')
      item.append(icon(glyph),text)
      details.append(item)
    }
    if(attention)append('status-attention',attention+(attention===1?' needs you':' need you'))
    if(updates)append('status-dot',updates+' unread')
    if(here)append('check','Current')
    details.append(el('span',permission))
    label.append(el('span',nameOf(grant)),details)
    row.append(icon('folder'),label,el('span','Preview'),icon('arrow-right'))
    return row
  }
  function sessionRow({grant,tuple,info,title,card,detail,fresh},term){
    const {peer,state}=grant,[id,,checkout,project]=tuple
    const row=option('session-'+peer+'-'+id,peer,
      ()=>open(peer,{...blank(),generation:state.generation,session:id,project,checkout}))
    function field(value,cls){
      const node=el('span',value,cls)
      const pos=term?value.toLowerCase().indexOf(term):-1
      if(pos>=0)node.replaceChildren(value.slice(0,pos),el('mark',value.slice(pos,pos+term.length)),value.slice(pos+term.length))
      return node
    }
    const meta=el('span',null,'switchMeta')
    if(!preview)meta.append(icon('workspaces'),field(nameOf(grant)))
    if(info)meta.append(projectIcon(info.identity),field(info.cardProject),icon(info.multiple?'across-worktrees':'git-branch'),field(info.cardTree))
    else meta.append(icon('home'),field('No project'))
    meta.append(icon(card.agent?.toLowerCase()||'terminal'))
    row.className='switchSession'
    if(card.status==='Needs you')row.classList.add('attention')
    row.setAttribute('aria-label',[title,card.agent,nameOf(grant),info?.description,card.status,fresh&&'Unread',detail].filter(Boolean).join(' · '))
    const status=statusLine({status:card.status})
    if(fresh){
      const text=card.status==='Plan ready'?'Unread · Plan ready':'Unread'
      status.replaceChildren(icon('status-dot'),el('span',text))
    }
    const footer=el('span',null,'switchState')
    footer.append(status)
    if(detail)footer.append(field(detail,'switchMessage'))
    row.append(meta,field(title,'switchTitle'),footer)
    return row
  }
  function render(preferred){
    lastQuery=query.value
    const browse=browsing(),selected=scope()
    const term=query.value.slice(+browse).trim().toLowerCase()
    const terms=term.split(/\s+/)
    const matches=text=>terms.every(part=>text.toLowerCase().includes(part))
    const exact=!browse&&!preview&&term&&grants.find(g=>nameOf(g).toLowerCase()===term)
    const workspaceRows=[],sessions=[]
    for(const grant of grants){
      const {peer,state}=grant,name=nameOf(grant)
      if(exact&&grant!==exact)continue
      if((browse||(!preview&&term&&!filter))&&matches(name))workspaceRows.push(workspaceRow(grant))
      if(browse||(preview&&preview!==peer))continue
      for(const tuple of state?.sessions||[]){
        const [id,label,checkout,project]=tuple
        const card=state.session_cards[id]||{}
        const title=card.title||label
        const info=sessionLocation(state,tuple)
        const detail=state.switcher_updates?.[id]?.preview
        const fresh=unread(grant,id)
        if(!term||matches([name,title,info?.description,info?.cardTree,project,checkout,card.status,card.agent,detail,fresh?'unread':''].join(' ')))
          sessions.push({grant,tuple,card,title,info,detail,fresh})
      }
    }
    query.placeholder=browse?'Find a workspace':selected?'Search in '+nameOf(selected):'Search workspaces and sessions'
    $('clearSwitch').hidden=!query.value||query.value==='@'
    $('closeSwitcher').hidden=!$('clearSwitch').hidden
    $('switchScope').replaceChildren(icon(browse?'arrow-left':'workspaces'),
      el('span',browse?'Back to sessions':selected?nameOf(selected):'All workspaces'))
    if(!browse)$('switchScope').append(el('kbd','@'))
    if(!query.value)$('switchScope').append(el('kbd','← →'))
    $('switchFilters').hidden=browse
    $('filterHint').hidden=!!query.value
    const sets=[sessions,sessions.filter(s=>needs(s.card.status)),sessions.filter(s=>s.fresh)]
    filters.forEach((b,i)=>{
      b.setAttribute('aria-pressed',filter===i)
      b.querySelector('small').textContent=sets[i].length
    })
    const restoreNew=list.querySelector('.newSession:focus')
    list.replaceChildren()
    function section(label,rows){
      if(!rows.length)return
      if(label)list.append(el('small',label))
      list.append(...rows)
    }
    section('Workspaces',workspaceRows)
    if(term||filter)section(filter?'':'Sessions',sets[filter].map(s=>sessionRow(s,term)))
    else groupNames.forEach((label,i)=>section(label,sessions.filter(s=>group(s)===i).map(s=>sessionRow(s,term))))
    const pending=grants.filter(g=>!g.state&&!g.failed&&(!preview||g.peer===preview))
    if(!browse&&pending.length)list.append(el('small','Loading sessions…'))
    if(!browse&&grants.some(g=>g.failed&&(!preview||g.peer===preview)))
      list.append(el('small','Could not load sessions.'))
    if(!list.children.length){
      const empty=el('div',null,'switchEmpty')
      const vacant=selected?.state&&!term&&!selected.state.sessions.length&&!browse
      empty.append(el('span',vacant?'No sessions in '+nameOf(selected):browse?'No matching workspaces':
        filter===1?'No requests for input':filter===2?'No unread updates':'No matching sessions'))
      if(vacant&&['Development','Agents'].includes(selected.access)){
        const start=button('New session',()=>create(selected),'newSession')
        start.prepend(icon('plus'))
        empty.append(start)
      }else if(filter&&!browse){
        const all=button('Show all sessions',()=>changeFilter(0))
        all.prepend(icon('list'))
        empty.append(all)
      }
      list.append(empty)
    }
    const first=list.querySelector('[role=option]')
    highlight(preferred?document.getElementById(preferred):first)
    if(active===first)list.scrollTop=0
    if(restoreNew)list.querySelector('.newSession')?.focus()
  }
  function inspect(grant){
    const link=socket(grant.peer)
    previews.add(link)
    const timeout=setTimeout(()=>link.close(),10000)
    link.onopen=()=>link.send(JSON.stringify({version:1,sequence:1,request:{target:blank(),op:'Inspect',id:''}}))
    link.onmessage=e=>{
      if(!previews.has(link))return
      grant.state=JSON.parse(e.data).response.State
      link.close()
      render(active?.id)
    }
    link.onclose=()=>{
      clearTimeout(timeout)
      if(previews.delete(link)&&!grant.state){
        grant.failed=true
        render(active?.id)
      }
    }
  }
  async function show(source){
    if(dialog.open||trigger.disabled)return
    origin=source
    const run=++version
    const {peer,state}=current()
    query.value=''
    preview=null
    history=[]
    filter=0
    grants=[current()]
    dialog.showModal()
    query.focus()
    render()
    try{
      const result=await handle('session',{peer})
      if(run!==version)return
      grants=result.grants
      for(const grant of grants){
        if(grant.peer===peer)grant.state=state
        else inspect(grant)
      }
      render(active?.id)
    }catch{
      if(run===version)list.append(el('small','Could not refresh workspaces.'))
    }
  }
  trigger.onclick=()=>show(trigger)
  dialog.onclose=()=>{
    version++
    for(const link of previews)link.close()
    previews.clear()
    grants=[]
    active=null
    list.replaceChildren()
    if(!trigger.closest('[hidden]'))origin?.focus({preventScroll:true})
  }
  dialog.onclick=e=>{
    if(e.target!==dialog)return
    const box=dialog.getBoundingClientRect()
    if(e.clientX<box.left||e.clientX>box.right||e.clientY<box.top||e.clientY>box.bottom)dialog.close()
  }
  $('closeSwitcher').onclick=()=>dialog.close()
  $('addWorkspace').onclick=()=>{dialog.close();add()}
  $('clearSwitch').onclick=()=>{query.value=browsing()?'@':'';refresh()}
  direct.onclick=()=>{
    const grant=destination()
    if(grant)open(grant.peer)
  }
  query.oninput=()=>{
    if(browsing()&&!lastQuery.startsWith('@'))history.push({preview,text:lastQuery,selected:active?.id})
    if(!browsing()&&lastQuery.startsWith('@'))history.pop()
    render()
  }
  dialog.onkeydown=e=>{
    if(e.isComposing||e.defaultPrevented)return
    const {key,shiftKey,altKey,ctrlKey,metaKey}=e
    const rows=[...list.querySelectorAll('[role=option]')]
    if(key==='Escape'){
      if(!e.repeat)back()
    }else if(altKey&&!browsing()&&/^Digit[123]$/.test(e.code)){
      changeFilter(Number(e.code.at(-1))-1)
    }else if(e.target!==query)return
    else if(key==='Tab'&&!shiftKey&&active?.dataset.peer)active.click()
    else if(key==='Enter'){
      if(!e.repeat){
        if(ctrlKey||metaKey)direct.click()
        else if(active)active.click()
        else list.querySelector('.newSession')?.click()
      }
    }else if(!query.value&&!altKey&&!ctrlKey&&!metaKey&&['ArrowLeft','ArrowRight'].includes(key)){
      const step=key==='ArrowRight'?1:-1
      if(shiftKey)changeFilter((filter+step+filters.length)%filters.length)
      else{
        const peers=[null,...grants.map(g=>g.peer)]
        preview=peers[(peers.indexOf(preview)+step+peers.length)%peers.length]
        history=[]
        refresh()
      }
    }else if(['ArrowUp','ArrowDown'].includes(key)&&rows.length){
      const index=active?rows.indexOf(active):key==='ArrowDown'?-1:0
      highlight(rows[(index+(key==='ArrowDown'?1:-1)+rows.length)%rows.length])
    }else return
    e.preventDefault()
  }
  return show
}
