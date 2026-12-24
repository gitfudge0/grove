// These are display-only. Copy, edit, fork and the host's approval checks all
// use the original message. Never infer a plan action from a message prefix.
export function numberedReceipt(article,context,node,icon,{key,status,glyph,title,meta,disclosure}){
  article.classList.add('messageReceipt')
  const author=node('div','You','author')
  if(status){
    const label=node('small',status)
    label.prepend(icon('check'))
    author.append(label)
  }
  const header=node('div',null,'receiptTitle'),heading=node('div',title)
  heading.append(node('small',meta))
  header.append(icon(glyph),heading)
  const list=node('ol',null,'receiptEntries')
  const details=node('details',null,'receiptDetails'),summary=node('summary',disclosure)
  details.dataset.passage=key
  details.open=context?.open.has(key)||false
  summary.prepend(icon('chev-right'))
  details.append(summary)
  article.append(author,header,list,details)
  function add(number,label,lines){
    const entry=node('li'),body=node('div')
    body.append(node('small',label),...lines.map(line=>node('div',line,'prompt')))
    entry.append(node('span',String(number)),body)
    list.append(entry)
    return {entry,body}
  }
  return {list,details,add}
}

function approval(article,row,context,key,node,icon){
  const {title,revision,artifact}=row.groveApproval
  const author=node('div','You','author'),toggle=node('button',null,'approvalDetails')
  toggle.type='button'
  toggle.setAttribute('aria-label','Approval message details')
  toggle.dataset.passage=key
  toggle.append(icon('chev-right'))
  author.append(toggle)
  const status=node('div',null,'approvedRevision')
  status.append(icon('status-success'),node('span','You approved this plan'),node('small','Revision '+revision))
  const open=artifact&&context?.plan?.(artifact)
  const name=node(open?'button':'div',null,'approvedTitle')
  name.append(node('strong',title))
  if(open){
    name.type='button'
    name.setAttribute('aria-label','Open plan '+title)
    name.dataset.passage=key+'-open'
    name.append(node('small','Open plan'),icon('zen'))
    name.onclick=open
  }
  const body=node('div',row.text,'prompt approvalText')
  function show(expanded){
    body.hidden=!expanded
    toggle.setAttribute('aria-expanded',String(expanded))
  }
  toggle.onclick=()=>show(body.hidden)
  show(context?.open.has(key)||false)
  article.classList.add('messageReceipt','approvalReceipt')
  article.append(author,status,name,body)
}

const count=(n,word)=>n+' '+word+(n===1?'':'s')
function review(row){
  const r=row.grovePlanReview
  if(!r||!row.text.startsWith('# Plan review: ')||typeof r.title!=='string'||typeof r.revision!=='string')return
  const pairs=a=>Array.isArray(a)&&a.every(p=>Array.isArray(p)&&p.length===2&&p.every(v=>typeof v==='string'))
  if(!pairs(r.answers)||!pairs(r.comments))return
  const meta=['Revision '+r.revision],entries=[]
  if(r.answers.length)meta.push(count(r.answers.length,r.changing?'previous answer':'answer'))
  if(r.comments.length)meta.push(count(r.comments.length,'comment'))
  for(const [label,text] of r.answers)entries.push({label,lines:[text]})
  for(const [section,text] of r.comments)entries.push({label:section==='Document'?'Comment':'Comment · '+section,lines:[text]})
  return {title:r.title,meta:meta.join(' · '),entries,changing:r.changing,
    status:r.sent===true&&(r.changing?'Changes requested':r.answers.length?'Answers sent':'Feedback sent'),
    disclosure:'Message details',raw:row.text}
}

function region(line){
  const fields=/^Region at \((\d+), (\d+)\) · (\d+) × (\d+) px in (\d+) × (\d+) px$/.exec(line)
  if(!fields)return
  const values=fields.slice(1).map(Number)
  const [x,y,w,h,sw,sh]=values
  if(values.some(n=>n>0xffffffff)||x>=sw||y>=sh||!w||!h||w>sw||h>sh)return
  return {x,y,w,h,sw,sh}
}

// Match the desktop annotation format. Unknown or partially parsed messages
// stay literal. Target descriptions are text, never selectors to evaluate.
function feedback(text){
  const match=/^Feedback on (?:artifact|report) (.+) \(revision ([a-fA-F0-9]{64})\):\n\n/.exec(text)
  if(!match)return
  const [,title,revision]=/^(.+?)(?: · Revision (\d+))?$/.exec(match[1])
  const body=text.slice(match[0].length),separator='\n\nOverall note\n',at=body.indexOf(separator)
  const overall=at<0?'':body.slice(at+separator.length)
  const [summary,...groups]=(at<0?body:body.slice(0,at)).split('\n\n')
  if(!groups.length)return
  const entries=[],details=[]
  let comments=0
  for(const group of groups){
    const [head,...notes]=group.split('\n• ')
    if(!notes.length)return
    const [name,...extra]=head.split('\n')
    const parts=/^(\d+)\. (Area|Component|Selected text|Whole artifact) · (.*)$/.exec(name)
    if(!parts||Number(parts[1])>0xffffffff)return
    const [,number,kind,label]=parts
    let area,heading=false
    for(const line of extra){
      if(line.startsWith('Region at ')){
        area=region(line)
        if(!area)return
      }else if(line.startsWith('Target: '))heading=/^h[1-6](:|$)/.test(line.slice(8).split(' > ').at(-1))
      else if(!line.startsWith('Section: '))return
      details.push(number+' · '+line)
    }
    if((kind==='Area')!==!!area)return
    const context=area?'Selected area · '+area.w+' × '+area.h+' px':kind==='Whole artifact'?kind:
      kind==='Component'&&heading?'Heading · “'+label+'”':kind+' · '+label
    entries.push({number,label:context,lines:notes.map(note=>note.replaceAll('\n  ','\n')),area})
    comments+=notes.length
  }
  if(summary!==count(comments,'comment')+' on '+count(entries.length,'target'))return
  details.push('Revision · '+match[2])
  return {title,meta:revision?'Revision '+revision+' · '+summary:summary,entries,overall,status:'Feedback sent',
    disclosure:'Target details',raw:details.join('\n')}
}

function areaThumbnail({x,y,w,h,sw,sh},node){
  const map=node('div',null,'receiptArea'),box=node('span')
  map.setAttribute('aria-hidden','true')
  const scale=Math.min(100/sw,76/sh)
  Object.assign(map.style,{width:sw*scale+'px',height:sh*scale+'px'})
  Object.assign(box.style,{left:x/sw*100+'%',top:y/sh*100+'%',width:w/sw*100+'%',height:h/sh*100+'%'})
  map.append(box)
  return map
}

export function workflowReceipt(article,row,context,index,node,icon){
  if(row.localPending||!row.text||row.content?.length>1||row.content?.some(part=>part?.type!=='text'))return false
  const key=JSON.stringify(['workflow',row.id||index,row.groveApproval?.revision||row.grovePlanReview?.revision])
  if(row.text.startsWith('# Explicit plan approval: ')&&typeof row.groveApproval?.title==='string'&&
    typeof row.groveApproval.revision==='string'){
    approval(article,row,context,key,node,icon)
    return true
  }
  const data=review(row)||feedback(row.text)
  if(!data)return false
  const {add,details,list}=numberedReceipt(article,context,node,icon,{key,glyph:'file',...data})
  if(data.changing)list.before(node('small','Reopen these decisions for review.'))
  data.entries.forEach(({number,label,lines,area},i)=>{
    const {entry}=add(number||i+1,label,lines)
    if(area)entry.append(areaThumbnail(area,node))
  })
  if(!list.childElementCount)list.remove()
  if(data.overall)details.before(node('div',data.overall,'prompt'))
  details.append(node('div',data.raw,'prompt'))
  return true
}
