// Keep the provider's exact labels as the accessible names and answer values.
// The choice grid and display hints follow views/components/question.rs.
function displayName(label){
  const suffix=' (Recommended)'
  if(label.endsWith(suffix)&&label.slice(0,-suffix.length).trim())return label.slice(0,-suffix.length)
  return label
}

const glyphs=new Map([
  ['restart','restart retry'],['copy','copy duplicate'],['folder','folder checkout directory'],
  ['play','run launch start'],['file','file files summary'],['archive','archive backup'],
  ['history','history minutes hours'],['contrast','accessibility contrast'],['eye','visual preview inspect'],
  ['monitor','local mac windows desktop'],['wifi','network server reconnection'],['download','download install installation'],
  ['search','search'],['project-bolt','performance speed'],['check','success successful']
].flatMap(([glyph,words])=>words.split(' ').map(word=>[word,glyph])))

function choiceGlyph(name){
  const lower=name.toLowerCase()
  if(/^i['’]ll /.test(lower))return 'person'
  if(lower.includes('/')&&lower.includes('.'))return 'file'
  if(/^(fix|feat)\//.test(lower))return 'git-branch'
  for(const word of lower.split(/[^\p{L}\p{N}]+/u))if(glyphs.has(word))return glyphs.get(word)
  return 'message-circle'
}

function layout(options){
  if(options.length<2||options.some(({label,description='',preview})=>
    preview!=null||label.includes('\n')||description.includes('\n')||
    [...displayName(label)].length>43||[...description].length>105))return 'list'
  if(options.length>4)return 'compact'
  return options.length===3?'three':'two'
}

// Use the same tolerance as QuestionNumber so decimal steps such as 0.1
// remain valid after subtraction and division in binary floating point.
function numericField(number,input,page,{node,questionAction}){
  const {min,max,unit}=number
  const increment=number.step??1
  const position=value=>{
    const pos=(value-min)/increment,nearest=Math.round(pos)
    const tolerance=8*Number.EPSILON*(Math.abs(value)+Math.abs(min)+increment)/increment
    return Math.abs(pos-nearest)<=Math.min(tolerance,.000001)?nearest:pos
  }
  const valid=value=>Number.isFinite(value)&&value>=min&&value<=max&&
    (number.step==null||Number.isInteger(position(value)))
  const decimals=n=>{
    const [base,exponent]=String(n).split('e')
    return Math.max(0,(base.split('.')[1]?.length||0)-Number(exponent||0))
  }
  const precision=Math.max(decimals(min),decimals(increment))
  const end=Math.floor(position(max))
  function adjusted(increase){
    const value=input.value.trim()?Number(input.value):NaN
    const idx=Number.isFinite(value)?
      increase?Math.floor(position(value))+1:Math.ceil(position(value))-1:
      increase?0:end
    const next=min+increment*Math.max(0,Math.min(end,idx))
    const candidate=next.toFixed(Math.min(precision,100))
    return valid(Number(candidate))&&Number(candidate)!==value?candidate:null
  }
  function adjust(increase){
    const button=questionAction(increase?'plus':'minus','',()=>{
      const next=adjusted(increase)
      if(next==null)return
      input.value=next
      input.dispatchEvent(new Event('input',{bubbles:true}))
    })
    button.setAttribute('aria-label',[(increase?'Increase':'Decrease')+' by',increment,unit].filter(Boolean).join(' '))
    return button
  }
  input.inputMode='decimal'
  if(number.default_value!=null)input.value=number.default_value
  const field=node('div',null,'question-number')
  const minus=adjust(false),plus=adjust(true)
  field.append(minus,input,plus)
  if(unit)field.append(node('span',unit))
  const hint='Range '+min+' to '+max+(unit?' '+unit:'')+(number.step!=null?' in steps of '+increment:'')
  page.append(field,node('small',hint))
  return {
    valid:text=>/^-?\d+(\.\d+)?$/.test(text)&&valid(Number(text)),
    refresh(){
      minus.disabled=adjusted(false)==null
      plus.disabled=adjusted(true)==null
    }
  }
}

function promptParts(q){
  const last=q.text.lastIndexOf('. ')
  if(q.description==null&&last>=0&&[...q.text].length>300&&q.text.trimEnd().endsWith('?')&&
    [...q.text.slice(last+2)].length<=150)return [q.text.slice(last+2),q.text.slice(0,last+1)]
  return [q.text,q.description]
}

export function questionPage(q,index,count,title,helpers){
  const {node,icon}=helpers
  const intro=node('div',null,'question-prompt'),page=node('section',null,'question-options')
  const [prompt,description]=promptParts(q)
  intro.tabIndex=0
  if(title)intro.append(node('strong',title))
  if(count>1)intro.append(node('small','Question '+(index+1)+' of '+count))
  const heading=node('strong',prompt,'question-text')
  if([...prompt].length>110)heading.classList.add('long')
  intro.append(heading)
  if(description){
    const context=node('p',description)
    intro.append(context)
    if([...description].length>220||description.split('\n').length>3){
      const expand=helpers.questionAction('chev-down','Read full context',()=>{
        const collapsed=context.classList.toggle('collapsed')
        expand.replaceChildren(icon(collapsed?'chev-down':'chev-up'),collapsed?'Read full context':'Show less')
        expand.setAttribute('aria-expanded',String(!collapsed))
        if(collapsed)intro.scrollTop=0
      },'question-context')
      context.id=helpers.id+'-context-'+index
      context.classList.add('collapsed')
      expand.setAttribute('aria-expanded','false')
      expand.setAttribute('aria-controls',context.id)
      intro.append(expand)
    }
  }
  const instruction=q.options.length?(q.multiple?'Select all that apply':'Select one'):''
  const hint=node('small')
  if(q.header||instruction)intro.append(hint)
  page.setAttribute('role','group')
  page.setAttribute('aria-label',q.text)
  page.dataset.layout=layout(q.options)
  if(q.options.every(o=>!o.description&&o.preview==null&&[...o.label].length<40))page.classList.add('plain')
  else if(['two','three'].includes(page.dataset.layout))page.classList.add('cards')
  const choices=[]
  let custom,other,numeric
  function choice(text,description,preview,own=false){
    const label=node('label',null,own?'own':'option')
    const input=node('input')
    input.type=q.multiple?'checkbox':'radio'
    input.name='choice-'+index
    input.value=text
    input.setAttribute('aria-label',text)
    const name=displayName(text)
    const copy=node('span',null,'choice-copy')
    const heading=node('span',name,'choice-title')
    copy.append(heading)
    if(name!==text)copy.append(node('span','Recommended','recommended'))
    if(description||preview){
      const detail=node('small',description)
      if(preview)detail.append(node('pre',preview))
      detail.id=helpers.id+'-'+index+'-'+choices.length
      input.setAttribute('aria-describedby',detail.id)
      copy.append(detail)
    }
    label.append(icon(own?'edit':choiceGlyph(name)),copy,input)
    page.append(label)
    return input
  }
  for(const option of q.options){
    const input=choice(option.label,option.description,option.preview)
    choices.push(input)
    input.onchange=()=>{
      if(!q.multiple&&custom){custom.value='';custom.hidden=true}
    }
  }
  const number=q.kind?.Number
  if(q.allow_custom||!q.options.length){
    custom=node(q.secret||number?'input':'textarea')
    if(q.secret)custom.type='password'
    if(!q.secret&&!number)custom.rows=choices.length?2:4
    custom.placeholder=q.placeholder||(number?'e.g. '+number.min:choices.length?'Write your answer':'Type your answer…')
    custom.setAttribute('aria-label',q.text)
    if(choices.length){
      other=choice(q.multiple?'Add a custom answer':'Write my own answer',null,null,true)
      custom.hidden=true
      other.onchange=()=>{
        custom.hidden=!other.checked
        if(other.checked)custom.focus()
      }
      custom.oninput=()=>{other.checked=true;custom.hidden=false}
    }
    if(number)numeric=numericField(number,custom,page,helpers)
    else page.append(custom)
  }
  function refresh(){
    const selected=choices.filter(input=>input.checked).length+Number(!!(other?.checked&&custom.value.trim()))
    hint.textContent=[q.header,instruction,q.multiple&&selected+' selected'].filter(Boolean).join(' · ')
    numeric?.refresh()
  }
  function read(){
    const values=choices.filter(input=>input.checked).map(input=>input.value)
    let extra=''
    if(custom&&(!other||other.checked)){
      extra=q.secret?custom.value:custom.value.trim()
      if(!extra.trim()||values.includes(extra))return null
      if(numeric&&!numeric.valid(extra.trim()))return null
      values.push(extra)
    }
    if(!values.length)return null
    const summary=q.secret?'Provided securely':values.map(v=>{
      if(number?.unit)return v+' '+number.unit
      return q.multiple&&extra&&v===extra?'Custom answer\n'+v:v
    }).join('\n')
    const impact=!q.secret&&!q.multiple&&!extra&&q.options.find(o=>o.label===values[0])?.description
    return {values,summary,impact}
  }
  return {intro,page,read,refresh}
}

// Measure the scrollable body without counting space reserved by the shortcut.
// The header, current prompt and submit controls stay available while reading.
export function questionOverflow(content,{questionAction,icon}){
  let body,frame,top=false
  const link=questionAction('chev-down','Show more',()=>{
    body.scrollTop=top?0:body.scrollTop+body.clientHeight*.85
  },'question-more')
  link.hidden=true
  link.setAttribute('aria-controls',content.id)
  const observer=new ResizeObserver(schedule)
  function schedule(){
    if(!frame)frame=requestAnimationFrame(measure)
  }
  function measure(){
    frame=0
    if(!body.isConnected||content.hidden){link.hidden=true;return}
    const available=body.clientHeight+link.offsetHeight
    link.hidden=available<96||body.scrollHeight<=available+1
    if(link.hidden)return
    top=body.scrollHeight-body.scrollTop-body.clientHeight<=1
    const bottom=body.getBoundingClientRect().bottom
    const count=top?0:[...body.querySelectorAll('.option')].filter(item=>item.getBoundingClientRect().bottom>bottom).length
    const text=top?'Back to top':!count?'Show more':count===1?'1 more option':count+' more options'
    if(link.textContent!==text)link.replaceChildren(icon(top?'chev-up':'chev-down'),text)
  }
  return {
    link,schedule,
    observe(next){
      observer.disconnect()
      body=next
      body.onscroll=schedule
      link.hidden=true
      observer.observe(body)
      schedule()
    }
  }
}
