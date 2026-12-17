// Provider diagnostics are untrusted literal text. Never interpret them as
// Markdown or commands, even when a server reports a URL or CLI suggestion.
function diagnostic(row){
  return typeof row.text==='string'?row.text:typeof row.message==='string'?row.message:''
}

function affectedTools(rows){
  const tools=new Map()
  for(const row of rows){
    const match=/^MCP server (.+) is unavailable$/.exec(row.title)
    if(!match)return
    const text=diagnostic(row)
    // Each server counts once. Later reports replace its sign-in reason.
    const signIn=text.split('\n\n').at(-1).startsWith('Authenticate this MCP server')
    tools.set(match[1],signIn)
  }
  return tools
}

function connectionLabel(tools){
  const count=tools.size,auth=[...tools.values()].filter(Boolean).length
  if(count===1)return auth?'1 tool connection needs sign-in':'1 tool connection unavailable'
  if(auth===count)return count+' tool connections need sign-in'
  return count+' tool connections unavailable'+(auth?' · '+auth+(auth===1?' needs':' need')+' sign-in':'')
}

export function providerNotices(rows,expanded,{node,action,icon,connections}){
  const tools=affectedTools(rows)
  const title=row=>row.title||'Provider warning'
  const label=tools?connectionLabel(tools):rows.length===1?title(rows[0]):rows.length+' provider warnings'
  const group=node('section',null,'providerNotices'),head=node('div',null,'noticeHead')
  const body=node('div',null,'noticeDetails'),copy=node('div')
  const toggle=action('',()=>{
    body.hidden=!body.hidden
    toggle.setAttribute('aria-expanded',String(!body.hidden))
  },'noticeToggle')
  toggle.setAttribute('aria-expanded',String(expanded))
  toggle.append(icon('chev-right'),icon('message-warning'),node('span',label))
  body.hidden=!expanded
  copy.append(toggle)
  head.append(copy)
  group.append(head,body)
  if(tools){
    group.classList.add('connectionNotices')
    copy.append(node('small','The agent can keep working without these tools.'))
    if(connections){
      const open=action('Open Connections',()=>connections(tools),'noticeConnections')
      open.prepend(icon('cog'))
      open.setAttribute('aria-haspopup','dialog')
      head.append(open)
    }
    const affected=node('small','Affected tools')
    affected.append(node('span',String(tools.size)))
    const list=node('div',null,'affectedTools')
    list.tabIndex=0
    list.setAttribute('role','region')
    list.setAttribute('aria-label','Affected tools')
    for(const [name,auth] of tools){
      const entry=node('div')
      entry.append(node('span',name),node('small',auth?'Sign-in required':'Unavailable'))
      list.append(entry)
    }
    list.onkeydown=e=>{
      const delta={ArrowDown:16,ArrowUp:-16,PageDown:list.clientHeight,PageUp:-list.clientHeight,
        Home:-list.scrollHeight,End:list.scrollHeight}
      if(!Object.hasOwn(delta,e.key))return
      e.preventDefault()
      e.stopPropagation()
      list.scrollTop+=delta[e.key]
    }
    body.append(affected,list)
    if([...tools.values()].some(Boolean))body.append(node('small','After signing in, reconnect when the agent finishes.'))
    body.append(node('small','Provider diagnostics'))
  }
  const diagnostics=new Map()
  for(const row of rows){
    const text=diagnostic(row)
    if(!diagnostics.has(text))diagnostics.set(text,new Set())
    diagnostics.get(text).add(title(row))
  }
  for(const [text,titles] of diagnostics){
    if(!tools||diagnostics.size>1)for(const name of titles)body.append(node('div',name))
    if(text)body.append(node('div',text,'diagnosticText'))
  }
  return group
}
