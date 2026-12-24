// Request controls stay mounted while unrelated questions, approvals and
// transcripts change. Only the host supplies actions and request fingerprints.
export function setupRequests({box,el,button,icon,agents,full,ready,key,host,mutate,preserveInteger}){
  const cards=new Map()
  let fieldId=0

  function heading(title,provider,source){
    const row=el('div',null,'requestHeading')
    const name=provider==='claude'?'Claude Code':'Codex'
    const by=el('small',source?name+' · '+source:name)
    by.prepend(icon(provider==='claude'?'claude':'codex'))
    row.append(icon(source?'status-attention':'lock'),el('strong',title),by)
    return row
  }
  function action(label,glyph,run,primary=false){
    const control=button(label,run,primary?'primary':'')
    control.prepend(icon(glyph))
    return control
  }
  function disclosure(label,content){
    const details=el('details'),summary=el('summary',label)
    summary.prepend(icon('chev-right'))
    details.append(summary,content)
    return details
  }
  function group(title){
    const tray=el('details',null,'requestGroup'),summary=el('summary',title)
    summary.prepend(icon('chev-right'),icon('status-attention'))
    tray.append(summary)
    tray.open=true
    return tray
  }
  const approvals=group('Approval needed'),forms=group('Input needed')

  function actionMenu(head,more){
    const trigger=action('','more',event=>{
      event.preventDefault()
      if(more.matches(':popover-open'))return more.hidePopover()
      more.showPopover({source:trigger})
      const rect=trigger.getBoundingClientRect()
      const top=window.visualViewport?.offsetTop||0,bottom=top+(window.visualViewport?.height||innerHeight)
      const up=rect.top-top>bottom-rect.bottom
      more.style.maxHeight=Math.max(0,(up?rect.top-top:bottom-rect.bottom)-12)+'px'
      more.style.left=Math.max(8,Math.min(innerWidth-8,rect.right)-more.offsetWidth)+'px'
      more.style.top=(up?rect.top-4-more.offsetHeight:rect.bottom+4)+'px'
      more.querySelector('button:enabled')?.focus({preventScroll:true})
    })
    trigger.setAttribute('aria-label','Other request actions')
    trigger.title='Other request actions'
    trigger.popoverTargetElement=more
    more.popover='auto'
    more.setAttribute('aria-label','Other request actions')
    more.addEventListener('click',event=>{
      if(event.target.closest('button:enabled')&&more.matches(':popover-open'))more.hidePopover()
    },true)
    head.append(trigger,more)
  }

  function approval(card,c,request,control,reply){
    const {title,details,choices,command_extra:extra}=control
    const edited=request.claudeInput
    const claude=!!edited&&typeof edited==='object'&&!Array.isArray(edited)
    const command=extra!=null?(request.claudeInput?.command??request.params?.command):null
    card.classList.toggle('commandApproval',command!=null)
    const summary=command!=null&&typeof edited?.description==='string'&&edited.description.trim()
    const agent=request.groveAgent
    const caption=summary?(agent?agent+': ':'')+summary:title
    card.setAttribute('aria-label',caption)
    const head=heading(caption,c.provider)
    const more=el('div',null,'otherActions')
    const reason=request.claudeRequest?.decision_reason??request.params?.reason
    const original=el('pre',details||JSON.stringify(request.claudeRequest||request.params||request,null,2),'requestDetails')
    card.append(head)
    if(command!=null){
      if(reason)card.append(el('p',reason))
      const lines=[command]
      if(request.params?.cwd)lines.push('Working directory\n'+request.params.cwd)
      if(extra)lines.push(extra)
      if(request.params?.proposedExecpolicyAmendment&&!choices.some(([id])=>id==='execpolicy'))
        lines.push('Proposed command prefix\n'+JSON.stringify(request.params.proposedExecpolicyAmendment,null,2))
      original.textContent=lines.join('\n\n')
      card.append(disclosure('Inspect command',original))
    }else card.append(original)

    const feedback=el('textarea'),input=el('textarea'),validation=el('p',null,'requestError')
    input.hidden=feedback.hidden=true
    input.rows=5
    input.spellcheck=false
    input.setAttribute('aria-label','Edited tool input')
    feedback.rows=2
    feedback.placeholder='Feedback when declining (optional)'
    feedback.setAttribute('aria-label','Feedback when declining')
    validation.setAttribute('role','alert')
    const direct=el('div',null,'requestActions')
    const has=id=>choices.some(([offered])=>offered===id)
    const allows=[]
    function overflow(id){
      if(command==null||['allow_once','deny','execpolicy'].includes(id))return false
      if(id==='allow_session')return has('allow_once')
      if(id==='cancel')return has('deny')
      return has('allow_once')||has('deny')
    }
    function jsonInput(){
      if(input.hidden)return null
      const data=JSON.parse(input.value,preserveInteger)
      if(!data||typeof data!=='object'||Array.isArray(data)||JSON.isRawJSON?.(data))throw Error('Expected an object')
      return data
    }
    function validate(){
      try{jsonInput();validation.textContent=''}
      catch{validation.textContent='Enter a valid JSON object to allow this request.'}
      for(const allow of allows)allow.disabled=!!validation.textContent
    }
    if(claude){
      if(full()){
        const edit=button('Edit tool input',()=>{
          input.hidden=!input.hidden
          edit.textContent=input.hidden?'Edit tool input':'Use original input'
          input.value=input.hidden?'':JSON.stringify(edited,null,2)
          validate()
          if(!input.hidden)input.focus()
        })
        input.oninput=validate
        more.append(edit)
      }
      if(has('deny')||has('cancel'))more.append(button('Add feedback',()=>{
        feedback.hidden=false
        feedback.focus()
      }))
    }
    for(const [choice,label,extended] of choices){
      if(extended&&!full())continue
      const deny=choice==='deny'||choice==='cancel'
      const alternative=choice==='deny'&&claude&&command!=null
      const control=action(alternative?'Ask for another approach':label,alternative?'reply':deny?'close':'check',()=>{
        const updated=deny?null:jsonInput()
        const reason=deny&&(feedback.value.trim()||(alternative?'Please try a different approach.':''))
        if(extended&&!confirm(label+' on '+host()+'?\n\n'+details))return
        return reply({choice,input:updated,feedback:reason||null})
      },choice==='allow_once')
      if(!deny)allows.push(control)
      if(choice==='execpolicy'){
        const policy=el('div')
        policy.append(el('pre',JSON.stringify(request.params?.proposedExecpolicyAmendment,null,2),'requestDetails'),control)
        card.append(disclosure('Matching command prefix',policy))
      }else if(overflow(choice))more.append(control)
      else direct.append(control)
    }
    if(more.childElementCount)actionMenu(head,more)
    if(!choices.length)card.append(el('p','Review this request on the host computer.'))
    card.append(input,feedback,validation,direct)
  }

  function formCard(form,c,request,reply){
    const {fields}=request.mode.Form
    const who=request.server_name==='cua_repl'?'Computer Use':request.server_name
    const title=who+(fields.length?' needs your input':' needs permission')
    form.autocomplete='off'
    form.setAttribute('aria-label',title)
    form.onsubmit=e=>e.preventDefault()
    form.append(heading(title,c.provider,request.server_name),el('p',request.message))
    const read=fields.map(field=>formField(form,field))
    function values(){
      const entries=[]
      let valid=true
      for(const field of read){
        const result=field()
        if(result===null)valid=false
        else if(result)entries.push(result)
      }
      return valid?Object.fromEntries(entries):null
    }
    const controls=el('div',null,'requestActions')
    const submit=action(fields.length?'Submit':'Allow','check',()=>{
      const content=values()
      if(content)return reply({action:'accept',content})
    },true)
    controls.append(action('Cancel request','close',()=>reply({action:'cancel',content:null})),
      action('Decline','close',()=>reply({action:'decline',content:null})),submit)
    form.append(controls)
    form.oninput=form.onchange=()=>{submit.disabled=!values()}
    form.oninput()
  }

  function formField(form,field){
    const {kind,title,required,description}=field
    const root=el('fieldset'),legend=el('legend',title+(required?' (required)':' (optional)'))
    root.append(legend)
    const enabled=el('input')
    enabled.type='checkbox'
    enabled.checked=required||field.default!=null
    if(!required){
      const include=el('label','Provide '+title)
      include.prepend(enabled)
      root.append(include)
    }
    const body=el('div',null,'requestField')
    const warning=el('small',null,'requestError')
    warning.id='request-error-'+(++fieldId)
    if(description)body.append(el('p',description))
    const number=kind.Number,multi=kind.MultiSelect
    const hint=fieldHint(number,multi)
    if(hint)body.append(el('small',hint))
    let read
    if(kind==='Boolean'||kind.Select||multi){
      const boolean=kind==='Boolean'
      const options=boolean?[{title:'Yes',value:'yes'}]:(kind.Select||multi).options
      const inputs=options.map(({title,value})=>{
        const input=el('input'),label=el('label',title)
        input.type=kind.Select?'radio':'checkbox'
        input.name='choice-'+fieldId
        input.value=value
        input.checked=boolean?field.default===true:multi?!!field.default?.includes(value):field.default===value
        label.prepend(input)
        if(boolean)label.append(el('small','Unchecked sends No.'))
        body.append(label)
        return input
      })
      read=()=>{
        if(boolean)return inputs[0].checked
        const selected=inputs.filter(i=>i.checked).map(i=>i.value)
        if(!multi&&selected.length===0)throw Error('Choose an option.')
        if(multi&&(selected.length<(multi.min_items??0)||selected.length>(multi.max_items??Infinity)))throw Error(hint)
        return multi?selected:selected[0]
      }
    }else{
      const input=el('input')
      input.setAttribute('aria-label',title)
      input.setAttribute('aria-describedby',warning.id)
      if(number){
        input.type='number'
        input.step=number.integer?'1':'any'
        if(number.minimum!=null)input.min=number.minimum
        if(number.maximum!=null)input.max=number.maximum
      }else if(kind.String.format)input.placeholder=kind.String.format
      input.value=field.default??''
      body.append(input)
      read=()=>{
        if(number){
          const value=input.valueAsNumber
          if(!Number.isFinite(value))throw Error('Enter a value.')
          if(number.integer&&!Number.isSafeInteger(value))throw Error('Enter a whole number within the supported range.')
          if(value<(number.minimum??-Infinity)||value>(number.maximum??Infinity))throw Error('Number is outside the allowed range.')
          return value
        }
        const text=input.value
        const {min_length:min,max_length:max,format}=kind.String
        const length=[...text].length
        if(!required&&!text)return undefined
        if(required&&!text)throw Error('Enter a value.')
        if(length<(min??0)||length>(max??Infinity))throw Error('Text length is outside the allowed range.')
        if(format&&!validFormat(text,format))throw Error('Enter a valid '+format+'.')
        return text
      }
    }
    body.append(warning)
    root.append(body)
    form.append(root)
    return ()=>{
      body.hidden=!enabled.checked
      if(body.hidden)return
      try{
        const value=read()
        warning.textContent=''
        if(value!==undefined)return [field.name,value]
      }catch(error){
        warning.textContent=error.message
        return null
      }
    }
  }

  function update(c,controls){
    const active=new Set(),focus=box.contains(document.activeElement)?document.activeElement:null
    const {provider,epoch}=c
    function mount(kind,request,control){
      if(!request||!control)return
      const form=kind==='Form',fingerprint=form?control:control.fingerprint
      const identity=JSON.stringify([key(),provider,epoch,kind,request.id,fingerprint,full()])
      active.add(identity)
      const previous=cards.get(identity)
      if(previous){
        if(c.error&&previous.inert&&previous.submitted){
          previous.submitted=previous.inert=false
          previous.removeAttribute('aria-busy')
        }
        return
      }
      const card=el(form?'form':'section',null,'requestCard')
      const error=el('div',null,'requestError')
      error.setAttribute('role','alert')
      const reply=async data=>{
        if(!ready()||cards.get(identity)!==card||card.inert||!card.isConnected)return
        card.inert=true
        card.setAttribute('aria-busy','true')
        error.textContent=''
        try{
          await mutate({Respond:{[kind]:{epoch,id:request.id,fingerprint,...data}}})
          card.submitted=true
        }catch(reason){
          card.inert=false
          card.removeAttribute('aria-busy')
          error.textContent=reason.message
        }
      }
      if(form)formCard(card,c,request,reply)
      else approval(card,c,request,control,reply)
      card.append(error)
      cards.set(identity,card)
    }
    if(agents()&&controls){
      mount('Approval',c.approval,controls.approval)
      c.requests?.approvals?.forEach((request,i)=>mount('Approval',request,controls.more_approvals?.[i]))
      if(full())c.requests?.forms?.forEach((request,i)=>mount('Form',request,i?controls.more_forms?.[i-1]:controls.form))
    }
    for(const [id,card] of cards)if(!active.has(id)){card.remove();cards.delete(id)}
    // Never detach an unchanged field. That would discard focus and composition.
    const commands=[...cards.values()].every(node=>node.matches('form,.commandApproval'))
    for(const id of active){
      const node=cards.get(id)
      const owner=node.matches('form')?forms:commands?box:approvals
      if(node.parentElement!==owner)owner.append(node)
    }
    for(const tray of [approvals,forms]){
      if(tray.childElementCount===1){tray.remove();tray.open=true}
      else if(!tray.isConnected)box.append(tray)
    }
    if(focus&&!focus.isConnected)document.getElementById('draft').focus({preventScroll:true})
  }
  function reset(){
    for(const card of cards.values())card.remove()
    cards.clear()
    box.replaceChildren()
    forms.open=approvals.open=true
  }
  return {update,reset}
}

function fieldHint(number,multi){
  if(multi){
    const {min_items:min,max_items:max}=multi
    if(min!=null&&max!=null)return 'Select '+min+(max===min?'':'–'+max)
    if(min!=null)return 'Select at least '+min
    if(max!=null)return 'Select up to '+max
    return 'Select all that apply'
  }
  if(number){
    const {minimum:min,maximum:max}=number
    const what=number.integer?'Enter a whole number':'Enter a number'
    if(min!=null&&max!=null)return what+' from '+min+' to '+max
    if(min!=null)return what+' of at least '+min
    if(max!=null)return what+' up to '+max
    return what
  }
}

// Check supported string formats without navigating to provider-supplied URLs.
// The host revalidates the complete form against the original schema on dispatch.
function validFormat(text,format){
  if(/[\s\p{Cc}]/u.test(text))return false
  if(format==='email')return /^[^@]+@[^@]+$/.test(text)
  if(format==='uri')return /^[a-z][a-z0-9+.\-]*:.+$/i.test(text)
  const date=text.slice(0,10)
  if(!/^\d{4}-\d{2}-\d{2}$/.test(date)||!Number.isFinite(Date.parse(date))||
    new Date(date).toISOString().slice(0,10)!==date)return false
  if(format==='date')return date===text
  return format==='date-time'&&/^T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?(?:Z|[+-](?:[01]\d|2[0-3]):[0-5]\d)$/i.test(text.slice(10))
}
