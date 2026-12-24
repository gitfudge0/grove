import {numberedReceipt} from './receipts.js'
import {markdown} from './response-markdown.js'

// Resolve only an earlier, unique message in this transcript. Older quotes
// carry text rather than cell coordinates, so ambiguous matches stay plain.
export function replyContext(items,text,feed){
  let byId
  const open=new Set([...feed.querySelectorAll('.messageReceipt [data-passage][aria-expanded=true],.receiptDetails[open]')].map(el=>el.dataset.passage))
  const focus=feed.contains(document.activeElement)?document.activeElement.closest('[data-passage]')?.dataset.passage:null
  function source(passage,index){
    if(passage.sources.length!==1||!passage.text.trim()||/[\r\n\t]/.test(passage.text))return
    if(!byId){
      byId=new Map()
      items.forEach((row,at)=>{
        if(!row?.id||!['agentMessage','userMessage'].includes(row.type))return
        byId.set(row.id,byId.has(row.id)?null:{row,at})
      })
    }
    const entry=byId.get(passage.sources[0].message_id)
    if(!entry||entry.at>=index)return
    if(!entry.tables){
      const original=text(entry.row)
      if(!original.includes('|'))return
      const rendered=markdown(original,()=>document.createTextNode(''))
      entry.tables=[...rendered.querySelectorAll('table')].map(t=>[...t.rows].map(tr=>[...tr.cells].map(td=>td.textContent)))
    }
    let match
    for(const table of entry.tables)for(const [row,cells] of table.entries())for(const [column,value] of cells.entries()){
      if(!value.includes(passage.text))continue
      if(match)return
      const label=(row?'Row '+row:'Header')+' · '+(table[0][column]||'Column '+(column+1))
      match={label,value,row,column,height:table.length,width:table[0].length}
    }
    return match
  }
  function restore(){
    if(!focus)return
    const element=[...feed.querySelectorAll('[data-passage]')].find(node=>node.dataset.passage===focus)
    const control=element?.matches('details')?element.firstChild:element
    control?.focus({preventScroll:true})
  }
  return {source,open,restore}
}

function sourceMap(cell,number,body,key,open,node){
  const button=node('button',null,'replyMap')
  button.type='button'
  button.title=cell.label
  button.setAttribute('aria-label','Show source cell for passage '+number)
  button.dataset.passage=key
  const rows=Math.min(6,cell.height),cols=Math.min(6,cell.width)
  const start=(at,n,total)=>Math.max(0,Math.min(total-n,at-Math.floor(n/2)))
  const firstRow=start(cell.row,rows,cell.height),firstCol=start(cell.column,cols,cell.width)
  button.style.gridTemplateColumns='repeat('+cols+',1fr)'
  for(let i=0;i<rows;i++)for(let j=0;j<cols;j++){
    const selected=i+firstRow===cell.row&&j+firstCol===cell.column
    button.append(node('span',null,selected?'marked':''))
  }
  const original=node('div',null,'replyOriginal')
  original.append(node('small',cell.label),node('div',cell.value,'prompt'))
  body.append(original)
  function show(expanded){
    original.hidden=!expanded
    button.setAttribute('aria-expanded',String(expanded))
  }
  button.onclick=()=>show(original.hidden)
  show(open.has(key))
  return button
}

export function renderReplyReceipt(article,row,provider,context,index,node,icon){
  const draft=row.reference
  const passages=[draft,...draft.additional||[]]
  const plural=passages.length>1
  const sources=passages.flatMap(p=>p.sources)
  const messages=new Set(sources.map(s=>s.message_id)).size
  const agent=provider?.toLowerCase()==='claude'?'Claude Code':provider==='opencode'?'OpenCode':'Codex'
  const roles=[...new Set(sources.map(s=>['assistant','codex','claude'].includes(s.role.toLowerCase())?agent:
    ['user','you'].includes(s.role.toLowerCase())?'yourself':'command output'))]
  article.classList.add('replyReceipt')
  const key=JSON.stringify([row.id,draft.id])
  const {add,details}=numberedReceipt(article,context,node,icon,{
    key,glyph:'reply',status:!row.localPending&&(plural?'Replies sent':'Reply sent'),
    title:(plural?'Replies':'Reply')+' to '+roles.join(' and '),
    meta:passages.length+' passage'+(plural?'s':'')+' from '+messages+' message'+(messages===1?'':'s'),
    disclosure:'Passage details'
  })
  details.classList.add('replyDetails')
  passages.forEach((passage,i)=>{
    const label=passage.reply?passage.text.trim().replace(/\s+/g,' '):'Selected text'
    const {entry,body}=add(i+1,label,[passage.reply||passage.text])
    const scoped=passage.thread_id===null||row.groveReplySources?.includes(i)
    const cell=scoped&&context?.source(passage,index)
    if(cell)entry.append(sourceMap(cell,i+1,body,key+'-'+i,context.open,node))
    const full=node('div')
    full.append(node('small',(i+1)+' · '+(cell?.label||'Selected text')),node('blockquote',passage.text,'prompt'))
    details.append(full)
  })
  if(row.text)details.before(node('div',row.text,'prompt'))
}
