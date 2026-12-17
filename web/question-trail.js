// All question state is owned by one mounted conversation. Answer values are
// never persisted in browser storage or inferred from successful transport.
export function questionTrail({form,receipt,agents,call,target,text}){
  const offered=new Map(),submitted=new Map()
  let history=[],owner
  const keyOf=value=>JSON.stringify(value)
  const stamp=item=>item?.id??keyOf([item?.type,item?.text])
  const latest=c=>c.requests?.acknowledgements?.[0]?.[0]??0

  return (c,items,loading)=>{
    const anchors=new Map()
    const identity=keyOf([c.provider,c.epoch])
    if(!agents()||identity!==owner){
      owner=identity
      offered.clear()
      submitted.clear()
      history=[]
    }
    if(!agents())return anchors
    const turn=target().turn
    const groups=[c.question,...(c.requests?.questions||[])].filter(group=>group?.questions.length&&!group.questions.some(q=>q.secret))
    const active=new Set()
    for(const group of groups){
      const asynchronous=group.source==='AsyncMessage'
      const id=keyOf([c.provider,c.epoch,asynchronous?null:turn,group])
      active.add(id)
      if(offered.has(id))continue
      const current={group}
      current.node=form(group,c.provider,async answers=>{
        if(offered.get(id)!==current||!agents())throw Error('Question changed')
        if(answers){
          submitted.set(id,{group,anchor:current.anchor,previous:current.previous,
            epoch:c.epoch,turn,after:current.after,asynchronous,answers,
            echo:asynchronous?group.questions.map(q=>q.text+'\n'+answers[q.id].join(', ')).join('\n\n'):null})
        }
        try{await call({ReplyQuestion:[c.epoch,group.instance,group.id,answers]},true)}
        catch(error){submitted.delete(id);throw error}
      })
      offered.set(id,current)
    }
    for(const [id,current] of offered){
      if(!active.has(id)){offered.delete(id);continue}
      current.after=latest(c)
      if(current.anchor==null&&!loading){
        current.anchor=items.length
        current.previous=stamp(items.at(-1))
      }
    }
    for(const [id,entry] of submitted){
      const same=keyOf(entry.epoch)===keyOf(c.epoch)
      const ack=same&&c.requests?.acknowledgements?.some(([seq,qid,bound])=>
        BigInt(keyOf(seq))>BigInt(keyOf(entry.after))&&keyOf(qid)===keyOf(entry.group.id)&&
        (entry.asynchronous||(bound??null)===(entry.turn??null)))
      if(ack){
        history.push({anchor:entry.anchor,previous:entry.previous,echo:entry.echo,
          node:receipt(entry.group,entry.answers,c.provider)})
        offered.delete(id)
        submitted.delete(id)
      }else if(!same||(!active.has(id)&&[...offered.values()].some(other=>keyOf(other.group.id)===keyOf(entry.group.id)))){
        submitted.delete(id)
      }
    }
    history=history.filter(row=>{
      const at=row.anchor??items.length
      if(row.anchor!=null&&(at>items.length||stamp(items[at-1])!==row.previous))return false
      return !row.echo||!items.some((item,i)=>i>=at&&item?.type==='userMessage'&&text(item)===row.echo)
    })
    for(const row of [...history,...offered.values()]){
      const at=Math.min(row.anchor??items.length,items.length)
      if(!anchors.has(at))anchors.set(at,[])
      anchors.get(at).push(row.node)
    }
    return anchors
  }
}
