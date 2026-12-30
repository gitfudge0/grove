// Only host-projected, revision-bound tokens can request image bytes. Markdown
// itself is never assigned to an image URL, even in a full-access session.
export function setupPreviews({el,button,icon,full,key,filename,target,openFile,read}){
  const cache=new Map(),expanded=new Set()
  let owner={},dialog,size=0
  const valid=stamp=>stamp===owner&&full()
  const observer=new IntersectionObserver(entries=>{
    for(const {target,isIntersecting} of entries){
      if(isIntersecting||!target.isConnected)observer.unobserve(target)
      if(isIntersecting&&target.isConnected)target.loadPreview()
    }
  },{rootMargin:'240px'})
  function reset(){
    owner={}
    observer.disconnect()
    cache.clear()
    expanded.clear()
    size=0
    dialog?.close()
  }

  // Bound the cache across repaints of an active turn. Image nodes keep their
  // own data when an entry is evicted, including the open viewer.
  async function image(item){
    const stamp=owner,t={...target()},destination=key()
    if(!valid(stamp)||!t.project||!item.id?.startsWith('preview:'))throw Error('Preview unavailable')
    if(cache.has(item.id))return cache.get(item.id)
    const current=()=>valid(stamp)&&key()===destination
    const pending=read(item.id,t,current).then(async result=>{
      if(!result||!current())throw Error('Session changed')
      const {data}=result
      const header=new DataView(data)
      if(header.getUint32(0)!==0x89504e47||header.getUint32(4)!==0x0d0a1a0a||
         header.getUint32(16)>2048||header.getUint32(20)>2048)throw Error('Invalid image')
      const url=await new Promise((resolve,reject)=>{
        const reader=new FileReader()
        reader.onload=()=>resolve(reader.result)
        reader.onerror=reject
        reader.readAsDataURL(new Blob([data],{type:'image/png'}))
      })
      if(!current())throw Error('Session changed')
      size+=url.length
      pending.lengthBytes=url.length
      for(const [id,value] of cache){
        if(size<=32*1024*1024)break
        if(value.lengthBytes){size-=value.lengthBytes;cache.delete(id)}
      }
      return url
    })
    cache.set(item.id,pending)
    try{return await pending}
    catch(error){if(cache.get(item.id)===pending)cache.delete(item.id);throw error}
  }

  function label(item){return item.alt||filename(item.source||'')||'Image'}
  function sourceButton(item){
    const name=filename(item.source)
    const control=button('',()=>{if(full())openFile(item.source,control)},'previewSource')
    control.title='Open '+item.source
    control.setAttribute('aria-label',control.title)
    control.append(el('span',name),icon('external-link'))
    return control
  }
  function gallery(items){
    const group=el('div',null,'previewGroup'),grid=el('div',null,'previewGrid')
    grid.dataset.columns=Math.min(3,items.length)
    group.append(grid)
    const token=items[0].id||items[0]
    function tile(item,n){
      const card=el('div',null,'previewTile'),slot=el('div',null,'previewSlot')
      const alt=label(item),stamp=owner
      card.append(slot)
      if(item.alt&&item.alt!==filename(item.source||''))card.append(el('small',item.alt))
      if(item.source&&full()&&(!n||!items.every(x=>x.source===item.source)))card.append(sourceButton(item))
      if(!item.id||!full()){
        slot.append(el('small',item.restricted?'Preview requires full checkout access.':'Preview unavailable. Only checkout images can be shown.'))
        return card
      }
      slot.textContent='Loading preview…'
      slot.loadPreview=async()=>{
        slot.textContent='Loading preview…'
        const img=el('img')
        img.alt=alt
        try{
          img.src=await image(item)
          await img.decode()
          if(!slot.isConnected||!valid(stamp))return
          const open=button('',()=>view(items,n,open),'previewOpen')
          open.setAttribute('aria-label','Enlarge '+alt)
          open.title='Enlarge '+alt
          open.append(img,icon('expand-all'))
          const pane=slot.closest('#content')
          const atEnd=pane&&pane.scrollHeight-pane.clientHeight-pane.scrollTop<=20
          slot.replaceChildren(open)
          if(atEnd&&!dialog?.open)pane.scrollTop=pane.scrollHeight
        }catch{
          if(!slot.isConnected||!valid(stamp))return
          slot.replaceChildren(el('small','Preview unavailable.'),button('Retry',slot.loadPreview))
        }
      }
      observer.observe(slot)
      return card
    }
    let toggle
    function fill(){
      const all=token&&expanded.has(token)
      const count=all?items.length:Math.min(3,items.length)
      while(grid.childElementCount>count)grid.lastChild.remove()
      for(let i=grid.childElementCount;i<count;i++)grid.append(tile(items[i],i))
      if(toggle){
        toggle.textContent=all?'Collapse gallery':'Show all '+items.length+' images'
        toggle.setAttribute('aria-expanded',String(!!all))
      }
    }
    if(items.length>3){
      toggle=button('',()=>{
        if(expanded.has(token))expanded.delete(token)
        else expanded.add(token)
        fill()
      },'previewToggle')
      group.append(toggle)
    }
    fill()
    return group
  }
  function render(row,prose){
    const {text,grovePreviews:items}=row,body=el('div',null,'prose')
    let offset=0
    const append=value=>{if(value.trim())body.append(...prose(value).childNodes)}
    for(let i=0;i<items.length;){
      const start=i
      append(text.slice(offset,items[i].start))
      do{offset=items[i++].end}while(i<items.length&&!text.slice(offset,items[i].start).trim())
      body.append(gallery(items.slice(start,i)))
    }
    append(text.slice(offset))
    return body
  }

  function view(items,at,trigger){
    const stamp=owner
    if(!valid(stamp))return
    const modal=dialog=el('dialog',null,'previewViewer')
    const toolbar=el('div',null,'previewToolbar'),title=el('strong'),stage=el('div',null,'previewStage')
    const controls=el('div',null,'previewControls'),position=el('span')
    let zoom=1,img,drag
    function tool(name,glyph,run){
      const control=button('',run)
      control.title=name
      control.setAttribute('aria-label',name)
      control.append(icon(glyph))
      return control
    }
    const close=tool('Close preview','close',()=>modal.close())
    const previous=tool('Previous image','chev-left',()=>show(at-1)),next=tool('Next image','chev-right',()=>show(at+1))
    const minus=tool('Zoom out','minus',()=>scale(zoom-1)),plus=tool('Zoom in','plus',()=>scale(zoom+1))
    const fit=button('Fit',()=>scale(1))
    if(items.length>1)controls.append(previous,position,next)
    controls.append(minus,fit,plus)
    const source=button('Open file',()=>{
      const item=items[at]
      if(!valid(stamp)||!item.source)return
      modal.close()
      openFile(item.source,trigger)
    })
    toolbar.append(title,source,close)
    modal.append(toolbar,stage,controls)
    document.body.append(modal)
    function scale(value){
      if(!img?.naturalWidth)return
      zoom=Math.max(1,Math.min(5,value))
      const x=(stage.scrollLeft+stage.clientWidth/2)/stage.scrollWidth
      const y=(stage.scrollTop+stage.clientHeight/2)/stage.scrollHeight
      const ratio=Math.min(1,stage.clientWidth/img.naturalWidth,stage.clientHeight/img.naturalHeight)
      img.style.width=Math.floor(img.naturalWidth*ratio*zoom)+'px'
      img.style.cursor=zoom===1?'zoom-in':'grab'
      stage.scrollLeft=x*stage.scrollWidth-stage.clientWidth/2
      stage.scrollTop=y*stage.scrollHeight-stage.clientHeight/2
      minus.disabled=zoom===1
      plus.disabled=zoom===5
      fit.textContent=zoom===1?'Fit':zoom+'× · Fit'
    }
    async function show(index){
      if(index<0||index>=items.length)return
      at=index
      const item=items[at],picture=img=el('img')
      source.hidden=!item.source||!full()
      source.title=item.source?'Open '+item.source:''
      picture.alt=title.textContent=label(item)
      modal.setAttribute('aria-label',label(item))
      position.textContent=(at+1)+' / '+items.length
      previous.disabled=at===0
      next.disabled=at===items.length-1
      minus.disabled=plus.disabled=fit.disabled=true
      stage.textContent='Loading preview…'
      try{
        picture.src=await image(item)
        await picture.decode()
        if(!valid(stamp)||!modal.open||picture!==img)return
        picture.draggable=false
        stage.replaceChildren(picture)
        fit.disabled=false
        scale(1)
      }catch{
        if(!valid(stamp)||!modal.open||picture!==img)return
        stage.replaceChildren(el('span','Preview unavailable.'))
        if(item.id)stage.append(button('Retry',()=>show(at)))
      }
    }
    stage.onpointerdown=e=>{
      if(e.target!==img||e.button!==0)return
      img.setPointerCapture(e.pointerId)
      drag=[e.clientX,e.clientY,stage.scrollLeft,stage.scrollTop]
    }
    stage.onpointermove=e=>{
      if(!drag)return
      stage.scrollLeft=drag[2]+drag[0]-e.clientX
      stage.scrollTop=drag[3]+drag[1]-e.clientY
    }
    stage.onpointerup=e=>{
      if(drag&&Math.hypot(drag[0]-e.clientX,drag[1]-e.clientY)<5)scale(zoom===1?2:1)
      drag=null
    }
    stage.onpointercancel=()=>drag=null
    stage.onclick=e=>{if(e.target===stage)modal.close()}
    modal.onkeydown=e=>{
      if(e.altKey||e.ctrlKey||e.metaKey)return
      if(e.key==='ArrowLeft')previous.click()
      else if(e.key==='ArrowRight')next.click()
      else if(e.key==='+'||e.key==='=')plus.click()
      else if(e.key==='-')minus.click()
      else if(e.key==='0')fit.click()
      else return
      e.preventDefault()
    }
    const resize=new ResizeObserver(()=>scale(zoom))
    modal.onclose=()=>{
      resize.disconnect()
      modal.remove()
      if(dialog===modal)dialog=null
      if(stamp===owner&&trigger.isConnected)trigger.focus({preventScroll:true})
    }
    modal.showModal()
    resize.observe(stage)
    show(at)
  }
  return {render,reset}
}
