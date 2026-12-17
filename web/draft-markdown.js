// The textarea owns the literal UTF-16 source, clipboard, IME and undo history.
// Only the painted spans change. No provider text becomes HTML or a live URL.
export function inlineSpans(line,base,decorate){
  const stack=[]
  const tokens=/\\[\s\S]|`+|\*{1,3}|_{1,3}|~~|\[|\]\((?:[^()\n]|\([^()\n]*\))*\)/g
  for(let match; (match=tokens.exec(line));){
    const token=match[0],i=match.index
    const before=line[i-1],after=line[tokens.lastIndex]
    if(token[0]==='\\')continue
    if(token[0]==='`'){
      const end=line.indexOf(token,tokens.lastIndex)
      if(end>tokens.lastIndex){
        decorate(base+i,base+tokens.lastIndex,base+end,base+end+token.length,'code')
        tokens.lastIndex=end+token.length
      }
      continue
    }
    if(token==='['){stack.push({token,i});continue}
    if(token[0]===']'){
      const open=stack.findLastIndex(entry=>entry.token==='[')
      if(open>=0){
        const start=stack[open].i
        stack.length=open
        if(i>start+1)decorate(base+start,base+start+1,base+i,base+tokens.lastIndex,'link')
      }
      continue
    }
    if(token[0]==='_'&&/\w/.test(before||'')&&/\w/.test(after||''))continue
    let used=0
    if(before&&!/\s/.test(before)){
      // In "**bold *nested***" the final run closes two different spans.
      while(stack.length){
        const open=stack.at(-1)
        if(!token.startsWith(open.token,used))break
        const width=open.token.length
        if(i+used<=open.i+width)break
        stack.pop()
        const style=open.token==='~~'?'strike':width===3?'strong emphasis':width===2?'strong':'emphasis'
        decorate(base+open.i,base+open.i+width,base+i+used,base+i+used+width,style)
        used+=width
      }
    }
    if(used<token.length&&after&&!/\s/.test(after))stack.push({token:token.slice(used),i:i+used})
  }
}

// A run's start and end always refer to the original string, including when
// its visible value is a replacement marker. Opening and closing syntax is
// exposed while the caret is within it.
export function draftRuns(source,caret=-1,tokens=[]){
  const runs=[]
  let base=0,fence
  for(const line of source.split('\n')){
    const events=[]
    function style(from,to,name){
      if(from>=to)return
      events.push({at:from,name,delta:1},{at:to,name,delta:-1})
    }
    function hide(from,to){
      if(caret<from||caret>=to)style(from,to,'hidden')
    }
    function decorate(from,start,end,to,name){
      hide(from,start)
      style(start,end,name)
      hide(end,to)
    }
    const end=base+line.length
    const delimiter=/^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line)
    if(fence||delimiter||/^( {4}|\t)/.test(line)){
      style(base,end,'block-code')
      if(!fence)fence=delimiter?.[1]
      else if(delimiter?.[1].startsWith(fence)&&!delimiter[2].trim())fence=null
    }else{
      const prefix=/^(?: {0,3}> ?)*(?: {0,3}([-*+]|\d{1,9}[.)])([ \t]+))?/.exec(line)
      const [lead,marker,gap]=prefix
      if(marker?.length===1){
        const pos=base+lead.length-gap.length-1
        if(caret!==pos)style(pos,pos+1,'bullet')
      }
      const body=line.slice(lead.length)
      const heading=/^ {0,3}(#{1,6})[ \t]+(?=\S)/.exec(body)
      const start=base+lead.length
      if(heading){
        const tail=/[ \t]+#+[ \t]*$/.exec(body)
        const contentEnd=tail&&tail.index>=heading[0].length?start+tail.index:end
        decorate(start,start+heading[0].length,contentEnd,end,'heading h'+heading[1].length)
        inlineSpans(source.slice(start+heading[0].length,contentEnd),start+heading[0].length,decorate)
      }else inlineSpans(body,start,decorate)
    }
    for(const {start,label} of tokens){
      if(start>=base&&start+label.length<=end&&source.startsWith(label,start))
        style(start,start+label.length,'image-token')
    }
    const active=new Map()
    let pos=base
    function emit(to){
      if(pos<to&&!active.has('hidden')){
        runs.push({start:pos,end:to,text:active.has('bullet')?'•':source.slice(pos,to),style:[...active.keys()].join(' ')})
      }
      pos=to
    }
    for(const {at,name,delta} of events.sort((a,b)=>a.at-b.at)){
      emit(at)
      const count=(active.get(name)||0)+delta
      if(count)active.set(name,count)
      else active.delete(name)
    }
    emit(Math.min(end+1,source.length))
    base=end+1
  }
  return runs
}

export function formatDraft(field){
  const layer=document.createElement('div')
  layer.className='draft-ink'
  layer.setAttribute('aria-hidden','true')
  field.parentElement.append(layer)
  let previous,tokenSource,position,composing=false,press,followFrame,drag
  function syncScroll(){
    if(layer.hidden||followFrame)return
    const max=field.scrollHeight-field.clientHeight
    if(max>0)layer.scrollTop=(layer.scrollHeight-layer.clientHeight)*field.scrollTop/max
  }
  function revealCaret(){
    if(layer.hidden)return
    const cursor=layer.querySelector('.draft-caret')
    if(!cursor)return
    const top=cursor.offsetTop
    if(top<layer.scrollTop)layer.scrollTop=top
    else if(top+cursor.offsetHeight>layer.scrollTop+layer.clientHeight)
      layer.scrollTop=top+cursor.offsetHeight-layer.clientHeight
  }
  // A monospace run can wrap even when the underlying textarea has no scroll
  // range. In that case the projection itself consumes vertical gestures.
  function pan(delta,event){
    if(layer.hidden||field.scrollHeight>field.clientHeight||!event.cancelable)return
    const before=layer.scrollTop
    layer.scrollTop+=delta
    if(layer.scrollTop!==before)event.preventDefault()
  }
  field.addEventListener('wheel',e=>{
    if(!e.ctrlKey)pan(e.deltaY*(e.deltaMode===1?20:1),e)
  },{passive:false})
  let touchY
  field.addEventListener('touchstart',e=>{touchY=e.touches[0].clientY},{passive:true})
  field.addEventListener('touchmove',e=>{
    const y=e.touches[0].clientY
    if(e.touches.length===1)pan(touchY-y,e)
    touchY=y
  },{passive:false})
  function paint(){
    const source=field.value
    if(drag&&drag.source===source&&!composing)return
    const focused=field===document.activeElement
    const caret=focused?field.selectionStart:-1
    // Native selection handles and marked IME text need their exact source
    // geometry. Resume the projection after the selection collapses.
    if(!source||composing||focused&&caret!==field.selectionEnd||field.hidden){
      layer.hidden=true
      layer.replaceChildren()
      previous=null
      return
    }
    if(previous===source&&position===caret&&tokenSource===field.imageTokens)return
    tokenSource=field.imageTokens
    previous=source
    position=caret
    const runs=draftRuns(source,caret,tokenSource)
    if(!runs.some(r=>r.style||r.text.length!==r.end-r.start)){
      layer.hidden=true
      layer.replaceChildren()
      return
    }
    const fragment=document.createDocumentFragment()
    let cursor
    function segment(run,start,end){
      if(start>=end)return
      const span=document.createElement('span')
      span.className=run.style
      span.dataset.offset=start
      span.textContent=run.text.slice(start-run.start,end-run.start)
      fragment.append(span)
    }
    for(const run of runs){
      if(!cursor&&caret>=run.start&&caret<=run.end){
        segment(run,run.start,caret)
        cursor=document.createElement('span')
        cursor.className='draft-caret'
        fragment.append(cursor)
        segment(run,caret,run.end)
      }else segment(run,run.start,run.end)
    }
    // The caret can follow hidden trailing syntax or a final newline.
    if(focused&&!cursor){
      cursor=document.createElement('span')
      cursor.className='draft-caret'
      fragment.append(cursor)
    }
    layer.replaceChildren(fragment)
    layer.hidden=false
    // Textarea caret scrolling can arrive after input. Resolve the painted
    // caret against the final wrap width before allowing free scrolling.
    syncScroll()
    if(cursor){
      revealCaret()
      cancelAnimationFrame(followFrame)
      followFrame=requestAnimationFrame(()=>{
        followFrame=null
        revealCaret()
      })
    }
  }
  function hit(x,y){
    layer.classList.add('measuring')
    try{
      const point=document.caretPositionFromPoint?.(x,y)
      const range=point?null:document.caretRangeFromPoint?.(x,y)
      const node=point?.offsetNode||range?.startContainer
      const offset=point?.offset??range?.startOffset
      if(node?.nodeType===Node.TEXT_NODE&&layer.contains(node)){
        return {node,offset,index:Number(node.parentElement.dataset.offset)+offset}
      }
    }finally{layer.classList.remove('measuring')}
  }
  // A drag starts in projected coordinates. Freeze that layout until release,
  // then hand the corresponding source range to the textarea for copy/edit.
  // Touch selection handles and long presses remain platform-owned.
  const highlight='draft-'+field.id
  field.addEventListener('pointerdown',e=>{
    press=null
    if(layer.hidden||e.button||e.shiftKey||e.ctrlKey||e.metaKey||e.altKey)return
    const anchor=hit(e.clientX,e.clientY)
    if(!anchor)return
    press={offset:anchor.index,x:e.clientX,y:e.clientY,source:field.value}
    if(e.pointerType==='mouse')drag={...press,anchor,id:e.pointerId}
  })
  document.addEventListener('pointermove',e=>{
    if(!drag||drag.id!==e.pointerId||drag.source!==field.value)return
    if(!drag.end&&Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<4)return
    const end=hit(e.clientX,e.clientY)
    drag.end=end
    if(!CSS.highlights)return
    if(!end){CSS.highlights.delete(highlight);return}
    const [first,last]=end.index<drag.offset?[end,drag.anchor]:[drag.anchor,end]
    const range=document.createRange()
    range.setStart(first.node,first.offset)
    range.setEnd(last.node,last.offset)
    CSS.highlights.set(highlight,new Highlight(range))
  })
  function release(e){
    if(!drag||e.pointerId!=null&&drag.id!==e.pointerId)return
    const {offset,end,source}=drag
    drag=null
    CSS.highlights?.delete(highlight)
    if(end&&e.type==='pointerup'&&source===field.value){
      press=null
      field.setSelectionRange(Math.min(offset,end.index),Math.max(offset,end.index),
        offset>end.index?'backward':'forward')
    }
    paint()
  }
  document.addEventListener('pointerup',release)
  document.addEventListener('pointercancel',release)
  window.addEventListener('blur',release)
  field.addEventListener('click',e=>{
    const p=press
    press=null
    if(!p||e.detail!==1||field.value!==p.source||Math.hypot(p.x-e.clientX,p.y-e.clientY)>4||
       field.selectionStart!==field.selectionEnd)return
    field.setSelectionRange(p.offset,p.offset)
    paint()
  })
  field.addEventListener('compositionstart',()=>{composing=true;paint()})
  field.addEventListener('compositionend',()=>{composing=false;paint()})
  for(const name of ['focus','blur','input','selectionchange','select','keyup'])field.addEventListener(name,paint)
  field.addEventListener('scroll',syncScroll,{passive:true})
  new ResizeObserver(()=>{syncScroll();revealCaret()}).observe(field)
  paint()
  return paint
}
