// Only host-projected, revision-bound tokens can request image bytes. Markdown
// itself is never assigned to an image URL, even in a full-access session.
export function setupPreviews({el,button,icon,full,key,filename,target,openFile,read}){
  const cache=new Map()
  let owner={},dialog,size=0
  const valid=(stamp,publication=false)=>stamp===owner&&(publication||full())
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
    size=0
    dialog?.close()
  }

  // Bound the cache across repaints of an active turn. Image nodes keep their
  // own data when an entry is evicted, including the open viewer.
  async function image(item,publication=false){
    const stamp=owner,t={...target()},destination=key()
    if(!valid(stamp,publication))throw Error('Preview unavailable')
    if(publication?!/^screenshot(-full)?:[\w-]+$/.test(item.id):!t.project||!item.id?.startsWith('preview:'))
      throw Error('Preview unavailable')
    if(cache.has(item.id))return cache.get(item.id)
    const current=()=>valid(stamp,publication)&&key()===destination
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
  // Only authored, complete markers opt into a special layout. Preserve
  // ordinary alt text literally, including incomplete chart captions.
  function layout(item){
    const alt=(item.alt||'').trim()
    if(alt.startsWith('Chart · ')){
      const [name,...rest]=alt.slice('Chart · '.length).split(' | ')
      const finding=rest.join(' | ').trim()
      if(name.trim()&&finding)return {...item,alt:name.trim(),finding,layout:'chart'}
    }
    if(alt.startsWith('Related · ')){
      const name=alt.slice('Related · '.length).trim()
      if(name)return {...item,alt:name,layout:'related'}
    }
    return item
  }
  // Each row shares an image height. Assign grid positions without moving
  // nodes so resizing and late decodes never detach a focused image.
  function arrange(tiles,width){
    if(!width)return
    const narrow=width<570,gap=12
    let row=1
    function place(items,orphan=false){
      const sum=items.reduce((total,item)=>total+item.ratio,0)
      const height=Math.min(Math.max(100,Math.min(...items.map(item=>item.height))),300,
        (width-gap*(items.length-1))/sum)
      const cap=orphan?Math.max(1,(width-gap)/2):width
      let left=0
      for(const {card,ratio} of items){
        const size=Math.min(width,Math.max(80,ratio*height),cap)
        if(left+size>width+0.01){row++;left=0}
        card.style.gridArea=row+' / 1'
        card.style.marginLeft=left+'px'
        card.style.width=size+'px'
        left+=size+gap
      }
      row++
    }
    for(let i=0;i<tiles.length;i+=3){
      const chunk=tiles.slice(i,i+3)
      if(narrow&&chunk.length===3){
        const split=chunk[0].ratio>=1.3?1:2
        place(chunk.slice(0,split))
        place(chunk.slice(split),split===2)
      }else if(narrow&&chunk.length===2&&chunk.every(tile=>tile.ratio>=1.3)){
        chunk.forEach(tile=>place([tile]))
      }else place(chunk)
    }
  }
  function overlay(){
    const corner=el('span',null,'previewCorner')
    corner.append(icon('zen'))
    return corner
  }
  function gallery(items){
    const group=el('div',null,'previewGroup'),stamp=owner
    const first=items[0],count=items.length
    const mode=first.layout||(count===1?'single':count===2?'pair':'series')
    const grid=el('div',null,'previewGrid')
    group.dataset.layout=mode
    group.append(grid)
    const tiles=[]
    const rows=count>1
    function tile(n){
      const item=items[n],alt=label(item)
      const card=el('div',null,'previewTile'),slot=el('div',null,'previewSlot')
      const caption=el('div',null,'previewCaption'),identity=el('div')
      const cell={card,ratio:1,height:300}
      tiles.push(cell)
      identity.append(el('strong',alt))
      if(mode==='related')identity.append(el('small','Related screenshot'))
      if(item.source&&full()&&(mode!=='pair'||n===0||item.source!==first.source))
        identity.append(sourceButton(item))
      caption.append(identity)
      if(mode==='related')caption.append(icon('chev-right'))
      card.append(slot,caption)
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
          const aspect=img.naturalWidth/img.naturalHeight
          if(aspect>=0.8&&aspect<=1.5)open.classList.add('previewCompact')
          open.append(img)
          if(mode==='related')card.onclick=event=>{
            if(!event.target.closest('button'))open.click()
          }
          const pane=slot.closest('#content')
          const atEnd=pane&&pane.scrollHeight-pane.clientHeight-pane.scrollTop<=20
          if(!first.layout){
            open.append(overlay())
            const dimensions=el('small',img.naturalWidth+' × '+img.naturalHeight)
            dimensions.title='Preview dimensions in pixels'
            identity.firstChild.after(dimensions)
            if(rows){
              cell.ratio=Math.max(.5,Math.min(4,aspect))
              cell.height=img.naturalHeight
              arrange(tiles,grid.clientWidth)
            }
          }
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
    items.forEach((_,n)=>grid.append(tile(n)))
    if(mode==='chart')grid.append(el('div',first.finding,'previewFinding'))
    if(rows){
      // The observer is local to the group and lives only as long as the grid.
      let width
      new ResizeObserver(([entry])=>{
        if(width===entry.contentRect.width)return
        width=entry.contentRect.width
        arrange(tiles,width)
      }).observe(grid)
    }
    return group
  }
  function render(row,prose){
    const {text}=row,items=row.grovePreviews.map(layout),body=el('div',null,'prose')
    let offset=0
    const append=value=>{if(value.trim())body.append(...prose(value).childNodes)}
    for(let i=0;i<items.length;){
      const start=i
      append(text.slice(offset,items[i].start))
      do{offset=items[i++].end}while(i<items.length&&!items[start].layout&&!items[i].layout&&!text.slice(offset,items[i].start).trim())
      body.append(gallery(items.slice(start,i)))
    }
    append(text.slice(offset))
    return body
  }

  // Only a row in the authenticated artifact inventory can request this
  // treatment. Markdown and checkout previews retain their own access checks.
  function publication(row,openArtifact){
    const card=el('div',null,'publicationCard'),head=el('div',null,'publicationHead')
    const identity=el('div'),slot=el('div',null,'previewSlot'),stamp=owner,destination=key()
    const active=()=>valid(stamp,true)&&destination===key()&&slot.isConnected
    const open=button(row.is_plan?'Review plan':'Open artifact',()=>{if(active())return openArtifact(row)})
    open.prepend(icon('zen'))
    identity.append(el('strong',row.title),el('small',row.plan_label||'HTML artifact'))
    head.append(icon('file'),identity,open)
    card.append(slot,head)
    slot.textContent='Preparing screenshot…'
    slot.loadPreview=async(attempt=0)=>{
      if(!active())return
      delete card.dataset.offline
      slot.textContent='Preparing screenshot…'
      try{
        const img=el('img')
        img.alt='Screenshot of '+row.title
        img.src=await image({id:'screenshot:'+row.id},true)
        await img.decode()
        if(!active())return
        const inspect=button('',()=>{if(active())view([{id:'screenshot-full:'+row.id,alt:row.title}],0,inspect,true)},'previewOpen')
        inspect.setAttribute('aria-label','Enlarge screenshot of '+row.title)
        inspect.append(img,overlay())
        const pane=slot.closest('#content')
        const atEnd=pane&&pane.scrollHeight-pane.clientHeight-pane.scrollTop<=20
        slot.replaceChildren(inspect)
        if(atEnd&&!dialog?.open)pane.scrollTop=pane.scrollHeight
      }catch(error){
        if(!active())return
        const waiting=error.message==='Preparing screenshot…'
        if(waiting&&attempt<40){
          setTimeout(()=>slot.loadPreview(attempt+1),Math.min(2000,500+attempt*250))
          return
        }
        const offline=/connection (closed|lost)|reconnect/i.test(error.message)
        if(offline)card.dataset.offline='true'
        const message=offline?'Host offline. Reconnect to load the screenshot.':
          waiting?'Screenshot timed out.':'Screenshot unavailable.'
        slot.replaceChildren(el('small',message),button('Retry',()=>slot.loadPreview()))
      }
    }
    observer.observe(slot)
    return card
  }

  function view(items,at,trigger,publication=false){
    const stamp=owner
    if(!valid(stamp,publication))return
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
        picture.src=await image(item,publication)
        await picture.decode()
        if(!valid(stamp,publication)||!modal.open||picture!==img)return
        picture.draggable=false
        stage.replaceChildren(picture)
        fit.disabled=false
        scale(1)
      }catch{
        if(!valid(stamp,publication)||!modal.open||picture!==img)return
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
  return {render,reset,publication}
}
