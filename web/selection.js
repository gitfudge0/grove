// Range.cloneContents() omits ancestors common to both endpoints, such as a
// single selected link. Retain semantic parents up to each message boundary
// and exclude app controls, metadata and inactive disclosure content.
export function selectionContent(range,roots){
  function copy(node){
    if(!range.intersectsNode(node))return
    if(node.nodeType===Node.TEXT_NODE){
      const from=node===range.startContainer?range.startOffset:0
      const to=node===range.endContainer?range.endOffset:node.length
      if(to>from)return document.createTextNode(node.data.slice(from,to))
      return
    }
    if(node.nodeType!==Node.ELEMENT_NODE||node.matches('button,summary,.code-block>div,[hidden]'))return
    const tag=node.localName
    const clone=document.createElement(tag)
    for(const child of node.childNodes){
      const part=copy(child)
      if(part)clone.append(part)
    }
    if(!clone.childNodes.length)return
    if(tag==='a')clone.setAttribute('href',node.getAttribute('href'))
    if(tag==='pre'&&node.dataset.language)clone.dataset.language=node.dataset.language
    if(tag==='ol'){
      const index=Array.from(node.children).findIndex(child=>range.intersectsNode(child))
      clone.start=node.start+Math.max(0,index)
    }
    return clone
  }
  const container=document.createElement('div'),owners=new Set()
  for(const root of roots){
    const part=copy(root)
    if(part){
      container.append(part)
      owners.add(root.closest('article'))
    }
  }
  const markdown=Array.from(container.children,serialize).map(text=>text.trimEnd()).join('\n\n')
  for(const block of container.querySelectorAll('pre'))block.removeAttribute('data-language')
  return {markdown,html:container.innerHTML,plain:plain(container),owners}
}

// Selection.toString() also includes intervening tool rows and controls.
// Build all three representations from the same contributing prose and code.
function plain(node){
  if(node.nodeType===Node.TEXT_NODE)return node.data
  const tag=node.localName
  if(tag==='br')return '\n'
  const gap=tag==='tr'?'\t':tag==='div'||tag==='li'||tag==='blockquote'||tag==='ul'||tag==='ol'||
    tag==='table'||tag==='thead'||tag==='tbody'?'\n':''
  return Array.from(node.childNodes,plain).join(gap)
}

function ticks(value,min){
  for(const match of value.matchAll(/`+/g))min=Math.max(min,match[0].length+1)
  return '`'.repeat(min)
}
function serialize(node){
  if(node.nodeType===Node.TEXT_NODE)return node.data
  const tag=node.localName
  if(tag==='table'){
    const rows=Array.from(node.rows,row=>'| '+Array.from(row.cells,cell=>serialize(cell).replaceAll('|','\\|')).join(' | ')+' |')
    if(rows.length&&node.querySelector('th'))rows.splice(1,0,'| '+'--- | '.repeat(node.rows[0].cells.length).trimEnd())
    return rows.join('\n')+'\n\n'
  }
  const value=Array.from(node.childNodes,serialize).join('')
  switch(tag){
    case 'strong':return '**'+value+'**'
    case 'em':return '*'+value+'*'
    case 'del':return '~~'+value+'~~'
    case 'a':return '['+value+']('+node.getAttribute('href')+')'
    case 'code':{
      const delimiter=ticks(value,1)
      const pad=/^`|`$/.test(value)?' ':''
      return delimiter+pad+value+pad+delimiter
    }
    case 'pre':{
      const fence=ticks(value,3)
      return fence+(node.dataset.language||'')+'\n'+value+'\n'+fence+'\n\n'
    }
    case 'li':{
      const parent=node.parentElement
      const index=Array.prototype.indexOf.call(parent.children,node)
      const marker=parent.localName==='ol'?(parent.start+index)+'. ':'- '
      const lines=value.trimEnd().split('\n')
      return marker+lines.join('\n'+' '.repeat(marker.length))+'\n'
    }
    case 'ul':case 'ol':return value+'\n'
    case 'blockquote':return value.trimEnd().replace(/^/gm,'> ')+'\n\n'
    case 'p':return value+(node.parentElement.localName==='li'?'\n':'\n\n')
    default:return /^h[1-6]$/.test(tag)?'#'.repeat(Number(tag[1]))+' '+value+'\n\n':value
  }
}
