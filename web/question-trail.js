// All question state is owned by one mounted conversation. Answer values are
// never persisted in browser storage or inferred from successful transport.
export function questionTrail({form,receipt,agents,call,target,text}){
  const offered=new Map(),submitted=new Map()
  const tray=document.getElementById('questionTray')
  let history=[],owner
  const keyOf=value=>JSON.stringify(value)
  const stamp=item=>item?.id??keyOf([item?.type,item?.text])
  const latest=c=>c.requests?.acknowledgements?.[0]?.[0]??0

  return (c,items,loading,anchor)=>{
    const anchors=new Map()
    const identity=keyOf([c.provider,c.epoch])
    if(!agents()||identity!==owner){
      owner=identity
      offered.clear()
      submitted.clear()
      history=[]
    }
    if(!agents()){
      tray.replaceChildren()
      return anchors
    }
    const turn=target().turn
    const groups=[c.question,...(c.requests?.questions||[])].filter(group=>group?.questions.length&&!group.questions.some(q=>q.secret))
    const active=new Set()
    for(const group of groups){
      const asynchronous=group.source==='AsyncMessage'
      const id=keyOf([c.provider,c.epoch,asynchronous?null:turn,group])
      active.add(id)
      if(offered.has(id))continue
      // The tray can be used before the first history page arrives. Keep one
      // position object through offer, submission and receipt so an answer
      // never drifts past activity appended while that page was in flight.
      const current={group,position:{at:Number.isSafeInteger(anchor)&&anchor>=0?anchor:null}}
      const {card,source}=form(group,c.provider,async answers=>{
        if(offered.get(id)!==current||!agents())throw Error('Question changed')
        if(answers){
          submitted.set(id,{group,position:current.position,
            epoch:c.epoch,turn,after:current.after,asynchronous,answers,
            echo:asynchronous?group.questions.map(q=>q.text+'\n'+answers[q.id].join(', ')).join('\n\n'):null})
        }
        try{await call({ReplyQuestion:[c.epoch,group.instance,group.id,answers]},true)}
        catch(error){submitted.delete(id);throw error}
      })
      current.card=card
      current.node=source
      offered.set(id,current)
    }
    for(const [id,current] of offered){
      if(!active.has(id)){offered.delete(id);continue}
      current.after=latest(c)
    }
    for(const [id,entry] of submitted){
      const same=keyOf(entry.epoch)===keyOf(c.epoch)
      const ack=same&&c.requests?.acknowledgements?.some(([seq,qid,bound])=>
        BigInt(keyOf(seq))>BigInt(keyOf(entry.after))&&keyOf(qid)===keyOf(entry.group.id)&&
        (entry.asynchronous||(bound??null)===(entry.turn??null)))
      if(ack){
        history.push({position:entry.position,echo:entry.echo,
          node:receipt(entry.group,entry.answers,c.provider)})
        offered.delete(id)
        submitted.delete(id)
      }else if(!same||(!active.has(id)&&[...offered.values()].some(other=>keyOf(other.group.id)===keyOf(entry.group.id)))){
        submitted.delete(id)
      }
    }
    if(!loading)for(const {position} of [...history,...offered.values(),...submitted.values()]){
      position.at??=items.length
      if(position.at<=items.length)position.previous??=stamp(items[position.at-1])
    }
    if(!loading)history=history.filter(row=>{
      const {at,previous}=row.position
      if(at>items.length||stamp(items[at-1])!==previous)return false
      return !row.echo||!items.some((item,i)=>i>=at&&item?.type==='userMessage'&&text(item)===row.echo)
    })
    // Keep live controls mounted through transcript redraws. Removing and
    // re-appending even the same input would lose focus and IME composition.
    const cards=new Set(Array.from(offered.values(),row=>row.card))
    const focused=tray.contains(document.activeElement)?document.activeElement:null
    for(const card of [...tray.children])if(!cards.has(card))card.remove()
    if(cards.size&&!tray.childElementCount)tray.parentElement.scrollTop=0
    for(const card of cards)if(!tray.contains(card))tray.append(card)
    if(focused&&!focused.isConnected)document.getElementById('draft').focus({preventScroll:true})
    for(const row of [...history,...offered.values()]){
      const {at,previous}=row.position
      if(previous==null||at>items.length)continue
      if(!anchors.has(at))anchors.set(at,[])
      anchors.get(at).push(row.node)
    }
    return anchors
  }
}
