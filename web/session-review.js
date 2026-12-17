import {markdown} from './response-markdown.js'

// As in native ReviewSummary, show the first prose paragraph, omit the
// deliverable field and keep verification in the compact session overview.
function overview(source,brief){
  const checks=[]
  if(brief)source=source.split('\n').filter(line=>{
    const match=/^\s*(Verification|Deliverable):\s*(.*)$/.exec(line)
    if(match?.[1]==='Verification')checks.push(match[2])
    return !match
  }).join('\n')
  const prose=markdown(source,()=>document.createElement('pre'))
  let text=''
  for(const p of prose.querySelectorAll('p')){
    const plain=p.cloneNode(true)
    plain.querySelectorAll('a').forEach(link=>link.remove())
    if(!/[\p{L}\p{N}]/u.test(plain.textContent))continue
    text=p.textContent
    break
  }
  const result=[text,...checks].join(' ').trim().replace(/\s+/g,' ')
  const chars=Array.from(result)
  if(chars.length<=240)return result
  const prefix=chars.slice(0,239).join('')
  const space=prefix.lastIndexOf(' ')
  return (space<0?prefix:prefix.slice(0,space))+'…'
}

export function sessionReview({tray,el,icon,button,call,agents,state,target,itemText}){
  let shown
  function receipt(delta){
    const s=state(),review=delta?.activity.review,pending=review?.pending
    if(!pending||s.session_cards[target().session]?.status!=='Review'||
       !['Done','Idle'].includes(s.conversation?.status))return
    const period=delta.periods[pending.period]
    if(!period||pending.period!==delta.periods.length-1||period.end_item==null||period.end_item>delta.rows.length)return
    return {id:pending.id,period,review}
  }
  function fresh(delta){
    return JSON.stringify(delta.revision)===JSON.stringify(state().conversation?.revision)
  }
  function render(delta){
    const current=receipt(delta)
    if(!current){
      shown=null
      tray.replaceChildren()
      return
    }
    const {id,period,review}=current
    const stamp=JSON.stringify([id,agents(),review.summary,period.end_item])
    if(shown?.stamp===stamp){
      shown.delta=delta
      if(shown.mark)shown.mark.disabled=shown.sent||!fresh(delta)
      return id
    }
    if(!fresh(delta))return
    const token=shown={stamp,delta,sent:false}
    const start=Math.min(review.reviewed_through||0,period.start_item)
    let source=review.summary
    if(!source){
      for(let i=period.end_item-1;i>=start;i--){
        const item=delta.rows[i]
        if(item?.type==='agentMessage'&&item.phase!=='commentary'&&itemText(item).trim()){
          source=itemText(item)
          break
        }
      }
    }
    const text=source?overview(source,!!review.summary):''
    const header=el('div',null,'reviewHeader')
    const description=el('p',text)
    const label=text?button('',()=>{
      description.hidden=!description.hidden
      label.setAttribute('aria-expanded',String(!description.hidden))
    }):el('span')
    if(text){
      label.setAttribute('aria-expanded','true')
      label.append(icon('chev-right'))
    }
    label.append(icon('status-success'),'Ready for review')
    header.append(label)
    if(agents()){
      const mark=button('Mark reviewed',async()=>{
        if(shown!==token||!agents()||!fresh(token.delta)||!receipt(token.delta))return
        token.sent=true
        mark.disabled=true
        try{await call({Session:{MarkReviewed:id}},true)}
        catch(error){
          if(shown!==token)return
          token.sent=false
          mark.disabled=!fresh(token.delta)
          throw error
        }
      },'markReviewed')
      token.mark=mark
      mark.prepend(icon('check'))
      header.append(mark)
    }
    tray.replaceChildren(header)
    if(text)tray.append(description)
    return id
  }
  return render
}
