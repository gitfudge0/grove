// The host supplies the category of each file using Grove's checkout classifier.
export function checkoutChanges({el,button,tool,icon,browse,panelAction,show,diffView,current,checkout}){
  const summary=tool('View changes','diff',checkout)
  const categories=el('div',null,'categories')
  let request=0,files=[]
  const expanded=new Set()
  function totals(row,items){
    const sum=field=>items.reduce((n,f)=>n+f[field],0)
    row.append(el('span','+'+sum('added'),'additions'),el('span','−'+sum('removed'),'deletions'))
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
      document.getElementById('pane').append(totals(row,[file]))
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
      row.append(totals(button(name,()=>changes(name,items)),items))
      categories.append(row)
      if(expanded.has(name))for(const child of children){
        const subset=items.filter(f=>f.child===child)
        const sub=el('div',null,'category child')
        sub.append(totals(button(child,()=>changes(child,subset)),subset))
        categories.append(sub)
      }
    }
  }
  async function refresh(){
    const id=++request
    try{
      const page=await browse('WorkingFiles')
      if(id!==request||!summary.isConnected)return
      files=JSON.parse(page.text).map((file,i)=>({...file,group:page.rows[i]?.[0],child:page.rows[i]?.[1]}))
      summary.replaceChildren(icon('unified'),files.length+(files.length===1?' file':' files'))
      totals(summary,files)
      summary.title='View changes'
      summary.onclick=files.length?()=>changes('Local changes',files):checkout
      paint()
    }catch(error){
      if(id!==request||!summary.isConnected)return
      categories.replaceChildren()
      summary.replaceChildren(icon('diff'),'View changes')
      summary.onclick=checkout
      summary.title=error.message
    }
  }
  return {summary,categories,refresh}
}
