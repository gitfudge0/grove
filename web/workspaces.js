// Each preview uses a read-only Inspect on its own approved socket. It never
// changes the active subscription, selected session or composer destination.
export function workspaceSwitcher({button,el,icon,statusLine,filename,handle,socket,blank,current,open,create,add}){
  const dialog=document.getElementById('switcher')
  const query=document.getElementById('switchQuery')
  const list=document.getElementById('switchResults')
  const trigger=document.getElementById('workspaceButton')
  const previews=new Set()
  let grants=[],preview,active,origin,version=0
  function highlight(row){
    active?.setAttribute('aria-selected','false')
    active=row
    if(!row)return query.removeAttribute('aria-activedescendant')
    row.setAttribute('aria-selected','true')
    query.setAttribute('aria-activedescendant',row.id)
    row.scrollIntoView({block:'nearest'})
  }
  function showSessions(peer){
    preview=peer
    query.value=''
    query.focus({preventScroll:true})
    render()
    const first=list.querySelector('[id^=session-]')
    if(first)highlight(first)
    else{
      highlight(document.getElementById('workspace-'+peer))
      list.lastElementChild.scrollIntoView({block:'nearest'})
      list.querySelector('.newSession')?.focus({preventScroll:true})
    }
  }
  function render(preferred){
    const search=query.value.trim().toLowerCase()
    const terms=search.split(/\s+/)
    const matches=text=>terms.every(term=>text.toLowerCase().includes(term))
    const workspaceRows=[],titles=[],sessions=[]
    function option(id,glyph,title,detail,run){
      const row=button('',run)
      row.id=id
      row.tabIndex=-1
      row.role='option'
      row.title=[title,detail].filter(Boolean).join(' · ')
      row.setAttribute('aria-selected','false')
      const body=el('span',null,'switchLabel')
      body.append(el('span',title))
      if(detail)body.append(el('small',detail))
      row.append(icon(glyph),body)
      row.onpointermove=e=>{
        if(e.pointerType==='mouse'&&active!==row)highlight(row)
      }
      return row
    }
    for(const grant of grants){
      const {peer,state}=grant
      const name=state?.workspace||'Workspace '+grant.workspace
      if(matches(name)){
        const label=({Development:'Full access',Agents:'Agents',View:'View only'})[grant.access]
        const row=option('workspace-'+peer,'folder',name,null,()=>open(peer))
        row.dataset.peer=peer
        row.append(el('small',label,'grantAccess'))
        if(peer===current().peer){
          const mark=el('span',null,'switchCurrent')
          mark.append(icon('check'),el('span','Current'))
          row.append(mark)
          row.setAttribute('aria-current','true')
        }
        const wrapper=el('div',null,'switchWorkspace')
        const show=button('',()=>showSessions(peer),'showSessions')
        show.title='Show sessions in '+name
        show.setAttribute('aria-label',show.title)
        show.append(icon('chev-right'))
        wrapper.append(row,show)
        workspaceRows.push(wrapper)
      }
      if(!search&&peer!==preview)continue
      for(const [id,label,checkout,project] of state?.sessions||[]){
        const card=state.session_cards[id]||{}
        const title=card.title||label
        const detail=[search&&name,card.project||filename(project),card.branch||filename(checkout)].filter(Boolean).join(' / ')
        if(search&&!matches([title,detail,project,checkout].join(' ')))continue
        const row=option('session-'+peer+'-'+id,card.agent?.toLowerCase()||'terminal',title,detail,
          ()=>open(peer,{...blank(),generation:state.generation,session:id,project,checkout}))
        row.append(statusLine({status:card.status}))
        ;(search&&matches(title)?titles:sessions).push(row)
      }
    }
    const restoreNew=list.querySelector('.newSession:focus')
    list.replaceChildren()
    function section(label,rows){
      if(rows.length)list.append(el('small',label),...rows)
    }
    section('Sessions',titles)
    section('Workspaces',workspaceRows)
    const selected=grants.find(g=>g.peer===preview)
    const name=selected?.state?.workspace
    if(search){
      section(titles.length?'More matching sessions':'Sessions',sessions)
      if(!list.children.length)list.append(el('small','No matching workspaces or sessions'))
    }else if(name){
      const heading='Sessions in '+name
      if(sessions.length)section(heading,sessions)
      else{
        const empty=el('div',null,'switchEmpty')
        empty.append(el('span','No sessions in '+name))
        if(['Development','Agents'].includes(selected.access)){
          const start=button('New session',()=>create(selected),'newSession')
          start.prepend(icon('plus'))
          empty.append(start)
        }
        section(heading,[empty])
      }
    }else list.append(el('small',selected?.failed?'Could not load sessions.':'Loading sessions…'))
    const fallback=search?list.querySelector('[role=option]'):sessions[0]||list.querySelector('[role=option]')
    highlight(preferred&&document.getElementById(preferred)||fallback)
    if(restoreNew)list.querySelector('.newSession')?.focus()
  }
  function inspect(grant){
    const link=socket(grant.peer)
    previews.add(link)
    const timeout=setTimeout(()=>link.close(),10000)
    link.onopen=()=>link.send(JSON.stringify({version:1,sequence:1,request:{target:blank(),op:'Inspect',id:''}}))
    link.onmessage=e=>{
      link.close()
      if(!previews.has(link))return
      grant.state=JSON.parse(e.data).response.State
      if(grant.state&&preview===grant.peer&&active?.dataset.peer===preview&&!query.value)
        showSessions(preview)
      else render(active?.id)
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
    preview=peer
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
  document.getElementById('closeSwitcher').onclick=()=>dialog.close()
  document.getElementById('addWorkspace').onclick=()=>{dialog.close();add()}
  query.oninput=()=>render()
  query.onkeydown=e=>{
    if(e.isComposing)return
    const rows=[...list.querySelectorAll('[role=option]')]
    if(e.key==='Tab'&&!e.shiftKey&&active?.dataset.peer){
      e.preventDefault()
      showSessions(active.dataset.peer)
    }else if(e.key==='Enter'){
      e.preventDefault()
      active?.click()
    }else if(['ArrowUp','ArrowDown'].includes(e.key)&&rows.length){
      e.preventDefault()
      highlight(rows[(rows.indexOf(active)+(e.key==='ArrowDown'?1:-1)+rows.length)%rows.length])
    }
  }
  return show
}
