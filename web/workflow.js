import {copyButton} from './conversation.js'

// These controls live outside the sandboxed document. No data from document
// scripts can select a session, answer a decision or authorize implementation.
export function setupWorkflow({$,el,button,panelAction,agents,full,key,mutate,returnToConversation}){
  const drafts=new Map()
  function mount({row,t,plan,valid,computer}){
    const token=plan?.token||plan?.annotation_token
    if(!agents()||!token||plan.change&&(!full()||!t.project))return
    const controls=plan.controls
    if(!controls&&!plan.change&&!plan.annotation_token)return
    const id=JSON.stringify([key(t),row.id,token])
    const draft=drafts.get(id)||{answers:new Map(),comment:''}
    drafts.set(id,draft)
    const box=el('fieldset',null,'workflow'),bar=el('div',null,'actions'),body=el('div'),error=el('small')
    error.setAttribute('role','alert')
    box.append(bar,body,error)
    $('pane').append(box)
    const decisions=controls?.decisions||[]
    const current=()=>valid()&&key(t)===key()
    async function send(command,publish=false){
      if(box.disabled||!current())return
      box.disabled=true
      error.textContent=''
      try{
        const result=await mutate({Plan:[command.Annotation ? plan.annotation_token : token,command]},t,current)
        if(!current()||result.Done==null)return
        if(publish){
          body.replaceChildren(el('p','PR description updated. Reopen the result before making another update.'))
          delete draft.preview
          update.remove()
        }else{
          if(command.Annotation&&draft.answers.size)draft.comment=''
          else if(command.Feedback&&draft.comment&&plan.annotation_token)draft.answers.clear()
          else drafts.delete(id)
          $('panel').close()
          returnToConversation()
        }
      }catch(e){
        if(current())error.textContent=e.message
      }finally{box.disabled=false}
    }
    function hide(){
      body.replaceChildren()
      error.textContent=''
      bar.hidden=false
      bar.querySelector('button')?.focus()
    }
    function feedback(answering=false){
      const questions=answering?decisions:[]
      bar.hidden=true
      const form=el('form',null,'workflowForm')
      body.replaceChildren(form)
      const action=el('button',questions.length?'Review response':'Send to Session','primary')
      const update=()=>action.disabled=questions.length?
        questions.some(d=>!draft.answers.get(d.key)?.value.trim()):!draft.comment.trim()
      for(const decision of questions){
        const field=el('fieldset')
        field.append(el('legend',decision.prompt))
        function option(label,value,description){
          const line=el('label'),radio=el('input'),text=el('span',label)
          radio.type='radio'
          radio.name=decision.key
          const saved=draft.answers.get(decision.key)
          radio.checked=!!saved&&!saved.custom&&value===saved.value
          if(description)text.append(el('small',description))
          radio.onchange=()=>{
            own.value=''
            draft.answers.set(decision.key,{value,label})
            update()
          }
          line.append(radio,text)
          field.append(line)
        }
        for(const choice of decision.options)option(choice.label,choice.id,choice.description)
        const own=el('textarea'),previous=draft.answers.get(decision.key)
        own.placeholder='Your answer'
        own.setAttribute('aria-label','Your answer to '+decision.prompt)
        if(previous?.custom)own.value=previous.value
        own.oninput=()=>{
          for(const radio of field.querySelectorAll('input'))radio.checked=false
          draft.answers.set(decision.key,{custom:true,value:own.value,label:own.value})
          update()
        }
        field.append(own)
        form.append(field)
      }
      const comment=el('textarea')
      comment.placeholder=questions.length?'Additional feedback (optional)':'Feedback for this revision'
      comment.setAttribute('aria-label',comment.placeholder)
      comment.value=draft.comment
      comment.oninput=()=>{draft.comment=comment.value;update()}
      const footer=el('div',null,'actions')
      footer.append(button('Cancel',hide),action)
      if(!answering||!plan.annotation_token)form.append(comment)
      form.append(footer)
      form.onsubmit=event=>{
        event.preventDefault()
        if(action.disabled)return
        if(questions.length)return review()
        const text=draft.comment.trim()
        if(plan.annotation_token){
          // Use the desktop's whole-artifact annotation envelope, including
          // indentation so a second paragraph cannot become a new target.
          return send({Annotation:'1 comment on 1 target\n\n1. Whole artifact · Whole artifact\n• '+text.replaceAll('\n','\n  ')})
        }
        if(plan.change)return send({Change:{Feedback:text}})
        return send({Feedback:{answers:{},response:text}})
      }
      update()
      form.querySelector('input,textarea').focus()
    }
    function review(){
      const answers=Object.create(null),summary=el('div',null,'workflowReview')
      for(const d of decisions){
        const answer=draft.answers.get(d.key)
        if(!answer?.value.trim())return
        answers[d.key]=(answer.custom?'custom:':'option:')+answer.value
        summary.append(el('strong',d.prompt),el('p',answer.label))
      }
      const response=plan.annotation_token?'':draft.comment.trim()
      if(response)summary.append(el('p',response))
      summary.append(el('small','Sending these answers requests an updated plan. Implementation requires separate approval.'))
      const footer=el('div',null,'actions'),edit=button('Edit',()=>feedback(true))
      footer.append(edit,button('Send response',()=>send({Feedback:{answers,response}}),'primary'))
      body.replaceChildren(summary,footer)
      edit.focus()
    }
    function preview(){
      const [url,markdown]=plan.change.preview
      bar.hidden=true
      const editor=el('textarea'),footer=el('div',null,'actions')
      editor.value=draft.preview??markdown
      editor.setAttribute('aria-label','Proposed PR description')
      editor.oninput=()=>draft.preview=editor.value
      footer.append(button('Cancel',hide),button('Publish',()=>{
        if(confirm('Replace the description of '+url+' with the edited text?'))return send({Change:{Publish:editor.value}},true)
      },'primary'))
      body.replaceChildren(el('strong',url),editor,footer)
      editor.focus()
    }
    if(plan.annotation_token||(!decisions.length&&(controls?.feedback||plan.change)))
      bar.append(panelAction('message-circle','Comment',()=>feedback()))
    if(controls?.feedback&&decisions.length)
      bar.append(panelAction('message-circle','Answer decisions',()=>feedback(true)))
    const update=panelAction('edit','Update PR description',preview)
    if(plan.change){
      const copy=copyButton('Copy Markdown',plan.change.markdown,true)
      bar.append(copy,panelAction('refresh','Regenerate',()=>{
        if(confirm('Capture the latest changes and regenerate?'))return send({Change:'Regenerate'})
      }))
      if(plan.change.preview)bar.append(update)
    }else if(controls?.approve&&!decisions.length){
      if(controls.change_decisions)bar.append(panelAction('edit','Change decisions',()=>send('ChangeDecisions')))
      bar.append(panelAction('check','Approve & implement',()=>{
        if(confirm('Approve '+row.title+' on '+computer+'?'))return send('Approve')
      }))
    }
  }
  return {mount,reset:()=>drafts.clear()}
}
