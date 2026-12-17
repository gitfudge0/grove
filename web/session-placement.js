// Keep the activity groups in native session_placement order.
export const sections=[
  ['Needs you',['Approval needed','Answer needed','Needs you','Failed','Disconnected','Reconnecting','Usage limit','Unknown']],
  ['Review',['Done','Review','Review · unread','Plan ready']],
  ['Working',['Starting','Closing','Working','Waiting']],
  ['Ready',[]]
]

// A status update is visible immediately. Only moving between groups waits.
export function sessionPlacement(repaint){
  let owner,timer,next=0
  const slots=new Map()
  function reset(){
    clearTimeout(timer)
    slots.clear()
    next=0
  }
  function observe(workspace,sessions,status){
    if(owner!==workspace){reset();owner=workspace}
    clearTimeout(timer)
    const now=performance.now(),live=new Set(),moves=new Set()
    let due=Infinity
    for(const [id] of sessions){
      live.add(id)
      const label=status(id)
      const group=sections.find(([,statuses])=>statuses.includes(label))?.[0]||'Ready'
      if(!slots.has(id))slots.set(id,{group,position:next++})
      const slot=slots.get(id)
      if(group===slot.group){slot.pending=null;continue}
      if(slot.pending!==group){
        slot.pending=group
        slot.due=now+500
      }
      if(group==='Needs you'||now>=slot.due){
        moves.add(id)
        slots.set(id,{group,position:next++})
      }else due=Math.min(due,slot.due)
    }
    for(const id of slots.keys())if(!live.has(id))slots.delete(id)
    if(Number.isFinite(due))timer=setTimeout(repaint,Math.ceil(due-now))
    const rows=[...sessions].sort(([a],[b])=>slots.get(a).position-slots.get(b).position)
    return {rows,moves,groups:rows.map(([id])=>slots.get(id).group)}
  }
  return {observe,reset}
}

// Retiring cards are inert and have no shortcut, action or session identity.
export function animateMoves(list,old,moves){
  if(!moves.size||matchMedia('(prefers-reduced-motion: reduce)').matches||!list.clientHeight)return
  const timing={duration:160,easing:'ease-out'}
  for(const id of moves){
    const before=old.get(String(id))
    const after=list.querySelector('[data-session="'+id+'"]')?.parentElement
    if(!before||!after)continue
    const ghost=before.node
    ghost.inert=true
    ghost.setAttribute('aria-hidden','true')
    ghost.querySelectorAll('button').forEach(button=>{
      delete button.dataset.session
      delete button.dataset.finish
      button.onclick=null
    })
    ghost.style.overflow='hidden'
    const anchor=[...list.children].find(n=>n.offsetTop-list.offsetTop>=before.top)
    list.insertBefore(ghost,anchor||null)
    const full={height:after.offsetHeight+'px',opacity:1}
    const empty={height:'0px',opacity:0}
    ghost.animate([full,empty],timing).onfinish=()=>ghost.remove()
    after.animate([{...empty,overflow:'hidden'},{...full,overflow:'hidden'}],timing)
  }
}
