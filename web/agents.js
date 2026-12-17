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
  const group=el('div',null,'checkoutGroup agentGroup')
  const heading=el('small'),list=el('div'),context=el('div',null,'checkoutGroup contextGroup')
  const meter=el('div',null,'contextMeter'),usage=el('div'),total=el('div')
  meter.setAttribute('role','meter')
  for(let i=0;i<26;i++)meter.append(el('span'))
  meter.setAttribute('aria-label','Context used')
  const refresh=tool('Refresh context','refresh',()=>mutate({Session:'RefreshContext'}))
  refresh.lastChild.remove()
  const title=el('small','Context')
  title.append(refresh)
  context.append(title,usage,meter,total)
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
    history.replaceChildren(icon(disclosure.previous?'chev-up':'chev-down'),'Previous agents ('+previous.length+')')
  }
  const dialog=el('dialog',null,'agentDialog')
  dialog.setAttribute('aria-label','Agents')
  const trigger=tool('Agents','list',()=>{
    close()
    dialog.append(group)
    dialog.showModal()
  })
  trigger.id='showAgents'
  const dismiss=tool('Close agents','close',()=>dialog.close())
  dismiss.lastChild.remove()
  dialog.append(dismiss)
  document.body.append(dialog)
  dialog.onclose=()=>{close();if(context.isConnected)context.before(group)}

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
    const mobile=dialog.open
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
      const parent=dialog.open?dialog:document.body
      parent.append(peek)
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
  $('checkoutPanel').addEventListener('scroll',close)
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
      button.replaceChildren(icon(provider.toLowerCase()),el('span',a.name),state,activity(a))
      button.setAttribute('aria-label',[provider,a.name,label,a.task,a.activity].filter(Boolean).join(' · '))
      rows.set(id,{button,agent:a,stamp})
    }
    layout()
    heading.textContent='Agents · '+running+' running'
    group.hidden=trigger.hidden=!agents.size
    if(!agents.size&&dialog.open)dialog.close()
    paint()
  }
  update()
  return {update,mount(panel,tools){
    const card=panel.querySelector('.checkoutGroup')||el('div',null,'checkoutGroup')
    if(!card.isConnected)panel.append(card)
    if(!dialog.open)card.append(group)
    card.append(context)
    tools.append(trigger)
  },sync(c){
    provider=c.provider?.toLowerCase()==='claude'?'Claude':'Codex'
    const u=c.context
    meter.hidden=!u?.window
    total.hidden=meter.hidden
    if(!u?.window){usage.textContent='Usage unavailable';return}
    const fraction=Math.min(1,u.used/u.window),percent=Math.round(100*fraction)
    meter.setAttribute('aria-valuenow',percent)
    for(const [i,bar] of Array.from(meter.children).entries())bar.classList.toggle('filled',i<26*fraction)
    usage.replaceChildren(el('strong',u.used.toLocaleString()),' tokens used')
    total.replaceChildren(el('span',u.window.toLocaleString()+' total'),el('b',percent+'% used'))
  }}
}
