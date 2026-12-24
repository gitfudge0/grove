import assert from 'node:assert/strict'

// Use the isolated, intercepted session from testLayout. No provider request
// leaves this tab, including the rejected attempt below.
export async function testPinnedQuestions({evaluate,send,capture}){
  const resize=async(width,height)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
    await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
  }
  const run=body=>evaluate(`(()=>{
    const get=s=>document.querySelector(s),form=get('#questionTray .questions')
    const first=s=>form.querySelector(s),draft=get('#draft')
    ${body}
  })()`)
  assert(await evaluate('testLink.fixture'))
  for(const provider of ['codex','claude']){
    await run(`
      const message=structuredClone(sessionFixture)
      const state=message.response.State
      state.turn='questions'
      const c=window.questionSession=state.conversation
      c.provider='${provider}'
      c.epoch=95
      c.periods=[]
      c.items=[{type:'userMessage',text:'Plan the export.'},{type:'agentMessage',text:'Select a format.'}]
      c.question={id:110,instance:8,source:'ServerRequest',questions:[
        {id:'format',text:'Which format should the export use?',multiple:true,allow_custom:true,
          options:[{label:'CSV for spreadsheets'},{label:'JSON for scripts'}]},
        {id:'limit',text:'How many results?',options:[],allow_custom:true,kind:{Number:{min:1,max:10,unit:'rows'}}}
      ]}
      window.publishQuestions=()=>{c.revision++;testLink.onmessage({data:JSON.stringify(message)})}
      window.originalQuestionDraft=draft.value
      draft.value='Keep this draft'
      draft.dispatchEvent(new Event('input'))
      draft.focus()
      publishQuestions()
    `)
    assert(await run(`
      return document.activeElement===draft&&!get('#feed .questions')&&
        document.querySelectorAll('#questionTray .questions').length===1&&
        first('.question-toggle').ariaExpanded==='true'&&get('#feed .question-source').getAttribute('aria-controls')===form.id
    `),'new request opens once without stealing focus')
    await capture('web-pinned-question-'+provider)
    assert(await run(`
      const next=()=>first('.primary').click()
      next()
      const number=first('input')
      number.value='11'
      number.dispatchEvent(new Event('input',{bubbles:true}))
      if(!first('button.primary').textContent.includes('Go to question 1'))return false
      number.value='3'
      number.dispatchEvent(new Event('input',{bubbles:true}))
      next()
      first('input').click()
      first('label:last-of-type input').click()
      const custom=first('textarea')
      custom.value='TSV'
      custom.dispatchEvent(new Event('input',{bubbles:true}))
      custom.setSelectionRange(1,2)
      questionSession.items.push({type:'agentMessage',text:'Separately, include a header?'})
      questionSession.requests.questions=[{id:111,instance:9,source:'AsyncMessage',questions:[
        {id:'header',text:'Include a header?',options:[{label:'Yes'},{label:'No'}]}
      ]}]
      publishQuestions()
      return custom===document.activeElement&&custom.selectionStart===1&&custom.selectionEnd===2&&
        get('#questionTray .questions')===form&&document.querySelectorAll('#feed .question-source').length===2
    `),'new output and a second request preserve the first input and caret')
    assert(await run(`
      first('.primary').click()
      if(first('input').value!=='3')return false
      const number=first('input')
      number.value='11'
      number.dispatchEvent(new Event('input',{bubbles:true}))
      if(!first('.primary').disabled)return false
      number.value='3'
      number.dispatchEvent(new Event('input',{bubbles:true}))
      first('.primary').click()
      first('.question-toggle').click()
      publishQuestions()
      get('.question-source').focus()
      return first('.question-content').hidden&&first('.question-toggle small').textContent==='How many results?'
    `),'review stays collapsed with its current prompt')
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',text:'\r',windowsVirtualKeyCode:13})
    await send('Input.dispatchKeyEvent',{type:'keyUp',key:'Enter',code:'Enter',windowsVirtualKeyCode:13})
    assert(await run(`
      const toggle=first('.question-toggle')
      return document.activeElement===toggle&&toggle.ariaExpanded==='true'&&
        first('.question-review strong').innerText==='CSV for spreadsheets\\nCustom answer\\nTSV'&&
        first('.question-review section:last-child strong').innerText==='3 rows'&&
        first('.primary').textContent==='Send answers'&&draft.value==='Keep this draft'
    `),'keyboard activation restores the matching review')
    await run(`
      get('#questionTray .questions:last-child input').click()
      first('.primary').click()
      if(!first('.primary').disabled)throw Error('Question submitted twice')
      draft.focus()
    `)
    assert.deepEqual(await evaluate('testLink.reply.ReplyQuestion'),[95,8,110,{format:['CSV for spreadsheets','TSV'],limit:['3']}])
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Error:"Request failed"}})})')
    assert(await run(`
      return document.activeElement===draft&&first('[role=alert]').textContent==='Request failed'&&first('input').value==='3'&&
        get('#questionTray .questions:last-child input').checked
    `),'rejection preserves both drafts')
    assert(await run(`
      questionSession.requests.questions=[{id:112,instance:11,source:'ServerRequest',questions:[
        {id:'private',text:'Private request',secret:true,options:[]}
      ]}]
      questionSession.question={...questionSession.question,instance:10}
      publishQuestions()
      const next=get('#questionTray .questions')
      return !form.isConnected&&next.querySelector('input[type=checkbox]')&&!next.querySelector(':checked')&&
        document.querySelectorAll('#questionTray .questions').length===1&&
        document.querySelectorAll('#feed .question-source').length===1&&get('#feed .question-source').getAttribute('aria-controls')===next.id
    `),'a new request starts fresh and private questions stay hidden')
    for(const [width,height] of [[320,568],[667,320]]){
      await resize(width,height)
      assert(await run(`
        const bounds=el=>el.getBoundingClientRect()
        const top=bounds(first('.question-heading')).top,actions=bounds(first('.actions'))
        const tray=bounds(get('#requests'))
        const scroll=first('.question-content')
        scroll.scrollTop=scroll.scrollHeight
        return scroll.scrollTop>0&&bounds(first('.question-heading')).top===top&&bounds(first('.actions')).top===actions.top&&
          tray.height<=innerHeight*.45+1&&tray.top<=top&&actions.bottom<=tray.bottom+1&&
          tray.bottom<=bounds(get('#composer')).top+1&&form.scrollWidth<=form.clientWidth&&draft.value==='Keep this draft'
      `),'fixed heading and actions around scrollable options at '+width)
      await capture('web-pinned-question-'+provider+'-'+width)
      assert(await run(`
        const notice=get('#notice'),before=notice.textContent
        notice.textContent='An additional request needs your attention. '.repeat(30)
        const separated=first('.actions').getBoundingClientRect().bottom<=notice.getBoundingClientRect().top+1
        notice.textContent=before
        return separated
      `),'long request notices do not cover the question actions at '+width)
    }
    await resize(1512,900)
    await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:provider==='claude'?'light':'dark'}]})
    await run(`
      questionSession.requests.questions=[]
      const options=[
        {label:'Run tests (Recommended)',description:'Check the selected worktree.'},
        {label:'Restart the host',description:'Reconnect after saving.'},
        {label:"I'll handle it",description:'Leave the current session open.'},
        {label:'Copy the command',description:'Review it before running.'},
        {label:'Open the folder',description:'Inspect the changes.'},
        {label:'Keep working',description:'Use the existing connection.'}
      ]
      window.offerChoices=(n,extra={})=>{
        questionSession.question={id:120+n,instance:20+n,source:'ServerRequest',questions:[
          {id:'file',text:'What should happen next?',header:'Next step',multiple:n===4,allow_custom:true,options:options.slice(0,n),...extra}
        ]}
        publishQuestions()
      }
      offerChoices(3)
      get('#questionTray input').click()
    `)
    const columns=()=>run(`return getComputedStyle(first('.question-options')).gridTemplateColumns.split(' ').length`)
    assert.equal(await columns(),3)
    assert(await run(`
      return first('.choice-title').textContent==='Run tests'&&first('.recommended').textContent==='Recommended'&&
        first('input').ariaLabel==='Run tests (Recommended)'&&first('.question-toggle .${provider}')&&
        !!first('.option .restart')&&!!first('.option .person')&&first('.option').clientHeight>=90
    `),'native action hints, explicit recommendation and original label')
    assert(await run(`
      const right=s=>first(s).getBoundingClientRect().right
      return Math.abs(right('.own input')-right('.option:nth-child(3) input'))<2&&
        get('.request-status').textContent==='Waiting for your answers…'
    `),'custom and provider selectors align at the right edge')
    await capture('web-choice-cards-'+provider)
    await resize(500,900)
    assert.equal(await columns(),1)
    assert(await run(`return first('input').checked&&form.scrollWidth<=form.clientWidth`),'responsive list retains the selection')
    await capture('web-choice-list-'+provider)
    await resize(1512,900)
    await run(`first('.primary').click()`)
    assert.equal(await run(`return first('.question-review strong').textContent`),'Run tests (Recommended)')
    assert.equal(await run(`return first('.question-review small').textContent`),'Check the selected worktree.')
    await capture('web-choice-review-'+provider)
    await run(`first('.primary').click()`)
    assert.deepEqual(await evaluate('testLink.reply.ReplyQuestion'),[95,23,123,{file:['Run tests (Recommended)']}])
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Ok:null}})})')
    await run(`offerChoices(4);get('#questionTray input').click()`)
    assert.equal(await columns(),2)
    assert(await run(`return first('.question-prompt small').textContent.endsWith('1 selected')`))
    const settle=()=>evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true)))))')
    await settle()
    await capture('web-choice-multiple-'+provider)
    assert(await run(`
      const more=first('.question-more')
      if(more.hidden)return false
      more.click()
      return first('.question-options').scrollTop>0
    `),'scroll shortcut reveals additional choices')
    await settle()
    assert(await run(`
      const more=first('.question-more')
      if(more.textContent!=='Back to top')return false
      more.click()
      return first('.question-options').scrollTop===0&&first('input').checked
    `),'scroll shortcut restores the beginning and preserves selection')
    await run(`offerChoices(6);get('#questionTray input').click()`)
    assert.equal(await columns(),3)
    assert(await run(`return first('.option').clientHeight<70`),'large option sets use compact rows')
    await capture('web-choice-compact-'+provider)
    for(const item of [{label:'Review',preview:'old\\nnew'},{label:'A'.repeat(44)},{label:'Test',description:'B'.repeat(106)}]){
      await run(`offerChoices(2,{options:[${JSON.stringify(item)},{label:'Later'}]})`)
      assert.equal(await columns(),1)
    }
    await run(`offerChoices(2,{text:'Background information. '.repeat(15)+'Continue?'})`)
    assert(await run(`
      const toggle=first('.question-context')
      if(first('.question-text').textContent!=='Continue?'||toggle.ariaExpanded!=='false')return false
      toggle.click()
      if(first('.question-prompt p').classList.contains('collapsed')||toggle.ariaExpanded!=='true')return false
      toggle.click()
      return first('.question-prompt p').textContent==='Background information. '.repeat(15).trimEnd()
    `),'long prompts can be expanded without losing the provider text')
    await run(`offerChoices(0,{text:'How long?',kind:{Number:{min:0.1,max:0.8,step:0.2,unit:'seconds'}}})`)
    assert(await run(`
      const input=first('input')
      const [less,more]=form.querySelectorAll('.question-number button')
      input.value='0.2'
      input.dispatchEvent(new Event('input',{bubbles:true}))
      if(!first('.primary').disabled)return false
      more.click()
      if(input.value!=='0.3'||first('.primary').disabled)return false
      less.click()
      if(input.value!=='0.1'||!less.disabled)return false
      input.value=''
      input.dispatchEvent(new Event('input',{bubbles:true}))
      less.click()
      return input.value==='0.7'&&more.disabled&&!first('.primary').disabled
    `),'fractional increments start at the lower bound and stop at the last valid value')
    await capture('web-choice-number-'+provider)
    await send('Emulation.setEmulatedMedia',{features:[]})
    await evaluate('delete window.offerChoices')
    await resize(1360,860)
    await run(`
      draft.value=originalQuestionDraft
      draft.dispatchEvent(new Event('input'))
      testLink.onmessage({data:JSON.stringify(sessionFixture)})
      delete window.originalQuestionDraft
      delete window.questionSession
      delete window.publishQuestions
    `)
    assert(await evaluate('!document.querySelector(".questions,.question-source")'),'no stale forms or source links')
    console.log('PASS '+provider+' pinned questions, concurrent drafts, keyboard review, rejection and responsive layout')
  }
}

// Inspection and history have independent replies. The form should work
// immediately even if its originating prompt is still in flight.
export async function testQuestionOrdering({evaluate,until,capture}){
  assert(await evaluate('testLink.fixture'))
  const run=body=>evaluate(`(()=>{
    const $=s=>document.querySelector(s),f=window.earlyQuestion
    ${body}
  })()`)
  for(const provider of ['codex','claude']){
    await run(`
      const m=structuredClone(sessionFixture),s=m.response.State,c=s.conversation
      Object.assign(s,{parity:true,turn:'quick',artifact_support:false})
      Object.assign(c,{provider:'${provider}',epoch:800,revision:${provider==='codex'?811:821},items:[],periods:[],status:'Working'})
      const publish=()=>testLink.onmessage({data:JSON.stringify(m)})
      const reply=(sequence,response)=>testLink.onmessage({data:JSON.stringify({version:1,sequence,response})})
      const rows=[{type:'userMessage',id:'before',text:'Ask me about a tree.'}]
      window.earlyQuestion={rows,c,reply,publish,
        ask(id){
          c.question={id,instance:id,source:'ServerRequest',questions:[{id:'q',text:'Which tree?',options:[{label:'Birch'},{label:'Maple'}]}]}
          c.revision++
          publish()
        },
        deliver(sequence){
          const delta={revision:c.revision,prefix:0,rows,periods:[],activity:{children:{},editable:[]}}
          reply(sequence,{History:[btoa(JSON.stringify(delta)),false]})
        }}
      publish()
      earlyQuestion.deliver(testLink.seq)
    `)
    await until('!!document.querySelector(\'#feed [data-message="before"]\')')
    const payload=await run(`
      f.c.question_anchor=2
      f.rows.push({type:'userMessage',id:'prompt',text:'Choose a tree.'})
      f.ask(17)
      f.page=testLink.seq
      if(!testLink.reply.History||$('.question-source'))throw Error('Question was bound to the previous history')
      $('.questions label input').click()
      $('.questions .primary').click()
      $('.questions .primary').click()
      return testLink.reply.ReplyQuestion
    `)
    assert.deepEqual(payload,[800,17,17,{q:['Birch']}])
    await run(`
      f.reply(testLink.seq,{Done:''})
      f.c.question=null
      delete f.c.question_anchor
      f.c.requests.acknowledgements=[[1,17,'quick']]
      f.publish()
      f.rows.push({type:'agentMessage',id:'later',text:'That is a deciduous tree.'})
      f.deliver(f.page)
    `)
    await until('!!document.querySelector("#feed .questionReceipt")')
    assert(await run(`
      const text=$('#feed').textContent
      return text.includes('Choose a tree.')&&text.includes('That is a deciduous tree.')&&
        text.indexOf('Choose a tree.')<text.indexOf('Response sent')&&text.indexOf('Response sent')<text.indexOf('That is a deciduous tree.')
    `),'fast receipt stays between the prompt and subsequent output')
    await capture('web-fast-receipt-'+provider)
    await run(`
      f.rows.push({type:'userMessage',id:'another',text:'Pick another.'})
      f.ask(18)
      if($('.question-source'))throw Error('Legacy host used a stale position')
      f.deliver(testLink.seq)
    `)
    await until('!!document.querySelector("#feed .question-source")')
    assert(await run(`
      const source=$('.question-source')
      return !!($('#feed [data-message="another"]').compareDocumentPosition(source)&Node.DOCUMENT_POSITION_FOLLOWING)
    `),'when the host lacks an explicit position, wait for the current history page')
    await run("delete window.earlyQuestion")
  }
  console.log('PASS Codex and Claude questions answered before history arrives, receipt order and older host fallback')
}
