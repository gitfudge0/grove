// Run only on the intercepted socket in the disposable browser fixture.
import assert from 'node:assert/strict'

export async function testPane({send,evaluate,capture,until}){
  assert(await evaluate('testLink.fixture'))
  const frame=()=>evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
  const click=selector=>evaluate(`document.querySelector('${selector}').click()`)
  const key=key=>send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,text:key==='Enter'?'\r':'',windowsVirtualKeyCode:{
    Enter:13,Escape:27,End:35,Home:36,ArrowDown:40,ArrowUp:38
  }[key]})
  const type=(selector,text)=>evaluate(`(()=>{
    const field=document.querySelector('${selector}')
    field.value=${JSON.stringify(text)}
    field.dispatchEvent(new Event('input',{bubbles:true}))
  })()`)
  const reply=(response,seq)=>evaluate(`testLink.onmessage({data:JSON.stringify({
    version:1,sequence:${seq??'testLink.seq'},response:${JSON.stringify(response)}
  })})`)
  const publish=async changes=>{
    await evaluate(`(()=>{
      Object.assign(paneFixture.response.State,${JSON.stringify(changes)})
      testLink.onmessage({data:JSON.stringify(paneFixture)})
    })()`)
    await frame()
  }
  const resize=async(width,height)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
    await frame()
  }
  await resize(1360,860)
  const draft=await evaluate('document.getElementById("draft").value')
  await type('#draft','Leave the main draft alone')
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      window.paneFixture=structuredClone(sessionFixture)
      const s=paneFixture.response.State
      s.conversation.provider='${provider}'
      s.conversation.revision=0
      s.session_cards[s.selected].agent='${provider}'
      s.session_cards[s.selected].title='Restore unsent messages'
      s.side_chat={messages:[],before:0,request:'',busy:false}
    })()`)
    const identity=provider+'-checkout'
    await publish({parity:true,draft_identity:identity,artifact_revision:'first-'+provider,artifact_support:true})
    assert.deepEqual(await evaluate('Array.from(document.querySelectorAll("#paneRail button:not([hidden])"),node=>node.dataset.page)'),
      ['session','changes','artifacts','files','chat'])
    await click('#changesTab')
    for(const [pr,rows,labels] of [
      [false,[null,null],['Review changes','Describe changes']],
      [true,[{session:42},{id:'saved',title:'Release'}],['Open review progress','Open description']],
      [false,[{id:'report',title:'Review'},{session:43}],['Open review','Open description progress']]
    ]){
      await click(pr?'[aria-label="Pull request actions"]':'[aria-label="Local changes actions"]')
      await frame()
      assert.deepEqual(await evaluate('testLink.reply.Session'),{ChangeMenu:{pull_request:pr}})
      await reply({Done:JSON.stringify(rows)})
      await frame()
      assert.deepEqual(await evaluate('Array.from(document.querySelectorAll(".changeMenu button"),b=>b.textContent)'),labels)
      if(rows[0]?.id){
        await click('.changeMenu button')
        await frame()
        assert.deepEqual(await evaluate('testLink.reply.Artifacts'),{Read:{id:'report',offset:0}})
        await reply({Error:'Result replaced'})
        await evaluate('document.getElementById("panel").close()')
      }else await key('Escape')
      await frame()
    }
    await click('#sessionTab')
    await evaluate('document.getElementById("sessionTitle").focus()')
    await key('Enter')
    await frame()
    assert(await evaluate('document.activeElement.id==="titleInput" && !document.getElementById("regenerateTitle").disabled'))
    for(const invalid of ['   ','x'.repeat(81)]){
      await type('#titleInput',invalid)
      assert(await evaluate('document.getElementById("saveTitle").disabled'))
    }
    await type('#titleInput','  Preserve    draft  ')
    await capture('web-rename-'+provider)
    await click('#saveTitle')
    assert.deepEqual(await evaluate('testLink.reply.Session'),{Rename:'Preserve draft'})
    assert(await evaluate('document.getElementById("saveTitle").disabled'))
    await reply({Error:'Session changed'})
    assert(await evaluate('!document.getElementById("titleEditor").hidden && document.getElementById("titleInput").value.trim()==="Preserve    draft"'))
    await key('Escape')
    assert(await evaluate('document.activeElement.id==="sessionTitle" && document.activeElement.textContent==="Restore unsent messages"'))
    assert.equal(await evaluate('getComputedStyle(document.querySelector("#sessionTitle .edit")).opacity'),'1')
    await click('#sessionTitle')
    await click('#regenerateTitle')
    assert.equal(await evaluate('testLink.reply.Session'),'RegenerateTitle')
    await reply({Done:''})
    assert(await evaluate('document.getElementById("titleEditor").hidden'))
    await evaluate('document.getElementById("notice").textContent="";document.getElementById("paneResize").focus()')
    for(const [code,width] of [['Home',280],['End',440],['Enter',336]]){
      await key(code)
      await until(`document.getElementById("checkoutPanel").offsetWidth===${width}`)
      assert.equal(await evaluate('Number(document.getElementById("paneResize").ariaValueNow)'),width)
    }
    await evaluate('document.getElementById("sessionTab").focus()')
    await key('ArrowUp')
    assert(await evaluate('document.activeElement.id==="chatTab" && document.activeElement.ariaSelected==="true"'))
    assert(await evaluate(`document.querySelector("#chatPage form small").textContent.includes("${provider==='codex'?'Luna':'Haiku'}")`))
    await type('#chatPage textarea','Can you check the saved state?')
    await click('#chatPage form button')
    assert.deepEqual(await evaluate('testLink.reply'),{SideQuestion:'Can you check the saved state?'})
    const request=await evaluate('testLink.requestId')
    await reply({Done:''})
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),'Can you check the saved state?')
    const side={request,busy:true,before:2,messages:[['user','Can you check the saved state?'],['assistant','The **draft** is still there.']]}
    await publish({side_chat:{...side,request:'older'}})
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),'Can you check the saved state?')
    await type('#chatPage textarea','Follow-up')
    await publish({side_chat:side})
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),'Follow-up')
    assert.equal(await evaluate('document.querySelector(".sideMessages .user .prompt").innerText'),'Can you check the saved state?')
    assert.equal(await evaluate('document.querySelector(".sideMessages .prose strong").textContent'),'draft')
    await click('#chatPage form button')
    assert.deepEqual(await evaluate('testLink.reply'),{StopSideChat:request})
    await reply({Done:''})
    await publish({side_chat:{...side,busy:false}})
    await click('.sideHistory>button')
    assert.deepEqual(await evaluate('testLink.reply'),{OlderSide:2})
    await reply({SideHistory:['other',2,[['user','Unrelated']]]})
    assert.equal(await evaluate('document.querySelectorAll(".sideRow").length'),2)
    await click('.sideHistory>button')
    await reply({SideHistory:[identity,2,[['user','Initial question'],['assistant','A previous answer']]]})
    assert.equal(await evaluate('document.querySelectorAll(".sideRow").length'),4)
    await capture('web-side-chat-'+provider)
    await resize(320,568)
    await click('#toggleCheckout')
    assert(await evaluate('document.getElementById("sessionCanvas").inert && document.getElementById("paneHeading").textContent==="Side chat"'))
    await capture('mobile-side-chat-'+provider)
    await click('#paneBack')
    assert(await evaluate('!document.getElementById("sessionPage").hidden && document.getElementById("sessionCanvas").inert'))
    await key('Escape')
    assert(await evaluate('!document.getElementById("sessionCanvas").inert'))
    await resize(1360,860)
    await click('#chatTab')
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),'Follow-up')
    await click('#chatPage form button')
    const follow=await evaluate('testLink.requestId')
    await publish({side_chat:{...side,request:follow}})
    await reply({Done:''})
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),'')
    const [session,primary]=await evaluate('[testLink.destination.session,testLink.destination.checkout]')
    const other=primary+'/feature'
    const empty={messages:[],before:0,request:'',busy:false}
    const select=async path=>{
      await evaluate(`(()=>{
        const picker=document.querySelector('#chatPage select')
        picker.value=${JSON.stringify(path)}
        picker.dispatchEvent(new Event('change'))
        paneFixture.sequence=sessionFixture.sequence=testLink.snapshot.sequence=testLink.subscription
      })()`)
      assert.equal(await evaluate('testLink.destination.checkout'),primary)
      assert.equal(await evaluate('testLink.destination.side_checkout'),path)
      assert(await evaluate('document.querySelector("#chatPage form").hidden'))
    }
    await publish({session_roots:{[session]:[other]},side_scope:[primary,identity],side_chat:empty})
    assert(await evaluate('!document.querySelector("#chatPage select").hidden && document.querySelector("#chatPage form").hidden'))
    await select(other)
    await publish({side_scope:[primary,identity]})
    assert(await evaluate('document.querySelector("#chatPage form").hidden && !document.querySelector("#chatPage select").value'))
    await select(other)
    await publish({side_scope:[other,identity+'-other']})
    const text='Line one\nLine two\nLine three\nLine four'
    await type('#chatPage textarea',text)
    assert(await evaluate('document.querySelector("#chatPage textarea").clientHeight>=80'))
    await click('#chatPage form button')
    const [pending,sequence]=await evaluate('[testLink.requestId,testLink.seq]')
    assert.equal(await evaluate('testLink.destination.side_checkout'),other)
    // Editing back to identical text is still a new draft.
    await type('#chatPage textarea','')
    await type('#chatPage textarea',text)
    await select(primary)
    await publish({side_scope:[primary,identity]})
    await type('#chatPage textarea','Private primary draft')
    await reply({Done:''},sequence)
    await select(other)
    await publish({side_scope:[other,identity+'-other'],side_chat:{...empty,request:pending,messages:[['user',text]]}})
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),text)
    await capture('web-scoped-side-chat-'+provider)
    await select(primary)
    await publish({side_scope:[primary,identity],side_chat:empty})
    assert.equal(await evaluate('document.querySelector("#chatPage textarea").value'),'Private primary draft')
    assert(await evaluate('!document.querySelector(".sideMessages .sideRow")'))
    await publish({session_roots:{}})
    await evaluate('paneFixture.sequence=sessionFixture.sequence=testLink.snapshot.sequence=testLink.subscription')
    await publish({side_scope:null})
    assert(await evaluate('document.querySelector("#chatPage select").hidden && !document.querySelector("#chatPage form").hidden'))
    await evaluate('paneFixture.response.State.conversation.provider="unsupported"')
    await publish({})
    assert(await evaluate('document.querySelector("#chatPage form").hidden && document.querySelector(".sideHistory [role=alert]").textContent.includes("unavailable")'))
    await evaluate(`paneFixture.response.State.conversation.provider='${provider}'`)
    await publish({})
    await click('#artifactsTab')
    await frame()
    assert.equal(await evaluate('testLink.reply.Artifacts.List.offset'),0)
    const rows=[{id:'new',group:'writeup',title:'Draft report',kind:'Report'},{id:'old',group:'writeup',title:'First attempt',kind:'Report'}]
    await reply({Artifacts:{List:{rows,next:2}}})
    await frame()
    assert.equal(await evaluate('testLink.reply.Artifacts.List.offset'),2)
    await reply({Artifacts:{List:{rows:[{id:'note',group:'note',title:'Changes.md',extension:'md'}]}}})
    await frame()
    assert.equal(await evaluate('document.querySelectorAll("#artifactsPage .openOutput").length'),2)
    await click('#artifactsPage .versions')
    await type('#artifactsPage input','first attempt')
    assert.deepEqual(await evaluate('Array.from(document.querySelectorAll("#artifactsPage .openOutput strong"),n=>n.textContent)'),['Draft report','First attempt'])
    await capture('web-versions-'+provider)
    await type('#artifactsPage input','')
    await click('#artifactsPage .versions')
    await click('#sessionTab')
    assert.equal(await evaluate('document.getElementById("draft").value'),'Leave the main draft alone')
    await publish({parity:false})
    assert(await evaluate('document.getElementById("sessionTitle").hidden && !document.getElementById("staticTitle").hidden'))
    await evaluate('testLink.onmessage({data:JSON.stringify(sessionFixture)})')
    console.log('PASS '+provider+' title edit, keyboard resize, private Side chat receipts, older pages, mobile Back and artifact versions')
  }
  await type('#draft',draft)
  await evaluate('delete window.paneFixture')
}

// Use the same values as session_pane::tests::example and add_activity. The
// browser also owns a sidebar, so compare positions relative to the workspace.
export async function testSessionGeometry({send,evaluate,capture,until}){
  assert(await evaluate('testLink.fixture'))
  const measure=()=>evaluate(`(async()=>{
    const $=s=>document.querySelector(s)
    if(!$('.tasks').open)$('.tasks summary').click()
    document.activeElement.blur()
    await document.fonts.ready
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
    return ['#conversationHeader','#checkoutPanel','.message.user','#composer'].map(sel=>{
      const r=$(sel).getBoundingClientRect()
      return [r.left-$('#body').getBoundingClientRect().left,r.top,r.width,r.height].map(Math.round)
    })
  })()`)
  await send('Emulation.setDeviceMetricsOverride',{width:1320,height:850,deviceScaleFactor:1,mobile:false})
  await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'dark'}]})
  const oldDraft=await evaluate(`(()=>{
    const d=document.getElementById('draft'),previous=d.value
    d.value=''
    d.dispatchEvent(new Event('input'))
    document.getElementById('railResize').dispatchEvent(new MouseEvent('dblclick'))
    return previous
  })()`)
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const m=structuredClone(sessionFixture),s=m.response.State,c=s.conversation
      const model='${provider}'==='codex'?'gpt-6.3-astra':'claude-sonnet-4-6'
      window.activityFixture=m
      Object.assign(s,{turn:'current',parity:true,artifact_support:true,artifact_revision:'pane-'+model,computer:'This Mac'})
      const selected=s.sessions.find(([id])=>id===s.selected)
      selected[2]='/Grove/remote-connections'
      Object.assign(s.session_cards[s.selected],{title:'Fix endless loop',project:'grove',agent:'${provider}',branch:'feat/remote-connections',
        status:'Working',tasks:[2,6],identity:{color:4,symbol:1}})
      const prompt={type:'userMessage',id:'u',text:'Local changes keeps loading and never resolves. Investigate the loop, fix it, commit and push the changes, then install locally.'}
      Object.assign(c,{provider:'${provider}',epoch:74,revision:${provider==='codex'?711:712},status:'Working',context:{used:81905,window:256900},
        items:[prompt],catalog:{model,models:[],speed:'standard',reported_speed:'Standard'}})
      testLink.onmessage({data:JSON.stringify(m)})
      const steps=['Trace the Local changes loading loop','Keep the latest checkout result','Add regression tests for slow Git reads',
        'Verify Local changes in the native app','Commit and push the verified changes','Install and verify the local build']
      const rows=[prompt,{id:'tasks',type:'plan',plan:steps.map((step,i)=>({step,activeForm:i===2?'Checking out-of-order responses':'',
        status:i<2?'completed':i===2?'inProgress':'pending'}))},
        {type:'agentMessage',id:'a',text:'I reproduced the loop with 29 changed files. A second refresh started before the first Git read finished, so the panel kept returning to “Loading changes…”.'},
        {type:'agentMessage',id:'b',text:'The panel now keeps the last confirmed result while it refreshes. A late reply from an older checkout can’t replace the current one.\\n\\nI’m checking the slow-read case and a second refresh that finishes out of order.'}]
      const periods=[{start_item:0,end_item:null,subagents:[
        {id:'tests',name:'Regression tests',activity:'Checking slow Git reads',status:'working'},
        {id:'trace',name:'Checkout trace',activity:'Found a second refresh request',status:'completed'}]}]
      const delta={revision:c.revision,prefix:0,rows,periods,activity:{
        context:{model,measured_at:Math.floor(Date.now()/1000)-840,
          categories:[{label:'MCP tools',tokens:1024,entries:[{label:'Atlassian fetch',tokens:370}]}]},
        usage:{windows:[{name:'Weekly',remaining_percent:73}]},children:{},editable:[]}}
      const base64=btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(delta))))
      testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{History:[base64,false]}})})
    })()`)
    await until('!!testLink.reply.Artifacts?.List')
    await evaluate("testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Artifacts:{List:{rows:[]}}}})})")
    await until(`document.querySelectorAll('.task-row').length===6&&document.querySelector('.contextGroup').innerText.includes('${provider==='codex'?'gpt-6.3-astra':'claude-sonnet-4-6'}')`)
    assert.deepEqual(await measure(),[[0,0,724,56],[724,0,336,850],[88,88,600,94],[60,668,628,126]])
    await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:1,y:1})
    const summary=await evaluate("document.querySelector('.contextGroup').innerText")
    assert.match(summary,/Measured 14 minutes ago/)
    assert.match(summary,/174,995 tokens left/)
    assert.match(summary,/73% remaining/)
    assert.doesNotMatch(summary,/MCP tools|Atlassian fetch|What uses context/)
    await capture('web-native-session-'+provider)
    assert.equal(await evaluate(`(()=>{
      const m=window.activityFixture,s=m.response.State,card=s.session_cards[s.selected]
      card.status='Interrupted'
      testLink.onmessage({data:JSON.stringify(m)})
      const label=document.querySelector('#sessionStatus').getAttribute('aria-label')
      card.status='Working'
      testLink.onmessage({data:JSON.stringify(m)})
      delete window.activityFixture
      return label
    })()`),'Interrupted · 1 agent working')
    const taskLayout=()=>evaluate(`(()=>{
      const rows=[...document.querySelectorAll('.tasks .task-row')]
      const [a,b]=[...document.querySelectorAll('#feed .response>.message:has(.prose)')].map(el=>el.getBoundingClientRect())
      return {
        jumps:rows.map(el=>el.tabIndex===0&&!!el.querySelector('.arrow-up')),
        heights:rows.map(el=>el.offsetHeight),
        gap:Math.round(b.top-a.bottom)
      }
    })()`)
    const resting=await taskLayout()
    assert.deepEqual(resting,{jumps:[true,true,true,false,false,false],heights:[34,34,72,34,34,34],gap:12})
    const opacity=()=>evaluate("getComputedStyle(document.querySelector('.tasks .task-row .arrow-up')).opacity")
    assert.equal(await opacity(),'0')
    const point=await evaluate(`(()=>{
      const r=document.querySelector('.tasks .task-row').getBoundingClientRect()
      return {x:r.x+r.width/2,y:r.y+r.height/2}
    })()`)
    await send('Input.dispatchMouseEvent',{type:'mouseMoved',...point})
    assert.equal(await opacity(),'1')
    assert.deepEqual(await taskLayout(),resting)
    await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:1,y:1})
    await evaluate("document.querySelector('.tasks summary').focus()")
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Tab',code:'Tab',windowsVirtualKeyCode:9})
    await send('Input.dispatchKeyEvent',{type:'keyUp',key:'Tab',code:'Tab',windowsVirtualKeyCode:9})
    assert(await evaluate("document.activeElement.matches('.tasks .task-row:focus-visible')"))
    assert.equal(await opacity(),'1')
    assert.deepEqual(await taskLayout(),resting)
    await evaluate('document.activeElement.blur()')
    if(provider==='claude'){
      // The connected native light fixture uses a 1120 × 850 workspace at 20px per rem.
      await send('Emulation.setDeviceMetricsOverride',{width:1156,height:680,deviceScaleFactor:1.25,mobile:false})
      await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'light'}]})
      assert.deepEqual(await measure(),[[0,0,560,56],[560,0,336,680],[42,88,500,94],[42,498,500,126]])
      assert.deepEqual(await taskLayout(),resting)
      await capture('web-native-session-claude-125')
    }
  }
  await evaluate(`(()=>{
    const d=document.getElementById('draft')
    d.value=${JSON.stringify(oldDraft)}
    d.dispatchEvent(new Event('input'))
  })()`)
  await send('Emulation.setEmulatedMedia',{features:[]})
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  console.log('PASS native Codex and Claude geometry, task jumps, response spacing and light 125% layout')
}
