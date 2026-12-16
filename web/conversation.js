// Provider text is untrusted. Build DOM nodes directly, never parse provider
// HTML or fetch remote images. Only host-projected display fields belong here.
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

function inline(parent,text){
  const tokens=/`([^`\n]+)`|\*\*([^*\n]+)\*\*|\*([^*\n]+)\*|\[([^\[\]\n]+)\]\((https?:\/\/[^\s)]+)\)/gi
  let start=0
  for(const token of text.matchAll(tokens)){
    parent.append(text.slice(start,token.index))
    const [,code,bold,italic,label,url]=token
    if(url){
      const link=node('a',label)
      link.href=url
      link.target='_blank'
      link.rel='noopener noreferrer'
      parent.append(link)
    }else parent.append(node(code?'code':bold?'strong':'em',code||bold||italic))
    start=token.index+token[0].length
  }
  parent.append(text.slice(start))
  return parent
}

function codeBlock(language,source){
  const block=node('div',null,'code-block')
  const bar=node('div',language)
  if(navigator.clipboard?.writeText){
    const copy=action('Copy',async()=>{
      try{await navigator.clipboard.writeText(source);copy.textContent='Copied'}
      catch{copy.textContent='Copy failed'}
      setTimeout(()=>{copy.textContent='Copy'},1800)
    })
    bar.append(copy)
  }
  block.append(bar,node('pre',source))
  return block
}

function columns(line){
  return line.trim().replace(/^\||\|$/g,'').split('|').map(cell=>cell.trim())
}

// Keep unfinished streaming fences readable. Unsupported markup stays literal.
function markdown(text){
  const body=node('div',null,'prose')
  const lines=text.split(/\r?\n/)
  let paragraph,list
  for(let i=0;i<lines.length;i++){
    const line=lines[i]
    const bullet=line.match(/^\s*([-+*]|\d+\.)\s+(.+)$/)
    if(bullet){
      paragraph=null
      const tag=bullet[1].endsWith('.')?'ol':'ul'
      if(list?.localName!==tag){
        list=node(tag)
        if(tag==='ol')list.start=parseInt(bullet[1],10)
        body.append(list)
      }
      list.append(inline(node('li'),bullet[2]))
      continue
    }
    list=null
    const heading=line.match(/^(#{1,6})\s+(.+)$/)
    if(line.startsWith('```')){
      const start=++i
      while(i<lines.length&&!lines[i].startsWith('```'))i++
      body.append(codeBlock(line.slice(3).trim(),lines.slice(start,i).join('\n')))
    }else if(line.includes('|')&&lines[i+1]?.includes('|')&&columns(lines[i+1]).every(c=>/^:?-{3,}:?$/.test(c))){
      const wrap=node('div',null,'table-wrap')
      const table=node('table')
      function tableRow(text,tag){
        const row=table.insertRow()
        for(const cell of columns(text))row.append(inline(node(tag),cell))
      }
      tableRow(line,'th')
      i++
      while(lines[i+1]?.includes('|')&&!lines[i+1].startsWith('```'))tableRow(lines[++i],'td')
      wrap.append(table)
      body.append(wrap)
    }else if(heading)body.append(inline(node('h'+heading[1].length),heading[2]))
    else if(line.startsWith('> '))body.append(inline(node('blockquote'),line.slice(2)))
    else if(line.trim()){
      if(!paragraph){paragraph=node('p');body.append(paragraph)}
      else paragraph.append('\n')
      inline(paragraph,line)
      continue
    }
    paragraph=null
  }
  return body
}

function tasks(row){
  const list=node('details',null,'tasks')
  list.open=true
  const completed=row.plan.filter(task=>task?.status==='completed').length
  list.append(node('summary','Tasks · '+completed+' of '+row.plan.length))
  if(row.explanation)list.append(node('p',row.explanation))
  for(const task of row.plan){
    if(!task)continue
    const entry=node('div',task.step||task.text||'')
    const status=task.status==='completed'?'Completed':['in_progress','inProgress'].includes(task.status)?'Working':'Pending'
    entry.prepend(node('span',status,'task-status'))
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

function activity(row){
  const failed=row.success===false||!!row.error||row.status==='failed'||(typeof row.exitCode==='number'&&row.exitCode!==0)
  const title=row.tool||activityNames.get(row.type)||'Activity'
  const heading=node('span',title)
  const status=typeof row.exitCode==='number'?'Exit '+row.exitCode:row.status
  if(status||failed)heading.append(node('small',status||'Failed',failed?'failed':''))
  const details=node('details')
  const summary=node('summary')
  summary.append(heading)
  details.append(summary)
  for(const [key,label] of [
    ['command','Command'],['arguments','Input'],['prompt','Prompt'],['query','Query'],
    ['path','Path'],['changes','Changes'],['diff','Diff'],['summary','Summary'],
    ['text','Activity'],['aggregatedOutput','Output'],['output','Output'],['result','Result'],
    ['contentItems','Content'],['progress','Progress'],['error','Error']
  ]){
    const value=row[key]
    if(value==null||value==='')continue
    const text=Array.isArray(value)&&value.every(v=>typeof v==='string')?value.join('\n'):
      typeof value==='string'?value:JSON.stringify(value,null,2)
    details.append(node('small',label),node('pre',text))
  }
  return details.childElementCount>1?details:heading
}

export function renderRow(row,provider){
  if(!row)return null
  const article=node('article',null,'message')
  if(row.type==='userMessage'){
    article.classList.add('user')
    if(row.localPending)article.classList.add('pending')
    article.append(node('div','You','author'),node('div',row.text,'prompt'))
    for(const item of row.content||[]){
      if(item?.type!=='image'||!/^data:image\/(png|jpeg|gif|webp);base64,/i.test(item.url))continue
      const img=node('img')
      img.alt='Attached image'
      img.loading='lazy'
      img.src=item.url
      article.append(img)
    }
  }else if(row.type==='agentMessage'){
    if(!row.text)return null
    article.setAttribute('aria-label',provider||'Assistant')
    article.append(markdown(row.text))
  }else if(row.type==='providerNotice'){
    article.setAttribute('role','status')
    article.append(node('div',row.title||'Notice','author'),node('div',row.text||row.message,'prompt'))
  }else if(row.type==='contextCompaction'){
    article.classList.add('activity')
    article.append(row.text||'Context compacted')
  }else if(Array.isArray(row.plan))article.append(tasks(row))
  else{
    article.classList.add('activity')
    article.append(activity(row))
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
  const heading=node('div','Answer needed · '+provider,'question-heading')
  const content=node('div')
  const footer=node('div',null,'actions')
  const error=node('div')
  error.setAttribute('role','alert')
  form.append(heading,content,footer,error)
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
    const submit=action('Send answers',async()=>{
      if(submit.disabled)return
      const fields=[...form.querySelectorAll('button')]
      for(const button of fields)button.disabled=true
      try{
        await send(Object.fromEntries(questions.map((q,i)=>[q.id,answers[i].values])))
      }catch(reason){
        for(const button of fields)button.disabled=false
        error.textContent=reason.message
      }
    },'primary')
    footer.replaceChildren(node('small','Review response'),submit)
  }
  if(pages.length)edit(0)
  return form
}
