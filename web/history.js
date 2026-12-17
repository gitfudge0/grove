import {readOnlyTranscript} from './transcript.js'

// Keep the live canvas mounted and subscribed while reading a closed record.
export function setupHistory({$,el,button,call,select,bytes,rail,narrow,ready}){
  const panel=$('historyRail'),list=$('historyList'),query=$('historyQuery')
  const canvas=$('historyCanvas'),feed=$('historyFeed'),reopen=$('reopen')
  const heading=$('historyCount'),status=$('historyStatus')
  let revision=0,selection=0,timer,selected
  function closePreview(){
    selection++
    selected=null
    canvas.hidden=true
    $('body').hidden=false
    feed.replaceChildren()
    $('historyTitle').textContent=''
    reopen.onclick=null
    list.querySelector('[aria-current=true]')?.setAttribute('aria-current','false')
  }
  function close(){
    clearTimeout(timer)
    revision++
    closePreview()
    panel.hidden=true
    query.value=""
    list.replaceChildren()
    $('historyButton')?.setAttribute('aria-pressed','false')
  }
  function marked(text){
    const node=el('span')
    const term=query.value.trim()
    if(!term){node.textContent=text;return node}
    const escaped=term.replace(/[.*+?^${}()|[\]\\]/g,'\\$&')
    for(const [i,part] of text.split(new RegExp('('+escaped+')','igu')).entries())
      node.append(i%2?el('mark',part):part)
    return node
  }
  async function preview(entry,row){
    const id=++selection
    selected=entry.token
    if(narrow.matches)rail(false)
    if($('headerTaskPanel').matches(':popover-open'))$('headerTaskPanel').hidePopover()
    canvas.hidden=false
    $('body').hidden=true
    $('historyTitle').textContent=entry.title
    $('historyTitle').title=entry.title
    list.querySelector('[aria-current=true]')?.setAttribute('aria-current','false')
    row.setAttribute('aria-current','true')
    feed.replaceChildren()
    status.textContent='Loading conversation…'
    reopen.hidden=!entry.reopen
    reopen.disabled=true
    $('historyBack').focus({preventScroll:true})
    try{
      const decoder=new TextDecoder()
      let offset=0,source=''
      while(true){
        const {History:[encoded,more]}=await call({Archive:{Preview:[entry.token,offset]}})
        if(id!==selection)return
        const chunk=bytes(encoded)
        offset+=chunk.length
        if(!chunk.length||offset>128*1024*1024)throw Error('Invalid history page.')
        source+=decoder.decode(chunk,{stream:more})
        if(!more)break
      }
      const rows=JSON.parse(source)
      const earlier=button('Earlier messages',()=>paint())
      const render=readOnlyTranscript(feed)
      let start=rows.length
      function paint(){
        start=Math.max(0,start-150)
        render(rows.slice(start),entry.provider)
        if(start)feed.prepend(earlier)
      }
      paint()
      canvas.scrollTop=0
      status.textContent=feed.childElementCount?'':'No saved messages.'
      reopen.disabled=false
      reopen.onclick=async()=>{
        if(id!==selection||!ready())return
        reopen.disabled=true
        try{
          const {Started}=await call({Archive:{Reopen:entry.token}},true,entry.target)
          if(id===selection)select({...entry.target,session:Started[1]})
        }
        catch(error){
          if(id===selection){status.textContent=error.message;reopen.disabled=false}
        }
      }
    }catch(error){if(id===selection)status.textContent=error.message}
  }
  async function search(id,offset=0){
    if(id!==revision)return
    const term=query.value.trim()
    try{
      const {Closed:[rows,more]}=await call({Archive:{Search:[term,offset]}})
      if(id!==revision)return
      list.querySelector('.more')?.remove()
      const total=offset+rows.length
      heading.textContent=term?total+(more?'+':'')+(total===1?' result':' results'):'Recent sessions'
      for(const entry of rows){
        const row=button('',()=>preview(entry,row),'historyRow')
        row.title=entry.title+' · '+entry.provider
        row.setAttribute('aria-current',String(selected===entry.token))
        row.append(marked(entry.title))
        if(entry.excerpt)row.append(marked(entry.excerpt))
        list.append(row)
      }
      if(!total)list.append(el('p',term?'No matches':'No closed sessions in this workspace.'))
      if(more){
        const next=button('Older sessions',()=>{next.disabled=true;search(id,total)},'more')
        list.append(next)
      }
    }catch(error){
      if(id===revision){heading.textContent='History unavailable';list.append(el('p',error.message))}
    }
  }
  function refresh(){
    const id=++revision
    clearTimeout(timer)
    list.replaceChildren()
    heading.textContent='Loading…'
    timer=setTimeout(()=>search(id),query.value?200:0)
  }
  query.oninput=refresh
  query.onkeydown=e=>{
    if(e.key==='Escape'&&query.value){e.preventDefault();query.value='';refresh()}
    else if(e.key==='Enter'||e.key==='ArrowDown'){
      e.preventDefault()
      list.querySelector('button')?.focus()
    }
  }
  $('historyBack').onclick=()=>{
    closePreview()
    if(narrow.matches)rail(true)
    query.focus()
  }
  $('historyClose').onclick=()=>{close();$('historyButton')?.focus()}
  document.addEventListener('keydown',e=>{
    if(e.key!=='Escape'||e.defaultPrevented||panel.hidden||document.querySelector('dialog[open],:popover-open'))return
    if(!canvas.hidden)$('historyBack').click()
    else $('historyClose').click()
  })
  return {close,toggle(){
    if(!panel.hidden)return $('historyClose').click()
    if(!ready())return
    rail(true)
    panel.hidden=false
    $('historyButton').setAttribute('aria-pressed','true')
    query.value=''
    query.focus()
    refresh()
  }}
}
