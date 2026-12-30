// Like file_browser::remote, consume only checkout-relative host pages. A
// remote Markdown or HTML document is source text, never browser content.
const maxEntries=2000,maxBytes=2*1024*1024
const encoder=new TextEncoder()
// Match native filename_parts. Let the stem truncate before the distinguishing tail.
function filenameParts(name){
  const dot=name.lastIndexOf('.')
  if(dot<=0)return [name,'']
  const part=name.lastIndexOf('_',dot)
  const split=part>0&&Array.from(name.slice(part)).length<=12?part:dot
  return [name.slice(0,split),name.slice(split)]
}
function nextPage({next},offset,count){
  if(next!=null&&(!count||next!==offset+count))throw Error('Invalid file page. Reopen Files to retry.')
  return next
}

export function setupFiles({$,el,icon,button,tool,key,target,browse,filename,pane,ready}){
  const page=$('filesPage'),toolbar=el('div',null,'fileToolbar'),tree=el('div',null,'fileTree')
  const project=el('span'),checkout=el('span')
  toolbar.append(icon('git-branch'),project,'/',checkout)
  page.append(toolbar,tree)
  const viewer=el('section'),bar=el('header'),title=el('strong'),source=el('div',null,'source')
  const back=tool('Back to conversation','arrow-left',()=>close(true))
  back.lastChild.remove()
  viewer.id='fileViewer'
  viewer.setAttribute('aria-label','Read-only file viewer')
  viewer.hidden=true
  source.tabIndex=0
  bar.append(back,title)
  viewer.append(bar,source,el('small','Read-only'))
  $('sessionCanvas').append(viewer)

  const expanded=new Map()
  let root,timer,request,selection
  function close(restore=false){
    if(viewer.hidden)return
    request=null
    viewer.hidden=true
    $('center').inert=$('conversationHeader').inert=false
    title.textContent=title.title=''
    source.replaceChildren()
    selection?.removeAttribute('aria-current')
    if(restore){
      if(selection?.isConnected&&selection.closest('#feed'))selection.focus({preventScroll:true})
      else pane.returnFromTool()
    }
    selection=null
  }
  document.addEventListener('keydown',event=>{
    if(viewer.hidden||event.key!=='Escape'||event.defaultPrevented||event.isComposing||
       $('body').hidden||document.querySelector('dialog[open],:popover-open,#rail.open'))return
    event.preventDefault()
    close(true)
  },true)
  async function preview(path,row){
    pane.revealConversation()
    const token=request={}
    selection?.removeAttribute('aria-current')
    selection=row
    row.setAttribute('aria-current','true')
    viewer.hidden=false
    $('center').inert=$('conversationHeader').inert=true
    back.setAttribute('aria-label',back.title=target().session?'Back to conversation':'Back to Home')
    title.textContent=title.title=path
    const retry=button('Retry',()=>preview(path,row))
    source.replaceChildren(el('p','Loading…'))
    source.scrollTop=source.scrollLeft=0
    back.focus({preventScroll:true})
    try{
      let offset=0,text=''
      do{
        const page=await browse({File:path},offset)
        if(request!==token)return
        if(page.preview){
          if(offset||page.next!=null)throw Error('Invalid image preview.')
          const image=el('img')
          image.alt=path
          image.src='data:image/png;base64,'+page.preview
          await image.decode()
          if(request!==token)return
          if(image.naturalWidth>320||image.naturalHeight>320)throw Error('Image preview exceeds the thumbnail limit.')
          source.replaceChildren(image,el('small',page.text))
          return
        }
        const length=encoder.encode(page.text).length
        if(offset+length>maxBytes||offset+length===maxBytes&&page.next!=null)
          throw Error('Preview unavailable. This file exceeds the 2 MiB limit.')
        offset=nextPage(page,offset,length)
        text+=page.text
      }while(offset!=null)
      source.replaceChildren(text?el('pre',text):el('p','Empty file'))
    }catch(error){
      if(request===token)source.replaceChildren(el('p',error.message),retry)
    }
  }

  function entry(path,folder,depth){
    const row=button('',()=>folder?toggle(!root.opened.has(path)):preview(path,row),'treeRow')
    row.style.setProperty('--depth',Math.min(depth,7))
    row.title=path
    const name=filename(path)
    if(!folder){
      const [stem,tail]=filenameParts(name),label=el('span',null,'treeLabel')
      label.append(el('span',stem))
      if(tail)label.append(el('span',tail,'treeTail'))
      row.setAttribute('aria-label',name)
      row.append(icon('file'),label)
      return {row,folder}
    }
    row.append(el('span',name))
    const children=el('div')
    const dir=directory(path,children,depth+1)
    function toggle(open){
      if(open)root.opened.add(path)
      else root.opened.delete(path)
      children.hidden=!open
      row.setAttribute('aria-expanded',String(open))
      row.replaceChildren(icon(open?'chev-down':'chev-right'),icon(open?'folder-open':'folder'),row.lastChild)
      if(open)dir.read()
    }
    row.onkeydown=event=>{
      if(!['ArrowLeft','ArrowRight'].includes(event.key)||event.altKey||event.ctrlKey||event.metaKey)return
      event.preventDefault()
      if(event.key==='ArrowRight'&&!children.hidden)children.querySelector('button')?.focus()
      else toggle(event.key==='ArrowRight')
    }
    toggle(root.opened.has(path))
    return {row,folder,children,dir}
  }
  function directory(path,container,depth){
    const owner=root
    const status=el('small','Loading…'),retry=button('Retry',read,'loadFiles')
    const entries=new Map()
    container.append(status)
    let loading=false,stamp
    async function read(){
      if(loading||owner!==root)return
      loading=true
      owner.pending++
      retry.disabled=true
      try{
        let offset=0
        const rows=new Map()
        do{
          const page=await browse({Directory:path},offset)
          if(owner!==root||!container.isConnected)return
          const count=offset+page.rows.length
          if(count>maxEntries||count===maxEntries&&page.next!=null)
            throw Error('This folder has more than 2,000 entries. Open a smaller folder.')
          offset=nextPage(page,offset,page.rows.length)
          for(let [child,type] of page.rows){
            if(owner.windows)child=child.replaceAll('\\','/')
            const index=child.lastIndexOf('/'),name=child.slice(index+1)
            const parent=index<0?'':child.slice(0,index)
            if(child.startsWith('/')||parent!==path||!name||name.includes('\0')||
              ['.','..'].includes(name)||!['file','folder'].includes(type))throw Error('Invalid directory entry.')
            if(name!=='.git')rows.set(child,type==='folder')
          }
        }while(offset!=null)
        const next=JSON.stringify([...rows])
        retry.remove()
        if(next===stamp&&rows.size){status.remove();return}
        stamp=next
        const nodes=[],focus=container.contains(document.activeElement)?document.activeElement:null
        for(const child of entries.keys())if(!rows.has(child))entries.delete(child)
        for(const [child,folder] of rows){
          if(entries.get(child)?.folder!==folder)entries.set(child,entry(child,folder,depth))
          const item=entries.get(child)
          nodes.push(item.row)
          if(folder)nodes.push(item.children)
        }
        if(!nodes.length){
          status.textContent='Empty folder'
          nodes.push(status)
        }
        container.replaceChildren(...nodes)
        if(focus){
          const nextFocus=focus.isConnected?focus:container.querySelector('button')||page
          nextFocus.focus({preventScroll:true})
        }
      }catch(error){
        if(owner!==root)return
        status.textContent=error.message
        container.append(status,retry)
      }finally{
        owner.pending--
        loading=retry.disabled=false
      }
    }
    function collect(list){
      list.push(read)
      for(const item of entries.values())if(item.folder&&!item.children.hidden)item.dir.collect(list)
    }
    return {read,collect}
  }
  tree.onkeydown=event=>{
    if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key)||event.altKey||event.metaKey||event.ctrlKey)return
    const rows=Array.from(tree.querySelectorAll('button:enabled')).filter(row=>row.offsetHeight)
    const at=rows.indexOf(event.target)
    const i={ArrowDown:at+1,ArrowUp:at-1,Home:0,End:rows.length-1}[event.key]
    event.preventDefault()
    rows[i]?.focus()
  }
  // Rotate one expanded directory at a time. Slow connections never build
  // up a backlog of refresh requests, and unchanged rows keep DOM focus.
  function refresh(){
    if(!root||root.pending||!ready()||document.hidden||!document.hasFocus()||
      !page.getClientRects().length||$('checkoutPanel').inert||$('body').hidden)return
    const list=[]
    root.dir.collect(list)
    list[root.cursor++%list.length]()
  }
  function leave(){
    clearInterval(timer)
    timer=null
    close()
  }
  return {
    preview,
    sync(state){
      const t=target()
      toolbar.title=state.computer
      viewer.setAttribute('aria-label','Read-only file viewer on '+state.computer)
      project.textContent=state.project_details?.[t.project]?.[0]||filename(t.project)
      checkout.textContent=t.project===t.checkout?'Main checkout':filename(t.checkout)
      if(!root){
        const opened=expanded.get(key())||new Set()
        expanded.set(key(),opened)
        root={opened,windows:/^(?:[a-z]:[\\/]|\\\\)/i.test(t.checkout),pending:0,cursor:0}
        root.dir=directory('',tree,0)
        root.dir.read()
      }
      if(!timer)timer=setInterval(refresh,1000)
    },
    leave,reset(clear){
      leave()
      root=null
      if(clear)expanded.clear()
      tree.replaceChildren()
      project.textContent=checkout.textContent=''
    }
  }
}
