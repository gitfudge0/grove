// Mirror gpui-component input/markdown.rs using textarea UTF-16 offsets.
function marker(text){
  const match=/^(?:[-*+]|(\d{1,9})[.)])[ \t]+/.exec(text)
  if(!match||Number(match[1])===999999999)return
  return {width:match[0].length,next:match[1]?Number(match[1])+1+match[0].slice(match[1].length):match[0]}
}

function parts(line){
  const [,quote,indent,rest]=/^((?: {0,3}> ?)*)([ \t]*)([\s\S]*)$/.exec(line)
  return {quote,indent,rest,depth:quote.split('>').length-1}
}

function fenceAt(lines){
  let fence
  for(const line of lines){
    const {depth,indent,rest}=parts(line)
    if(fence&&(depth!==fence.depth||rest.trim()&&indent.length<fence.minimum))fence=null
    const list=!fence&&marker(rest)
    const match=/^(`{3,}|~{3,})([\s\S]*)$/.exec(rest.slice(list?.width||0))
    if(!match)continue
    const [,ticks,suffix]=match
    if(fence){
      if(ticks.startsWith(fence.ticks)&&!suffix.trim())fence=null
    }else if(ticks[0]!=='`'||!suffix.includes('`')){
      fence={depth,ticks,minimum:list?indent.length+list.width:0}
    }
  }
  return fence
}

export function continuation(source,caret){
  const lines=source.slice(0,caret).split('\n')
  const before=lines.pop()
  const start=caret-before.length
  const tail=source.indexOf('\n',caret)
  const end=tail<0?source.length:tail
  const line=source.slice(start,end)
  const {quote,indent,rest}=parts(before)
  const prefix=quote+indent
  const insert=(extra='')=>[caret,caret,'\n'+prefix+extra]
  const full=parts(line)
  const fence=fenceAt(lines)
  if(fence&&full.depth===fence.depth&&(!full.rest.trim()||full.indent.length>=fence.minimum)){
    return insert(' '.repeat(Math.max(0,fence.minimum-indent.length)))
  }
  const opening=fenceAt([line])
  if(opening)return insert(' '.repeat(Math.max(0,opening.minimum-indent.length)))
  if(indent.includes('\t')||indent.length>=4){
    const parent=lines.findLast(previous=>previous.trim()&&parts(previous).indent.length<indent.length)
    if(!parent||!marker(parts(parent).rest))return insert()
  }
  const list=marker(rest)
  if(list){
    const task=/^\[[ xX]\] /.test(rest.slice(list.width))
    if(!line.slice(prefix.length+list.width+(task?4:0)).trim())return [start+prefix.length,end,'']
    return insert(list.next+(task?'[ ] ':''))
  }
  if(quote){
    if(!line.slice(quote.length).trim())return [start+quote.lastIndexOf('>'),end,'']
    return insert()
  }
  return [caret,caret,'\n']
}

export function continueMarkdown(event){
  const field=event.target
  if(event.key!=='Enter'||!event.shiftKey||event.isComposing||event.defaultPrevented||
     event.metaKey||event.ctrlKey||event.altKey||field.readOnly||field.selectionStart!==field.selectionEnd)return
  const [start,end,text]=continuation(field.value,field.selectionStart)
  if(text==='\n')return
  event.preventDefault()
  field.setSelectionRange(start,end)
  // Browser editing commands retain the textarea's native undo and redo stack.
  if(!document.execCommand(text?'insertText':'delete',false,text)){
    field.setRangeText(text,start,end,'end')
    field.dispatchEvent(new Event('input',{bubbles:true}))
  }
}
