// The host supplies the category of each file using Grove's checkout classifier.
export function checkoutChanges({$,el,button,tool,icon,browse,panelAction,show,diffView,current,checkout,
  worktrees,commits,pullRequest,launch,script,changeAction,changeMenu,target}){
  const panel=$('changesPage'),summary=button('',()=>changes('Local changes',files),'localSummary')
  const categories=el('div',null,'categories'),status=el('div',null,'changesStatus')
  const branch=button('',()=>commits(),'currentBranch')
  const reload=tool('Refresh status','refresh',refresh)
  reload.lastChild.remove()
  const retry=button('Retry',refresh),message=el('span')
  status.setAttribute('role','status')
  status.append(message,retry)
  const local=el('div',null,'changesHeading')
  local.append(summary)
  let request=0,files,stamp,menu
  const expanded=new Set()
  function totals(row,items,count=true){
    const sum=field=>items.reduce((n,f)=>n+(f[field]||0),0)
    if(count){
      const label=row===summary&&panel.classList.contains('conversationChanges')?
        items.length+(items.length===1?' file':' files'):items.length
      row.append(el('span',label,'fileCount'))
    }
    const added=sum('added'),removed=sum('removed')
    row.append(el('span',added?'+'+added:'','additions'),el('span',removed?'−'+removed:'','deletions'))
    return row
  }
  function changes(title,items){
    show(title,null,'viewer')
    for(const file of items){
      const row=panelAction('file',file.path,async()=>{
        const version=show(file.path,()=>changes(title,items),'viewer',title)
        try{
          const patch=JSON.parse((await browse({WorkingPatch:file.path})).text)
          if(!current(version))return
          const pane=document.getElementById('pane')
          if(!patch.Text){
            pane.append(el('p',patch==='Binary'?'Binary file':'This diff is too large to display.'))
            return
          }
          const lines=[]
          for(const h of patch.Text.hunks){
            lines.push('@@ -'+h.old_start+' +'+h.new_start+' @@ '+h.header)
            for(const line of h.lines)lines.push(({Add:'+',Del:'-',Context:' '})[line.kind]+line.text.replace(/\n$/,''))
          }
          pane.append(lines.length?diffView(lines.join('\n')):el('p','No line changes'))
        }catch(error){if(current(version))document.getElementById('pane').append(el('p',error.message))}
      },'file')
      $('pane').append(totals(row,[file],false))
    }
  }
  function paint(){
    categories.replaceChildren()
    for(const name of ['Code','Tests','Docs','Config','Uncategorized']){
      const items=files.filter(f=>f.group===name)
      if(!items.length)continue
      const children=new Set(items.map(f=>f.child).filter(Boolean))
      const row=el('div',null,'category')
      if(children.size){
        const toggle=button('',()=>{
          if(expanded.has(name))expanded.delete(name)
          else expanded.add(name)
          paint()
          categories.querySelector('[data-group="'+name+'"]').focus({preventScroll:true})
        },'categoryToggle')
        toggle.dataset.group=name
        toggle.setAttribute('aria-label',name+' subcategories')
        toggle.setAttribute('aria-expanded',String(expanded.has(name)))
        toggle.append(icon(expanded.has(name)?'chev-down':'chev-right'))
        row.append(toggle)
      }
      const open=button('',()=>changes(name,items))
      open.append(el('span',name))
      row.append(totals(open,items))
      categories.append(row)
      if(expanded.has(name))for(const child of children){
        const subset=items.filter(f=>f.child===child)
        const sub=el('div',null,'category child')
        const open=button('',()=>changes(child,subset))
        open.append(el('span',child))
        sub.append(totals(open,subset))
        categories.append(sub)
      }
    }
  }
  function renderSummary(){
    summary.replaceChildren(icon('diff'),el('span','Local changes'))
    summary.disabled=!files?.length
    summary.setAttribute('aria-label',files?.length?'View local changes, '+files.length+' files':'Local changes')
    if(files?.length)totals(summary,files)
    else summary.append(el('span',files?'Clean':'Loading…','fileState'))
  }
  async function refresh(){
    if(!panel.contains(summary))return
    const id=++request
    reload.disabled=true
    status.hidden=true
    renderSummary()
    try{
      const page=await browse('WorkingFiles')
      if(id!==request)return
      files=JSON.parse(page.text).map((file,i)=>({...file,group:page.rows[i]?.[0]||'Uncategorized',child:page.rows[i]?.[1]}))
      renderSummary()
      paint()
    }catch(error){
      if(id!==request)return
      message.textContent=(files?'Refresh failed. Showing the last result. ':'')+error.message
      if(!files)summary.querySelector('.fileState').textContent=''
      status.hidden=false
    }finally{if(id===request)reload.disabled=false}
  }
  function overflow(scope){
    const title=scope==='local'?'Local changes':'Pull request'
    const more=tool(title+' actions','more',async()=>{
      if(menu?.matches(':popover-open'))menu.hidePopover()
      menu=el('div',null,'changeMenu')
      menu.popover='auto'
      menu.setAttribute('aria-label',title+' actions')
      const popup=menu
      const close=()=>{popup.hidePopover();more.focus({preventScroll:true})}
      popup.append(el('span','Checking changes…'))
      popup.ontoggle=()=>{
        const open=popup.matches(':popover-open')
        more.setAttribute('aria-expanded',String(open))
        if(!open)popup.remove()
      }
      popup.onkeydown=e=>{
        if(e.key==='Escape'){e.preventDefault();close()}
        else if(['ArrowDown','ArrowUp','Home','End'].includes(e.key)){
          e.preventDefault()
          const first=popup.firstChild,last=popup.lastChild
          ;(e.key==='Home'||!['End'].includes(e.key)&&document.activeElement===last?first:last).focus()
        }
      }
      more.after(popup)
      popup.showPopover()
      function position(){
        const r=more.getBoundingClientRect()
        popup.style.left=Math.max(8,r.right-popup.offsetWidth)+'px'
        popup.style.top=(r.bottom+popup.offsetHeight+8>innerHeight?r.top-popup.offsetHeight-4:r.bottom+4)+'px'
      }
      position()
      let rows
      try{rows=await changeMenu(scope)}
      catch(error){
        if(popup.matches(':popover-open')){close();throw error}
        return
      }
      if(!popup.matches(':popover-open')||popup!==menu)return
      popup.replaceChildren()
      const actions=[['Review changes','eye','/review','review'],['Describe changes','edit','/describe-changes','description']]
      actions.forEach(([create,glyph,command,name],index)=>{
        const row=rows[index]
        const label=row?'Open '+name+(row.session?' progress':''):create
        popup.append(tool(label,glyph,()=>{close();return changeAction(command+' '+scope,row)}))
      })
      position()
      popup.firstChild.focus()
    })
    more.className='paneMore'
    more.setAttribute('aria-haspopup','true')
    more.setAttribute('aria-expanded','false')
    more.lastChild.remove()
    return more
  }
  function sync(state){
    const {project,checkout:path,session}=target()
    const scripts=state.project_scripts?.[project]||[]
    const name=state.checkouts[project]?.find(([p])=>p===path)?.[1]||state.session_cards[session]?.branch||'Commit history'
    const next=JSON.stringify([name,scripts,!!state.conversation,!!session])
    if(next===stamp)return
    stamp=next
    function section(...items){
      const block=el('div',null,'checkoutGroup')
      block.append(...items)
      return block
    }
    panel.classList.toggle('conversationChanges',!!session)
    const launchers=[tool('Terminal','terminal',launch),tool('Worktrees','across-worktrees',worktrees)]
    const shortcuts=[session?section(el('strong','Tools'),...launchers):section(...launchers)]
    if(scripts.length){
      const actions=[el('strong','Scripts'),...scripts.map(([id,name])=>tool(name,'play',()=>script(id,name)))]
      if(session)shortcuts[0].append(...actions)
      else shortcuts.push(section(...actions))
    }
    branch.replaceChildren(icon('git-branch'),el('span',name))
    branch.title='View commit history for '+name
    const title=el('div',null,'branchLine')
    title.append(branch,reload)
    const pull=el('div',null,'branchLine')
    pull.append(tool('View pull request','git-pull-request',pullRequest))
    local.replaceChildren(summary)
    if(state.conversation){
      local.append(overflow('local'))
      pull.append(overflow('pr'))
    }
    const git=tool('Git actions',session?'git':'chev-right',checkout)
    const blocks=[section(title),section(local,status,categories)]
    if(session){
      git.className='gitActions'
      git.append(icon('chev-right'))
      blocks.push(section(pull,git))
    }else blocks.push(section(pull),section(git))
    panel.replaceChildren(...(session?[...blocks,...shortcuts]:[...shortcuts,...blocks]))
    refresh()
  }
  return {sync,refresh,reset(){
    request++
    files=stamp=null
    expanded.clear()
    menu?.remove()
    panel.replaceChildren()
    categories.replaceChildren()
  }}
}
