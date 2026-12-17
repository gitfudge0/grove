import {providerNotices} from './provider-notices.js'
import {markdown} from './response-markdown.js'
// Provider text is untrusted. Build DOM nodes directly, never parse provider
// HTML or fetch remote images. Only host-projected display fields belong here.
let icon
export function useIcons(renderIcon){icon=renderIcon}

function node(tag,text,cls){
  const element=document.createElement(tag)
  if(text!=null)element.textContent=text
  if(cls)element.className=cls
  return element
}

function action(label,run,cls){
  const button=node('button',label,cls)
  button.type='button'
  button.onclick=run
  return button
}

export function copyButton(label,source){
  let timer
  const copy=action('',async()=>{
    try{
      await navigator.clipboard.writeText(typeof source==='function'?source():source)
      show('Copied','check')
    }catch{show('Copy failed','status-failed')}
    clearTimeout(timer)
    timer=setTimeout(()=>show(label,'copy'),1800)
  })
  function show(text,glyph){
    copy.replaceChildren(icon(glyph))
    copy.setAttribute('aria-label',text)
    copy.title=text
  }
  show(label,'copy')
  return copy
}

function codeBlock(language,source){
  const block=node('div',null,'code-block')
  const bar=node('div',language)
  if(navigator.clipboard?.writeText)bar.append(copyButton('Copy code',source))
  const code=node('pre',source)
  code.dataset.language=language
  block.append(bar,code)
  return block
}

// Match grove_core::tasks::current. A removed task loses its history. Provider
// IDs survive renames, but positional IDs must follow the title across reorders.
export function checklist(items){
  const snapshots=[]
  items.forEach((row,index)=>{
    if(row?.type!=='plan'||!Array.isArray(row.plan))return
    const plan=row.plan.flatMap((task,i)=>{
      const step=typeof task?.step==='string'&&task.step.trim()
      if(!step)return []
      const id=String(task.id??'step-'+i)
      const active=['in_progress','inProgress'].includes(task.status)
      return [{id,step,active,positional:/^(step|todo)-/.test(id),status:task.status,
        activeForm:typeof task.activeForm==='string'?task.activeForm.trim():''}]
    })
    snapshots.push({index,plan})
  })
  const last=snapshots.pop()
  if(!last?.plan.length)return
  for(const task of last.plan){
    let first=last.index,start=task.active?first:null
    for(let i=snapshots.length-1;i>=0;i--){
      const {index,plan}=snapshots[i]
      const prior=plan.find(p=>p.positional||task.positional?p.step===task.step:p.id===task.id)
      if(!prior)break
      first=index
      if(prior.active)start=index
    }
    task.start=start??first
  }
  return {plan:last.plan,explanation:items[last.index].explanation}
}

function taskPhase(phase){
  const waiting=phase==='Waiting'
  const stopped=['Interrupted','Failed','Disconnected'].includes(phase)
  const running=['Starting','Working'].includes(phase)
  function mark(completed,active){
    const glyph=completed?'status-success':!active?'task-pending':waiting?'status-attention':stopped?'status-stopped':'status-working'
    const marker=icon(glyph)
    if(active&&running)marker.classList.add('spinning')
    marker.removeAttribute('aria-hidden')
    marker.setAttribute('role','img')
    marker.setAttribute('aria-label',completed?'Completed':!active?'Pending':waiting?'Waiting for you':stopped?'Stopped':'In progress')
    return marker
  }
  return {waiting,stopped,running,mark}
}

export function tasks(row,phase,jump){
  const list=node('details',null,'tasks')
  list.open=true
  const plan=row.plan.filter(Boolean)
  const done=plan.filter(task=>task.status==='completed').length
  const current=plan.find(task=>task.active)
  const complete=done===plan.length
  const {waiting,stopped,mark}=taskPhase(phase)
  const header=node('summary')
  header.setAttribute('aria-label','Tasks, '+done+' of '+plan.length+' done')
  const meter=node('span',null,'task-meter')
  const fill=node('span')
  fill.style.width=100*done/plan.length+'%'
  meter.append(fill)
  header.append(icon('chev-right'),mark(complete,!!current),node('span','Tasks'),node('span',done+'/'+plan.length),meter)
  const note=complete?'All '+done+' tasks done':!current?'':waiting?current.step+' · Waiting for you':
    stopped?'Stopped at '+current.step:current.activeForm||current.step
  if(note){
    const description=node('span',note,'task-note')
    header.setAttribute('aria-description',note)
    description.title=note
    header.append(description)
    if(current&&(waiting||stopped))header.append(node('span',waiting?'Waiting for you':note,'task-phase'))
  }
  list.append(header)
  if(row.explanation)list.append(node('p',row.explanation))
  for(const task of plan){
    const entry=jump?action('',()=>jump(task.start),'task-row'):node('div',null,'task-row')
    entry.title=task.step||task.text||''
    entry.append(mark(task.status==='completed',task.active),node('span',entry.title,'task-title'))
    if(jump){
      entry.setAttribute('aria-label','Jump to start: '+entry.title)
      const hint=node('span','Jump to start','task-jump')
      hint.prepend(icon('arrow-up'))
      entry.append(hint)
    }
    list.append(entry)
  }
  return list
}

const activityNames=new Map([
  ['commandExecution','Command'],['fileChange','File changes'],['webSearch','Web search'],
  ['mcpToolCall','Tool'],['dynamicToolCall','Tool'],['reasoning','Thinking'],
  ['imageView','View image'],['imageGeneration','Generate image'],['remotePublication','Artifact'],
  ['collabAgentToolCall','Agent'],['subAgentActivity','Agent activity']
])

// Operation labels and glyphs mirror CodexView's work_activity rows. Keep
// the unshortened provider operation and input inside the disclosure.
const toolKinds=new Map()
for(const [names,glyph,verb] of [
  ['bash shell exec_command write_stdin','terminal'],
  ['read','file','Reading'],['read_file','file'],
  ['write','edit','Writing'],['write_file apply_patch','edit'],
  ['edit multiedit','edit','Editing'],['search grep glob websearch','search','Searching'],
  ['fetch webfetch','external-link','Fetching'],['think thought thinking','brain','Thinking'],
  ['wait wait_agent','status-limited','Waiting'],['sleep','status-limited','Sleeping']
])for(const name of names.split(' '))toolKinds.set(name,{glyph,verb})

function internal(row){
  return row?.tool==='mcp__grove_activity__report_activity'||
    row?.server==='grove_activity'&&row.tool==='report_activity'
}

function isTool(row){
  return row&&!internal(row)&&!Array.isArray(row.plan)&&
    !['userMessage','agentMessage','plan','providerNotice','contextCompaction','subAgentActivity','remotePublication'].includes(row.type)
}

function operation(row,running,failed){
  const tool=typeof row.tool==='string'?row.tool:''
  const kind=toolKinds.get(tool.split('__').at(-1).toLowerCase())
  const command=typeof row.command==='string'?row.command.trim().replace(/\s+/g,' '):'command'
  const paths=Array.isArray(row.changes)?row.changes.map(c=>c?.path).filter(Boolean):[]
  let title=tool||activityNames.get(row.type)||'Activity'
  let glyph=kind?.glyph||'tool'
  let verb=kind?.verb
  switch(row.type){
    case 'commandExecution':glyph='terminal';title='Command · '+command;break
    case 'reasoning':glyph='brain';title='Thinking…';break
    case 'fileChange':glyph='edit';verb='Updating files';title='File changes'+(paths.length?' · '+paths.join(', '):'');break
    case 'webSearch':glyph='search';verb='Searching the web';title='Web search · '+(row.action?.query||row.query||'Searching…');break
    case 'mcpToolCall':title='Tool · '+(row.server||'Connected tool')+' / '+(tool||'Starting…');break
    case 'imageView':glyph='eye';break
    case 'imageGeneration':glyph='gallery';break
  }
  if(row.status==='outcomeUnknown')title='Outcome unknown · '+title
  else if(row.type==='commandExecution')title=running?'Running '+command+'…':(failed?'Command failed · ':'Ran ')+command
  else if(row.type==='reasoning')title='Thinking…'
  else if(verb==='Waiting')title='Waiting…'
  else if(running)title=(verb||(tool?'Using '+tool:'Working'))+'…'
  else if(failed)title='Tool failed · '+title
  return [failed?'message-error':glyph,title.trim().replace(/\s+/g,' ')]
}

function activity(row,running){
  const failed=row.success===false||row.is_error===true||row.error!=null||row.status==='failed'||(typeof row.exitCode==='number'&&row.exitCode!==0)
  const [glyph,title]=operation(row,running,failed)
  const heading=node('span',null,'tool-heading')
  heading.title=title
  heading.append(icon(glyph),node('span',title))
  if(failed)heading.classList.add('failed')
  if(running)heading.classList.add('running')
  const details=node('details')
  const summary=node('summary')
  summary.append(heading,icon('chev-right'))
  details.append(summary)
  const fields=[]
  for(const [key,label] of [
    ['server','Server'],['tool','Tool'],['status','Status'],['durationMs','Duration (ms)'],
    ['action','Action'],['revisedPrompt','Revised prompt'],['agentsStates','Agents'],
    ['exitCode','Exit code'],['command','Command'],['arguments','Input'],['prompt','Prompt'],['query','Query'],
    ['path','Path'],['changes','Changes'],['diff','Diff'],['summary','Summary'],
    ['text','Activity'],['aggregatedOutput','Output'],['output','Output'],['result','Result'],
    ['contentItems','Content'],['progress','Progress'],['error','Error']
  ]){
    const value=row[key]
    if(value==null||value==='')continue
    const text=Array.isArray(value)&&value.every(v=>typeof v==='string')?value.join('\n'):
      typeof value==='string'?value:JSON.stringify(value,null,2)
    fields.push(label+'\n'+text)
    details.append(node('small',label),node('pre',text))
  }
  if(!fields.length)return heading
  if(navigator.clipboard?.writeText)details.append(copyButton('Copy activity',()=>fields.join('\n\n')))
  return details
}

function echoPairs(row){
  const pairs=row.groveAnswerLayout?.pairs
  if(!Array.isArray(pairs)||!pairs.length||typeof row.text!=='string')return
  // The host validates the digest. Layout offsets count UTF-8 bytes.
  const bytes=new TextEncoder().encode(row.text)
  const decoder=new TextDecoder('utf-8',{fatal:true,ignoreBOM:true})
  let offset=0
  function read(length){
    if(!Number.isSafeInteger(length)||length<0||length>bytes.length-offset)throw Error('Invalid length')
    const start=offset
    offset+=length
    return decoder.decode(bytes.subarray(start,offset))
  }
  try{
    const values=[]
    for(const [prompt,answer] of pairs){
      if(values.length&&read(2)!=='\n\n')return
      const question=read(prompt)
      if(read(1)!=='\n')return
      values.push([question,read(answer)])
    }
    if(offset===bytes.length)return values
  }catch{return}
}

function labeledPair([prompt,value],index,pairs){
  const pair=node('div',null,'answerPair')
  pair.append(node('small',pairs.length===1?'Question':'Question '+(index+1)),node('span',prompt),
    node('small','Your answer'),node('strong',value))
  return pair
}

export function questionReceipt(group,answers,provider){
  const card=node('section',null,'questionReceipt')
  const head=node('div',null,'questionSent')
  head.setAttribute('role','status')
  head.append(icon('status-success'),'Response sent',node('small',provider==='claude'?'Claude Code':'Codex'))
  card.append(head)
  if(group.title)card.append(node('strong',group.title))
  const pairs=group.questions.map(q=>{
    const unit=q.kind?.Number?.unit
    const value=q.secret?'Provided securely':answers[q.id].map(v=>unit?v+' '+unit:v).join('\n')
    return [q.text,value]
  })
  const count=pairs.length
  const more=count===1?'View question and answer':'View all '+count+' questions and answers'
  const toggle=action(more,()=>{
    const expanded=card.classList.toggle('expanded')
    toggle.setAttribute('aria-expanded',String(expanded))
    toggle.textContent=expanded?'Hide questions and answers':more
  })
  toggle.setAttribute('aria-expanded','false')
  const footer=node('div',null,'actions')
  footer.append(node('small',count===1?'1 answer':count+' answers'),toggle)
  card.append(...pairs.map(labeledPair),footer)
  return card
}

export function renderRow(row,provider,running=false){
  if(!row||internal(row)||row.type==='subAgentActivity')return null
  const article=node('article',null,'message')
  if(row.type==='userMessage'){
    article.classList.add('user')
    if(row.localPending)article.classList.add('pending')
    const pairs=echoPairs(row)
    if(pairs){
      article.classList.add('echoedAnswers')
      article.append(...pairs.map(labeledPair))
      return article
    }
    article.append(node('div','You','author'))
    if(row.reference)article.append(node('blockquote',row.reference.text,'prompt'))
    if(row.text)article.append(node('div',row.text,'prompt'))
    const images=node('div',null,'message-images')
    for(const item of row.content||[]){
      if(item?.type!=='image'||!/^data:image\/(png|jpeg|gif|webp);base64,/i.test(item.url))continue
      const img=node('img')
      img.alt='Attached image'
      img.loading='lazy'
      img.src=item.url
      images.append(img)
    }
    const count=images.childElementCount
    if(count){
      article.append(node('small',count+(count===1?' attachment':' attachments'),'attachment-count'),images)
    }
  }else if(row.type==='agentMessage'){
    if(!row.text)return null
    article.setAttribute('aria-label',provider||'Assistant')
    article.append(markdown(row.text,codeBlock))
  }else if(row.type==='providerNotice'){
    article.setAttribute('role','status')
    article.append(node('div',row.title||'Notice','author'),node('div',row.text||row.message,'prompt'))
  }else if(row.type==='contextCompaction'){
    article.classList.add('compaction')
    article.append(row.text||'Context compacted')
  }else if(Array.isArray(row.plan)){
    const list=checklist([row])
    if(!list)return null
    article.append(tasks(list))
  }
  else{
    article.classList.add('activity')
    article.append(activity(row,running))
  }
  return article
}

function questionPage(q,index,count){
  const page=node('section')
  if(count>1)page.append(node('small','Question '+(index+1)+' of '+count))
  page.append(node('strong',q.text))
  if(q.description)page.append(node('p',q.description))
  const choices=[]
  let custom,other
  function choice(text,description,preview){
    const label=node('label')
    const input=node('input')
    input.type=q.multiple?'checkbox':'radio'
    input.name='choice-'+index
    input.value=text
    const title=node('span',text)
    if(description)title.append(node('small',description))
    if(preview)title.append(node('pre',preview))
    label.append(input,title)
    page.append(label)
    return input
  }
  if(q.options.length){
    page.append(node('small',q.multiple?'Choose one or more':'Choose one'))
    for(const option of q.options){
      const input=choice(option.label,option.description,option.preview)
      choices.push(input)
      input.onchange=()=>{
        if(!q.multiple&&custom){custom.value='';custom.hidden=true}
      }
    }
  }
  const number=q.kind?.Number
  if(q.allow_custom||!q.options.length){
    custom=node('input')
    custom.type=q.secret?'password':'text'
    custom.placeholder=q.placeholder||'Your answer'
    custom.setAttribute('aria-label',q.text)
    if(number){
      custom.inputMode='decimal'
      if(number.default_value!=null)custom.value=number.default_value
      page.append(node('small',number.min+' – '+number.max+' '+(number.unit||'')))
    }
    if(choices.length){
      other=choice(q.multiple?'Add a custom answer':'Write my own answer')
      custom.hidden=true
      other.onchange=()=>{
        custom.hidden=!other.checked
        if(other.checked)custom.focus()
      }
      custom.oninput=()=>{other.checked=true;custom.hidden=false}
    }
    page.append(custom)
  }
  function read(){
    const values=choices.filter(input=>input.checked).map(input=>input.value)
    let extra=''
    if(custom&&(!other||other.checked)){
      extra=custom.value
      if(!extra.trim()||values.includes(extra))return null
      if(number&&(!/^-?\d+(\.\d+)?$/.test(extra.trim())||Number(extra)<number.min||Number(extra)>number.max))return null
      values.push(extra)
    }
    if(!values.length)return null
    const summary=q.secret?'Secure answer provided':values.map(v=>extra&&other&&v===extra?'Custom answer · '+v:v).join('\n')
    return {values,summary}
  }
  return {page,read}
}

// The parent replaces this form when the request changes. Keep drafts in the
// original inputs while paging and reviewing, and send only on explicit submit.
export function questionForm(group,provider,send){
  const form=node('form',null,'questions')
  form.autocomplete='off'
  form.onsubmit=e=>e.preventDefault()
  const questions=group.questions
  const pages=questions.map((q,i)=>questionPage(q,i,questions.length))
  const heading=node('div',null,'question-heading')
  heading.append(icon('status-answer'),'Answer needed',node('small',provider==='claude'?'Claude Code':'Codex'),
    action('Cancel questions',()=>submit(null)))
  if(group.title)heading.append(node('strong',group.title))
  const content=node('div')
  const footer=node('div',null,'actions')
  const error=node('div')
  error.setAttribute('role','alert')
  form.append(heading,content,footer,error)
  let locked=false
  async function submit(answers){
    if(locked||!form.isConnected)return
    locked=true
    error.textContent=''
    const fields=[...form.querySelectorAll('button,input')]
    for(const field of fields)field.disabled=true
    try{await send(answers)}
    catch(reason){
      locked=false
      for(const field of fields)field.disabled=false
      edit(0)
      error.textContent=reason.message
    }
  }
  function edit(index,fromReview=false){
    const {page}=pages[index]
    content.replaceChildren(page)
    const count=node('small')
    footer.replaceChildren(count)
    if(index>0&&!fromReview)footer.append(action('Back',()=>edit(index-1)))
    const last=index===pages.length-1||fromReview
    const next=action(last?'Review response':'Next',()=>{
      if(!last)return edit(index+1)
      const answers=pages.map(p=>p.read())
      const missing=answers.indexOf(null)
      if(missing>=0)return edit(missing)
      review(answers)
    },'primary')
    footer.append(next)
    function refresh(){
      const completed=pages.filter(p=>p.read()).length
      count.textContent=pages.length>1?completed+' of '+pages.length+' answered':''
      next.disabled=last&&!pages[index].read()
    }
    page.oninput=page.onchange=refresh
    refresh()
  }
  function review(answers){
    content.replaceChildren()
    questions.forEach((q,i)=>{
      const row=node('section')
      row.append(action('Edit',()=>edit(i,true)),node('small',q.text),node('strong',answers[i].summary))
      content.append(row)
    })
    const confirm=action('Send answers',()=>submit(
      Object.fromEntries(questions.map((q,i)=>[q.id,answers[i].values]))),'primary')
    footer.replaceChildren(node('small','Review response'),confirm)
  }
  if(pages.length)edit(0)
  return form
}

// Each prompt and the entire following response are two history turns. Keep
// boundaries in source coordinates so work periods and edit IDs stay valid.
const batch=10
function turns(items){
  const prompts=[],boundaries=[]
  items.forEach((item,i)=>{
    if(item?.type==='userMessage')prompts.push(i)
  })
  prompts.forEach((index,i)=>{
    boundaries.push(index)
    if(index+1<(prompts[i+1]??items.length))boundaries.push(index+1)
  })
  return {prompts,boundaries}
}
function workLabel(duration,active){
  const verb=active?'Working':'Worked'
  if(duration==null)return verb
  const seconds=Math.floor(duration/1000)
  const time=seconds<60?seconds+'s':seconds<120?'1m '+seconds%60+'s':Math.floor(seconds/60)+'m'
  return verb+' for '+time
}
function footer(time,prose){
  const bar=node('div',null,'message-actions')
  if(typeof time==='number'){
    const stamp=node('time',new Date(time).toLocaleTimeString([],{hour:'numeric',minute:'2-digit'}))
    stamp.title=new Date(time).toLocaleString()
    bar.append(stamp)
  }
  if(prose.length&&navigator.clipboard?.writeText)bar.append(copyButton('Copy response',()=>prose.join('\n\n')))
  return bar
}

// Child snapshots and archived records omit work periods. Native Grove
// falls back to the response after each prompt, including leading work.
function inferredPeriods(items,working){
  const periods=[]
  let start=0
  for(let i=0;i<items.length;i++){
    if(items[i]?.type!=='userMessage')continue
    if(i>start)periods.push([start,i])
    start=i+1
  }
  if(start<items.length)periods.push([start,working?null:items.length])
  return periods
}

export function transcript(feed,scroll,rail,render,text){
  const readOnly=!rail
  if(readOnly)feed.classList.add('readonly-transcript')
  let anchor,expanded=false,selected=0,visible=[],markers=[],frame
  const source=(row,index)=>row?.id||index+':'+row?.type+':'+(row?text(row).slice?.(0,100):'')
  // A narrower viewport wraps the same answer onto more lines. Record which
  // block intersected the top edge before reflow, or follow the end if pinned.
  const warningState=new Map()
  let viewport
  const resized=()=>viewport&&(viewport.width!==scroll.clientWidth||viewport.height!==scroll.clientHeight)
  function readingPoint(top){
    let element=feed
    for(;;){
      const child=Array.from(element.children).find(node=>node.getBoundingClientRect().bottom>top)
      if(!child||!child.matches('.prompt-row,.response,.message,.prose,.prose>*,details,summary,.activity'))break
      element=child
    }
    if(element===feed)return
    const rect=element.getBoundingClientRect()
    return {element,offset:rect.top-top,height:rect.height}
  }
  function mark(){
    frame=null
    if(!scroll.clientHeight||!scroll.clientWidth)return
    const top=scroll.getBoundingClientRect().top
    const nearBottom=scroll.scrollHeight-scroll.scrollTop-scroll.clientHeight<=20
    viewport={width:scroll.clientWidth,height:scroll.clientHeight,nearBottom,
      point:nearBottom?null:readingPoint(top)}
    const current=nearBottom?markers.length-1:visible.findLast(pair=>pair.element.getBoundingClientRect().top<=top+20)?.index??visible[0]?.index
    if(selected!==current){
      markers[selected]?.removeAttribute('aria-current')
      selected=current
      markers[selected]?.setAttribute('aria-current','true')
    }
  }
  function resize(){
    if(!resized()||!scroll.clientHeight||!scroll.clientWidth)return
    const {nearBottom,point}=viewport
    if(nearBottom)scroll.scrollTop=scroll.scrollHeight
    else if(point?.element.isConnected){
      const rect=point.element.getBoundingClientRect()
      const scale=point.offset<0&&point.height?rect.height/point.height:1
      scroll.scrollTop+=rect.top-scroll.getBoundingClientRect().top-point.offset*scale
    }
    mark()
  }
  if(!readOnly)scroll.onscroll=()=>{
    if(!frame)frame=requestAnimationFrame(()=>{
      frame=null
      if(!resized())mark()
    })
  }
  paint.resize=resize
  paint.capture=mark
  return paint
  function paint(data,options,move){
    const {items,provider}=data
    const periods=data.periods??inferredPeriods(items,data.status==='working')
    const {edit,pending=[],artifacts}=options
    const {prompts,boundaries}=turns(items)
    const latest=!readOnly&&boundaries.length>batch?boundaries.at(-batch):0
    if(!readOnly&&!move)resize()
    const following=readOnly||!feed.childElementCount||scroll.scrollHeight-scroll.scrollTop-scroll.clientHeight<=20
    let start=latest
    if(move?.start!=null)start=move.start
    else if(anchor!=null&&(expanded||!following)){
      const prior=items.findIndex((item,i)=>source(item,i)===anchor)
      if(prior>=0)start=Math.min(latest,prior)
      else expanded=false
    }
    anchor=items.length?source(items[start],start):null
    const hidden=boundaries.filter(index=>index<start).length
    let noticeFocus
    for(const group of feed.querySelectorAll('.providerNotices')){
      const key=group.dataset.notice
      const list=group.querySelector('.affectedTools')
      if(group.querySelector('.noticeDetails').hidden)warningState.delete(key)
      else warningState.set(key,list?.scrollTop||0)
      if(group.contains(document.activeElement))noticeFocus={key,control:document.activeElement.className}
    }
    const oldOpen=new Set(Array.from(feed.querySelectorAll('details[open]'),d=>d.dataset.source))
    const collapsed=new Set(Array.from(feed.querySelectorAll('.toolGroup:not([open])'),d=>d.dataset.source))
    const focusedQuestion=feed.contains(document.activeElement)&&document.activeElement.closest('.questions,.questionReceipt')?document.activeElement:null
    const rows=[]
    // Preserve browser state (open tools, scrolled command output and images)
    // when a child streams a new item into an otherwise unchanged response.
    const previous=readOnly?new Map(Array.from(feed.querySelectorAll('article.message'),row=>[row.itemIndex,row])):null
    function message(row,index,running=false){
      if(!readOnly)return render(row,provider,running)
      const stamp=JSON.stringify([provider,row,running])
      const old=previous.get(index)
      if(old?.stamp===stamp)return old
      const element=render(row,provider,running)
      if(element){element.stamp=stamp;element.itemIndex=index}
      return element
    }
    let destination
    visible=[]
    function disclose(className,title,id){
      const group=node('details',null,className)
      group.dataset.source=id
      group.open=oldOpen.has(id)
      const summary=node('summary',title)
      summary.append(icon('chev-right'))
      group.append(summary)
      return group
    }
    if(hidden||expanded){
      const bar=node('div',null,'history-controls')
      if(hidden){
        const earlier=action('Earlier conversation · '+hidden+(hidden===1?' turn':' turns'),()=>{
          expanded=true
          paint(data,options,{start:hidden<=batch?0:boundaries[hidden-batch]})
        })
        earlier.prepend(icon('chev-up'))
        bar.append(earlier)
      }
      if(expanded){
        const collapse=action('Collapse to latest 10',()=>{
          expanded=false
          options.browse?.(false)
          paint(data,options,{start:latest,bottom:true})
        })
        collapse.prepend(icon('chev-down'))
        bar.append(collapse)
      }
      rows.push(bar)
    }
    // A trailing notice or checklist does not turn the last unphased
    // answer into commentary. Look only for later prose or tools in its turn.
    const commentaryRows=new Set()
    let later=false
    for(let i=items.length-1;i>=start;i--){
      const row=items[i]
      if(!row||internal(row))continue
      if(row.type==='userMessage'){later=false;continue}
      if(row.type==='agentMessage'){
        if(row.phase==='commentary'||(row.phase!=='final_answer'&&later))commentaryRows.add(i)
        later=true
      }else if(isTool(row))later=true
    }
    const work=new Map()
    for(const [from,to,duration] of periods){
      let first=from
      const end=to??items.length
      while(first<end&&(items[first]?.type==='userMessage'||!items[first]))first++
      if(first<end||to==null)work.set(first,{end,duration,active:to==null})
    }
    let period,group,answer,prose=[],last,marker=0,anchorRow,run
    // A single call is already a disclosure. Introduce the outer group only
    // for adjacent calls of the same class, leaving reasoning separate.
    function appendTool(parent,element,row,index,running){
      const reasoning=row.type==='reasoning'
      if(run?.parent!==parent||run.reasoning!==reasoning||run.end!==index){
        run={parent,reasoning,end:index+1,first:element,key:'tools:'+source(row,index),commands:row.type==='commandExecution',running,unknown:row.status==='outcomeUnknown'}
        parent.append(element)
        return
      }
      run.end++
      run.commands&&=row.type==='commandExecution'
      run.running||=running
      run.unknown||=row.status==='outcomeUnknown'
      if(!run.list){
        run.list=disclose('toolGroup','',run.key)
        run.list.open=!collapsed.has(run.key)
        run.label=node('span')
        run.list.firstChild.prepend(icon('terminal'),run.label)
        run.first.replaceWith(run.list)
        run.list.append(run.first)
      }
      run.label.textContent=run.unknown?'Tool outcome unknown':run.commands?
        (run.running?'Running commands…':'Ran commands'):(run.running?'Working…':'Activity')
      run.list.append(element)
    }
    const finish=()=>{
      if(prose.length){
        const bar=footer(last.groveReceivedAt,prose)
        if(anchorRow)edit?.(bar,anchorRow)
        answer.append(bar)
      }
      anchorRow=null
      prose=[]
      answer=null
      group=period=null
    }
    for(let i=start;i<=items.length;i++){
      const row=items[i]
      const blocks=options.questionAnchors?.get(i)
      if(blocks?.length){
        if(answer)answer.append(...blocks)
        else rows.push(...blocks)
      }
      if(row?.type==='userMessage'){
        finish()
        const prompt=message(row,i)
        prompt.dataset.message=source(row,i)
        const bar=footer(row.groveReceivedAt,[])
        edit?.(bar,row)
        const entry=node('section',null,'prompt-row')
        entry.append(prompt)
        if(bar.childElementCount||!readOnly)entry.append(bar)
        rows.push(entry)
        while(prompts[marker]<i)marker++
        visible.push({element:entry,index:marker})
        continue
      }
      if(!answer){
        answer=node('section',null,'response')
        rows.push(answer)
      }
      if(period&&i>=period.end)group=period=null
      if(row?.type==='providerNotice'&&i>start&&items[i-1]?.type==='providerNotice'&&!options.questionAnchors?.has(i))continue
      if(work.has(i)){
        period=work.get(i)
        group=disclose('work',workLabel(period.duration,period.active),'work:'+(items[i-1]?.id||row?.id||i))
        if(period.active){
          group.classList.add('running')
          period.latest=items.findLastIndex((item,index)=>index>=i&&index<period.end&&isTool(item))
          // Expanding restores the complete sequence, including the latest
          // operation in its original tool group. Keep the header focused.
          const active=group
          active.firstChild.onclick=event=>{
            event.preventDefault()
            active.open=!active.open
            paint(data,options,{start})
            const restored=Array.from(feed.querySelectorAll('.work')).find(d=>d.dataset.source===active.dataset.source)
            restored?.firstChild.focus({preventScroll:true})
          }
        }
        group.append(node('small',period.active?'No parent activity has been reported yet.':'No parent activity was reported.','no-activity'))
        answer.append(group)
      }
      if(i===move?.task){
        // Checklists themselves have no transcript row. A collapsed period
        // owns the jump, otherwise target the next visible item at that point.
        const owner=group||answer
        const offset=owner.children.length
        const groupAtStart=!!group
        destination=()=>groupAtStart&&!owner.open?owner:
          owner.children[offset]||owner.lastElementChild||owner.previousElementSibling||owner
      }
      if(!row||internal(row))continue
      if(row.type==='providerNotice'){
        let end=i+1
        while(items[end]?.type==='providerNotice'&&!options.questionAnchors?.has(end))end++
        const key=JSON.stringify([provider,data.epoch,source(row,i),row.title])
        const notice=providerNotices(items.slice(i,end),warningState.has(key),{node,action,icon,connections:options.connections})
        notice.dataset.notice=key
        answer.append(notice)
        continue
      }
      if(row.id)anchorRow=row
      for(const link of artifacts?.get(row.id)||[])answer.append(link())
      if((!readOnly&&Array.isArray(row.plan))||row.type==='subAgentActivity'||row.type==='remotePublication')continue
      const busy=!!period?.active&&['starting','working'].includes(data.status?.toLowerCase())
      const running=busy&&(['inProgress','running','in_progress'].includes(row.status)||
        (provider?.toLowerCase()==='claude'&&row.type==='reasoning'&&!row.status&&i===items.length-1))
      const element=message(row,i,running)
      if(!element)continue
      const agent=row.type==='agentMessage'
      if(agent){
        prose.push(text(row))
        element.dataset.message=source(row,i)
        last=row
      }else if(element.classList.contains('activity')){
        const tool=element.querySelector('details')
        if(tool){
          tool.dataset.source='tool:'+source(row,i)
          tool.open=oldOpen.has(tool.dataset.source)
        }
      }
      const commentary=commentaryRows.has(i)
      if(element.classList.contains('activity')){
        const live=period?.active&&period.latest===i
        element.querySelector('.tool-heading')?.classList.toggle('running',running||!!(live&&busy))
        appendTool(!group||(live&&!group.open)?answer:group,element,row,i,running)
      }else if(group&&commentary&&(!period.active||group.open))group.append(element)
      else answer.append(element)
    }
    finish()
    function restoreNotices(){
      for(const group of feed.querySelectorAll('.providerNotices')){
        const key=group.dataset.notice
        const list=group.querySelector('.affectedTools')
        if(list&&warningState.has(key))list.scrollTop=warningState.get(key)
        if(noticeFocus?.key===key){
          const target=Array.from(group.querySelectorAll('button,[tabindex]')).find(el=>el.className===noticeFocus.control)
          target?.focus({preventScroll:true})
        }
      }
    }
    if(readOnly){
      feed.replaceChildren(...rows.filter(row=>row.childElementCount))
      restoreNotices()
      return
    }
    for(const element of pending)rows.push(element)
    // Refresh the destination lookup after paging, including user-initiated
    // collapse. A task snapshot is hidden inside its owning response or work.
    function reveal(index,target){
      options.browse?.(true)
      expanded=expanded||index<start
      const at=boundaries.findLastIndex(boundary=>boundary<=index)
      const next=Math.max(0,hidden-Math.ceil((hidden-at)/batch)*batch)
      paint(data,options,{start:index<start?(next?boundaries[next]:0):start,...target})
    }
    options.onNavigate?.(task=>reveal(task,{task}))
    markers=prompts.map((index,i)=>{
      const label='Go to message '+(i+1)
      const control=action('',()=>reveal(index,{jump:i}))
      control.title=text(items[index]).slice(0,240)
      control.setAttribute('aria-label',label+' · '+control.title)
      return control
    })
    const focused=Array.from(rail.children).indexOf(document.activeElement)
    rail.replaceChildren(...markers)
    markers[focused]?.focus({preventScroll:true})
    selected=-1
    feed.replaceChildren(...rows)
    restoreNotices()
    if(focusedQuestion?.isConnected)focusedQuestion.focus({preventScroll:true})
    if(destination)destination().scrollIntoView({block:'start'})
    else if(move?.jump!=null)visible.find(pair=>pair.index===move.jump)?.element.scrollIntoView({block:'start'})
    else if(move?.bottom||(!move&&following))scroll.scrollTop=scroll.scrollHeight
    mark()
  }
}
// The header is an independent read-only view of the same checklist as the
// composer dock. Keep its focus and scroll container mounted across updates.
export function headerTasks(trigger,panel){
  const heading=panel.querySelector('strong'),current=panel.querySelector('[role=status]')
  const note=panel.querySelector('p'),list=panel.querySelector('#headerTaskList')
  const open=()=>panel.matches(':popover-open')
  function position(){
    if(!open())return
    const r=trigger.getBoundingClientRect(),v=window.visualViewport
    const x=v?.offsetLeft||0,y=v?.offsetTop||0
    const width=v?.width||innerWidth,height=v?.height||innerHeight
    panel.style.maxWidth=Math.max(0,width-16)+'px'
    panel.style.maxHeight=Math.max(0,height-16)+'px'
    panel.style.left=Math.max(x+8,Math.min(r.right,x+width-8)-panel.offsetWidth)+'px'
    panel.style.top=Math.max(y+8,Math.min(r.bottom,y+height-8-panel.offsetHeight))+'px'
  }
  const observer=new ResizeObserver(position)
  panel.onbeforetoggle=event=>{
    const visible=event.newState==='open'
    trigger.setAttribute('aria-expanded',String(visible))
    if(visible){
      observer.observe(panel)
      observer.observe(trigger.parentElement)
    }else observer.disconnect()
    for(const viewport of [window,window.visualViewport]){
      if(visible)viewport?.addEventListener('resize',position)
      else viewport?.removeEventListener('resize',position)
    }
  }
  panel.ontoggle=()=>{
    if(!open())return
    panel.scrollTop=list.scrollTop=0
    position()
    panel.focus({preventScroll:true})
  }
  panel.onkeydown=event=>{
    if(event.key!=='Escape')return
    event.preventDefault()
    event.stopPropagation()
    panel.hidePopover()
    trigger.focus({preventScroll:true})
  }
  return (row,phase='Idle')=>{
    const plan=row?.plan
    trigger.hidden=!plan?.length
    if(trigger.hidden){
      if(open())panel.hidePopover()
      trigger.replaceChildren()
      trigger.removeAttribute("aria-label")
      trigger.removeAttribute("title")
      panel.removeAttribute("aria-label")
      heading.textContent=current.textContent=note.textContent=''
      list.replaceChildren()
      return
    }
    const {mark,waiting,running}=taskPhase(phase)
    const completed=plan.filter(task=>task.status==='completed').length
    const active=plan.find(task=>task.active)
    const failed=['Disconnected','Failed'].includes(phase)
    const label=waiting?'Needs you':failed?'Failed':phase==='Interrupted'?'Idle':phase
    const name=label+' · '+completed+' of '+plan.length+' tasks complete'
    const glyph=running?'working':waiting?'attention':failed?'failed':phase==='Done'?'success':'idle'
    const symbol=icon('status-'+glyph)
    if(running)symbol.classList.add('spinning')
    trigger.replaceChildren(symbol,(running?'':label+' · ')+completed+'/'+plan.length)
    trigger.title=name+' · Show task list'
    trigger.setAttribute('aria-label',name)
    panel.setAttribute('aria-label',name)
    heading.textContent=name
    current.textContent=active?'Current: '+(active.activeForm||active.step):completed===plan.length?'All tasks done':''
    note.textContent=row.explanation||''
    const scroll=list.scrollTop
    list.replaceChildren(...plan.map(task=>{
      const line=node('div')
      line.append(mark(task.status==='completed',task.active),node('span',task.step))
      return line
    }))
    list.scrollTop=scroll
    position()
  }
}
