// Scope belongs to the deferred Home draft. Only Continue changes the stored
// selection. A session's destination always comes from the host.
export const across='across-worktrees',addProject='add-project'
export function setupScope({$,el,icon,projectIcon,storage,select,target,state,available,ready}){
  const dialog=$('worktreeScope'),query=$('scopeSearch'),list=$('scopeList')
  const apply=$('applyScope'),warning=$('scopeWarning')
  let pending=[],saved=[],owner,stamp
  const valid=({project,checkout})=>!!project&&available(state(),project,checkout)
  const supported=()=>state()?.scoped_start===true
  function restore(){
    const key='grove:roots:'+state().workspace_identity
    if(owner===key)return
    owner=key
    saved=JSON.parse(storage.getItem(key)||'[]')
    if(!Array.isArray(saved))saved=[]
  }
  function commit(roots){
    saved=roots
    if(saved.length)storage.setItem(owner,JSON.stringify(roots))
    else storage.removeItem(owner)
  }
  function update(){
    const invalid=pending.some(root=>!valid(root))
    const message=!ready()?'Waiting for the host…':!supported()?'Full access required.':
      invalid?'Deselect unavailable worktrees or retry discovery.':
      pending.length>64?'Select up to 64 worktrees.':''
    warning.hidden=!message
    warning.textContent=message
    $('scopeCount').textContent=pending.length+' selected'
    apply.disabled=!pending.length||!!message
  }
  function render(){
    const s=state()
    stamp=JSON.stringify([s.projects,s.checkouts,s.project_details])
    const term=query.value.trim().toLowerCase()
    const focus=document.activeElement
    let restoreFocus
    list.replaceChildren()
    function row(root,branch,missing=false){
      const {project,checkout}=root
      const label=el('label')
      const input=el('input')
      input.type='checkbox'
      input.checked=pending.some(item=>item.project===project&&item.checkout===checkout)
      input.onchange=()=>{
        if(input.checked)pending.push(root)
        else pending=pending.filter(item=>item.checkout!==checkout||item.project!==project)
        if(missing){render();query.focus()}
        else update()
      }
      input.onkeydown=e=>{
        if(e.key==='Enter'){e.preventDefault();if(!e.repeat)input.click()}
      }
      input.scopePath=checkout
      if(focus?.scopePath===checkout)restoreFocus=input
      label.append(icon(missing?'status-warning':'git-branch'),el('span',branch||'Detached checkout'),input)
      list.append(label)
    }
    for(const project of s.projects){
      const name=s.project_details?.[project]?.[0]||project.split(/[\\/]/).pop()
      const rows=(s.checkouts[project]||[]).filter(([path,branch])=>[name,branch,path].join(' ').toLowerCase().includes(term))
      if(!rows.length)continue
      const heading=el('strong')
      heading.append(projectIcon(s.project_details?.[project]?.[1]),el('span',name))
      list.append(heading)
      for(const [checkout,branch] of rows)row({project,checkout},branch)
    }
    const missing=pending.filter(root=>!valid(root))
    if(missing.length){
      list.append(el('strong','Unavailable worktrees'))
      for(const root of missing)row(root,'Unavailable worktree',true)
    }
    if(!list.childElementCount)list.append(el('p',term?'No matching worktrees.':'No worktrees are available in this workspace.'))
    restoreFocus?.focus({preventScroll:true})
    update()
  }
  function open(){
    const t=target()
    if(t.session||!ready()||dialog.open)return
    pending=saved.length?[...saved]:t.project?[{project:t.project,checkout:t.checkout}]:[]
    query.value=''
    render()
    dialog.showModal()
    list.scrollTop=0
    query.focus()
  }
  query.oninput=render
  $('cancelScope').onclick=()=>dialog.close()
  dialog.onclick=e=>{
    if(e.target===dialog){
      const rect=dialog.getBoundingClientRect()
      if(e.clientX<rect.left||e.clientX>rect.right||e.clientY<rect.top||e.clientY>rect.bottom)dialog.close()
    }
  }
  apply.onclick=()=>{
    update()
    if(apply.disabled)return
    commit([...pending])
    dialog.close()
    select({...target(),...saved[0],turn:null,revision:''})
    $('draft').focus({preventScroll:true})
  }
  return {
    open,restore,clear:()=>commit([]),close:()=>dialog.close(),
    current:()=>saved[0],count:()=>saved.length,
    roots:()=>saved.map(root=>root.checkout),
    invalid:()=>saved.length>0&&(!supported()||saved.some(root=>!valid(root))),
    sync(){
      if(!dialog.open)return
      const s=state()
      if(stamp!==JSON.stringify([s.projects,s.checkouts,s.project_details]))render()
      else update()
    }
  }
}
