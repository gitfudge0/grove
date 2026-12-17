// The file input is only a chooser. A second selection must append to the
// current draft, and cancelling a chooser must leave that draft untouched.
export function setupAttachments({$,el,button,icon,draftKey,notice,updateSend,editing,attachmentData,storage,bytes}){
  const drafts=new Map()
  const field=$('draft'),picker=$('attachments'),tray=$('fileList')
  const urls=[]
  let destination,previous=''
  const current=()=>drafts.get(draftKey())||[]
  const image=file=>/^image\/(png|jpeg|webp|gif)$/i.test(file.type)
  // Keep image data in this tab only. Leave space for text drafts and
  // settings, and never persist the contents of ordinary local files.
  const imageKey=key=>'grove:images:'+key
  const infoKey=key=>'grove:attachments:'+key
  const warning=$('attachmentWarning')
  function forget(key){
    storage.removeItem(imageKey(key))
    storage.removeItem(infoKey(key))
  }
  function rememberRanges(key,entries){
    if(!entries.length)return
    const info=entries.map(({start,label})=>label?[label,start]:null)
    try{storage.setItem(infoKey(key),JSON.stringify(info))}catch{}
  }
  async function remember(key,entries){
    forget(key)
    rememberRanges(key,entries)
    const images=entries.filter(item=>item.label)
    if(!images.length)return
    try{
      const budget=2*1024*1024
      if(images.reduce((sum,item)=>sum+item.file.size,0)>budget)throw Error()
      const data=await Promise.all(images.map(({file})=>attachmentData(file)))
      if(drafts.get(key)!==entries)return
      const value=JSON.stringify(data)
      const used=Object.keys(storage).filter(k=>k.startsWith('grove:images:'))
        .reduce((sum,k)=>sum+storage.getItem(k).length,0)
      if(value.length+used>budget)throw Error()
      storage.setItem(imageKey(key),value)
    }catch{
      if(drafts.get(key)===entries&&draftKey()===key)
        warning.textContent='Images are available now. Reattach them if you reload this tab.'
    }
  }
  function restore(){
    const key=draftKey()
    warning.textContent=''
    if(!drafts.has(key)&&storage.getItem(infoKey(key))){
      const info=JSON.parse(storage.getItem(infoKey(key)))
      const labels=info.filter(Boolean)
      const entries=[]
      try{
        const data=JSON.parse(storage.getItem(imageKey(key))||'[]')
        if(data.length===labels.length){
          for(const [index,[label,start]] of labels.entries()){
            const [,type,encoded]=data[index].match(/^data:(image\/(?:png|jpeg|webp|gif));base64,(.+)$/i)
            const file=new File([bytes(encoded)],label,{type})
            entries.push({file,label,start:start!=null&&field.value.startsWith(label,start)?start:null})
          }
        }
      }catch{entries.length=0}
      if(entries.length)drafts.set(key,entries)
      else{
        for(const [label,start] of labels.sort((a,b)=>b[1]-a[1])){
          if(start!=null&&field.value.startsWith(label,start))
            field.setRangeText('',start,start+label.length,'preserve')
        }
        storage.setItem(key,field.value)
      }
      const missing=info.length-entries.length
      if(missing){
        // A consumed missing token must never remove later text on another reload.
        if(entries.length)rememberRanges(key,entries)
        else forget(key)
        warning.textContent=missing===1?'Reattach 1 file after reload.':'Reattach '+missing+' files after reload.'
      }
    }
    render()
  }
  function clear(){
    for(const url of urls)URL.revokeObjectURL(url)
    urls.length=0
    tray.replaceChildren()
    picker.value=''
    previous=''
    field.imageTokens=[]
  }
  function syncTokens(){
    const entries=current()
    const text=field.value
    // Retain only generated labels whose source range survived the edit.
    // Ordinary prose containing "Image 1" is never a removal target.
    if(entries.length&&previous!==text){
      let left=0,right=0
      const limit=Math.min(previous.length,text.length)
      while(left<limit&&previous[left]===text[left])left++
      while(right<limit-left&&previous.at(-1-right)===text.at(-1-right))right++
      for(const entry of entries){
        if(entry.start==null||entry.start+entry.label.length<=left)continue
        if(entry.start>=previous.length-right)entry.start+=text.length-previous.length
        else entry.start=null
      }
    }
    if(previous!==text&&entries.length)rememberRanges(draftKey(),entries)
    previous=text
    field.imageTokens=entries.filter(entry=>entry.start!=null)
  }
  function render(){
    clear()
    previous=field.value
    syncTokens()
    const entries=current()
    for(const entry of entries){
      const {file}=entry
      const chip=el('div',null,'attachment')
      const remove=button('',()=>removeEntry(entry))
      remove.type='button'
      remove.append(icon('close'))
      remove.setAttribute('aria-label','Remove '+(entry.label||file.name))
      if(image(file)){
        chip.classList.add('image')
        const preview=el('img')
        preview.alt=entry.label||file.name
        preview.src=URL.createObjectURL(file)
        urls.push(preview.src)
        chip.append(preview)
      }else{
        const name=el('span',file.name)
        name.title=file.name
        chip.append(icon('file'),name)
      }
      chip.append(remove)
      tray.append(chip)
    }
  }
  function replace(entries){
    if(entries.length)drafts.set(draftKey(),entries)
    else drafts.delete(draftKey())
    warning.textContent=''
    remember(draftKey(),entries)
    render()
    field.dispatchEvent(new Event('input',{bubbles:true}))
  }
  function removeEntry(entry){
    const entries=current()
    if(!entries.includes(entry))return
    const remaining=entries.filter(item=>item!==entry)
    if(entry.label){
      const edits=[]
      let number=0
      for(const item of entries){
        if(!item.label)continue
        const label=item===entry?'':'Image '+(++number)
        if(item.start!=null&&item.label!==label&&field.value.slice(item.start,item.start+item.label.length)===item.label)
          edits.push({start:item.start,end:item.start+item.label.length,label})
        item.label=label
      }
      for(const {start,end,label} of edits.sort((a,b)=>b.start-a.start)){
        field.setRangeText(label,start,end,'preserve')
        for(const item of remaining)if(item.start>=end)item.start+=label.length-(end-start)
      }
    }
    replace(remaining)
    field.focus({preventScroll:true})
  }
  function add(files){
    if(!files.length||editing())return
    const entries=current().slice()
    const total=[...entries.map(entry=>entry.file),...files]
    if(total.length>256||total.reduce((n,f)=>n+f.size,0)>20*1024*1024)
      return notice('Attach at most 256 files and 20 MiB.')
    if(total.filter(image).length>10)return notice('Attach at most 10 images.')
    if(files.some(file=>file.type.startsWith('image/')&&!image(file)))
      return notice('Attach a PNG, JPEG, WebP or GIF image.')
    const cursor=field.selectionEnd
    let inserted='',count=entries.filter(entry=>entry.label).length
    for(const file of files){
      const entry={file}
      if(image(file)){
        if(!inserted&&cursor&&!/\s/.test(field.value[cursor-1]))inserted=' '
        entry.start=cursor+inserted.length
        entry.label='Image '+(++count)
        inserted+=entry.label+' '
      }
      entries.push(entry)
    }
    if(inserted){
      for(const entry of current())if(entry.start!=null&&entry.start>=cursor)entry.start+=inserted.length
      field.setRangeText(inserted,cursor,cursor,'end')
    }
    replace(entries)
    tray.scrollTop=tray.scrollHeight
    field.focus({preventScroll:true})
  }
  field.addEventListener('input',syncTokens,{capture:true})
  picker.onclick=()=>{destination=draftKey()}
  picker.onchange=()=>{
    const files=Array.from(picker.files)
    picker.value=''
    if(destination!=null&&destination!==draftKey())return notice('Destination changed. Select the files again.')
    add(files)
  }
  function receive(event,transfer){
    if(!transfer?.files.length)return
    event.preventDefault()
    add(Array.from(transfer.files))
  }
  field.onpaste=e=>receive(e,e.clipboardData)
  $('composer').ondragover=e=>{if(e.dataTransfer.types.includes('Files'))e.preventDefault()}
  $('composer').ondrop=e=>receive(e,e.dataTransfer)
  return {current,restore,replace,
    reset(switching){
      clear()
      warning.textContent=''
      if(!switching){
        drafts.clear()
        for(const name of Object.keys(storage))if(name.startsWith('grove:images:'))storage.removeItem(name)
      }
    },
    confirm(item){
      if(!item.files.length||drafts.get(item.key)!==item.files)return
      drafts.delete(item.key)
      forget(item.key)
      if(item.key===draftKey()){clear();warning.textContent='';updateSend()}
    }
  }
}
