// Home may browse a provider without changing the active launch configuration.
// A single checkout owns these results, including requests that outlive a popup.
const maxAge=5*60*1000
export function modelCatalogs({key,request}){
  let owner
  const entries=new Map()
  function entry(agent){
    const next=key()
    if(owner!==next){entries.clear();owner=next}
    if(!entries.has(agent))entries.set(agent,{})
    return entries.get(agent)
  }
  function load(agent,refresh=false){
    const item=entry(agent)
    if(item.pending)return item.pending
    if(!refresh&&!item.error&&item.checked&&Date.now()-item.checked<maxAge)return Promise.resolve(item)
    item.pending=request(agent,refresh).then(({Catalog})=>{
      if(!Catalog)throw Error('Models unavailable')
      item.data=Catalog
      item.checked=Date.now()
      item.error=false
    }).catch(()=>{item.error=true}).finally(()=>{item.pending=null}).then(()=>item)
    return item.pending
  }
  return {entry,load,clear(){entries.clear()}}
}

const $=id=>document.getElementById(id)
const names={codex:'Codex',claude:'Claude Code'}
const favoriteKey='grove:model-favorites'
const identity=(provider,id)=>JSON.stringify([provider,id])
function savedFavorites(){
  try{
    const saved=JSON.parse(localStorage.getItem(favoriteKey)||'[]')
    return new Set(saved.filter(key=>typeof key==='string'))
  }catch{return new Set()}
}

export function setupModelPicker({icon,button,el,catalogs,state,choose,refreshSession,refreshed,place,notice}){
  const trigger=$('model-picker'),popup=$('modelBrowser'),rail=$('modelProviders')
  const query=$('modelSearch'),refresh=$('refreshModels'),list=$('model-picker-options')
  let filter,legacy,active,sessionError=false,refreshing=null,timer,version=0
  const favorites=savedFavorites()
  const open=()=>popup.matches(':popover-open')
  function providers(){
    const {session,provider}=state()
    return session?[provider]:Array.from($('provider').options,option=>option.value.toLowerCase())
      .filter(agent=>Object.hasOwn(names,agent))
  }
  function hasFavorite(provider){
    return [...favorites].some(key=>key.startsWith('["'+provider+'",'))
  }
  const scope=()=>providers().filter(agent=>filter==='favorites'?hasFavorite(agent):filter===agent)
  const agentName=provider=>Array.from($('provider').options).find(o=>o.value.toLowerCase()===provider)?.value
  function highlight(row){
    active?.classList.remove('highlight')
    active=row
    if(!row)return query.removeAttribute('aria-activedescendant')
    active.classList.add('highlight')
    active.scrollIntoView({block:'nearest'})
    query.setAttribute('aria-activedescendant',active.id)
  }
  function control(label,glyph,run){
    const b=button('',run)
    b.type='button'
    b.setAttribute('aria-label',label)
    b.title=label
    b.append(icon(glyph))
    return b
  }
  function filters(){
    rail.replaceChildren()
    for(const id of ['favorites',...providers()]){
      const b=control((names[id]||'Favorite')+' models',id==='favorites'?'star':id,()=>{
        filter=id
        legacy=false
        highlight()
        filters()
        query.focus({preventScroll:true})
        discover()
      })
      b.dataset.provider=id
      b.setAttribute('aria-pressed',String(filter===id))
      rail.append(b)
    }
  }
  function paint(){
    if(!open())return
    const {provider,session,model,catalog}=state()
    const search=query.value.toLowerCase().trim()
    const focused=list.contains(document.activeElement)?document.activeElement:null
    const cursor=active?.dataset.key
    const scroll=list.scrollTop
    const rows=[]
    let failed=sessionError,busy=refreshing,older=0
    for(const agent of scope()){
      const item=session?{data:catalog}:catalogs.entry(agentName(agent))
      failed||=!!item.error
      busy||=!!item.pending
      for(const m of item.data?.models||[]){
        if(!m.model)continue
        const key=identity(agent,m.model)
        const name=m.displayName||m.model
        const favorite=favorites.has(key)
        if(filter==='favorites'&&!favorite)continue
        if(!search&&filter!=='favorites'&&m.isLegacy===true){
          older++
          if(!legacy)continue
        }
        if(![name,m.model].some(text=>text.toLowerCase().includes(search)))continue
        const row=el('div')
        row.id='model-result-'+rows.length
        row.dataset.key=key
        row.setAttribute('role','option')
        row.tabIndex=0
        const selected=provider===agent&&!!model&&[m.model,m.id,m.resolvedModel].includes(model)
        row.setAttribute('aria-selected',String(selected))
        row.setAttribute('aria-label',name+' · '+names[agent])
        const info=el('div'),title=el('span',name),brand=el('small',names[agent])
        title.onpointerenter=()=>{title.title=title.scrollWidth>title.clientWidth?name:''}
        brand.prepend(icon(agent))
        info.append(title,brand)
        const check=el('span',null,'modelCheck')
        if(selected)check.append(icon('check'))
        const star=control((favorite?'Remove ':'Add ')+name+' favorite',favorite?'star-filled':'star',event=>{
          event.stopPropagation()
          if(favorite)favorites.delete(key)
          else favorites.add(key)
          try{localStorage.setItem(favoriteKey,JSON.stringify([...favorites]))}
          catch{notice('Favorites are available until this page closes.')}
          paint()
        })
        star.setAttribute('aria-pressed',String(favorite))
        row.append(info,check,star)
        row.onpointermove=event=>{if(event.pointerType==='mouse'&&active!==row)highlight(row)}
        row.onclick=()=>{
          if(!open()||!providers().includes(agent))return
          popup.hidePopover()
          choose(agent,m.model)
          trigger.focus({preventScroll:true})
        }
        rows.push(row)
      }
    }
    list.replaceChildren(...rows)
    if(older){
      const toggle=button('Legacy models · '+older,()=>{
        legacy=!legacy
        paint()
        list.querySelector('.legacy')?.focus()
      },'legacy')
      toggle.type='button'
      toggle.setAttribute('aria-expanded',String(legacy))
      toggle.prepend(icon(legacy?'chev-down':'chev-right'))
      list.append(toggle)
    }
    refresh.disabled=busy||!scope().length
    if(failed&&!busy){
      const retry=button('Retry',()=>discover(true))
      retry.type='button'
      list.append(el('small','Could not refresh models.'),retry)
    }else if(!list.childElementCount&&!busy){
      list.append(el('small',search?'No matching models. Try another name or provider.':
        filter==='favorites'?(scope().length?'No saved favorites are currently available. Choose a provider to browse models.':
        'No favorite models yet. Star a model in a provider list.'):'No models to show.'))
    }
    place(popup,trigger)
    list.scrollTop=scroll
    highlight(rows.find(row=>row.dataset.key===cursor))
    if(focused){
      const old=focused.closest('[role=option]')
      const next=rows.find(row=>row.dataset.key===old?.dataset.key)
      const focus=focused===old?next:next?.querySelector('button')
      ;(focus||query).focus({preventScroll:true})
    }
  }
  async function discover(force=false){
    const run=++version
    clearTimeout(timer)
    const {session,owner,provider}=state()
    if(session){
      if(force&&!refreshing){
        const request=refreshing={}
        sessionError=false
        paint()
        try{await refreshSession()}catch{
          if(refreshing===request)sessionError=true
        }finally{
          if(refreshing===request){refreshing=null;paint()}
        }
      }
    }else{
      const jobs=scope().map(agent=>catalogs.load(agentName(agent),force))
      paint()
      await Promise.all(jobs)
    }
    if(run!==version||!open()||state().owner!==owner)return
    if(!session&&provider===state().provider)refreshed(catalogs.entry(agentName(provider)).data)
    paint()
    if(!session&&scope().length){
      const entries=scope().map(agent=>catalogs.entry(agentName(agent)))
      const wait=Math.min(...entries.map(item=>item.error?30000:Math.max(1000,item.checked+maxAge-Date.now())))
      timer=setTimeout(()=>discover(),wait)
    }
  }
  refresh.onclick=()=>discover(true)
  query.oninput=()=>{highlight();list.scrollTop=0;paint()}
  popup.onkeydown=event=>{
    if(event.isComposing)return
    const row=event.target.closest('[role=option]')
    const rows=Array.from(list.querySelectorAll('[role=option]'))
    if(event.key==='Escape'){
      popup.hidePopover()
      trigger.focus({preventScroll:true})
    }else if(['ArrowUp','ArrowDown'].includes(event.key)&&rows.length&&(row||event.target===query)){
      const i=rows.indexOf(row||active)
      highlight(rows[Math.max(0,Math.min(rows.length-1,i+(event.key==='ArrowDown'?1:-1)))])
      if(row)active.focus()
    }else if((event.key==='Enter'||event.key===' '&&row)&&(event.target===query||event.target===row)){
      ;(row||active||rows[0])?.click()
    }else return
    event.preventDefault()
    event.stopPropagation()
  }
  const position=()=>{if(open())place(popup,trigger)}
  const observer=new ResizeObserver(position)
  trigger.onclick=event=>{
    event.preventDefault()
    if(open())return popup.hidePopover()
    query.value=''
    filter=providers().some(hasFavorite)?'favorites':state().provider
    legacy=false
    sessionError=false
    highlight()
    filters()
    popup.showPopover({source:trigger})
    trigger.setAttribute('aria-expanded','true')
    query.focus({preventScroll:true})
    discover()
    observer.observe(popup)
    window.addEventListener('resize',position)
    window.visualViewport?.addEventListener('resize',position)
  }
  popup.onbeforetoggle=event=>{
    if(event.newState!=='closed')return
    trigger.setAttribute('aria-expanded','false')
    clearTimeout(timer)
    version++
    refreshing=null
    observer.disconnect()
    window.removeEventListener('resize',position)
    window.visualViewport?.removeEventListener('resize',position)
  }
  return paint
}
