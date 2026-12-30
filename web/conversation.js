import {workflowReceipt} from './receipts.js'
import {promptText} from './replies.js'
import {renderReplyReceipt,replyContext} from './reply-receipt.js'
import {questionPage,questionOverflow} from './question-fields.js'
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

export function copyButton(label,source,labeled=false){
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
    if(labeled)copy.append(node('span',text))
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

export function tasks(row,phase,jump,disclosure={}){
  const list=node('details',null,'tasks')
  list.open=disclosure.open!==false
  list.ontoggle=()=>{if(list.isConnected)disclosure.open=list.open}
  const plan=row.plan
  const done=plan.filter(task=>task.status==='completed').length
  const {waiting,stopped,running,mark}=taskPhase(phase)
  const header=node('summary')
  header.setAttribute('aria-label','Tasks, '+done+' of '+plan.length+' done')
  const meter=node('span',null,'task-meter')
  const fill=node('span')
  fill.style.width=100*done/plan.length+'%'
  meter.append(fill)
  if(done===plan.length)meter.classList.add('complete')
  header.append(icon('chev-right'),node('span','Tasks'),node('span',done+(jump?' of ':'/')+plan.length,'task-count'),meter)
  list.append(header)
  if(row.explanation)list.append(node('p',row.explanation))
  // Only fold a continuous prefix, keeping out-of-order completions in context.
  let prefix=0
  while(plan[prefix]?.status==='completed')prefix++
  let previous
  if(plan.length>8&&prefix>=5){
    previous=node('details',null,'earlierTasks')
    previous.open=!!disclosure.earlier
    previous.ontoggle=()=>{if(previous.isConnected)disclosure.earlier=previous.open}
    const summary=node('summary')
    summary.dataset.task='previous'
    summary.append(icon('chev-right'),prefix+' completed')
    previous.append(summary)
    list.append(previous)
  }
  for(const [index,task] of plan.entries()){
    const started=task.active||task.status==='completed'
    const entry=jump&&started?action('',()=>jump(task.start),'task-row'):node('div',null,'task-row')
    const title=node('span',task.step,'task-title')
    if(task.active)title.classList.add('currentTask')
    entry.dataset.task='item-'+task.id
    entry.append(mark(task.status==='completed',task.active),title)
    const detail=task.active&&(waiting?'Waiting for you':stopped?'Stopped':running&&task.activeForm)
    if(detail&&detail!==task.step)title.append(node('small',detail,'task-phase'))
    if(jump&&started){
      entry.append(icon('arrow-up'))
      entry.setAttribute('aria-label','Jump to start: '+task.step)
      entry.setAttribute('aria-description',detail||entry.firstChild.getAttribute('aria-label'))
      entry.title='Jump to start: '+task.step
    }
    ;(previous&&index<prefix?previous:list).append(entry)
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

function questionAction(glyph,label,run,cls){
  const control=action(label,run,cls)
  control.prepend(icon(glyph))
  return control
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
  const toggle=questionAction('chev-right',more,()=>{
    const expanded=card.classList.toggle('expanded')
    toggle.setAttribute('aria-expanded',String(expanded))
    toggle.replaceChildren(icon(expanded?'chev-down':'chev-right'),expanded?'Hide questions and answers':more)
  })
  toggle.setAttribute('aria-expanded','false')
  const footer=node('div',null,'actions')
  footer.append(node('small',count===1?'1 answer':count+' answers'),toggle)
  card.append(...pairs.map(labeledPair),footer)
  return card
}

export function renderRow(row,provider,running=false,context,index){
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
    if(row.reference)renderReplyReceipt(article,row,provider,context,index,node,icon)
    else if(!workflowReceipt(article,row,context,index,node,icon)){
      article.append(node('div','You','author'))
      if(row.text)article.append(node('div',row.text,'prompt'))
    }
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
    const prose=text=>markdown(text,codeBlock)
    article.append(row.grovePreviews?.length&&context?.previews?context.previews.render(row,prose):prose(row.text))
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

// The source stays in the transcript. The single editable form lives in the
// composer tray and keeps its inputs and review through collapse and streaming.
let questionId=0
export function questionForm(group,provider,send){
  const card=node('form',null,'questions')
  card.id='question-'+(++questionId)
  card.autocomplete='off'
  card.onsubmit=e=>e.preventDefault()
  const agent=provider==='claude'?'Claude Code':'Codex'
  card.setAttribute('aria-label','Questions from '+agent)
  const questions=group.questions
  const helpers={node,icon,questionAction,id:card.id}
  const pages=questions.map((q,i)=>questionPage(q,i,questions.length,group.title,helpers))
  const source=questionAction('status-answer','',()=>disclose(true,true),'question-source')
  source.append(node('span','View question · '+(group.title||questions[0].text)))
  source.setAttribute('aria-controls',card.id)
  const heading=node('div',null,'question-heading')
  const toggle=action('',()=>disclose(content.hidden,true),'question-toggle')
  const status=node('span'),detail=node('small')
  toggle.append(icon('chev-right'),status,detail)
  const cancel=questionAction('close','Cancel',()=>submit(null),'question-cancel')
  cancel.append(node('span',' questions'))
  cancel.setAttribute('aria-label','Cancel questions')
  heading.append(toggle,cancel)
  const content=node('div',null,'question-content')
  content.id=card.id+'-content'
  toggle.setAttribute('aria-controls',content.id)
  const footer=node('div',null,'actions')
  const error=node('div')
  error.setAttribute('role','alert')
  const overflow=questionOverflow(content,helpers)
  card.append(heading,content,overflow.link,error,footer)
  let locked=false,index=0,reviewing=false
  function disclose(expanded,focus){
    if(focus&&!card.isConnected)return
    const label=reviewing?'Review response':'Answer needed'
    const prompt=questions[index].text
    status.replaceChildren(icon('status-answer'),label)
    if(expanded)detail.replaceChildren(icon(provider==='claude'?'claude':'codex'),agent)
    else detail.textContent=prompt
    toggle.setAttribute('aria-label',label+' from '+agent+'. '+prompt)
    toggle.setAttribute('aria-expanded',String(expanded))
    content.hidden=cancel.hidden=error.hidden=footer.hidden=!expanded
    if(expanded)overflow.schedule()
    else overflow.link.hidden=true
    if(focus){
      toggle.focus({preventScroll:true})
      card.scrollIntoView({block:'nearest'})
    }
  }
  async function submit(answers){
    if(locked||!card.isConnected)return
    locked=true
    error.textContent=''
    if(card.contains(document.activeElement))toggle.focus({preventScroll:true})
    const fields=[...card.querySelectorAll('button:not(.question-toggle),input,textarea')]
    for(const field of fields)field.disabled=true
    footer.querySelector('.primary').replaceChildren(icon('status-working'),'Sending…')
    try{await send(answers)}
    catch(reason){
      if(!card.isConnected)return
      locked=false
      for(const field of fields)field.disabled=false
      edit(index,true)
      error.textContent=reason.message
    }
  }
  function edit(nextIndex,fromReview=false){
    const focused=card.contains(document.activeElement)
    index=nextIndex
    reviewing=false
    const {intro,page}=pages[index]
    content.replaceChildren(intro,page)
    overflow.observe(page)
    content.scrollTop=0
    disclose(true,false)
    const count=node('small')
    const controls=node('div',null,'question-buttons')
    footer.replaceChildren(count,controls)
    if(pages.length>1){
      const back=questionAction('chev-left','Back',()=>edit(index-1))
      back.disabled=index===0
      controls.append(back)
    }
    const next=action('',()=>{
      if(locked)return
      const answers=pages.map(p=>p.read())
      const missing=answers.indexOf(null)
      if(index<pages.length-1&&(!fromReview||missing>=0))return edit(index+1)
      if(missing>=0)return edit(missing)
      review(answers)
    },'primary')
    controls.append(next)
    function refresh(){
      pages[index].refresh()
      overflow.schedule()
      const answers=pages.map(p=>p.read())
      const missing=answers.indexOf(null)
      const advance=index<pages.length-1&&(!fromReview||missing>=0)
      const back=!advance&&missing>=0&&missing!==index
      const label=advance?'Next':back?'Go to question '+(missing+1):'Review response'
      const answered=answers.filter(Boolean).length
      count.textContent=answered+' of '+pages.length+' answered'
      if(answered===pages.length)count.prepend(icon('check'))
      next.disabled=!advance&&!back&&missing>=0
      if(next.textContent!==label)next.replaceChildren(icon('arrow-right'),label)
    }
    page.oninput=page.onchange=refresh
    refresh()
    if(focused)intro.focus()
  }
  function review(answers){
    reviewing=true
    const list=node('div',null,'question-review')
    questions.forEach((q,i)=>{
      const row=node('section')
      const change=questionAction('edit','Edit',()=>edit(i,true))
      change.setAttribute('aria-label','Edit question '+(i+1))
      const copy=node('div')
      copy.append(node('p',(questions.length>1?(i+1)+'. ':'')+q.text),node('strong',answers[i].summary))
      if(answers[i].impact)copy.append(node('small',answers[i].impact))
      row.append(copy,change)
      list.append(row)
    })
    content.replaceChildren(list)
    overflow.observe(list)
    content.scrollTop=0
    const confirm=questionAction('send','Send answers',()=>submit(
      Object.fromEntries(questions.map((q,i)=>[q.id,answers[i].values]))),'primary')
    const count=node('small',pages.length===1?'1 answer':pages.length+' answers')
    count.prepend(icon('check'))
    footer.replaceChildren(count,confirm)
    disclose(true,true)
  }
  if(pages.length)edit(0)
  return {card,source}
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
    const focusedQuestion=feed.contains(document.activeElement)&&document.activeElement.closest('.question-source,.questionReceipt')?document.activeElement:null
    const rows=[]
    // Preserve browser state (open tools, scrolled command output and images)
    // when a child streams a new item into an otherwise unchanged response.
    const previous=readOnly?new Map(Array.from(feed.querySelectorAll('article.message'),row=>[row.itemIndex,row])):null
    const replies=replyContext(items,text,feed)
    replies.plan=options.plan
    replies.previews=options.previews
    function message(row,index,running=false){
      if(!readOnly)return render(row,provider,running,replies,index)
      const stamp=JSON.stringify([provider,row,running])
      const old=previous.get(index)
      if(old?.stamp===stamp)return old
      const element=render(row,provider,running,replies,index)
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
        if(navigator.clipboard?.writeText&&text(row))bar.append(copyButton('Copy message',()=>promptText(text(row))))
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
      replies.restore()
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
      control.title=promptText(text(items[index])).slice(0,240)
      control.setAttribute('aria-label',label+' · '+control.title)
      return control
    })
    const focused=Array.from(rail.children).indexOf(document.activeElement)
    rail.replaceChildren(...markers)
    markers[focused]?.focus({preventScroll:true})
    selected=-1
    feed.replaceChildren(...rows)
    replies.restore()
    restoreNotices()
    if(focusedQuestion?.isConnected)focusedQuestion.focus({preventScroll:true})
    if(destination)destination().scrollIntoView({block:'start'})
    else if(move?.jump!=null)visible.find(pair=>pair.index===move.jump)?.element.scrollIntoView({block:'start'})
    else if(move?.bottom||(!move&&following))scroll.scrollTop=scroll.scrollHeight
    mark()
  }
}
