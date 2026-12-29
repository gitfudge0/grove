// Use the session's existing history subscription. Never open a second control
// connection or replace the parent transcript when inspecting a child.
export function setupAgents({$,el,tool,icon,mutate,readOnlyTranscript,key}){
  function commandBody(a){
    const text=a.activity?.trim()||''
    const command=/^(?:sh|bash|zsh|\/bin\/(?:sh|bash|zsh)|\/usr\/bin\/bash) -l?c (?:'([^']+)'|"([^"]+)")$/.exec(text)
    return (command?.[1]||command?.[2])?.trim()
  }
  function activity(a){
    const text=a.activity?.trim()||''
    const body=commandBody(a)
    if(body)return el('small',body,'agentCommand')
    return el('small',!text||/^activity unavailable$/i.test(text)?a.task||'':text)
  }
  const group=el('div',null,'agentGroup')
  const heading=el('small'),list=el('div'),context=el('div',null,'contextGroup')
  const meter=el('div',null,'contextMeter'),percent=el('span'),total=el('div')
  const model=el('div',null,'contextModel'),breakdown=el('div'),limits=el('div')
  const error=el('div',null,'refreshError')
  error.setAttribute('role','alert')
  meter.setAttribute('role','meter')
  meter.setAttribute('aria-valuemin','0')
  meter.setAttribute('aria-valuemax','100')
  for(let i=0;i<24;i++)meter.append(el('span'))
  meter.setAttribute('aria-label','Context used')
  let conversation,contextStamp,refreshing
  const refresh=tool('Refresh context','refresh',async()=>{
    const request=refreshing={}
    refresh.disabled=true
    error.textContent=''
    try{await mutate({Session:'RefreshContext'})}
    catch(e){
      if(request===refreshing)error.textContent=(meter.hidden?'Refresh failed. ':'Refresh failed. Values may be stale. ')+e.message
    }finally{if(request===refreshing)refresh.disabled=false}
  })
  refresh.lastChild.remove()
  const title=el('div',null,'contextTitle')
  title.append(icon('chart-pie'),'Context',refresh,percent)
  context.append(title,model,meter,total,error,breakdown,limits)
  function measured(at){
    const seconds=Math.max(0,Math.floor(Date.now()/1000-at))
    if(seconds<60)return 'just now'
    const [unit,length]=seconds<3600?['minute',60]:seconds<86400?['hour',3600]:['day',86400]
    const n=Math.floor(seconds/length)
    return n+' '+unit+(n===1?'':'s')+' ago'
  }
  function usage(){
    if(!conversation)return
    const u=conversation.context,details=metadata?.context,catalog=conversation.catalog
    const selected=provider==='Codex'&&(catalog?.model||catalog?.resolved_model)
    const identity=selected||details?.model||catalog?.model||provider
    const age=details?.measured_at?measured(details.measured_at):null
    const windows=(metadata?.usage?.windows||[]).filter(w=>Number.isFinite(w.remaining_percent))
    const stamp=JSON.stringify([provider,u,details,identity,age,windows])
    if(stamp===contextStamp)return
    contextStamp=stamp
    model.replaceChildren(icon(provider.toLowerCase()),el('span',identity===provider?identity:provider+' · '+identity))
    if(age)model.append(el('small','Measured '+age))
    percent.hidden=meter.hidden=!u?.window
    if(u?.window){
      const fraction=Math.min(1,Math.max(0,u.used/u.window)),value=Math.round(100*fraction)
      meter.setAttribute('aria-valuenow',value)
      meter.setAttribute('aria-valuetext',value+'% used, '+u.used+' of '+u.window+' tokens')
      context.classList.toggle('warning',value>=80)
      for(const [i,bar] of Array.from(meter.children).entries()){
        const filled=Math.min(1,Math.max(0,24*fraction-i))
        bar.style.setProperty('--fill',(filled*100)+'%')
      }
      percent.textContent=value+'% used'
      total.textContent=Math.max(0,u.window-u.used).toLocaleString('en-US')+' tokens left'
    }else{
      percent.textContent=''
      total.textContent='Usage unavailable'
    }
    breakdown.replaceChildren()
    for(const category of details?.categories||[]){
      breakdown.append(el('div',category.label+' · '+category.tokens))
      for(const entry of category.entries||[])breakdown.append(el('div',entry.label+' · '+entry.tokens,'contextItem'))
    }
    limits.replaceChildren(...windows.map(w=>{
      const row=el('div',null,'allowance')
      row.append(el('span',/limit$/i.test(w.name)?w.name:w.name+' limit'),
        el('span',Math.round(w.remaining_percent)+'% remaining'))
      return row
    }))
  }
  // Mirror checkout_agent_groups. Newer observations replace an agent in
  // place, and a child can still be running after its parent turn has ended.
  const limit=5,disclosures=new Map(),older=el('div')
  let active=[],previous=[],disclosure={}
  const more=el('button',null,'agentMore'),history=el('button',null,'agentPrevious')
  group.append(heading,list,more,history,older)
  function toggle(field){
    disclosure[field]=!disclosure[field]
    disclosures.set(key(),disclosure)
    layout()
  }
  more.onclick=()=>toggle('all')
  history.onclick=()=>toggle('previous')
  function arrange(container,entries){
    for(const [index,id] of entries.entries()){
      const button=rows.get(id).button
      if(container.children[index]!==button)container.insertBefore(button,container.children[index]||null)
    }
    while(container.children.length>entries.length)container.lastChild.remove()
  }
  function layout(){
    const visible=disclosure.all?active:active.slice(0,limit)
    arrange(list,visible)
    arrange(older,disclosure.previous?previous:[])
    if(current&&!rows.get(current)?.button.isConnected||hover&&!rows.get(hover)?.button.isConnected)close()
    more.hidden=active.length<=limit
    more.setAttribute('aria-expanded',String(!!disclosure.all))
    more.replaceChildren(icon('plus'),disclosure.all?'Show fewer':'Show '+(active.length-limit)+' more')
    history.hidden=!previous.length
    history.setAttribute('aria-expanded',String(!!disclosure.previous))
    history.replaceChildren(icon(disclosure.previous?'chev-down':'chev-right'),'Previous agents ('+previous.length+')')
  }
  const peek=el('section',null,'agentPeek')
  peek.popover='manual'
  peek.setAttribute('role','dialog')
  peek.tabIndex=-1
  const head=el('div'),name=el('strong'),detail=el('small'),body=el('div',null,'agentBody'),foot=el('small')
  const identity=el('div',null,'agentIdentity'),role=el('small')
  const task=el('div'),command=el('div',null,'agentCommand'),notice=el('div'),empty=el('div')
  detail.className='agentDetail'
  detail.append(notice,task,command,empty)
  identity.append(role,name)
  const messages=el('div')
  body.append(messages)
  const render=readOnlyTranscript(messages)
  let following=true,painted
  body.onscroll=()=>{following=body.scrollHeight-body.scrollTop-body.clientHeight<=3}
  const followEnd=()=>{if(following)body.scrollTop=body.scrollHeight}
  const size=new ResizeObserver(followEnd)
  size.observe(body)
  size.observe(messages)
  // The live work disclosure moves the latest command between two groups.
  // Its intermediate height can clamp scrollTop even when the final height
  // is unchanged, so restore following before the queued scroll event.
  new MutationObserver(followEnd).observe(messages,{childList:true})
  const exit=tool('Close preview','close',()=>close())
  exit.lastChild.remove()
  head.append(identity,exit)
  peek.append(head,detail,body,foot)
  const statuses={working:['Working','working'],completed:['Done','success'],failed:['Failed','failed'],interrupted:['Interrupted','stopped']}
  const status=a=>statuses[a.status]||['Unknown','idle']
  const rows=new Map()
  let current,provider,children,explicit,timer,hover
  let metadata,received,tick
  function freshness(){
    const [items,live,,truncated]=Object.hasOwn(children,current)?children[current]:[]
    const ages=metadata.observed_ms||{}
    const age=Object.hasOwn(ages,current)?ages[current]:null
    const seconds=Math.floor((age+performance.now()-received)/1000)
    const label=live&&Number.isFinite(age)
      ?'Observed '+seconds+'s ago · '+items.length+' messages and tool calls'
      :items?.length&&!live?'Saved child transcript · observation time unavailable':'Observation time unavailable'
    const text=(truncated?'Earlier activity unavailable · ':'')+label
    if(foot.textContent!==text)foot.textContent=text
  }
  function close(){
    clearTimeout(timer)
    hover=null
    if(!current)return
    const source=rows.get(current)?.button
    const restore=peek.contains(document.activeElement)
    clearInterval(tick)
    current=null
    explicit=false
    source?.setAttribute('aria-expanded','false')
    peek.hidePopover()
    peek.remove()
    painted=null
    messages.replaceChildren()
    following=true
    if(restore)source?.focus({preventScroll:true})
  }
  function position(){
    if(!current)return
    const row=rows.get(current).button.getBoundingClientRect()
    if(!row.width){close();return}
    const mobile=$('checkoutPanel').classList.contains('single')
    const pane=mobile?{left:0,top:0,width:innerWidth,height:innerHeight,bottom:innerHeight}:$('content').getBoundingClientRect()
    const width=Math.min(pane.width-16,360),height=Math.min(pane.height-16,360)
    const left=mobile?(innerWidth-width)/2:Math.max(pane.left+8,Math.min(row.left-8,pane.left+pane.width-8)-width)
    const top=mobile?(innerHeight-height)/2:Math.max(pane.top+8,Math.min(row.top,pane.bottom-height-8))
    Object.assign(peek.style,{width:width+'px',height:height+'px',left:left+'px',top:top+'px'})
  }
  function paint(){
    if(!current)return
    const a=rows.get(current).agent
    const [items=[],live,error]=Object.hasOwn(children,current)?children[current]:[]
    const [label,glyph]=status(a)
    const state=el('span',label,'status')
    state.prepend(icon('status-'+glyph))
    role.replaceChildren(icon(provider.toLowerCase()),el('span',a.role))
    name.replaceChildren(el('span',a.name),state)
    peek.setAttribute('aria-label',[provider,a.name,a.role,label+' activity preview'].filter(Boolean).join(' · '))
    const refreshing=metadata.refreshing?.includes(current)
    notice.hidden=!error&&!refreshing
    if(!notice.hidden)notice.replaceChildren(icon(error?'status-warning':'status-working'),
      error?'Child activity could not be refreshed':'Refreshing child activity…')
    task.textContent=a.task||''
    command.textContent=commandBody(a)?a.activity:''
    empty.textContent=items.length?'':metadata.evicted?.includes(current)?'Child transcript is no longer retained':
      provider==='Claude'&&!['working','unknown'].includes(a.status)?'Historical child messages are unavailable':
      'No child messages received yet'
    detail.hidden=notice.hidden&&!task.textContent&&!command.textContent&&!empty.textContent
    freshness()
    const working=!!live&&['working','unknown'].includes(a.status)
    if(items===painted?.items&&working===painted.working){position();return}
    painted={items,working}
    render(items,provider,working)
    position()
    followEnd()
  }
  function open(id,pin){
    clearTimeout(timer)
    if(!rows.get(id)?.button.isConnected)return
    if(current!==id){
      close()
      current=id
      rows.get(id).button.setAttribute('aria-expanded','true')
      document.body.append(peek)
      peek.showPopover()
      tick=setInterval(freshness,1000)
      paint()
    }
    if(pin){explicit=true;peek.focus({preventScroll:true})}
  }
  function leave(){
    if(explicit)return
    clearTimeout(timer)
    timer=setTimeout(close,260)
  }
  peek.onpointerenter=()=>clearTimeout(timer)
  peek.onpointerleave=leave
  document.addEventListener('pointerdown',e=>{
    if(current&&!peek.contains(e.target)&&!rows.get(current)?.button.contains(e.target))close()
  },true)
  document.addEventListener('keydown',e=>{
    if(current&&e.key==='Escape'){e.stopPropagation();e.preventDefault();close()}
  },true)
  window.addEventListener('resize',position)
  $('sessionPage').addEventListener('scroll',()=>close(false))
  new ResizeObserver(position).observe($('content'))
  function makeRow(id){
    const button=el('button',null,'agentRow')
    button.setAttribute('aria-haspopup','dialog')
    button.setAttribute('aria-expanded','false')
    button.onpointerenter=e=>{
      if(explicit||e.pointerType==='touch')return
      clearTimeout(timer)
      hover=id
      timer=setTimeout(()=>open(id,false),220)
    }
    button.onpointerleave=()=>{if(hover===id||(!hover&&current===id))leave()}
    button.onclick=()=>open(id,true)
    return button
  }
  function update(delta){
    const agents=new Map()
    for(const period of delta?.periods||[])for(const a of period.subagents||[])agents.set(a.id,{...a,name:a.name.trim()||'Agent'})
    metadata=delta?.activity||{}
    if(!delta){
      refreshing=null
      refresh.disabled=false
      error.textContent=''
    }
    usage()
    received=performance.now()
    children=metadata.children||{}
    if(!delta||current&&!agents.has(current)||hover&&!agents.has(hover))close()
    for(const [id,row] of rows)if(!agents.has(id)){row.button.remove();rows.delete(id)}
    disclosure=delta?disclosures.get(key())||{}:{}
    const latest=new Set(delta?.periods?.at(-1)?.subagents?.map(a=>a.id))
    active=[]
    previous=[]
    let running=0
    for(const [id,a] of agents){
      if(latest.has(id)||a.status==='working'||a.status==='unknown')active.push(id)
      else previous.push(id)
      if(a.status==='working')running++
      const button=rows.get(id)?.button||makeRow(id)
      const stamp=JSON.stringify([a,provider])
      if(rows.get(id)?.stamp===stamp)continue
      const [label,glyph]=status(a)
      const state=el('span',label,'status')
      state.prepend(icon('status-'+glyph))
      const mark=el('span',null,'agentIcon')
      mark.append(icon(provider.toLowerCase()))
      button.replaceChildren(mark,el('span',a.name),state,activity(a))
      button.setAttribute('aria-label',[provider,a.name,label,a.task,a.activity].filter(Boolean).join(' · '))
      rows.set(id,{button,agent:a,stamp})
    }
    layout()
    heading.replaceChildren('Agents',el('span',running+' running'))
    group.hidden=!agents.size
    paint()
  }
  update()
  return {update,close:()=>close(false),mount(panel){
    panel.append(group,context)
  },sync(c){
    provider=({claude:'Claude',codex:'Codex',opencode:'OpenCode'})[c.provider?.toLowerCase()]||c.provider
    conversation=c
    usage()
  }}
}
