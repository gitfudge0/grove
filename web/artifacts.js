// The host orders immutable revisions newest first. Group keys and transcript
// anchors are opaque and must never be used as user-facing titles.
const glyph=row=>({Plan:'list',Review:'diff',Report:'chart-pie',Dashboard:'chart-pie',
  Visual:'gallery',Canvas:'gallery'})[row.kind]||'file'
const kind=row=>row.kind||(row.is_plan?'Plan':row.extension?'File':'Artifact')
function groups(rows){
  const byGroup=new Map()
  for(const row of rows){
    const id=row.group||row.id
    if(!byGroup.has(id))byGroup.set(id,[])
    byGroup.get(id).push(row)
  }
  return Array.from(byGroup.values())
}
function metadata(row){
  if(!row.updated_at)return kind(row)
  const seconds=Math.max(0,Date.now()/1000-row.updated_at)
  const age=seconds<60?'just now':seconds<3600?Math.floor(seconds/60)+'m ago':
    seconds<86400?Math.floor(seconds/3600)+'h ago':Math.floor(seconds/86400)+'d ago'
  return kind(row)+' · '+age
}
export function setupArtifacts({$,el,button,tool,icon,call,show,openArtifact,key,state,target,agents,ready,current}){
  const page=$('artifactsPage'),plans=$('planShortcuts'),tab=$('artifactsTab')
  const preferences=new Map()
  let active,stream=Promise.resolve(),pendingPlans
  // The authenticated connection owns a single inventory cursor. A request
  // for a different session would also discard a partially read document.
  function transfer(read){
    const next=stream.then(read)
    stream=next.catch(()=>{})
    return next
  }
  function inventory(destination,valid){
    return transfer(async()=>{
      const rows=[]
      let offset=0
      do{
        if(!valid())return
        const {Artifacts:{List:list}}=await call({Artifacts:{List:{offset}}},false,destination)
        if(!valid())return
        rows.push(...list.rows)
        if(list.next!=null&&(!list.rows.length||list.next!==rows.length))throw Error('Invalid artifact page.')
        offset=list.next
      }while(offset!=null)
      return rows
    })
  }
  function empty(glyph,title,text){
    const box=el('div',null,'emptyOutputs'),body=el('div')
    body.append(el('strong',title),el('p',text))
    box.append(icon(glyph),body)
    return box
  }
  function collection(root,rows,prefs,open){
    const filter=el('label',null,'outputFilter'),input=el('input'),results=el('div')
    input.type='search'
    input.placeholder='Filter session artifacts'
    input.setAttribute('aria-label',input.placeholder)
    input.value=prefs.query||''
    filter.append(icon('search'),input)
    function render(){
      const all=rows()
      if(!all.length){
        root.replaceChildren(empty('gallery','No artifacts yet','Plans, reports and files shared in this session will appear here.'))
        return
      }
      if(!filter.isConnected)root.replaceChildren(filter,results)
      const query=prefs.query?.trim().toLowerCase()||''
      const matching=groups(all).filter(versions=>versions.some(row=>
        row.title.toLowerCase().includes(query)||kind(row).toLowerCase().includes(query)))
      const focused=results.contains(document.activeElement)?document.activeElement.dataset.output:null
      results.replaceChildren()
      if(!matching.length)results.append(empty('search','No matching artifacts','Try another title or file type.'))
      for(const file of [false,true]){
        const items=matching.filter(([row])=>!!row.extension===file)
        if(!items.length)continue
        const section=el('div',null,'outputSection'),heading=el('div',file?'Linked files':'Session artifacts')
        heading.append(el('span',items.length))
        section.append(heading)
        for(const versions of items){
          const latest=versions[0],id=latest.group||latest.id,count=versions.length
          const expanded=prefs.expanded.has(id)
          const block=el('div',null,'outputItem'),line=el('div',null,'outputLine')
          const action=(row,version)=>{
            const control=button('',()=>open(row),'openOutput'),label=el('span')
            control.dataset.output='open-'+row.id
            control.title='Open '+row.title+', version '+version+', in Grove'
            control.setAttribute('aria-label',control.title)
            label.append(el('strong',row.title),el('small',(row!==latest?'Version '+version+' · ':'')+metadata(row)))
            control.append(icon(glyph(row)),label)
            return control
          }
          const toggle=button('',()=>{
            if(expanded)prefs.expanded.delete(id)
            else prefs.expanded.add(id)
            render()
          },'versions')
          toggle.dataset.output='toggle-'+id
          toggle.title=(expanded?'Collapse':'Expand')+' details and versions of '+latest.title
          toggle.setAttribute('aria-label',toggle.title)
          toggle.setAttribute('aria-expanded',String(expanded))
          toggle.append(icon(expanded?'chev-down':'chev-right'))
          if(count>1)toggle.append(String(count))
          line.append(action(latest,count),toggle)
          block.append(line)
          if(expanded){
            const detail=el('div',null,'outputDetails')
            detail.append(el('p',latest.title),el('small','Version '+count+' · '+metadata(latest)))
            versions.slice(1).forEach((row,index)=>detail.append(action(row,count-index-1)))
            block.append(detail)
          }
          section.append(block)
        }
        results.append(section)
      }
      if(focused)Array.from(results.querySelectorAll('button')).find(b=>b.dataset.output===focused)?.focus({preventScroll:true})
    }
    input.oninput=()=>{prefs.query=input.value;render()}
    return render
  }
  function mark(){
    if(!active)return
    const prefs=active.prefs
    if(!page.hidden&&!$('checkoutPanel').inert)prefs.unread.clear()
    tab.classList.toggle('unseen',!!prefs.unread.size)
    tab.setAttribute('aria-label',prefs.unread.size?'Artifacts, new outputs':'Artifacts')
  }
  function shortcuts(){
    plans.replaceChildren()
    if(!agents()||!active?.rows||!pendingPlans?.length)return
    for(const [row] of groups(active.rows)){
      if(!row.is_plan||!pendingPlans.includes(row.anchor))continue
      const link=tool(row.title,'list',()=>openArtifact(row))
      link.setAttribute('aria-label','Open plan '+row.title)
      plans.append(link)
    }
  }
  function observe(s){
    if(!s.artifact_support||!s.conversation){
      if(active)reset()
      return
    }
    const owner=key(),revision=JSON.stringify(s.artifact_revision)
    if(active?.owner!==owner){
      const prefs=preferences.get(owner)||{expanded:new Set(),unread:new Set()}
      preferences.set(owner,prefs)
      const view=active={owner,prefs}
      view.render=collection(page,()=>view.rows,prefs,row=>openArtifact(row))
      mark()
    }
    active.revision=revision
    const pending=s.conversation.pending_plan_anchors
    if(JSON.stringify(pendingPlans)!==JSON.stringify(pending)){
      pendingPlans=pending
      shortcuts()
    }
  }
  function load(){
    const view=active
    if(!view)return Promise.resolve([])
    const {revision,prefs}=view
    if(view.rows&&view.loaded===revision)return Promise.resolve(view.rows)
    if(view.loading&&view.loading.revision===revision)return view.loading.promise
    if(!view.rows)page.replaceChildren(el('p','Loading artifacts…','outputNote'))
    const valid=()=>view===active&&revision===view.revision
    const promise=inventory({...target()},valid).then(rows=>{
      if(!valid()||!rows)return []
      const next=new Set(rows.map(row=>row.id))
      if(prefs.ids){
        for(const id of prefs.unread)if(!next.has(id))prefs.unread.delete(id)
        for(const id of next)if(!prefs.ids.has(id))prefs.unread.add(id)
      }
      prefs.ids=next
      page.querySelector('.outputNote')?.remove()
      view.loaded=revision
      view.rows=rows
      view.render()
      shortcuts()
      mark()
      return rows
    }).catch(error=>{
      if(!valid())return []
      const note=el('p',error.message,'outputNote')
      note.append(button('Retry',()=>{view.loading=null;load()}))
      page.querySelector('.outputNote')?.remove()
      page.prepend(note)
      return []
    })
    view.loading={revision,promise}
    return promise
  }
  function workspace(){
    const s=state()
    if(!ready()||!s.artifact_support)return
    show('Workspace artifacts',null,'session')
    const list=el('div',null,'outputSources')
    $('pane').append(list)
    for(const [id,label,checkout,project] of s.sessions){
      if(!Object.hasOwn(s.activity||{},id)&&id!==s.selected)continue
      if(id===s.selected&&!s.conversation)continue
      const card=s.session_cards[id]
      const destination={generation:s.generation,project,checkout,session:id,turn:null,revision:''}
      const name=card?.title||label
      list.append(tool(name,card?.agent?.toLowerCase()||'gallery',()=>source(name,destination)))
    }
    if(!list.childElementCount)list.append(el('p','No conversations with shared artifacts are available.'))
  }
  async function source(name,destination){
    const version=show(name,workspace,'session','workspace artifacts')
    const valid=()=>current(version)
    const root=el('div',null,'workspaceOutputs')
    root.append(el('p','Loading artifacts…'))
    $('pane').append(root)
    try{
      const rows=await inventory(destination,valid)
      if(!valid()||!rows)return
      const prefs={expanded:new Set()}
      function display(){
        if(!valid())show(name,workspace,'session','workspace artifacts')
        $('pane').replaceChildren(root)
        collection(root,()=>rows,prefs,row=>openArtifact(row,destination,display))()
      }
      display()
    }catch(error){
      if(valid())root.replaceChildren(el('p',error.message),button('Retry',()=>source(name,destination)))
    }
  }
  function plan(id){
    const view=active
    if(!view?.rows||view.loaded!==view.revision)return
    const row=view.rows.find(r=>r.is_plan&&r.id===id)
    if(!row)return
    return ()=>{
      if(active===view&&view.loaded===view.revision&&view.rows.includes(row))return openArtifact(row)
    }
  }
  function reset(clear){
    active=pendingPlans=null
    if(clear)preferences.clear()
    page.replaceChildren()
    plans.replaceChildren()
    tab.classList.remove('unseen')
    tab.setAttribute('aria-label','Artifacts')
  }
  return {observe,load,plan,workspace,transfer,reset,sync(){mark();load()}}
}
