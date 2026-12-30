// Every review belongs to a single host snapshot. Pagination and writes use
// the revision carried by the response that supplied the displayed scope.
export function setupGit({$,el,button,panelAction,icon,call,mutate,show,diffView,
  state,target,current,selectCheckout,filename}){
  const pane=$('pane')
  const close=()=>$('panel').close()
  function locationLabel(t){
    const row=el('p',null,'gitLocation')
    row.append(icon('laptop'),el('span',state().computer+' · '+t.checkout))
    return row
  }
  function actions(...items){
    const row=el('div',null,'actions gitActions')
    row.append(...items)
    return row
  }
  function group(title,...items){
    const section=el('section',null,'gitGroup')
    section.append(el('strong',title),...items)
    pane.append(section)
    return section
  }
  async function read(title,op,render,back,scope=target()){
    const n=show(title,back,'viewer',back?'Git actions':'')
    const valid=()=>current(n,scope)
    const restart=()=>read(title,op,render,back,{...scope,revision:''})
    pane.append(el('p','Loading…'))
    try{
      const {Repository:[text,revision]}=await call({Repository:op},false,scope)
      if(!valid())return
      if(scope.revision&&scope.revision!==revision)throw Error('Checkout changed. Review the first page again.')
      pane.replaceChildren()
      await render(op.Browse?JSON.parse(text):text,{...scope,revision},valid)
    }catch(error){
      if(!valid())return
      pane.replaceChildren(el('p',error.message),panelAction('refresh',scope.revision?'Review Git actions':'Retry',scope.revision?checkout:restart))
    }
  }
  function review(t,label,op,description,back=checkout){
    const n=show('Review '+label.toLowerCase(),back,'viewer')
    const scope=el('pre',description,'reviewScope'),error=el('p')
    error.setAttribute('role','alert')
    const apply=panelAction('check',label,async()=>{
      if(!current(n,t)||apply.disabled)return
      apply.disabled=true
      error.textContent='Waiting for the host…'
      try{
        await mutate({Repository:op},t,()=>current(n,t))
        if(current(n,t)){
          if(op==='Remove')close()
          else await checkout()
        }
      }catch(e){
        if(!current(n,t))return
        error.textContent=e.message
        pane.append(panelAction('refresh','Refresh checkout',checkout))
      }
    },'primary')
    pane.append(locationLabel(t),scope,error,actions(button('Cancel',back),apply))
  }
  function editor(t,label,field,op,initial='',back=checkout){
    show(label,back,'session')
    const form=el('form',null,'registration'),row=el('label',field)
    const input=el(field==='Commit message'?'textarea':'input')
    input.value=initial
    const submit=el('button','Review '+label.toLowerCase(),'primary')
    row.append(input)
    form.append(row,actions(button('Cancel',back),submit))
    const changed=()=>submit.disabled=!input.value.trim()
    input.oninput=changed
    changed()
    form.onsubmit=event=>{
      event.preventDefault()
      const value=input.value.trim()
      if(value)review(t,label,op(value),value,()=>editor(t,label,field,op,value,back))
    }
    pane.append(form)
    input.focus()
  }
  function documentPage(title,query,back,scope=target(),offset=0){
    return read(title,{Browse:[query,offset]},(page,t)=>{
      pane.append(diffView(page.text||'No changes'))
      if(page.next!=null)pane.append(panelAction('arrow-right','Next page',()=>documentPage(title,query,back,t,page.next)))
    },back,scope)
  }
  function commits(offset=0,scope=target()){
    return read('Commit history',{Browse:['History',offset]},(page,t)=>{
      const here=()=>commits(offset,t)
      for(const [sha,subject] of page.rows){
        const detail=()=>read(sha,{Browse:[{Commit:sha},0]},(commit,current)=>{
          pane.append(panelAction('history','Review revert',()=>review(current,'Revert commit',{Edit:{Revert:sha}},sha+'\n'+subject,detail)),diffView(commit.text))
          if(commit.next!=null)pane.append(panelAction('arrow-right','Next page',()=>documentPage(sha,{Commit:sha},detail,current,commit.next)))
        },here,t)
        const row=panelAction('git',subject,detail)
        row.append(el('code',sha.slice(0,8),'sha'))
        pane.append(row)
      }
      if(!page.rows.length)pane.append(el('p','No commits'))
      if(page.next!=null)pane.append(panelAction('history','Older commits',()=>commits(page.next,t)))
    },checkout,scope)
  }
  function hunk(path,staged,index,t){
    const label=staged?'Unstage hunk':'Stage hunk'
    return read(path,{Browse:[{Hunk:[path,staged]},index]},async(page,scope,valid)=>{
      const text=new TextEncoder().encode(page.text.trim())
      const digest=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',text)))
      if(!valid())return
      const op={Edit:{Hunk:{path,staged,index,digest}}}
      const reviewHunk=()=>review(scope,label,op,page.text,()=>hunk(path,staged,index,t))
      pane.append(diffView(page.text),actions(panelAction(staged?'minus':'plus',label,reviewHunk)))
      if(page.next!=null)pane.append(panelAction('arrow-right','Next hunk',()=>hunk(path,staged,page.next,scope)))
    },checkout,t)
  }
  function discard(){
    return read('Review discard',{Browse:['DiscardScope',0]},(page,t)=>{
      const paths=page.rows.map(([path])=>path)
      if(!paths.length){pane.append(el('p','No tracked edits to discard.'));return}
      pane.append(el('p','Discarding these tracked edits cannot be undone. Untracked files are kept.'),
        el('pre',paths.join('\n')),panelAction('trash','Review tracked edits',()=>
          review(t,'Discard tracked edits',{Edit:{Discard:paths}},'Permanently discard tracked edits in these files?\n'+paths.join('\n'),discard)))
    },checkout)
  }
  function pullRequest(){
    return read('Pull request',{Browse:['PullRequest',0]},(page,t)=>{
      const [heading,branch,head,url,status,...checks]=page.text.split('\n')
      if(!status){pane.append(el('p',page.text));return}
      const top=group(heading,el('p',branch),el('p',status))
      if(/^https:\/\/github\.com\/[^/\s]+\/[^/\s]+\/pull\/\d+$/i.test(url)){
        const link=el('a','Open on GitHub')
        link.href=url
        link.target='_blank'
        link.rel='noopener noreferrer'
        top.append(link)
      }
      if(checks.length){
        const details=el('details',null,'checkList')
        details.append(el('summary','Checks ('+checks.length+')'),...checks.map(line=>el('p',line)))
        top.append(details)
      }
      top.append(el('code',head))
      if(page.merge)top.append(panelAction('git-pull-request','Review merge',()=>
        review(t,'Merge pull request',{Edit:{Merge:page.merge}},page.merge,pullRequest)))
    })
  }
  function worktrees(){
    return read('Worktrees','Worktrees',(_,t)=>{
      for(const [path,branch] of state().checkouts[t.project]||[]){
        const row=panelAction('git-branch',branch||filename(path),()=>selectCheckout(path))
        row.title=path
        if(path===t.checkout)row.append(icon('check'))
        pane.append(row)
      }
      pane.append(actions(panelAction('plus','New worktree',()=>editor(t,'Create worktree','Worktree name',Create=>({Create}),'',worktrees)),
        panelAction('refresh','Refresh worktrees',worktrees)))
      if(t.checkout!==t.project)pane.append(panelAction('trash','Review removal',()=>
        review(t,'Remove worktree','Remove','Remove this checkout?\n'+t.checkout,worktrees)))
    })
  }
  function files(page,t){
    const rows=group('Changed files')
    if(!page.rows.length)rows.append(el('p','No local changes.'))
    for(const [path,kind] of page.rows){
      const staged=kind==='staged',label=staged?'Unstage':'Stage'
      const file=panelAction('file',path,()=>documentPage(path,{Diff:path},checkout,t),'file')
      const edit=panelAction(staged?'minus':'plus',label,()=>review(t,label+' file',{Edit:{[label]:path}},path))
      const part=panelAction('diff','Hunks',()=>hunk(path,staged,0,t))
      part.setAttribute('aria-label','Review '+(staged?'staged':'unstaged')+' hunks in '+path)
      rows.append(actions(file,part,edit))
    }
    if(page.next!=null)rows.append(panelAction('arrow-right','More files',()=>
      read('Changed files',{Browse:['Changes',page.next]},files,checkout,t)))
  }
  function checkout(){
    return read('Git actions',{Browse:['Changes',0]},(page,t)=>{
      const actionsFor=(op,glyph,label)=>panelAction(glyph,label,()=>review(t,label,op,
        ['Stage','Unstage'].includes(op)?page.rows.map(([path])=>path).join('\n')+(page.next?'\n… and all remaining files':''):
          label+' on '+t.checkout))
      pane.append(locationLabel(t),actions(panelAction('refresh','Refresh',checkout),
        panelAction('list','Status',()=>read('Checkout status','Status',text=>pane.append(el('pre',text)),checkout)),
        panelAction('diff','Diff',()=>read('Working changes','Diff',text=>pane.append(diffView(text||'No changes')),checkout)),
        panelAction('history','History',()=>commits()),panelAction('list','Branches',()=>documentPage('Branches','Branches',checkout,t))))
      group('Git',actions(
        actionsFor('Stage','plus','Stage all'),actionsFor('Unstage','minus','Unstage all'),
        panelAction('check','Commit staged changes',()=>editor(t,'Commit','Commit message',Commit=>({Commit}))),
        actionsFor('Fetch','refresh','Fetch'),actionsFor('Pull','download','Pull'),actionsFor('Push','git-push','Push'),
        panelAction('arrow-up','Publish branch',()=>editor(t,'Publish branch','Remote name',Publish=>({Edit:{Publish}}))),
        panelAction('trash','Review discard',discard)))
      files(page,t)
      group('Checkout',actions(panelAction('across-worktrees','Worktrees',worktrees),panelAction('git-pull-request','View pull request',pullRequest)))
    })
  }
  return {checkout,commits,pullRequest,worktrees}
}
