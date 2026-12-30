// Preferences and immutable model revisions are local to this browser origin.
// Each pack points to its own verified pair so a VAD update cannot invalidate
// another language. Matching files share a single content-addressed cache entry.
const key='grove:speech'
const day=86400000
const size=files=>Math.ceil(files.reduce((sum,file)=>sum+file.size,0)/1048576)+' MiB'
const read=()=>{
  try{return JSON.parse(localStorage.getItem(key))||{}}catch{return {}}
}
const selected=()=>read().language||'en'
const packs=()=>read().packs||{}
const save=change=>localStorage.setItem(key,JSON.stringify({...read(),...change}))
const names=(catalog,pack)=>catalog.languages.filter(l=>l.pack===pack).map(l=>l.name).join(', ')
function pair(catalog,language){
  return [language.pack,'silero_vad.onnx.gz'].map(name=>catalog.files.find(file=>file.name===name))
}
async function prune(){
  const cache=await caches.open('grove-speech-v2')
  const current=new Set(Object.values(packs()).flat().map(file=>'/speech/cache/'+file.blob+(file.raw?'.raw':'')))
  for(const request of await cache.keys()){
    if(!current.has(new URL(request.url).pathname))await cache.delete(request)
  }
}
// Keep English installations made before the language picker. The previous
// cache stored the VAD uncompressed and has a separate pinned digest.
async function migrate(catalog){
  if(packs()['en-ru-uk.tzf.gz']||!await caches.has('grove-english-v1'))return
  const old=await caches.open('grove-english-v1')
  const files=pair(catalog,catalog.languages.find(l=>l.code==='en'))
  if(files[0].sha256!=='5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53'||
     files[1].sha256!=='4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13')return
  const [model,vad]=await Promise.all([old.match('/english.tzf.gz'),old.match('/silero.onnx')])
  if(!model||!vad)return
  files[1]={...files[1],raw:true,size:2204103,sha256:'f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31'}
  const cache=await caches.open('grove-speech-v2')
  await cache.put('/speech/cache/'+files[0].blob,model)
  await cache.put('/speech/cache/'+files[1].blob+'.raw',vad)
  save({packs:{...packs(),[files[0].name]:files}})
  await caches.delete('grove-english-v1')
}

export function setupSpeechSettings({$,el,allowed,reset}){
  const dialog=$('speechDialog'),language=$('speechLanguage'),entry=$('speechSettings')
  let catalog=read().catalog,job,remove,notice,failed=false,loaded=false
  const current=()=>catalog?.languages.find(l=>l.code===selected())
  const supported=()=>isSecureContext&&window.caches&&window.WebAssembly&&window.DecompressionStream
  function configuration(){
    const item=current()
    return item&&{...item,files:packs()[item.pack]}
  }
  function render(){
    if(!dialog.open)return
    const item=configuration(),files=item&&pair(catalog,item)
    const installed=item?.files,available=files?.every(Boolean)
    const update=installed&&available&&files.some((file,i)=>file.blob!==installed[i].blob)
    const local=packs(),rows=Object.entries(local)
    const updates=new Set(rows.filter(([,assets])=>assets.some(file=>
      catalog?.files.some(next=>next.name===file.name&&next.blob!==file.blob)
    )).map(([pack])=>pack))
    const options=(catalog?.languages||[]).map(l=>new Option(l.name+
      (updates.has(l.pack)?' · Update available':local[l.pack]?' · Installed':''),l.code))
    language.replaceChildren(...options)
    language.value=selected()
    language.disabled=!!job||!!remove||!options.length
    $('speechName').textContent=item?.name||'TinyASR'
    $('speechSize').textContent=available?'TinyASR · '+size(files)+' · '+names(catalog,item.pack):''
    const state=$('speechState')
    state.textContent=installed?update?'Update available':'Installed':item?'Not installed':''
    state.className=update?'update':installed?'installed':''
    const result=updates.size?updates.size+' update'+(updates.size===1?'':'s')+' available':
      rows.length?'All models up to date':'No installed models'
    $('speechChecked').textContent=read().checked?result+' · Last checked '+new Date(read().checked).toLocaleString():'Not checked yet'
    $('speechOn').setAttribute('aria-pressed',String(!!read().daily))
    $('speechOff').setAttribute('aria-pressed',String(!read().daily))
    $('checkSpeech').disabled=!!job||!!remove||!supported()
    $('speechCancel').hidden=!job&&!remove
    $('speechConfirm').hidden=!remove
    $('speechInstall').hidden=!!job||!!remove||!available||!supported()||!!installed&&!update&&!failed
    $('speechInstall').textContent=failed&&installed&&!update?'Repair model':failed?'Try again':installed?'Update model':'Download'
    $('speechReturn').hidden=!!job||!!remove||!installed
    const message=$('speechMessage')
    message.textContent=remove?'Remove '+names(catalog,remove)+'?':notice||
      (update?'A newer model is available':installed?'Ready to dictate':'Download a model to dictate')
    message.classList.toggle('error',failed)
    $('speechDetail').textContent=remove?'All languages in this pack will be removed. Drafts stay intact.':
      installed?'Use the microphone in the composer to start.':'Audio capture stays off during setup.'
    $('speechRevision').textContent=(installed||[]).map(file=>file.name+' · '+file.blob.slice(0,10)).join(' / ')
    $('speechStorage').hidden=!rows.length
    $('speechPacks').replaceChildren(...rows.map(([pack,assets])=>{
      const row=el('div',null,'speechRow'),info=el('div',names(catalog,pack)||pack),button=el('button','Remove model…')
      info.append(el('p',size(assets)+(updates.has(pack)?' · Update available':' · This browser')))
      button.disabled=!!job||!!remove
      if(pack===item?.pack)button.id='speechRemove'
      button.onclick=()=>{remove=pack;render();$('speechCancel').focus()}
      row.append(info)
      if(updates.has(pack)){
        const update=el('button','Update','primary')
        update.disabled=button.disabled
        update.onclick=()=>install(catalog.languages.find(l=>l.pack===pack))
        row.append(update)
      }
      row.append(button)
      return row
    }))
  }
  function stop(){
    job?.abort()
    job=null
    remove=notice=null
    failed=false
    render()
  }
  async function check(live){
    if(!allowed()||job||remove)return
    const task=job=new AbortController()
    notice=live?'Checking TinyASR…':'Loading languages…'
    failed=false
    render()
    try{
      const path=live?'/speech/check':'/speech/catalog'
      const response=await fetch(path,{method:'POST',signal:AbortSignal.any([task.signal,AbortSignal.timeout(30000)])})
      if(!response.ok)throw Error()
      const data=await response.json()
      if(job!==task||!allowed())return
      if(!live)await migrate(data).catch(()=>{})
      if(job!==task||!allowed())return
      if(live||!catalog){
        catalog=data
        save({catalog,...(live?{checked:Date.now()}:{})})
      }
      notice=null
    }catch{
      if(job===task)notice=live?'Couldn’t check TinyASR. Try again.':'Couldn’t load the language catalog.'
    }finally{
      if(job===task){job=null;render()}
    }
  }
  function autoCheck(){
    const {daily,attempt=0,checked=0}=read()
    if(!daily||!allowed()||job||remove||!Object.keys(packs()).length||Date.now()-Math.max(attempt,checked)<day)return
    save({attempt:Date.now()})
    check(true)
  }
  function sync(){
    entry.hidden=!allowed()
    if(!allowed()){
      if(dialog.open)dialog.close()
      if(job)stop()
      loaded=false
    }else if(!loaded&&supported()){
      loaded=true
      check(false).then(autoCheck)
    }
  }
  function open(repair=false){
    if(!allowed())return
    reset()
    if(repair){
      failed=true
      notice='The installed model could not load. Download it again to repair it.'
    }
    if(!supported())notice='Local dictation requires a supported browser on HTTPS or localhost.'
    dialog.showModal()
    render()
    if(!catalog&&supported())check(false)
  }
  function install(item=current()){
    if(job||!allowed())return
    const files=pair(catalog,item)
    const worker=new Worker('/dictation-worker.js')
    const task=job=new AbortController()
    const end=()=>{
      worker.terminate()
      if(job===task)job=null
    }
    task.signal.onabort=end
    failed=false
    notice='Downloading…'
    render()
    const fail=()=>{
      end()
      notice='Installation failed. Check the connection and model compatibility.'
      failed=true
      render()
    }
    worker.onerror=fail
    worker.onmessage=({data})=>{
      if(job!==task)return
      if(data.error)return fail()
      if(data.installed){
        try{save({packs:{...packs(),[item.pack]:files}})}catch{return fail()}
        end()
        prune().catch(()=>{})
        notice=item.name+' model ready'
      }else notice=data.verifying?'Verifying files…':'Downloading '+data.progress+'…'
      render()
    }
    worker.postMessage({install:true,code:item.code,files})
  }
  $('speechInstall').onclick=()=>install()
  $('checkSpeech').onclick=()=>check(true)
  $('speechCancel').onclick=stop
  $('speechConfirm').onclick=()=>{
    const remaining=packs()
    delete remaining[remove]
    save({packs:remaining})
    stop()
    prune().catch(()=>{})
  }
  $('speechOff').onclick=()=>{save({daily:false});render()}
  $('speechOn').onclick=()=>{save({daily:true});render();autoCheck()}
  language.onchange=()=>{save({language:language.value});stop()}
  entry.onclick=()=>open()
  $('closeSpeech').onclick=$('speechReturn').onclick=()=>dialog.close()
  dialog.onclose=()=>{remove=null;if(!job)notice=null}
  window.addEventListener('storage',event=>{
    if(event.key===key){catalog=read().catalog;render()}
  })
  setInterval(autoCheck,3600000)
  return {configuration,open,sync}
}
