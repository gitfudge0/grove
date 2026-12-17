// Share delimiter matching with the composer. Build only inert DOM nodes from
// provider text, with navigation limited to explicit HTTP(S) destinations.
import {inlineSpans} from './draft-markdown.js'

function node(tag,text){
  const el=document.createElement(tag)
  if(text!=null)el.textContent=text
  return el
}

function inline(root,text){
  const spans=[]
  inlineSpans(text,0,(from,start,end,to,style)=>spans.push({from,start,end,to,style}))
  const stack=[{element:root,at:0,end:text.length}]
  function append(owner,end){
    if(end>owner.at)owner.element.append(text.slice(owner.at,end).replace(/\\([\\`*_[\]~])/g,'$1'))
  }
  for(const span of spans.sort((a,b)=>a.from-b.from)){
    while(stack.length>1&&span.from>=stack.at(-1).end){
      const last=stack.pop()
      append(last,last.end)
    }
    const parent=stack.at(-1)
    if(span.from<parent.at||span.to>parent.end||stack.length>32)continue
    let element
    if(span.style==='link'){
      const url=text.slice(span.end+2,span.to-1)
      if(!/^https?:\/\/[^\s]+$/i.test(url)||!URL.canParse(url)||parent.element.closest('a'))continue
      element=node('a')
      element.href=url
      element.target='_blank'
      element.rel='noopener noreferrer'
    }else element=node(({strike:'del',emphasis:'em',code:'code'})[span.style]||'strong')
    append(parent,span.from)
    parent.at=span.to
    parent.element.append(element)
    if(span.style==='strong emphasis'){
      const nested=node('em')
      element.append(nested)
      element=nested
    }
    if(span.style==='code')element.textContent=text.slice(span.start,span.end)
    else stack.push({element,at:span.start,end:span.end})
  }
  for(const owner of stack.reverse())append(owner,owner.end)
}

function cells(line){
  return line.trim().replace(/^\||(?<!\\)\|$/g,'').split(/(?<!\\)\|/).map(s=>s.trim().replaceAll('\\|','|'))
}

function table(lines,index){
  const header=cells(lines[index]),rule=cells(lines[index+1])
  if(header.length!==rule.length||!rule.every(s=>/^:?-+:?$/.test(s)))return
  const wrap=node('div'),grid=node('table')
  wrap.className='table-wrap'
  wrap.append(grid)
  function add(cells,tag){
    const row=grid.insertRow()
    rule.forEach((align,i)=>{
      const cell=node(tag)
      if(align.endsWith(':'))cell.style.textAlign=align.startsWith(':')?'center':'right'
      inline(cell,cells[i]||'')
      row.append(cell)
    })
  }
  add(header,'th')
  index+=2
  while(lines[index]?.includes('|')&&!/^\s*(?:`{3,}|~{3,})/.test(lines[index]))add(cells(lines[index++]),'td')
  return {wrap,index}
}

const item=/^( {0,3})([-+*]|\d{1,9}[.)])([ \t]+)(.*)$/
const quote=/^ {0,3}> ?/
const rule=/^ {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$/

// Parse containers before their children so a nested fence never consumes
// prose outside its list item. An unfinished fence stays visible during streaming.
export function markdown(text,codeBlock){
  const body=node('div')
  body.className='prose'
  function blocks(parent,lines,depth){
    if(depth>24){parent.append(node('p',lines.join('\n')));return}
    let paragraph
    for(let i=0;i<lines.length;){
      const line=lines[i]
      const fence=/^([ \t]*)(`{3,}|~{3,})(.*)$/.exec(line)
      const heading=/^ {0,3}(#{1,6})[ \t]+(.+)$/.exec(line)
      const bullet=item.exec(line)
      const grid=line.includes('|')&&lines[i+1]?.includes('|')&&table(lines,i)
      if(fence){
        const start=++i
        const closing=new RegExp('^\\s*'+fence[2][0]+'{'+fence[2].length+',}\\s*$')
        while(i<lines.length&&!closing.test(lines[i]))i++
        const source=lines.slice(start,i).map(s=>s.startsWith(fence[1])?s.slice(fence[1].length):s).join('\n')
        parent.append(codeBlock(fence[3].trim(),source))
        i++
      }else if(grid){
        parent.append(grid.wrap)
        i=grid.index
      }else if(quote.test(line)){
        const group=node('blockquote'),inner=[]
        while(i<lines.length&&quote.test(lines[i]))inner.push(lines[i++].replace(quote,''))
        blocks(group,inner,depth+1)
        parent.append(group)
      }else if(rule.test(line)){
        parent.append(node('hr'))
        i++
      }else if(bullet){
        const ordered=bullet[2].length>1
        const list=node(ordered?'ol':'ul')
        if(ordered)list.start=parseInt(bullet[2],10)
        while(i<lines.length){
          const match=item.exec(lines[i])
          if(!match||match[1]!==bullet[1]||ordered!==(match[2].length>1)||rule.test(lines[i]))break
          const indent=lines[i++].length-match[4].length
          const inner=[match[4]]
          while(i<lines.length){
            const next=lines[i]
            if(!next.trim()){inner.push('');i++;continue}
            if(next.startsWith('\t'))inner.push(next.slice(1))
            else if(next.startsWith(' '.repeat(indent)))inner.push(next.slice(indent))
            else break
            i++
          }
          const li=node('li')
          blocks(li,inner,depth+1)
          list.append(li)
        }
        parent.append(list)
      }else if(heading){
        const title=node('h'+heading[1].length)
        inline(title,heading[2].replace(/[ \t]+#+[ \t]*$/,''))
        parent.append(title)
        i++
      }else if(line.trim()){
        if(!paragraph){paragraph=node('p');parent.append(paragraph)}
        else paragraph.append('\n')
        inline(paragraph,line)
        i++
        continue
      }else i++
      paragraph=null
    }
  }
  blocks(body,text.split(/\r?\n/),0)
  return body
}
