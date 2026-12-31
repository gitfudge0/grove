// Browser-side provider fixtures. Only the isolated non-provider QA run loads
// this hook. Never forward a synthetic answer or permission to the real server.
import assert from 'node:assert/strict'
import {testPane,testSessionGeometry} from './grove-web-pane.mjs'
import {testReplies,testWorkflowReceipts} from './grove-web-replies.mjs'
import {testPreviews} from './grove-web-previews.mjs'
import {testPinnedQuestions,testQuestionOrdering} from './grove-web-questions.mjs'

export function instrumentSocket() {
  window.WebSocket=class extends WebSocket {
    constructor(...args) {
      super(...args)
      window.testLink=this
      this.addEventListener('message',event=>{
        if(this.fixture)return event.stopImmediatePropagation()
        const message=JSON.parse(event.data)
        if(message.sequence===this.subscription&&message.response.State)this.snapshot=message
      })
    }
    send(data) {
      const message=JSON.parse(data)
      if(message.subscribe)this.subscription=message.sequence
      if(this.fixture){
        if(message.attachments)this.upload=message
        this.destination=message.request.target
        this.reply=message.request.op
        this.seq=message.sequence
        this.requestId=message.request.id
        return
      }
      super.send(data)
    }
  }
}

export async function testInteractions({evaluate,click,capture}) {
  // Project a conversation into the selected QA session. The following
  // reload discards the fixture and checks the real terminal still exists.
  const fingerprint=Array(32).fill(7)
  const form={id:9,server_name:'Test server',message:'Choose settings',mode:{Form:{fields:[
    {name:'enabled',title:'Enable',required:true,kind:'Boolean'},
    {name:'count',title:'Count',required:true,kind:{Number:{integer:true,minimum:1}}},
    {name:'items',title:'Trees',kind:{MultiSelect:{min_items:1,max_items:1,options:[{title:'Oak',value:'oak'},{title:'Maple',value:'maple'}]}}}
  ]}}}
  const question={id:77,instance:3,questions:[{id:'q',text:'Which tree?',allow_custom:true,options:[{label:'Oak'},{label:'Maple'}]}]}
  for(const provider of ['codex','claude']){
    const approval=provider==='codex'?{id:10,method:'item/commandExecution/requestApproval',params:{command:'echo example'}}:
      {id:10,claudeRequest:{tool_name:'Bash',input:{command:'echo example'}},claudeInput:{command:'echo example'}}
    const choices=[['deny','Decline and continue',false]]
    if(provider==='claude')choices.push(['allow_once','Allow once',false])
    const c={provider,epoch:12,approval,question,queued:[],revision:1,queue:{},
      items:[{type:'plan',plan:[{step:'Inspect tree',status:'inProgress'}]},
        {type:'agentMessage',text:'Visible<grove-review-summary>Hidden</grove-review-summary>'},
        {type:'agentMessage',text:'<grove-review-summary>Hidden'},
        {type:'agentMessage',text:'Streaming<grove-rev'}],
      requests:{questions:[],approvals:[],forms:[form]}}
    const controls={approval:{title:'Allow command?',command_extra:'',details:'Command requested\necho example\n'+'Example detail\n'.repeat(20),choices,fingerprint},form:fingerprint}
    await evaluate(`(()=>{
      const link=window.testLink
      link.fixture=true
      const message=window.requestFixture=structuredClone(link.snapshot)
      message.controls=${JSON.stringify(controls)}
      Object.assign(message.response.State,{terminal:false,parity:false,conversation:${JSON.stringify(c)}})
      link.onmessage({data:JSON.stringify(message)})
    })()`)
    assert(await evaluate('!document.querySelector(".campfire")&&!document.getElementById("campfire").offsetWidth'),
      provider+' session excludes Home scenery')
    assert(await evaluate('document.querySelector("#sessionTasks .tasks").open'),'new requests keep Session tasks open')
    assert.deepEqual(await evaluate('[...document.querySelectorAll("#feed article")].map(row=>row.lastChild.textContent)'),['Visible','Streaming'])
    assert.equal(await evaluate('document.querySelector("#interact").innerText.includes("Allow once")'),provider==='claude')
    assert(await evaluate('document.querySelector("#interact button").getBoundingClientRect().bottom<=document.getElementById("interact").getBoundingClientRect().bottom'))
    assert.equal(await evaluate('document.querySelector(".commandApproval pre").textContent'),'echo example')
    await evaluate('document.querySelector(".commandApproval summary").click()')
    await capture('web-command-inspect-'+provider)
    if(provider==='claude'){
      assert(await evaluate(`(()=>{
        const card=document.querySelector(".commandApproval")
        card.querySelector(".requestHeading button").click()
        if(!card.querySelector(".otherActions").matches(":popover-open"))return false
        card.querySelector(".otherActions button").click()
        const editor=card.querySelector("textarea")
        editor.value="[]"
        editor.dispatchEvent(new Event("input"))
        return card.querySelector(".primary").disabled&&!!card.querySelector(".requestError").innerText
      })()`),'invalid Claude JSON disables acceptance and still permits denial')
    }
    await click(provider==='claude'?'Ask for another approach':'Decline and continue')
    assert.deepEqual(await evaluate('testLink.reply.Respond.Approval'),{epoch:12,id:10,choice:'deny',feedback:provider==='claude'?'Please try a different approach.':null,input:null,fingerprint})
    await evaluate(`(()=>{
      const link=testLink
      link.onmessage({data:JSON.stringify({version:1,sequence:link.seq,response:{Error:'Turn changed. Refresh first.'}})})
    })()`)
    assert.equal(await evaluate('testLink.reply'),'Inspect','only refresh after a stale response')
    await evaluate(`(()=>{
      const link=testLink
      requestFixture.sequence=link.snapshot.sequence=link.subscription
      requestFixture.response.State.turn='refreshed'
      link.onmessage({data:JSON.stringify(requestFixture)})
    })()`)
    assert.equal(await evaluate('testLink.reply'),'Inspect','refresh never replays a permission')
    await click(provider==='claude'?'Ask for another approach':'Decline and continue')
    assert.equal(await evaluate('testLink.destination.turn'),'refreshed')
    assert.equal(await evaluate('testLink.reply.Respond.Approval.choice'),'deny')
    await evaluate(`(()=>{
      const form=document.querySelector(".questions")
      const option=form.querySelector("input[type=radio]")
      option.click()
      const custom=form.querySelector("textarea[placeholder]")
      custom.value="Pine"
      custom.dispatchEvent(new Event("input"))
      if(option.checked)throw Error("Ambiguous answer")
      option.click()
      if(custom.value)throw Error("Stale custom answer")
    })()`)
    await click('Review response')
    assert.equal(await evaluate('testLink.reply.ReplyQuestion'),undefined)
    await click('Edit')
    assert.equal(await evaluate('document.querySelector(".questions input[type=radio]").checked'),true)
    await click('Review response')
    await click('Send answers')
    assert.deepEqual(await evaluate('testLink.reply.ReplyQuestion'),[12,3,77,{q:['Oak']}])
    assert(await evaluate(`(()=>{
      const form=document.querySelector("#interact form")
      const count=form.querySelector("input[type=number]")
      count.value='2'
      count.dispatchEvent(new Event('input',{bubbles:true}))
      const submit=form.querySelector('.primary')
      if(submit.disabled||!form.textContent.includes("Unchecked sends No."))return false
      const [include,oak,maple]=form.querySelectorAll('fieldset:last-of-type input')
      include.click()
      if(!submit.disabled)return false
      oak.click()
      if(submit.disabled)return false
      maple.click()
      if(!submit.disabled)return false
      maple.click()
      return !submit.disabled
    })()`),'required booleans, optional fields and selection limits')
    assert(await evaluate(`(()=>{
      const first=document.querySelector("#interact form")
      const count=first.querySelector('input[type=number]')
      count.focus()
      const m=requestFixture
      const c=m.response.State.conversation
      c.approval=null
      m.controls.approval=null
      c.requests.forms.push({id:33,server_name:'Tools',message:'Permit access?',mode:{Form:{fields:[]}}})
      m.controls.more_forms=[Array(32).fill(9)]
      testLink.onmessage({data:JSON.stringify(m)})
      return first===document.querySelector('#interact form')&&count.value==='2'&&document.activeElement===count&&
        document.querySelectorAll('#interact form').length===2
    })()`),'approval removal and new form preserve the current form and focus')
    await capture('web-requests-'+provider)
    await click('Submit')
    assert.deepEqual(await evaluate('testLink.reply.Respond.Form'),{epoch:12,id:9,action:'accept',content:{enabled:false,count:2,items:['oak']},fingerprint})
    assert(await evaluate(`(()=>{
      const form=document.querySelector('#interact form')
      const id=testLink.requestId
      form.querySelector('.primary').click()
      if(testLink.requestId!==id||!form.inert)return false
      testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Error:'Form changed'}})})
      return true
    })()`),'pending forms cannot submit twice')
    assert(await evaluate(`(()=>{
      const form=document.querySelector('#interact form')
      const input=form.querySelector('input[type=number]')
      return !form.inert&&form.textContent.includes('Form changed')&&input.value==='2'
    })()`),'rejected form keeps the typed fields and allows recovery')
    await evaluate(`(()=>{
      const form=document.querySelector('#interact form:last-of-type')
      form.querySelector('.primary').click()
    })()`)
    assert.deepEqual(await evaluate('testLink.reply.Respond.Form'),{epoch:12,id:33,action:'accept',content:{},fingerprint:Array(32).fill(9)})
    const extra=Array(32).fill(10)
    assert(await evaluate(`(()=>{
      const m=requestFixture,c=m.response.State.conversation
      c.approval={...${JSON.stringify(approval)},id:40}
      c.requests.forms=[]
      c.requests.approvals=[{...c.approval,id:41,groveAgent:'Reviewer'}]
      m.controls=${JSON.stringify(controls)}
      m.controls.more_approvals=[{...m.controls.approval,title:'Reviewer: verify changes',fingerprint:${JSON.stringify(extra)}}]
      testLink.onmessage({data:JSON.stringify(m)})
      const cards=document.querySelectorAll('#interact .commandApproval')
      const second=cards[1]
      if(cards.length!==2||!second.textContent.includes('Reviewer'))return false
      if(c.provider==='claude'){
        second.querySelector('.requestHeading button').click()
        second.querySelector('.otherActions button').click()
        const input=second.querySelector('textarea')
        input.value=JSON.stringify({command:'echo edited'})
        input.dispatchEvent(new Event('input'))
        second.querySelector('.primary').click()
      }else second.querySelector('.requestActions button').click()
      return second.inert&&!cards[0].inert
    })()`),'second approval locks only its own card')
    const edited=provider==='claude'
    assert.deepEqual(await evaluate('testLink.reply.Respond.Approval'),{epoch:12,id:41,choice:edited?'allow_once':'deny',
      feedback:null,input:edited?{command:'echo edited'}:null,fingerprint:extra})
    await evaluate('delete window.requestFixture')
  }
  console.log('PASS Codex and Claude browser fixtures for approvals, questions and concurrent typed forms')
}

// Mirror the native remote_composer_native_qa conversation on the isolated
// terminal subscription. No fixture message may reach the host.
export async function testLayout({send,evaluate,capture,until}) {
  await evaluate(`(()=>{
    const link=window.testLink
    link.fixture=true
    const message=structuredClone(link.snapshot)
    const state=message.response.State
    const id=state.selected
    const card=state.session_cards[id]
    Object.assign(card,{project:'Grove',branch:'drafts',title:'Restore unsent messages',agent:'Codex',status:'Done',tasks:[5,5]})
    state.sessions.push([id+1,'Filter archived sessions','/Grove/search','/Grove'])
    state.session_cards[id+1]={...card,title:'Filter archived sessions',branch:'search',agent:'Claude',tasks:[2,5]}
    state.switcher_updates={
      [id]:{completion:[0,1],preview:'Saved the draft'},
      [id+1]:{completion:[0,2],preview:'Review the archive filters. '.repeat(8)}
    }
    state.workspace_identity='layout-fixture'
    state.computer='Office Mac'
    state.workspace='Grove'
    state.terminal=false
    state.side_chat={messages:[],before:0,request:'',busy:false}
    state.parity=false
    state.conversation={
      provider:'codex',epoch:13,revision:2,queue:{},queued:[],periods:[[0,3,84000]],
      catalog:{model:'gpt-5.4',access:'workspace-write',effort:'high',speed:'standard',reported_speed:'Standard',models:[
        {model:'gpt-5.4',displayName:'GPT-5.4',serviceTiers:[{id:'priority'}],
          supportedReasoningEfforts:[{reasoningEffort:'low'},{reasoningEffort:'high'}]},
        {model:'alternate',displayName:'Alternate'}
      ]},
      context:{used:32000,window:100000},requests:{questions:[],approvals:[],forms:[]},
      items:[
        {type:'userMessage',text:'If I switch sessions while typing, my draft disappears. Can you fix that and add a regression test?'},
        {type:'agentMessage',text:'I traced the reset to the session switch. The composer was clearing its input before saving the previous draft.'},
        {type:'agentMessage',text:'I fixed the draft loss. Each session now keeps its own text, cursor position and attachments when you switch away.\\n\\n**All 12 tests passed.** The new test switches from one session to another and back, then checks that the original draft is intact.'}
      ]
    }
    window.sessionFixture=structuredClone(message)
    link.onmessage({data:JSON.stringify(message)})
  })()`)
  assert.equal(await evaluate('document.querySelector(".work summary").textContent'),'Worked for 1m 24s')
  assert.equal(await evaluate('document.querySelector(".prose strong").textContent'),'All 12 tests passed.')
  // The selected Codex session is seen. Previewing Claude must leave it unread.
  await evaluate('document.getElementById("workspaceButton").click()')
  assert.deepEqual(await evaluate('Array.from(document.querySelectorAll("#switchResults .sessionTasks"),el=>el.textContent)'),['2/5','5/5'])
  assert(await evaluate('document.querySelector("#closeSwitcher .icon").getBoundingClientRect().width===20'))
  await capture('switcher-progress')
  await send('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
  assert(await evaluate(`Array.from(document.querySelectorAll('#switchResults .switchState')).every(line=>
    line.scrollWidth<=line.clientWidth&&line.querySelector('.switchMessage').clientHeight===16)`))
  await capture('switcher-progress-phone')
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  await evaluate('document.querySelector("#switchFilters button:last-of-type").click()')
  assert.deepEqual(await evaluate('Array.from(document.querySelectorAll("#switchResults .switchTitle"),el=>el.textContent)'),['Filter archived sessions'])
  await evaluate('document.getElementById("switchScope").click()')
  await evaluate('document.querySelector("#switchResults [data-peer]").click()')
  assert(await evaluate(`(()=>{
    const row=document.querySelector('#switchResults [aria-selected=true]')
    const message=row.querySelector('.switchMessage')
    return message.textContent.startsWith('Review the archive filters')&&message.scrollWidth>message.clientWidth&&
      message.clientHeight===parseFloat(getComputedStyle(message).lineHeight)&&row.querySelector('.sessionTasks').textContent==='2/5'
  })()`))
  assert.equal(await evaluate('document.querySelector("#switchResults .status>span").textContent'),'Unread')
  await capture('switcher-unread')
  await evaluate('document.getElementById("switcher").close()')
  await until('document.activeElement.id==="workspaceButton"')
  for(const [width,height] of [[1440,738],[1440,900],[1280,800],[1100,720],[1080,738],[1024,768],[820,600],[819,600],[768,1024],[390,844]]){
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<800})
    for(const value of ['light','dark']){
      await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value}]})
      await evaluate('document.fonts.ready.then(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true)))))')
      const dimensions=await evaluate(`(()=>{
        const rect=id=>document.getElementById(id).getBoundingClientRect()
        return [rect('rail').width,rect('send').height,rect('composer').width,document.documentElement.scrollWidth]
      })()`)
      assert.equal(dimensions[0],width>=820?260:0)
      assert.equal(dimensions[1],width<820?40:24)
      assert(dimensions[2]>0&&dimensions[2]<=760)
      assert.equal(dimensions[3],width)
      const checkout=await evaluate('document.getElementById("checkoutPanel").offsetWidth')
      const available=width-dimensions[0]
      assert.equal(checkout,available>=620?Math.min(336,available-330):0,'Pane visibility at '+width)
      const overflow=await evaluate(`[...document.querySelectorAll('main,#conversationHeader,#composer,#choices,#feed,#historyCanvas,#checkoutPanel,#panePages')]
        .filter(el=>el.clientWidth&&el.scrollWidth>el.clientWidth+1).map(el=>el.id||el.localName)`)
      assert.deepEqual(overflow,[],'Overflow at '+width+': '+overflow.join(', '))
      if(width===1440&&height===738){
        const bounds=await evaluate('document.querySelector("#composer").getBoundingClientRect().toJSON()')
        assert.deepEqual([bounds.x,bounds.y,bounds.width,bounds.height],[320,574,748,126])
      }
      await capture('web-session-'+width+'x'+height+'-'+value)
    }
  }
  await evaluate('document.getElementById("menu").click()')
  assert.equal(await evaluate('document.querySelector("main").inert'),true)
  assert.equal(await evaluate('document.querySelector("#rail .title").innerText'),'Restore unsent messages')
  assert(await evaluate('document.querySelector("#sessions .sessionDone").offsetWidth>=40'))
  await capture('web-drawer')
  await evaluate('document.getElementById("dismiss").click()')
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  await send('Emulation.setEmulatedMedia',{features:[]})
  // Closing the phone drawer hides the rail until the desktop media query
  // change is delivered. Focusing a hidden Done button would do nothing.
  await until('innerWidth===1360 && document.getElementById("rail").getClientRects().length>0')
  await testSessionCards({send,evaluate,capture})
  await testArtifactHandoffs({evaluate,until})
  await testHeaderTasks({send,evaluate,capture})
  await testPane({send,evaluate,capture,until})
  await testReadingPosition({send,evaluate,capture})
  await testNotices({send,evaluate,capture})
  await testPinnedQuestions({send,evaluate,capture})
  await testImageDelivery({send,evaluate,capture})
  await testPreviews({send,evaluate,capture,until})
  await testComposerControls({send,evaluate,capture})
  await testSessionStates({send,evaluate,capture})
  await testQueue({send,evaluate,capture})
  await testInterrupt({send,evaluate,capture})
  await testRichResponses({send,evaluate,capture})
  await testReplies({send,evaluate,capture})
  await testReviewTray({send,evaluate,capture})
  await testWorkflowReceipts({evaluate,capture,send,until})
  await testQuestionOrdering({evaluate,until,capture})
  await testSessionGeometry({send,evaluate,capture,until})
  await testTranscript({evaluate,capture,send,until})
  console.log('PASS native session fixture, both themes, desktop, tablet and mobile geometry')
}

async function testArtifactHandoffs({evaluate,until}){
  assert(await evaluate('testLink.fixture'))
  const html=Buffer.from('<h1>Result</h1>')
  const chunk={id:'result',offset:0,total:html.length,data:html.toString('base64url'),
    sha256:[...new Uint8Array(await crypto.subtle.digest('SHA-256',html))]}
  const open=async plan=>{
    await evaluate(`(async()=>{
      const respond=response=>testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response})})
      document.querySelector('#workspaceArtifacts').click()
      document.querySelector('.outputSources button').click()
      await new Promise(resolve=>requestAnimationFrame(resolve))
      if(testLink.reply.Artifacts?.List?.offset!==0)throw Error('Expected artifact list request')
      respond({Artifacts:{List:{rows:[{id:'result',title:'Snapshot',group:'Documents'}]}}})
      await new Promise(resolve=>requestAnimationFrame(resolve))
      document.querySelector('.workspaceOutputs .openOutput').click()
      await new Promise(resolve=>requestAnimationFrame(resolve))
      if(testLink.reply.Artifacts?.Read?.id!=='result')throw Error('Expected artifact read request')
      respond({Artifacts:{Chunk:${JSON.stringify({...chunk,plan})}}})
    })()`)
    await until('!!document.querySelector("#panel[open] #pane iframe")')
  }
  const submit=(label,answer)=>evaluate(`(()=>{
    const {confirm,prompt}=window
    try{
      window.confirm=window.prompt=()=>${JSON.stringify(answer)}
      const previous=testLink.seq
      const action=label=>document.querySelector('#pane button[title="'+label+'"]')
      if('${label}'==='Send feedback'){
        if(!document.querySelector('.workflowForm'))action('Comment').click()
        const form=document.querySelector('.workflowForm'),input=form.querySelector('textarea')
        input.value=${JSON.stringify(answer)}
        input.dispatchEvent(new Event('input'))
        form.querySelector('.primary').click()
        if(testLink.seq===previous)form.querySelector('button').click()
      }else if('${label}'==='Update PR description'){
        action('Update PR description').click()
        document.querySelector('.workflow .primary').click()
      }else action('${label}').click()
      if(testLink.seq!==previous)return [testLink.seq,testLink.reply.Plan]
    }finally{Object.assign(window,{confirm,prompt})}
  })()`)
  const reply=(sequence,response)=>evaluate(`testLink.onmessage({data:JSON.stringify(${JSON.stringify({version:1,sequence,response})})})`)
  const visible=()=>evaluate('document.querySelector("#panel").open')
  const plan={token:'plan-r1',controls:{approve:true,feedback:true,decisions:[]}}
  const review={token:'review-r1',change:{markdown:'Review'}}
  const description={token:'description-r1',change:{markdown:'Description',preview:['example','Proposed body']}}
  const draft=await evaluate('document.querySelector("#draft").value')
  await evaluate('document.querySelector("#draft").value="A separate draft"')
  await open({token:'pending',annotation_token:'pending-comment',controls:{approve:false,feedback:true,decisions:[
    {key:'choice',prompt:'Release?',options:[{id:'pilot',label:'Pilot'}]}, {key:'scope',prompt:'Which team?',options:[]}
  ]}})
  assert(await evaluate(`(()=>{
    const panel=document.querySelector('.workflow')
    if(panel.querySelector('[title="Approve & implement"]'))return false
    const before=testLink.seq
    panel.querySelector('[title="Answer decisions"]').click()
    const form=panel.querySelector('form'),review=form.querySelector('.primary')
    if(!panel.querySelector('[title="Comment"]')||form.querySelector(':scope > textarea'))return false
    if(!review.disabled||form.querySelector('input').checked)return false
    form.querySelector('input').click()
    if(!review.disabled)return false
    const own=form.querySelectorAll('fieldset textarea')[1]
    own.value='Engineering'
    own.dispatchEvent(new Event('input'))
    review.click()
    return testLink.seq===before&&panel.querySelector('.workflowReview').textContent.includes('Engineering')
  })()`))
  const [answerId,answerCommand]=await evaluate(`(()=>{
    document.querySelector('.workflow .primary').click()
    return [testLink.seq,testLink.reply.Plan]
  })()`)
  assert.deepEqual(answerCommand,['pending',{Feedback:{answers:{choice:'option:pilot',scope:'custom:Engineering'},response:''}}])
  await reply(answerId,{Done:'Revision requested'})
  assert(!await visible())
  await open({annotation_token:'read-comment'})
  const [annotationId,annotationCommand]=await submit('Send feedback','Add a label\n\n• Keep it short')
  assert.deepEqual(annotationCommand,['read-comment',{Annotation:'1 comment on 1 target\n\n1. Whole artifact · Whole artifact\n• Add a label\n  \n  • Keep it short'}])
  await reply(annotationId,{Done:'Sent feedback'})
  for(const workflow of [plan,review,description]){
    const annotation_token=workflow.token+'-comment'
    await open({...workflow,annotation_token})
    const [id,command]=await submit('Send feedback','Check the heading')
    assert.deepEqual(command,[annotation_token,{Annotation:'1 comment on 1 target\n\n1. Whole artifact · Whole artifact\n• Check the heading'}])
    await reply(id,{Done:'Sent feedback'})
  }
  await open(plan)
  assert.equal(await submit('Approve & implement',false),undefined)
  assert.equal(await submit('Send feedback','  '),undefined)
  const [failed]=await submit('Approve & implement',true)
  assert(await visible())
  assert.equal(await submit('Approve & implement',true),undefined,'duplicate while pending')
  await reply(failed,{Error:'Stale plan'})
  assert(await visible(),'rejected submissions keep the viewer')
  assert.equal(await evaluate('document.querySelector("#pane [role=alert]").textContent'),'Stale plan')
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const message=structuredClone(sessionFixture)
      message.response.State.conversation.provider='${provider}'
      testLink.onmessage({data:JSON.stringify(message)})
    })()`)
    for(const [artifact,label,answer,expected] of [
      [plan,'Approve & implement',true,'Approve'],
      [plan,'Send feedback','More detail',{Feedback:{answers:{},response:'More detail'}}],
      [review,'Send feedback','Check this',{Change:{Feedback:'Check this'}}],
      [description,'Send feedback','Revise',{Change:{Feedback:'Revise'}}]
    ]){
      if(!await visible())await open(artifact)
      const [id,command]=await submit(label,answer)
      assert.deepEqual(command,[artifact.token,expected])
      await reply(id,{Done:'Dispatched to host'})
      assert(!await visible(),'accepted '+label+' closes '+artifact.token)
      assert.equal(await evaluate('document.querySelector("#draft").value'),'A separate draft')
    }
  }
  await evaluate('document.querySelector("#draft").value='+JSON.stringify(draft))
  await open(description)
  const [update]=await submit('Update PR description',true)
  await reply(update,{Done:'PR description updated'})
  assert(await visible(),'publication is separate from conversation feedback')
  const [generation,selected]=await evaluate('[sessionFixture.response.State.generation,sessionFixture.response.State.selected]')
  for(const [label,answer,response] of [
    ['Send feedback','Feedback',{Done:'Feedback dispatched'}],
    ['Regenerate',true,{Started:[generation,selected+1,'late']}]
  ]){
    const [late]=await submit(label,answer)
    await evaluate('document.querySelector("#close").click()')
    await open(description)
    await reply(late,response)
    assert(await visible(),'late '+label+' cannot close a reopened copy')
  }
  const [regen,command]=await submit('Regenerate',true)
  assert.deepEqual(command,[description.token,{Change:'Regenerate'}])
  await reply(regen,{Started:[generation,selected,'active']})
  assert(!await visible(),'regeneration returns to the retained session')
  assert(await evaluate('testLink.subscription!==sessionFixture.sequence && testLink.destination.session===sessionFixture.response.State.selected'))
  // Regeneration subscribed again. Subsequent fixtures clone either snapshot.
  await evaluate(`(()=>{
    testLink.snapshot.sequence=sessionFixture.sequence=testLink.subscription
    testLink.onmessage({data:JSON.stringify(sessionFixture)})
  })()`)
  console.log('PASS artifact approval, feedback, regeneration, rejection and stale replies')
}

async function testImageDelivery({send,evaluate,capture}){
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const message=structuredClone(window.sessionFixture)
      const state=message.response.State
      state.turn=null
      const conversation=state.conversation
      Object.assign(conversation,{provider:'${provider}',revision:51,items:[],periods:[]})
      window.publishImage=()=>testLink.onmessage({data:JSON.stringify(message)})
      window.imageReceipt=accepted=>{
        const {sequence,request,attachments}=testLink.upload
        testLink.onmessage({data:JSON.stringify({version:1,sequence,response:{Done:''}})})
        state.prompt_receipts={[request.id]:accepted}
        if(accepted){
          conversation.revision++
          conversation.items=[{type:'userMessage',id:'picture',content:[{type:'text',text:request.op.Prompt},
            ...attachments.images.map(url=>({type:'image',url}))]}]
        }
        publishImage()
      }
      publishImage()
      const field=document.getElementById('draft')
      field.value='Inspect'
      field.dispatchEvent(new Event('input'))
      const transfer=new DataTransfer()
      const canvas=document.createElement('canvas')
      const c=canvas.getContext('2d')
      c.fillStyle='#3269ae';c.fillRect(0,0,300,150)
      const bytes=Uint8Array.from(atob(canvas.toDataURL().split(',')[1]),ch=>ch.charCodeAt(0))
      transfer.items.add(new File([bytes],'test.png',{type:'image/png'}))
      transfer.items.add(new File(['abc'],'notes.txt',{type:'text/plain'}))
      field.dispatchEvent(new ClipboardEvent('paste',{clipboardData:transfer,bubbles:true,cancelable:true}))
    })()`)
    for(const accepted of [false,true]){
      assert(await evaluate(`(async()=>{
        testLink.upload=null
        document.getElementById('send').click()
        for(let i=0;i<30&&!testLink.upload;i++)await new Promise(resolve=>setTimeout(resolve,20))
        const outgoing=testLink.upload
        return outgoing?.request.op.Prompt==='Inspect Image 1 '&&outgoing.attachments.images.length===1&&
          outgoing.attachments.files[0].data==='YWJj'&&document.querySelectorAll('#feed .pending img').length===1
      })()`),'outgoing image preview and exact attachment payload for '+provider)
      await evaluate('imageReceipt('+accepted+')')
      assert.equal(await evaluate('document.querySelectorAll("#fileList .attachment").length'),accepted?0:2)
      assert.equal(await evaluate('document.querySelector("#draft").value'),accepted?'':'Inspect Image 1 ')
      assert.equal(await evaluate('document.querySelectorAll("#feed .pending").length'),0)
    }
    await send('Emulation.setDeviceMetricsOverride',{width:320,height:568,deviceScaleFactor:1,mobile:true})
    await evaluate('document.querySelector("#feed .message-images img").decode().then(()=>true)')
    assert(await evaluate(`(()=>{
      const img=document.querySelector('#feed .message-images img')
      return img.width===56&&img.height===56&&document.querySelector('.attachment-count').textContent==='1 attachment'&&
        document.documentElement.scrollWidth===320
    })()`))
    await capture('message-image-'+provider)
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('testLink.onmessage({data:JSON.stringify(window.sessionFixture)});delete window.imageReceipt;delete window.publishImage')
    console.log('PASS '+provider+' attachment payload, rejection recovery and confirmation thumbnails')
  }
}

// The socket fixture captures every mutation without forwarding it to a provider.
async function testComposerControls({send,evaluate,capture}){
  assert(await evaluate('testLink.fixture'))
  const action=selector=>evaluate('document.querySelector('+JSON.stringify(selector)+').click()')
  const settings=()=>evaluate('testLink.reply.Configure.settings')
  assert.equal(await evaluate('document.querySelector("#context").ariaValueNow'),'32')
  assert.equal(await evaluate('document.querySelector("#currentModel").textContent'),'GPT-5.4 · High')
  await action('#currentModel')
  assert(await evaluate('document.querySelector("#modelCard").matches(":popover-open")'))
  assert(await evaluate('document.querySelector("#speed button:last-child").disabled'))
  await evaluate('Promise.all(document.getElementById("modelCard").getAnimations().map(a=>a.finished)).then(()=>true)')
  await capture('web-model-settings')
  await action('#speed button:nth-child(2)')
  assert.equal((await settings()).speed,'fast')
  await evaluate('document.querySelector("#effort").value="0";document.querySelector("#effort").dispatchEvent(new Event("change"))')
  assert.equal((await settings()).effort,'low')
  await action('#resetModel')
  assert.equal((await settings()).reset,true)
  await action('#model-picker')
  const key=(key,code)=>send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,windowsVirtualKeyCode:code})
  const options='#model-picker-options [role=option]'
  await evaluate('Promise.all(document.getElementById("modelBrowser").getAnimations().map(a=>a.finished)).then(()=>true)')
  assert.equal(await evaluate('document.activeElement.id'),'modelSearch')
  assert.deepEqual(await evaluate('Array.from(document.querySelectorAll("#modelProviders button"),b=>b.dataset.provider)'),['favorites','codex'])
  await capture('web-model-browser')
  await action(options+':last-child button')
  assert.equal((await settings()).reset,true)
  await key('Escape',27)
  assert.equal(await evaluate('document.activeElement.id'),'model-picker')
  await action('#model-picker')
  assert.equal(await evaluate('document.querySelector("#modelProviders [aria-pressed=true]").dataset.provider'),'favorites')
  await action(options+' button')
  assert(await evaluate('document.getElementById("model-picker-options").textContent.includes("No favorite")'))
  await action('#modelProviders [data-provider=codex]')
  await action('#refreshModels')
  assert.equal(await evaluate('testLink.reply'),'RefreshModels')
  await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Error:"Offline"}})})')
  assert(await evaluate('document.getElementById("model-picker-options").innerText.includes("Retry")'))
  assert.equal(await evaluate('document.querySelectorAll("#model-picker-options [role=option]").length'),2)
  await action('#model-picker-options > button:last-child')
  await evaluate(`(()=>{
    testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})
    const m=structuredClone(sessionFixture)
    m.response.State.conversation.catalog.models.push({model:'old-gpt-id',displayName:'Old example',isLegacy:true})
    m.response.State.conversation.revision++
    testLink.onmessage({data:JSON.stringify(m)})
  })()`)
  assert.equal(await evaluate('document.querySelectorAll("#model-picker-options [role=option]").length'),2)
  await action('#model-picker-options .legacy')
  assert.equal(await evaluate('document.querySelectorAll("#model-picker-options [role=option]").length'),3)
  const search=text=>evaluate('(()=>{const q=document.getElementById("modelSearch");q.focus();q.value='+JSON.stringify(text)+';q.dispatchEvent(new Event("input"))})()')
  await search('old-gpt')
  assert(await evaluate('document.querySelector("#model-picker-options [role=option]").textContent.includes("Old example")'))
  await search('alternate')
  await key('ArrowDown',40)
  await key('Enter',13)
  assert.equal(await evaluate('testLink.reply.Configure.model'),'alternate')
  assert(await evaluate('document.querySelector("#modelCard").matches(":popover-open")'))
  await action('#access')
  await action('#accessMenu button:first-child')
  assert.equal((await settings()).access,'read-only')
  await action('#addContext')
  await action('#addSkill')
  assert.equal(await evaluate('document.querySelector("#draft").value'),'$')
  await evaluate('document.querySelector("#draft").value="";document.querySelector("#draft").dispatchEvent(new Event("input"))')
  console.log('PASS browser composer fixture for model, effort, speed, access and context')
}

async function testSessionStates({send,evaluate,capture}){
  const resize=(width,height)=>send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
  const tick=()=>evaluate('document.fonts.ready.then(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true)))))')
  for(const provider of ['codex','claude']){
    const claude=provider==='claude'
    await evaluate(`(()=>{
      const m=structuredClone(window.sessionFixture)
      const state=m.response.State
      const c=state.conversation
      const provider='${provider}'
      state.session_cards[state.selected].agent=provider==='claude'?'Claude':'Codex'
      Object.assign(c,{provider,revision:${claude?8:7},status:'Idle',items:[],periods:[],
        catalog:{model:'test',models:[{model:'test',displayName:'Example',supportsFastMode:true}],
          effort:'high',reported_speed:provider==='claude'?'cooldown':'Fast',sandbox:'workspaceWrite',
          approval:'untrusted',permission_modes:['plan','default','bypassPermissions'],
          resolved_access:provider==='claude'?'default':null}})
      window.refreshSession=(status,settings={})=>{
        c.status=status
        c.error=status==='Disconnected'?'The provider disconnected before acknowledging this message. Your draft is still here.':null
        Object.assign(c.catalog,settings)
        testLink.onmessage({data:JSON.stringify(m)})
      }
      refreshSession('Idle')
    })()`)
    assert.equal(await evaluate('document.querySelector("#sessionIntro span").innerText'),'Grove · drafts')
    assert(await evaluate('!document.querySelector(".campfire")&&!document.getElementById("campfire").offsetWidth'),
      provider+' empty session excludes Home scenery')
    for(const speed of [null,'standard','fast',...(claude?[]:['ultrafast']),null]){
      await evaluate("refreshSession('Idle',{speed:"+JSON.stringify(speed)+"})")
      assert.deepEqual(await evaluate(`[
        document.querySelector('#currentModel').textContent,
        !!document.querySelector('#currentModel .lightning'),
        !!document.querySelector('#fastIndicator .lightning')
      ]`),['Example · High',speed==='fast',speed==='fast'],provider+' '+speed)
      if(speed==='fast'){
        for(const width of [320,1440]){
          await resize(width,738)
          await tick()
          assert(await evaluate(`(()=>{
            const bolt=document.querySelector('#currentModel .lightning').getBoundingClientRect()
            const chip=document.querySelector('#currentModel').getBoundingClientRect()
            return bolt.width>0&&bolt.left>=chip.left&&bolt.right<=chip.right
          })()`))
          await capture('fast-'+provider+'-'+width)
        }
      }
    }
    assert.equal(await evaluate('document.querySelectorAll("#speed [aria-pressed=true]").length'),0)
    assert.equal(await evaluate('document.querySelector("#access").textContent'),claude?'Ask for permission':'Workspace access · ask for untrusted commands')
    for(const [width,height] of [[320,568],[667,320],[390,340],[820,600],[1440,738]]){
      await resize(width,height)
      await tick()
      const bounds=await evaluate(`(()=>{
        const rect=id=>document.getElementById(id).getBoundingClientRect()
        return [document.documentElement.scrollWidth,rect('sessionIntro').height,
          rect('draft').top,rect('send').right,rect('send').bottom,rect('composer').bottom]
      })()`)
      const [size,intro,top,right,bottom,footer]=bounds
      assert(size===width&&intro>0&&top>=0&&right<=width&&bottom<=height&&footer<=height,provider+' '+width+' '+bounds)
      await capture('empty-'+provider+'-'+width)
      await evaluate("refreshSession('Working')")
      assert.equal(await evaluate('document.querySelector("#sessionIntro").offsetHeight'),0)
      assert.equal(await evaluate('document.querySelector("#composer").getBoundingClientRect().bottom'),footer)
      await evaluate("refreshSession('Disconnected')")
      await tick()
      assert(await evaluate(`(()=>{
        const alert=document.querySelector('.provider-alert'),button=alert.querySelector('button')
        const text=document.createRange()
        text.selectNodeContents(button.lastChild)
        return button.textContent==='Reconnect'&&text.getClientRects().length===1&&
          alert.scrollWidth<=alert.clientWidth+1&&button.getBoundingClientRect().right<=alert.getBoundingClientRect().right
      })()`),provider+' disconnected at '+width)
      if(width===320||width===1440)await capture('disconnected-'+provider+'-'+width)
      await evaluate("refreshSession('Idle')")
    }
    await evaluate(`document.querySelector('#access').click()`)
    assert(await evaluate('document.querySelector("#accessMenu").matches(":popover-open")'))
    await evaluate(`refreshSession('Idle',{yolo_access:true,access:'${claude?'bypassPermissions':'full-access'}'})`)
    assert(await evaluate(`document.querySelector('#access').matches('[hidden]:disabled') &&
      !document.querySelector('#accessMenu').matches(':popover-open') && document.querySelector('#yoloAccess').offsetWidth>0`))
    await resize(320,568)
    await tick()
    await evaluate('Promise.allSettled(document.querySelector("#accessMenu").getAnimations().map(a=>a.finished)).then(()=>true)')
    assert(await evaluate(`(()=>{
      const button=document.querySelector('#send')
      const r=button.getBoundingClientRect()
      return button.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))
    })()`))
    await capture('fixed-access-'+provider)
    await evaluate("refreshSession('Idle',{yolo_access:false})")
    const accessLabel=claude?'Bypass permissions':'Full access'
    assert.equal(await evaluate('document.querySelector("#access").getAttribute("aria-label")'),'Choose access level, '+accessLabel)
    assert(await evaluate('document.querySelector("#access:not([disabled]) .icon").getBoundingClientRect().width>0'))
    await resize(1360,860)
    await tick()
    assert.equal(await evaluate('document.querySelector("#access").innerText'),accessLabel)
  }
  await evaluate('testLink.onmessage({data:JSON.stringify(window.sessionFixture)});delete window.refreshSession')
  console.log('PASS Codex and Claude empty sessions, inherited speed and locked access')
}

async function testInterrupt({evaluate,send,capture}){
  const escape=(autoRepeat=false)=>send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27,autoRepeat})
  const hint=()=>evaluate('document.querySelector("#stopHint").textContent')
  const armed='Press Esc again to stop the agent'
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const m=structuredClone(window.sessionFixture)
      const state=m.response.State,c=state.conversation
      c.provider='${provider}'
      window.turn=(id,request=false)=>{
        state.turn=id
        c.status=id?'Working':'Idle'
        c.approval=request?{id:7}:null
        testLink.onmessage({data:JSON.stringify(m)})
      }
      turn('first')
      const d=document.querySelector('#draft')
      d.value='Preserve this'
      d.focus()
      d.setSelectionRange(0,3)
    })()`)
    await escape()
    assert.equal(await hint(),'','selection takes priority')
    await evaluate('document.querySelector("#draft").setSelectionRange(0,0)')
    await escape(true)
    assert.equal(await hint(),'','held Escape cannot arm')
    await escape()
    assert.equal(await hint(),armed)
    await escape(true)
    assert.equal(await hint(),armed,'held Escape cannot confirm')
    await evaluate('document.querySelector("#draft").dispatchEvent(new Event("input",{bubbles:true}))')
    assert.equal(await hint(),'')
    await escape()
    await evaluate('turn("second")')
    assert.equal(await hint(),'','turn change disarms')
    await evaluate('turn("second",true)')
    await escape()
    assert.equal(await hint(),'','approval takes priority')
    await evaluate('turn("second")')
    await escape()
    if(provider==='codex'){
      await evaluate('new Promise(resolve=>setTimeout(resolve,3100))')
      assert.equal(await hint(),'','stop confirmation expires')
      await escape()
    }
    assert.equal(await hint(),armed)
    await capture('stop-confirm-'+provider)
    await escape()
    assert.equal(await evaluate('testLink.reply'),'Stop')
    const seq=await evaluate('testLink.seq')
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})});turn("second")')
    assert.equal(await hint(),'Stopping agent…')
    await escape()
    await escape()
    assert.equal(await evaluate('testLink.seq'),seq,'one Stop per turn')
    await evaluate('turn(null)')
    assert.equal(await hint(),'')
    await escape()
    assert.equal(await hint(),'','idle session ignores Escape')
    assert.equal(await evaluate('document.querySelector("#draft").value'),'Preserve this')
    await evaluate('document.querySelector("#draft").value="";testLink.onmessage({data:JSON.stringify(window.sessionFixture)})')
  }
  console.log('PASS Codex and Claude interruption confirmation, expiry, selection, repeats, approval, turn guards and draft preservation')
}

async function testDraftMarkdown({send,evaluate,capture},field,provider){
  const original=await evaluate(`document.querySelector('${field}').value`)
  const source='## Heading 2\n- **é🦀** and *italic* with `code` and [link](https://example.com)\n1. Ordered'
  const edit=(text,offset=text.length)=>evaluate(`(()=>{
    const input=document.querySelector('${field}')
    input.focus()
    input.value=${JSON.stringify(text)}
    input.setSelectionRange(${offset},${offset})
    input.dispatchEvent(new Event('input',{bubbles:true}))
    input.scrollTop=0
  })()`)
  const layer=field+' ~ .draft-ink'
  const read=selector=>evaluate('document.querySelector('+JSON.stringify(layer)+')'+selector)
  const value=()=>evaluate(`document.querySelector('${field}').value`)
  const frame=()=>evaluate('document.fonts.ready.then(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true)))))')
  await edit(source)
  await frame()
  assert.equal(await value(),source)
  assert.equal(await read('.textContent'),'Heading 2\n• é🦀 and italic with code and link\n1. Ordered')
  assert(await read('.querySelector(".h2").offsetHeight>0'))
  assert.equal(await read('.querySelectorAll("a,img").length'),0)
  await capture('markdown-'+field.slice(1)+'-'+provider)
  const drag=await evaluate(`(()=>{
    const r=document.querySelector('${layer} .emphasis').getBoundingClientRect()
    return {x:r.x+1,end:r.right-1,y:r.y+r.height/2}
  })()`)
  await send('Input.dispatchMouseEvent',{type:'mousePressed',x:drag.x,y:drag.y,button:'left',buttons:1,clickCount:1})
  await send('Input.dispatchMouseEvent',{type:'mouseMoved',x:drag.end,y:drag.y,button:'left',buttons:1})
  await frame()
  await send('Input.dispatchMouseEvent',{type:'mouseReleased',x:drag.end,y:drag.y,button:'left',clickCount:1})
  await frame()
  assert.equal(await evaluate(`(()=>{const d=document.querySelector('${field}');return d.value.slice(d.selectionStart,d.selectionEnd)})()`),'italic','selecting rendered emphasis')
  await edit(source)
  await frame()
  for(const [style,offset] of [['.h2',3],['.strong',source.indexOf('é')]]){
    const point=await evaluate(`(()=>{
      const r=document.querySelector('${layer} ${style}').getBoundingClientRect()
      return {x:r.x+1,y:r.y+r.height/2}
    })()`)
    for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,...point,button:'left',clickCount:1})
    await frame()
    assert.equal(await evaluate(`document.querySelector('${field}').selectionStart`),offset,'source offset for '+style)
  }
  await send('Input.insertText',{text:'漢'})
  assert.equal(await value(),source.replace('é','漢é'))
  await evaluate(`document.querySelector('${field}').select()`)
  await frame()
  assert(await read('.hidden'),'native selection owns literal source')
  await edit(source)
  await send('Input.imeSetComposition',{text:'日本',selectionStart:2,selectionEnd:2})
  assert(await read('.hidden'),'IME must own marked text')
  await send('Input.insertText',{text:'日本語'})
  await frame()
  assert.equal(await value(),source+'日本語')
  assert.equal(await read('.hidden'),false)
  await edit('**unfinished')
  assert(await read('.hidden'))
  await edit('🦀 **bold *é*** and ~~gone~~')
  assert.equal(await read('.querySelector(".strong.emphasis").textContent'),'é')
  assert.equal(await read('.querySelector(".strike").textContent'),'gone')
  await send('Emulation.setDeviceMetricsOverride',{width:320,height:568,deviceScaleFactor:1,mobile:true})
  await edit(source+'\n```sh\n'+('x'.repeat(128))+'\n```',3)
  await frame()
  assert(await read('.scrollWidth<=document.querySelector("'+layer+'").clientWidth'))
  assert.equal(await evaluate('document.documentElement.scrollWidth'),320)
  await capture('markdown-mobile-'+field.slice(1)+'-'+provider)
  await send('Emulation.setTouchEmulationEnabled',{enabled:true})
  const point=await evaluate(`(()=>{
    const r=document.querySelector('${layer} .strong').getBoundingClientRect()
    return {x:r.x+1,y:r.y+r.height/2}
  })()`)
  await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]})
  await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
  await evaluate('new Promise(r=>setTimeout(r,220))')
  await send('Emulation.setTouchEmulationEnabled',{enabled:false})
  assert.equal(await evaluate(`document.querySelector('${field}').selectionStart`),source.indexOf('é'),'touch offset after hidden markers')
  const code='`'+'i'.repeat(224)+'`'
  await edit(code)
  await frame()
  const visible=await evaluate(`(()=>{
    const layer=document.querySelector('${layer}')
    const cursor=layer.querySelector('.draft-caret').getBoundingClientRect()
    const r=layer.getBoundingClientRect()
    return [cursor.top>=r.top-1&&cursor.bottom<=r.bottom+1,layer.scrollHeight,layer.clientHeight,layer.scrollTop]
  })()`)
  assert(visible[0],'caret clipped at end of code '+visible)
  await capture('markdown-end-'+field.slice(1)+'-'+provider)
  const center=await evaluate(`(()=>{
    const r=document.querySelector('${field}').getBoundingClientRect()
    return {x:r.x+r.width/2,y:r.y+r.height/2}
  })()`)
  for(const deltaY of [-500,500]){
    await send('Input.dispatchMouseEvent',{type:'mouseWheel',...center,deltaX:0,deltaY})
    await evaluate('new Promise(r=>setTimeout(r,100))')
    const scroll=await read('.scrollTop')
    assert.equal(scroll,deltaY>0?visible[1]-visible[2]:0,'long inline code scrolls in both directions')
  }
  await send('Emulation.setTouchEmulationEnabled',{enabled:true})
  await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[{x:center.x,y:center.y-28}]})
  for(const dy of [-8,10,28])await send('Input.dispatchTouchEvent',{type:'touchMove',touchPoints:[{x:center.x,y:center.y+dy}]})
  await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
  await frame()
  assert(await read('.scrollTop')<visible[1]-visible[2],'touch scroll toward the beginning of long code')
  await send('Emulation.setTouchEmulationEnabled',{enabled:false})
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  await edit(source)
  if(field==='#draft'){
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',text:'\r',windowsVirtualKeyCode:13})
    assert.equal(await evaluate('testLink.reply.Prompt'),source,'literal Markdown reaches the prompt request')
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Error:"Unsent draft on host"}})})')
    assert.equal(await value(),source,'rejected prompt retains literal source')
    assert.match(await evaluate('document.querySelector("#notice").textContent'),/Open this session on the host/)
    await evaluate('document.querySelector("#notice").textContent=""')
  }
  await edit(original)
  console.log('PASS '+provider+' '+field+' Markdown, click mapping, Unicode, IME and mobile wrapping')
}

// Match the native transcript_selection_copies_rich_text_and_markdown fixture.
// Isolate clipboard writes from the desktop while exercising the DOM copy event.
async function testRichResponses({send,evaluate,capture}){
  const quote='> - [a link](https://example.com) and `make`'
  const code='printf "é🦀"\n'+('x'.repeat(100))
  const text=[quote,'','Outside the selection','',
    '4. **Build *locally*** and ~~check~~','   - Nested step','',
    '     ```sh',...code.split('\n').map(s=>'     '+s),'     ```','',
    'Follow-up prose','',
    '| Language | Example | State | Author | Details | Source | Size | Date | Status | Version |',
    '| --- | :---: | --- | --- | --- | --- | --- | --- | --- | ---: |',
    '| Rust | a\\|b | ok | title | notes | lib | 42 | today | Ready | 1 |','',
    '#### Final notes','[ignored](javascript:alert(1)) <img src="missing">'].join('\n')
  const frame=()=>evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const m=structuredClone(window.sessionFixture)
      const c=m.response.State.conversation
      Object.assign(c,{provider:'${provider}',revision:${provider==='codex'?71:72},periods:[],
        items:[{type:'agentMessage',id:'formatted-answer',text:${JSON.stringify(text)}}]})
      testLink.onmessage({data:JSON.stringify(m)})
      window.savedClipboard=navigator.clipboard.writeText
      navigator.clipboard.writeText=async text=>{window.copiedResponse=text}
      document.querySelector('#draft').blur()
      document.querySelector('#content').scrollTop=0
    })()`)
    await frame()
    assert.equal(await evaluate('document.querySelector("#feed ol[start] strong em")?.textContent'),'locally')
    assert.equal(await evaluate('document.querySelector("#feed del").textContent'),'check')
    assert.equal(await evaluate('document.querySelector("#feed ol ul pre").textContent'),code)
    assert.equal(await evaluate('document.querySelector("#feed ol+p").textContent'),'Follow-up prose')
    assert.equal(await evaluate('document.querySelector("#feed td:nth-child(2)").textContent'),'a|b')
    assert.equal(await evaluate('document.querySelectorAll("#feed a,#feed img").length'),1)
    await evaluate('document.querySelector("#feed .code-block button").click()')
    assert.equal(await evaluate('window.copiedResponse'),code)
    for(const [width,height] of [[1360,860],[320,568],[667,320]]){
      await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
      await evaluate('document.querySelector("#content").scrollTop=0')
      await frame()
      const result=await evaluate(`(()=>{
        const body=document.querySelector('#feed .prose')
        const entry=body.querySelector('blockquote li')
        const first=entry.querySelector('a').firstChild,last=entry.querySelector('code').firstChild
        getSelection().setBaseAndExtent(first,0,last,last.length)
        const transfer=new DataTransfer()
        entry.dispatchEvent(new ClipboardEvent('copy',{bubbles:true,cancelable:true,clipboardData:transfer}))
        const table=body.querySelector('.table-wrap')
        table.scrollLeft=table.scrollWidth
        const heading=document.createRange()
        heading.selectNodeContents(table.querySelector('th:last-child'))
        return [transfer.getData('text/plain'),transfer.getData('text/html'),body.scrollWidth<=body.clientWidth+1,
          table.querySelector('td:last-child').getBoundingClientRect().right<=table.getBoundingClientRect().right+1,
          heading.getClientRects().length]
      })()`)
      assert.equal(result[0],'a link and make')
      assert.match(result[1],/<blockquote><ul><li>.*<a href="https:\/\/example.com">a link<\/a> and <code>make<\/code>/)
      assert(!result[1].includes('Outside'))
      assert.deepEqual(result.slice(2),[true,true,1],'table overflow or broken Version heading at '+width)
      await frame()
      await evaluate('document.querySelector("#feed").dispatchEvent(new PointerEvent("pointerup"))')
      await frame()
      assert(await evaluate(`(()=>{
        const r=document.querySelector('.selection-tools:popover-open').getBoundingClientRect()
        const pane=document.querySelector('#content').getBoundingClientRect()
        return r.left>=pane.left&&r.right<=pane.right+1&&r.top>=pane.top&&r.bottom<=pane.bottom+1
      })()`),'selection actions fit the transcript')
      await capture('rich-response-'+width+'-'+provider)
      await evaluate('document.querySelector(".selection-tools .copySelection").click()')
      assert.equal(await evaluate('window.copiedResponse'),quote)
      await evaluate('window.copiedResponse=""')
      await send('Input.dispatchKeyEvent',{type:'keyDown',key:'C',code:'KeyC',modifiers:10,windowsVirtualKeyCode:67})
      assert.equal(await evaluate('window.copiedResponse'),quote)
      await evaluate('getSelection().removeAllRanges()')
      await frame()
    }
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('navigator.clipboard.writeText=window.savedClipboard;testLink.onmessage({data:JSON.stringify(window.sessionFixture)})')
    console.log('PASS '+provider+' nested Markdown, literal code, rich selection, shortcut and mobile tables')
  }
}

async function testNewline({send,evaluate},field){
  const enter=async()=>{
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',text:'\r',modifiers:8,windowsVirtualKeyCode:13})
    await send('Input.dispatchKeyEvent',{type:'keyUp',key:'Enter',code:'Enter',modifiers:8,windowsVirtualKeyCode:13})
  }
  const value=()=>evaluate('document.querySelector("'+field+'").value')
  const start=await value()
  const set=(text,a=text.length,b=a)=>evaluate(`(()=>{
    const input=document.querySelector('${field}')
    input.focus()
    input.value=${JSON.stringify(text)}
    input.setSelectionRange(${a},${b})
    input.dispatchEvent(new Event('input',{bubbles:true}))
  })()`)
  const sample='> 9. [x] é🦀'
  await set(sample)
  await enter()
  assert.equal(await value(),sample+'\n> 10. [ ] ')
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'z',code:'KeyZ',modifiers:2,windowsVirtualKeyCode:90,commands:['Undo']})
  assert.equal(await value(),sample)
  for(const [source,expected,a,b] of [
    ['> - [ ] ','> '],['- parent\n    - child','- parent\n    - child\n    - '],
    ['~~~\n  - literal','~~~\n  - literal\n  '],['## Title','## Title\n'],
    ['- é🦀 tail','- é🦀\n-  tail',5],['- é🦀 tail','- \n tail',2,5]
  ]){
    await set(source,a,b)
    await enter()
    assert.equal(await value(),expected,field+' continuation of '+source)
  }
  await set(start)
}

async function testQueue({send,evaluate,capture}){
  const key=key=>send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,windowsVirtualKeyCode:{ArrowUp:38,Escape:27,Enter:13}[key]})
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const m=structuredClone(window.sessionFixture)
      const c=m.response.State.conversation
      c.provider='${provider}'
      c.queue={revision:10,editable:[41,42],attached:[41],can_steer:false,resume:true}
      c.queued=[[41,'A'.repeat(240)],[42,'Second\\nline']]
      window.publishQueue=(options={},value)=>{
        Object.assign(c.queue,options)
        if(value)c.queued[1][1]=value
        testLink.onmessage({data:JSON.stringify(m)})
      }
      publishQueue()
      const d=document.querySelector('#draft')
      d.value=''
      d.focus()
    })()`)
    await testNewline({send,evaluate},'#draft')
    await testDraftMarkdown({send,evaluate,capture},'#draft',provider)
    assert(await evaluate('document.querySelector(".queued .steer").parentElement.disabled'))
    await evaluate('document.querySelector("#queueTray [aria-expanded]").click()')
    assert.equal(await evaluate('document.querySelectorAll(".queued").length'),0)
    await evaluate('document.querySelector("#draft").focus()')
    await key('ArrowUp')
    assert.equal(await evaluate('document.querySelector(".queued.selected span").textContent'),'Second…')
    await key('Enter')
    assert.equal(await evaluate('document.activeElement.id'),'queueEditor')
    await testNewline({send,evaluate},'#queueEditor')
    await testDraftMarkdown({send,evaluate,capture},'#queueEditor',provider)
    await key('Escape')
    assert.equal(await evaluate('document.activeElement.id'),'draft')
    await evaluate(`(()=>{
      const d=document.querySelector('#draft')
      d.value='Unsent draft'
      d.setSelectionRange(3,6)
      document.querySelector('.queued button').click()
      document.querySelector('#queueEditor').value='My edit'
      publishQueue({revision:11})
    })()`)
    assert(await evaluate('document.querySelector("#saveQueue").disabled && document.querySelector("#queueEditor").value==="My edit" && !document.querySelector("#queueWarning").hidden'))
    await capture('web-queue-stale-'+provider)
    await key('Escape')
    assert.deepEqual(await evaluate('(()=>{const d=document.querySelector("#draft");return [d.value,d.selectionStart,d.selectionEnd]})()'),['Unsent draft',3,6])
    await send('Emulation.setDeviceMetricsOverride',{width:320,height:568,deviceScaleFactor:1,mobile:true})
    await evaluate(`publishQueue({can_steer:true,resume:false});document.querySelector('.queued:last-child button').click()`)
    assert(await evaluate('document.querySelector("#queueEditor").value==="Second\\nline" && document.querySelector("#saveQueue").getBoundingClientRect().right<=320 && document.documentElement.scrollWidth===320'))
    await capture('mobile-queue-edit-'+provider)
    const updated='## Updated\n**Do not strip** `x` 🦀'
    await evaluate(`document.querySelector("#queueEditor").value=${JSON.stringify(updated)};document.querySelector("#queueEditor").dispatchEvent(new Event("input"))`)
    await key('Enter')
    assert.deepEqual(await evaluate('testLink.reply.Queue'),[11,{Edit:[42,updated]}])
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})')
    assert(await evaluate('document.querySelector("#queueEditor").readOnly'))
    await evaluate(`publishQueue({revision:12},${JSON.stringify(updated)})`)
    assert(await evaluate('document.querySelector("#queueEditor").hidden && document.querySelector("#draft").value==="Unsent draft"'))
    await evaluate('publishQueue({uncertain:[42],editable:[41],resume:true})')
    assert(await evaluate('document.querySelector(".queue-head .arrow-up").parentElement.disabled && document.querySelector(".uncertain").innerText.includes("will not resend")'))
    await evaluate('document.querySelector(".uncertain").scrollIntoView({block:"nearest"})')
    await capture('mobile-queue-uncertain-'+provider)
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('document.querySelector("#draft").value="";testLink.onmessage({data:JSON.stringify(window.sessionFixture)})')
  }
  console.log('PASS Codex and Claude queue navigation, stale edits, confirmed save, draft restoration and uncertain delivery')
}

// Supply the same two projections the host sends. Include a prefix delta so
// the test covers the live history path and not just the bounded preview.
async function testTranscript({evaluate,capture,send,until}){
  const resize=async(width,height,mobile)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile})
    // A resize can arrive between frames. The desktop pane must never consume
    // the whole canvas, even before its ResizeObserver notification.
    assert(await evaluate('document.getElementById("sessionCanvas").clientWidth>0'),'visible conversation on resize')
    await until(`innerWidth===${width}&&document.getElementById("checkoutPanel").classList.contains("single")===${mobile}`)
  }
  for(const provider of ['codex','claude']){
    const result=await evaluate(`(async()=>{
      const link=testLink
      if(!link.fixture)throw Error('Fixture socket required')
      const $=selector=>document.querySelector(selector)
      const message=structuredClone(link.snapshot)
      const state=message.response.State
      state.terminal=false
      state.parity=true
      state.artifact_support=false
      const rows=[],periods=[]
      for(let i=0;i<7;i++){
        const start_item=rows.length
        rows.push({type:'userMessage',id:'u'+i,text:'Question '+i},
          {type:'agentMessage',id:'c'+i,phase:'commentary',text:'Checking '+i},
          {type:'commandExecution',id:'t'+i,command:'echo hello',exitCode:1,aggregatedOutput:'hello'},
          {type:'agentMessage',id:'a'+i,text:'**Answer** '+i})
        if(i===0)rows.splice(start_item+1,0,{type:'plan',plan:[{id:'draft',step:'Check drafts',status:'inProgress'}]})
        periods.push({start_item,end_item:rows.length,duration_ms:1000})
      }
      rows.push({type:'plan',plan:[{id:'draft',step:'Preserve draft',status:'in_progress',activeForm:'Preserving draft'}]})
      state.conversation={provider:'${provider}',status:'Working',epoch:14,queue:{editable:[42],revision:4},queued:[[42,'Keep my text']],periods:[],items:[],
        requests:{questions:[],approvals:[],forms:[]}}
      periods.at(-1).subagents=[{id:'child',name:'Regression tests',role:'Reviewer',task:'Check draft recovery',activity:"bash -lc 'cargo test session_switching'",status:'working'}]
      const frame=()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
      async function publish(revision,prefix){
        state.conversation.revision=revision
        link.onmessage({data:JSON.stringify(message)})
        if(!link.reply.History?.child_deltas)throw Error('Expected incremental child history')
        const delta={revision,prefix,rows:rows.slice(prefix),periods,activity:{children:{child:[[{type:'commandExecution',command:'echo hello',aggregatedOutput:'hello',exitCode:0},
          {type:'agentMessage',text:'**Draft preserved** at update '+revision}],true,false,false]},skills:[{name:'tree-report',enabled:true},{name:'tree-hidden',enabled:false}],editable:[['u6',false]],edited:0,attempts:0}}
        delta.activity.observed_ms={child:42000}
        if(revision===rev+3)delta.activity.refreshing=['child']
        const child=delta.activity.children.child
        if(revision===rev+9){
          child[1]=false
          child[0]=[{type:'agentMessage',id:'note',phase:'commentary',text:'Inspecting the saved retry path.'},
            {type:'commandExecution',id:'saved-tool',command:'cargo test retry',status:'inProgress',aggregatedOutput:'running tests before disconnect'},
            {type:'agentMessage',id:'saved-answer',phase:'final_answer',text:'The saved result remains available.'}]
        }else if(revision===rev+4){
          delta.activity.reused_items=['child']
          child[0]=[]
          child[2]=true
        }else if(revision>=rev+5){
          for(let i=0;i<revision-rev+35;i++)child[0].push({type:'agentMessage',text:'Child result '+i})
        }
        link.onmessage({data:JSON.stringify({version:1,sequence:link.seq,response:{History:[btoa(JSON.stringify(delta)),false]}})})
        await frame()
      }
      const rev='${provider}'==='codex'?20:30
      await publish(rev,0)
      // Inspect omits the recent items. The reader can open the title editor
      // before history finishes decoding. Wait for the first prompt to enable
      // regeneration, including when the editor is already open.
      $('#sessionTitle').click()
      if($('#titleEditor').hidden)throw Error('Could not edit the conversation title')
      for(let i=0;i<60&&$('#regenerateTitle').disabled;i++)await frame()
      if($('#regenerateTitle').disabled)throw Error('Missing paged title action')
      $('#cancelTitle').click()
      window.updateAgent=n=>publish(rev+n,rows.length)
      window.toolTurn=async(done=false)=>{
        const start=periods.at(-1).start_item
        rows.splice(start+1,rows.length,
          {type:'agentMessage',phase:'commentary',id:'progress',text:'Checking the available tools.'},
          {type:'commandExecution',id:'cmd1',command:'echo amber',exitCode:0,aggregatedOutput:'amber'},
          {type:'commandExecution',id:'cmd2',command:'echo maple',exitCode:0,aggregatedOutput:'maple'},
          {type:'mcpToolCall',server:'grove_activity',tool:'report_activity',id:'internal',arguments:{label:'Internal only'}},
          {type:'mcpToolCall',server:'Files',tool:'Read',id:'read',status:done?'completed':'inProgress',
            arguments:{path:'a'.repeat(250)},result:done?'maple':null})
        if(done)rows.push({type:'agentMessage',id:'answer',phase:'final_answer',text:'Finished checking tools.'})
        periods.at(-1).end_item=done?rows.length:null
        state.conversation.status=done?'Done':'Working'
        await publish(rev+(done?11:10),start+1)
      }
      window.groupAgents=async()=>{
        const agent=(id,status)=>({id,name:id,status,activity:'Checking workspace'})
        periods[0].subagents=[agent('child','working'),agent('Previous','completed'),agent('Earlier','working'),agent('Unconfirmed','unknown')]
        periods.at(-1).subagents=[periods.at(-1).subagents[0],...['One','Two','Three','Four'].map(id=>agent(id,'completed'))]
        await window.updateAgent(8)
      }
      const prefix='${provider}'==='claude'?'/':'$'
      const draftField=$('#draft')
      draftField.focus()
      draftField.value=prefix+'tree'
      draftField.dispatchEvent(new Event('input'))
      await frame()
      const suggestions=document.querySelectorAll('#references button')
      if(suggestions.length!==1)throw Error('Expected just the enabled skill')
      suggestions[0].click()
      if(draftField.value!==prefix+'tree-report ')throw Error('Wrong skill prefix')
      draftField.value=''
      draftField.dispatchEvent(new Event('input'))
      const visible=()=>document.querySelectorAll('#feed .user').length
      const counts=[visible()]
      const previous=navigator.clipboard.writeText
      let copied
      navigator.clipboard.writeText=async text=>{copied=text}
      $('.response [aria-label="Copy response"]').click()
      navigator.clipboard.writeText=previous
      $('.history-controls button').click()
      counts.push(visible())
      $('.history-controls button:last-child').click()
      counts.push(visible())
      // Both provider projections reuse one session and its disclosure choice.
      if(!$('.tasks').open)$('.tasks summary').click()
      if(!$('.task-phase')?.textContent.includes('Preserving draft'))throw Error('Missing active task detail')
      $('.task-row').click()
      if(visible()!==7)throw Error('Task did not reveal the earlier response')
      $('.history-controls button:last-child').click()
      $('.message-map button').click()
      counts.push(visible())
      $('.work summary').click()
      $('.work .activity summary').click()
      if(!$('.tasks').open||!$('#composer').classList.contains('browsing'))throw Error('Minimap should only compact the composer')
      rows.at(-1).plan[0].status='completed'
      await publish(rev+1,rows.length-1)
      const draft=$('#draft').value
      $('.queued button').click()
      const queued=$('#queueEditor').value
      $('#cancelQueue').click()
      const strong=$('.response>.message .prose strong')
      const selection=getSelection()
      selection.setBaseAndExtent(strong.firstChild,0,strong.firstChild,strong.textContent.length)
      await frame()
      $('#feed').dispatchEvent(new PointerEvent('pointerup'))
      await frame()
      $('.selection-tools .primary').click()
      $('.inlineReply .primary').click()
      const reference=$('.reference span').textContent
      $('.reference .removeReply').click()
      $('[aria-label="Edit message"]').click()
      const restoreDisabled=$('.edit-message button:last-child').disabled
      $('.edit-message button').click()
      await frame()
      return [queued,reference,counts,copied,$('.tasks').open,$('.tasks summary').textContent,$('.work').open,
        $('.activity details').open,!!$('.activity .failed'),restoreDisabled,$('#draft').value===draft,
        $('.message-map').getBoundingClientRect().right<=$('#feed').getBoundingClientRect().left]
    })()`)
    assert.deepEqual(result,['Keep my text','Answer',[5,7,5,7],'Checking 2\n\n**Answer** 2',true,'Tasks1 of 1',true,true,true,true,true,true])
    await capture('web-transcript-'+provider)
    const center=selector=>evaluate(`(()=>{
      const node=document.querySelector("${selector}")
      node.scrollIntoView({block:"nearest"})
      const r=node.getBoundingClientRect()
      return {x:r.x+r.width/2,y:r.y+r.height/2}
    })()`)
    await evaluate('document.querySelector(".history-controls button:last-child").click();document.querySelector(".task-row").focus()')
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',text:'\r',windowsVirtualKeyCode:13})
    assert.equal(await evaluate('document.querySelectorAll("#feed .user").length'),7)
    assert(await evaluate('document.querySelector(".tasks .task-meter span").style.width==="100%"'))
    const checkTasks=async()=>{
      await until('document.querySelector(".tasks[open] .task-row")?.getBoundingClientRect().width>0')
      const layout=await evaluate(`(()=>{
        const rect=selector=>document.querySelector(selector).getBoundingClientRect()
        return [rect('.tasks').left-rect('#sessionPage').left,
          rect('#sessionPage').right-rect('.tasks').right,
          rect('.tasks summary .chev-right').left-rect('.task-row [role=img]').left,
          rect('.tasks summary span').left-rect('.task-title').left,
          rect('.task-meter').width===0]
      })()`)
      assert.deepEqual(layout,[0,0,0,0,true])
    }
    const compact='document.querySelector("#composer").classList.contains("browsing") && document.querySelector(".tasks").open && document.querySelector("#draft").offsetHeight===24'
    assert(await evaluate(compact))
    assert.equal(await evaluate('Math.round(document.querySelector("#feed .work").getBoundingClientRect().top-document.querySelector("#content").getBoundingClientRect().top)'),0)
    await checkTasks()
    await capture('web-tasks-'+provider)
    const wheel=async deltaY=>{
      const point=await center('#content')
      await send('Input.dispatchMouseEvent',{type:'mouseWheel',...point,deltaX:0,deltaY})
      await evaluate('new Promise(resolve=>setTimeout(resolve,160))')
    }
    await evaluate('document.querySelector("#draft").value="Kept while reading\\nSecond line";document.querySelector("#draft").setSelectionRange(2,5)')
    await wheel(5000)
    // Passive listeners can see a wheel event a frame before its default
    // action updates the scroll offset. Reproduce that ordering explicitly.
    await evaluate(`(async()=>{
      const pane=document.querySelector('#content')
      const frame=()=>new Promise(resolve=>requestAnimationFrame(()=>resolve()))
      pane.dispatchEvent(new WheelEvent('wheel',{deltaY:-400}))
      await frame()
      await frame()
      pane.scrollTop-=400
      await frame()
      await frame()
    })()`)
    assert(await evaluate(compact),'delayed scroll compacts the composer')
    await wheel(5000)
    assert(await evaluate('document.querySelector(".tasks").open'),'downward gesture expands the composer')
    await wheel(-400)
    assert(await evaluate(compact),'upward wheel gesture compacts the composer')
    assert.equal(await evaluate('document.querySelector("#draftPreview").innerText'),'Kept while reading…')
    await wheel(5000)
    assert(await evaluate('document.querySelector(".tasks").open && document.querySelector("#draft").offsetHeight>=72'),'return to latest restores task preference')
    assert.deepEqual(await evaluate('(()=>{const d=document.querySelector("#draft");return [d.value,d.selectionStart,d.selectionEnd]})()'),['Kept while reading\nSecond line',2,5])
    await evaluate('document.querySelector("#draft").value="";document.querySelector(".tasks summary").click()')
    assert(await evaluate('!!document.querySelector(".agentGroup + .contextGroup")'))
    await evaluate('document.getElementById("draft").focus()')
    const row=await center('.agentRow')
    await send('Input.dispatchMouseEvent',{type:'mouseMoved',...row})
    await evaluate('window.updateAgent(2)')
    await evaluate('new Promise(resolve=>setTimeout(resolve,330))')
    assert(await evaluate('document.activeElement.id==="draft" && document.querySelector(".agentPeek:popover-open .prose strong")?.textContent==="Draft preserved"'))
    await send('Input.dispatchMouseEvent',{type:'mouseMoved',...await center('.agentPeek')})
    await evaluate('new Promise(resolve=>setTimeout(resolve,330))')
    await evaluate('window.updateAgent(3)')
    assert(await evaluate('document.querySelector(".agentPeek:popover-open")?.innerText.includes("update '+(provider==='codex'?23:33)+'")'))
    assert(await evaluate(`(()=>{
      const panel=document.querySelector('.agentPeek')
      return panel.querySelector('.agentIdentity small').textContent==='Reviewer'&&
        panel.querySelector('.agentCommand').textContent==="bash -lc 'cargo test session_switching'"&&
        document.querySelector('.agentRow small').textContent==='cargo test session_switching'&&
        panel.innerText.includes('Refreshing child activity')&&panel.innerText.includes('Observed 42s ago')
    })()`),'child role, original command, refresh state and age')
    await capture('web-agents-'+provider)
    assert(await evaluate(`(async()=>{
      for(let i=0;i<30;i++){
        const label=document.querySelector('.agentPeek>small:last-child').textContent
        if(parseInt(label.split(' ')[1])>42)return true
        await new Promise(resolve=>setTimeout(resolve,100))
      }
      return false
    })()`),'age advances without another delta')
    await evaluate('document.querySelector(".agentBody .activity summary").click();window.updateAgent(4)')
    assert(await evaluate('document.querySelector(".agentBody .activity details").open && document.querySelector(".agentPeek").textContent.includes("could not be refreshed") && document.querySelector(".agentBody strong").textContent==="Draft preserved"'))
    assert(await evaluate(`(()=>{
      const body=document.querySelector('.agentBody')
      body.querySelector('.work>summary').click()
      const expanded=body.querySelector('.work[open]>.activity details[open]')
      if(!expanded||body.querySelectorAll('.activity').length!==1)return false
      body.querySelector('.work>summary').click()
      return !!body.querySelector('.response>.activity details[open]')&&body.querySelectorAll('.activity').length===1
    })()`),'one child command remains open through work expansion and collapse')
    await evaluate('window.updateAgent(5)')
    const atEnd='(()=>{const b=document.querySelector(".agentBody");return b.scrollHeight>b.clientHeight && b.scrollHeight-b.clientHeight-b.scrollTop<3})()'
    assert(await evaluate(atEnd),'child preview follows new output')
    await evaluate('document.querySelector(".agentBody").scrollTop=0;new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))')
    await evaluate('window.updateAgent(6)')
    assert.equal(await evaluate('document.querySelector(".agentBody").scrollTop'),0)
    await evaluate('document.querySelector(".agentBody").scrollTop=99999;new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))')
    await evaluate('window.updateAgent(7)')
    assert(await evaluate(atEnd),'scrolling to bottom resumes following')
    const escape=()=>send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    await escape()
    assert(await evaluate('!document.querySelector(".agentPeek")'))
    await evaluate('document.querySelector(".agentRow").focus()')
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',text:'\r',windowsVirtualKeyCode:13})
    assert.equal(await evaluate('document.activeElement.className'), 'agentPeek')
    await escape()
    assert(await evaluate('document.activeElement.classList.contains("agentRow")'))
    await resize(320,568,true)
    await send('Emulation.setTouchEmulationEnabled',{enabled:true})
    await evaluate('document.querySelector(".history-controls button:last-child").click()')
    for(const selector of ['#toggleCheckout','.tasks summary','.task-row','#toggleCheckout','.agentRow']){
      await until(`document.querySelector("${selector}")?.getBoundingClientRect().width>0`)
      const point=await center(selector)
      await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]})
      await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
      await evaluate('new Promise(resolve=>setTimeout(resolve,100))')
      if(selector==='.task-row'){
        assert.equal(await evaluate('document.querySelectorAll("#feed .user").length'),7)
        assert(await evaluate(compact))
        await evaluate('new Promise(resolve=>setTimeout(resolve,200))')
        await capture('mobile-browsing-'+provider)
      }else if(selector==='.tasks summary'){
        await checkTasks()
        await capture('mobile-tasks-'+provider)
      }
    }
    assert(await evaluate('document.querySelector(".agentPeek:popover-open")?.getBoundingClientRect().right<=320 && document.documentElement.scrollWidth===320'))
    await evaluate('new Promise(resolve=>setTimeout(resolve,250))')
    assert(await evaluate(`(()=>{
      const peek=document.querySelector('.agentPeek')
      return peek.scrollWidth===peek.clientWidth&&peek.scrollHeight===peek.clientHeight&&
        peek.querySelector('.agentBody').clientHeight>=100&&peek.innerText.includes('messages and tool calls')
    })()`),'mobile agent preview keeps the child transcript and observation time visible')
    await capture('mobile-agents-'+provider)
    await evaluate('document.querySelector(".agentBody").scrollTop=0;document.querySelector(".agentBody .activity summary").click()')
    assert(await evaluate('document.querySelector(".agentBody .activity details").open && document.querySelector(".agentBody .terminal") && document.querySelector(".agentBody").scrollWidth<=document.querySelector(".agentBody").clientWidth'))
    await capture('mobile-agent-output-'+provider)
    await evaluate('window.updateAgent(9)')
    assert(await evaluate(`(()=>{
      const body=document.querySelector('.agentBody'),work=body.querySelector('.work')
      if(work?.open!==false||work.querySelector('summary').textContent!=='Worked'||body.querySelector('.running')||
        body.innerText.includes('Inspecting the saved retry path.')||!body.innerText.includes('The saved result remains available.'))return false
      work.querySelector('summary').click()
      work.querySelector('.activity summary').click()
      return work.innerText.includes('Inspecting the saved retry path.')&&work.innerText.includes('running tests before disconnect')&&
        !body.querySelector('.history-controls,.edit-message')&&body.scrollWidth<=body.clientWidth
    })()`),'restored child tools use a completed work disclosure')
    await capture('mobile-agent-saved-'+provider)
    await escape()
    await evaluate('document.querySelector("#paneBack").click()')
    await send('Emulation.setTouchEmulationEnabled',{enabled:false})
    await resize(1360,860,false)
    await evaluate('window.groupAgents()')
    const names=()=>evaluate('Array.from(document.querySelectorAll(".agentRow>.agentIcon+span"),node=>node.textContent)')
    const visible=['Regression tests','Earlier','Unconfirmed','One','Two']
    assert.deepEqual(await names(),visible)
    assert.equal(await evaluate('document.querySelector(".agentMore").textContent'),'Show 2 more')
    await evaluate('document.querySelector(".agentMore").click();document.querySelector(".agentPrevious").click()')
    assert.deepEqual(await names(),[...visible,'Three','Four','Previous'])
    await evaluate('window.updateAgent(9)')
    assert.deepEqual(await names(),[...visible,'Three','Four','Previous'])
    await evaluate('document.querySelector(".agentPrevious").scrollIntoView({block:"nearest"})')
    await capture('web-agent-groups-'+provider)
    await evaluate('document.querySelector(".agentRow:last-child").click();document.querySelector(".agentMore").click();document.querySelector(".agentPrevious").click()')
    assert.deepEqual(await names(),visible)
    assert(await evaluate('!document.querySelector(".agentPeek")'))
    await evaluate('window.toolTurn()')
    const last='#feed .response:last-child'
    assert(await evaluate(`(()=>{
      const response=document.querySelector('${last}')
      return response.innerText.includes('Checking the available tools.')&&response.innerText.includes('Reading…')&&
        !response.innerText.includes('echo amber')&&!response.textContent.includes('report_activity')&&
        !!response.querySelector('.tool-heading.running .file')
    })()`),'active work exposes the latest operation and hides internal reports')
    await resize(320,568,true)
    await evaluate(`document.querySelector('${last}>.activity summary').click();document.querySelector('${last}>.activity').scrollIntoView({block:'end'})`)
    assert(await evaluate('document.documentElement.scrollWidth===320 && document.getElementById("content").scrollWidth<=320'))
    await capture('mobile-active-tools-'+provider)
    assert(await evaluate(`(()=>{
      const selector='${last}'
      document.querySelector(selector+'>.work>summary').click()
      const response=document.querySelector(selector),work=response.querySelector('.work[open]')
      if(!work||!work.innerText.includes('Checking the available tools.')||
        !work.innerText.includes('echo amber')||!work.querySelector(':scope>.toolGroup + .activity:last-child details[open]')||
        work.querySelectorAll('.activity').length!==3||response.querySelector(':scope>.activity'))return false
      work.querySelector('summary').scrollIntoView({block:'start'})
      return document.activeElement===work.firstChild&&response.clientWidth>0&&response.scrollWidth<=response.clientWidth
    })()`),'expanded live work keeps commentary and the latest tool in source order')
    await capture('mobile-expanded-live-'+provider)
    await evaluate(`document.querySelector('${last}>.work>summary').click()`)
    assert(await evaluate(`!!document.querySelector('${last}>.activity details[open]')`),'latest tool disclosure survives collapse')
    await evaluate('window.toolTurn(true)')
    await evaluate(`document.querySelector('${last}>.work>summary').click()`)
    assert(await evaluate(`(()=>{
      const response=document.querySelector('${last}')
      return response.querySelector('.toolGroup>summary')?.textContent==='Ran commands'&&
        response.innerText.includes('Tool · Files / Read')&&response.innerText.includes('Finished checking tools.')&&
        !response.querySelector('.tool-heading.running')&&response.querySelector('.work>.activity:last-child details').open
    })()`),'completed work keeps the open disclosure and groups commands')
    await evaluate(`document.querySelector('${last} .toolGroup>summary').click();document.querySelector('${last} .toolGroup').scrollIntoView({block:'start'})`)
    assert(await evaluate(`!document.querySelector('${last} .toolGroup').open&&document.documentElement.scrollWidth===320`))
    await capture('mobile-completed-tools-'+provider)
    // The two provider fixtures share the same subscription and item IDs.
    // Close this turn before reusing its IDs for the next provider.
    await evaluate(`document.querySelector('${last}>.work>summary').click()`)
    await resize(1360,860,false)
    console.log('PASS '+provider+' active tool summary, grouped commands and completed output')
    console.log('PASS '+provider+' child grouping, hover, history reuse, scroll following, keyboard, touch and Context ordering')
    await evaluate(`(()=>{
      document.querySelector('.tasks summary')?.click()
      document.querySelector('.history-controls button:last-child')?.click()
    })()`)
  }
  console.log('PASS Codex and Claude browser fixtures for transcript paging, copy, activities, tasks, selection replies, queued text and edit cancellation')
}

// The caller reloads immediately after the isolated provider switch.
export async function testHomeModels({evaluate,capture}){
  await evaluate(`(()=>{
    const m=structuredClone(testLink.snapshot)
    testLink.fixture=true
    m.response.State.agents=['Codex','Claude']
    testLink.onmessage({data:JSON.stringify(m)})
    document.getElementById('currentModel').click()
    document.getElementById('model-picker').click()
  })()`)
  const before=await evaluate('document.getElementById("provider").value')
  const other=before==='Codex'?'Claude':'Codex'
  await evaluate('document.querySelector("#modelProviders [data-provider='+other.toLowerCase()+']").click()')
  await evaluate('document.getElementById("refreshModels").click()')
  assert.equal(await evaluate('testLink.reply.Catalog.agent'),other)
  await evaluate(`testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Catalog:{
    models:[{model:'new-model',displayName:'Example'}]}}})})`)
  assert.equal(await evaluate('document.getElementById("provider").value'),before)
  await evaluate('Promise.all(document.getElementById("modelBrowser").getAnimations().map(a=>a.finished)).then(()=>true)')
  await capture('mobile-other-provider')
  await evaluate('document.querySelector("#model-picker-options [role=option]").click()')
  assert.equal(await evaluate('document.getElementById("provider").value'),other)
  assert.equal(await evaluate('document.getElementById("draft").value'),'retained text')
  assert(await evaluate('document.getElementById("currentModel").textContent.includes("Example")'))
  console.log('PASS browsing and choosing another provider with retained mobile draft')
}

async function testSessionCards({send,evaluate,capture}){
  const id=await evaluate('sessionFixture.response.State.selected')
  const publish=(status,allow=true,removed=false)=>evaluate(`(()=>{
    const m=structuredClone(sessionFixture)
    const s=m.response.State
    s.finishable_sessions=${allow&&!removed?'[s.selected,s.selected+1]':'[]'}
    s.session_cards[s.selected].status=${JSON.stringify(status)}
    s.session_cards[s.selected].tasks=[3,4]
    if(${removed})s.sessions.pop()
    testLink.onmessage({data:JSON.stringify(m)})
  })()`)
  const rows=()=>evaluate('Array.from(document.querySelectorAll("#sessions [data-session]"),b=>Number(b.dataset.session))')
  const settle=()=>new Promise(resolve=>setTimeout(resolve,720))
  await publish('Done',false)
  assert.equal(await evaluate('document.querySelector("#sessions [data-finish]")===null'),true)
  await publish('Approval needed')
  assert.equal(await evaluate('document.querySelector("#sessions small").textContent'),'Needs you')
  const done='#sessions [data-finish="'+id+'"]'
  assert(await evaluate('(()=>{const button=document.querySelector('+JSON.stringify(done)+');button.focus();return document.activeElement===button})()'))
  await settle()
  assert(await evaluate('document.querySelector("#sessions .status-approval")!==null'))
  assert(await evaluate(`(()=>{
    const heading=document.querySelector('#sessions small[data-activity=attention]')
    const next=heading.nextElementSibling
    return !heading.querySelector('.icon')&&getComputedStyle(heading).color===getComputedStyle(next.querySelector('.status')).color&&
      next.getBoundingClientRect().top-heading.getBoundingClientRect().bottom===2
  })()`))
  assert.deepEqual(await evaluate(`(()=>{
    const rail=document.querySelector('#workspace'),original=rail.style.getPropertyValue('--sidebar')
    const meter=document.querySelector('#sessions .sessionTasks span')
    const label=document.querySelector('#sessions .status-approval+span')
    try {
      return [260,300].map(width=>{
        rail.style.setProperty('--sidebar',width+'px')
        const gap=meter.parentElement.getBoundingClientRect().left-label.getBoundingClientRect().right
        return [meter.offsetWidth,meter.firstChild.offsetWidth,label.scrollWidth<=label.clientWidth,gap]
      })
    } finally { rail.style.setProperty('--sidebar',original) }
  })()`),[[16,12,true,8],[40,30,true,8]])
  assert.equal(await evaluate('getComputedStyle(document.activeElement).opacity'),'1')
  await capture('web-session-actions')
  await publish('Working')
  assert.equal(await evaluate('document.querySelector("#sessions small").textContent'),'Needs you')
  assert(await evaluate('document.querySelector("#sessions .status-working")!==null'))
  await publish('Answer needed')
  await settle()
  assert.deepEqual(await rows(),[id,id+1])
  await publish('Review')
  await settle()
  assert.deepEqual(await rows(),[id+1,id])
  assert.equal(await evaluate('Number(document.activeElement.dataset.finish)'),id)
  await evaluate('document.querySelector("#grid").click();document.querySelectorAll(".sessionGrid [data-finish]")[1].click()')
  assert.equal(await evaluate('testLink.reply'),'FinishSession')
  assert.equal(await evaluate('testLink.destination.session'),id+1)
  assert.equal(await evaluate('document.querySelectorAll(".sessionGrid .session").length'),2)
  assert(await evaluate('document.querySelectorAll(".sessionGrid [data-finish]")[1].disabled'))
  await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Error:"Turn changed"}})})')
  assert.equal(await evaluate('document.getElementById("notice").textContent'),'Turn changed')
  assert.deepEqual(await rows(),[id+1,id])
  await evaluate('document.getElementById("notice").textContent="";document.querySelectorAll(".sessionGrid [data-finish]")[1].click()')
  assert(await evaluate('document.querySelectorAll(".sessionGrid [data-finish]")[1].disabled'))
  await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})')
  await publish('Done',true,true)
  assert.equal(await evaluate('document.querySelectorAll(".sessionGrid .session").length'),1)
  assert.equal(await evaluate('Number(document.querySelector("#sessions [aria-current=true]").dataset.session)'),id)
  await evaluate('document.querySelector("#close").click();testLink.onmessage({data:JSON.stringify(sessionFixture)})')
  console.log('PASS session grants, task meter, activity settlement, focus, background Done and confirmed removal')
}

async function testHeaderTasks({send,evaluate,capture}){
  const resize=(width,height)=>send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
  const tick=()=>evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
  const press=(key,code)=>send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,text:key==='Enter'?'\r':'',windowsVirtualKeyCode:code})
  let revision=80
  await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'dark'}]})
  for(const provider of ['codex','claude']){
    const publish=async(status,count=5,computer='Studio Mac',project=true)=>{
      await evaluate(`(()=>{
        const m=structuredClone(sessionFixture)
        const s=m.response.State,c=s.conversation
        s.computer=${JSON.stringify(computer)}
        const row=s.sessions.find(([id])=>id===s.selected)
        row[2]='/grove'
        row[3]=${project}?row[2]:''
        c.status='${status}'
        c.revision=${revision++}
        c.provider='${provider}'
        const card=s.session_cards[s.selected]
        Object.assign(card,{agent:c.provider,status:c.status,title:'Restart Grove and restore service',
          project:'grove',identity:{color:4,symbol:0}})
        const plan=Array.from({length:${count}},(_,i)=>({
          step:['Review logs','Restart Grove','Checking service health','Verify connections','Check logs'][i]||'Verify '+('x'.repeat(160)),
          status:c.status==='Done'||i<2?'completed':i===2?'in_progress':'pending',
          activeForm:i===2?'Checking the service':''
        }))
        c.items=[{type:'userMessage',text:'Restart Grove and verify that the service is healthy.'},
          {type:'plan',plan,explanation:'Check service health and connections after restarting Grove.'}]
        c.periods=[[0,c.status==='Working'?null:c.items.length]]
        card.tasks=plan.length?[c.status==='Done'?plan.length:2,plan.length]:null
        testLink.onmessage({data:JSON.stringify(m)})
      })()`)
      await tick()
    }
    await publish('Working')
    assert.deepEqual(await evaluate(`(()=>{
      const q=s=>document.querySelector(s)
      return [q('#paneHeading').textContent,q('#headerTasks').hidden,q('#headerMeter').childElementCount,
        q('#currentStep').textContent,q('#sessionTasks .task-phase').textContent,
        q('#sessionLocation').parentElement.id,q('#sessionTasks .tasks').open]
    })()`),['Session',true,5,'Checking service health','Checking the service','statusLine',true])
    assert.deepEqual(await evaluate(`(()=>{
      const q=s=>document.querySelector(s),location=q('#sessionLocation')
      return [location.ariaLabel,location.firstElementChild.textContent,
        location.querySelector('.locationDot').offsetWidth,location.querySelector('button,[tabindex]')===null,
        ...['#sessionLocation','#host','#account','#sessions .session'].map(s=>getComputedStyle(q(s+' .laptop')).width)]
    })()`),['Studio Mac · grove / Main checkout','Studio Mac',3,true,'12px','12px','12px','12px'])
    await capture('web-machine-meter-'+provider)
    await evaluate('document.querySelector("#sessionTab").focus()')
    await press('ArrowDown',40)
    assert(await evaluate('document.activeElement.id==="changesTab"&&!document.querySelector("#headerTasks").hidden'))
    await publish('Working',5,'This computer')
    assert(await evaluate('document.querySelector(".locationComputer").textContent==="This computer"&&document.querySelector("#headerTasks").textContent==="2/5"'))
    await capture('web-machine-count-'+provider)
    await publish('Working')
    // 260px sidebar, 400px conversation and 336px right pane.
    await resize(996,768)
    await tick()
    assert(await evaluate(`(()=>{
      const q=s=>document.querySelector(s)
      return q('#conversationHeader').offsetHeight===75&&q('#headerTasks').offsetWidth>0&&
        q('#sessionLocation').getBoundingClientRect().bottom<=q('#headerTasks').getBoundingClientRect().top&&
        [...document.querySelectorAll('#sessionLocation>span>span,#currentStep')].every(n=>n.scrollWidth<=n.clientWidth+1)
    })()`))
    await capture('web-machine-narrow-'+provider)
    await resize(1360,860)
    await tick()
    await evaluate(`(()=>{
      if(testLink.reply.Repository)testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Repository:[JSON.stringify({rows:[],text:'[]'}),'',[]]}})})
      document.querySelector('#headerTasks').focus()
    })()`)
    await press('Enter',13)
    await tick()
    assert(await evaluate('document.activeElement===document.querySelector("#sessionTasks summary")'))
    await capture('web-header-tasks-'+provider)
    await publish('Waiting')
    assert(await evaluate('document.querySelector("#sessionTasks .status-attention")&&document.querySelector("#sessionTasks .task-phase").textContent==="Waiting for you"'))
    await evaluate('document.querySelector("#paneHide").click()')
    assert(await evaluate('document.activeElement.id==="toggleCheckout"&&document.querySelector("#toggleCheckout").textContent==="2/5"'))
    await evaluate('document.querySelector("#toggleCheckout").click()')
    await resize(320,568)
    await tick()
    assert(await evaluate(`(()=>{
      const q=s=>document.querySelector(s)
      const host=q('.locationComputer span')
      return host.scrollWidth<=host.clientWidth&&q('#sessionLocation .laptop').getBoundingClientRect().width===12&&
        q('#sessionLocation').getBoundingClientRect().bottom<=q('#sessionStatus').getBoundingClientRect().top&&
        q('#toggleCheckout').textContent==='2/5'
    })()`))
    await capture('mobile-machine-count-'+provider)
    await send('Emulation.setTouchEmulationEnabled',{enabled:true})
    const point=await evaluate('(()=>{const r=document.getElementById("toggleCheckout").getBoundingClientRect();return {x:r.x+r.width/2,y:r.y+r.height/2}})()')
    await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]})
    await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
    await tick()
    await send('Emulation.setTouchEmulationEnabled',{enabled:false})
    assert(await evaluate('document.getElementById("sessionCanvas").inert&&document.getElementById("paneBack").offsetWidth>=36'))
    await capture('mobile-header-tasks-'+provider)
    await publish('Working',36)
    for(const [width,height] of [[320,568],[667,320],[1360,860]]){
      await resize(width,height)
      await tick()
      assert(await evaluate(`(()=>{
        const panel=document.getElementById('checkoutPanel'),list=document.getElementById('sessionPage')
        const r=panel.getBoundingClientRect(),header=document.querySelector('#conversationHeader')
        const expected=panel.classList.contains('single')?innerWidth:parseFloat(panel.style.getPropertyValue('--pane-width'))
        return Math.abs(r.width-expected)<1&&r.left>=0&&r.top===0&&r.right<=innerWidth+1&&r.bottom===innerHeight&&
          header.scrollWidth<=header.clientWidth+1&&panel.scrollWidth<=panel.clientWidth+1&&
          list.scrollWidth<=list.clientWidth+1&&list.scrollHeight>list.clientHeight
      })()`),'bounded task page at '+width)
      await capture('long-header-'+provider+'-'+width)
    }
    await evaluate('document.querySelector("#sessionPage").scrollTop=80')
    await publish('Working',37)
    assert.equal(await evaluate('document.querySelector("#sessionPage").scrollTop'),80)
    await publish('Done',36)
    assert(await evaluate('document.querySelector(".earlierTasks summary").textContent==="36 completed"&&!document.querySelector(".earlierTasks").open'))
    await evaluate('document.querySelector(".earlierTasks summary").click()')
    await publish('Done',37)
    assert(await evaluate('document.querySelector(".earlierTasks").open&&document.querySelector(".task-count").textContent==="37 of 37"'))
    await evaluate('document.querySelector(".earlierTasks summary").click()')
    await tick()
    await publish('Idle',0)
    assert(await evaluate('document.getElementById("headerTasks").hidden&&document.getElementById("headerMeter").hidden&&!document.querySelector("#sessionTasks .tasks")'))
    await publish('Idle',0,'Studio Mac',false)
    assert(await evaluate(`(()=>{
      const location=document.getElementById('sessionLocation')
      return !location.hidden&&location.childElementCount===1&&location.textContent==='Studio Mac'&&location.ariaLabel==='Studio Mac · /grove'
    })()`))
    await evaluate('testLink.onmessage({data:JSON.stringify(sessionFixture)})')
    console.log('PASS '+provider+' machine labels, task rail, progress, focus, touch, streaming and disclosure bounds')
  }
  await send('Emulation.setEmulatedMedia',{features:[]})
}

async function testReviewTray({send,evaluate,capture}){
  const resize=(width,height)=>send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
  const tick=()=>evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const m=structuredClone(sessionFixture)
      const s=m.response.State,c=s.conversation
      s.parity=true
      s.artifact_support=false
      c.status='Done'
      c.provider='${provider}'
      const card=s.session_cards[s.selected]
      card.agent=c.provider
      const rows=[{type:'userMessage',text:'Keep my changes'},
        {type:'plan',plan:[{step:'Restore draft',status:'completed'}]},
        {type:'agentMessage',phase:'final_answer',text:'Recovered **unsent messages**.\\n\\nAdditional information.'}]
      let revision=100
      window.publishReview=(id,summary,empty=false)=>{
        card.status=id?'Review':'Ready'
        c.revision=++revision
        testLink.onmessage({data:JSON.stringify(m)})
        if(!testLink.reply.History)throw Error('Expected a history request')
        const delta={revision,rows:empty?rows.slice(0,2):rows,periods:[{start_item:0,end_item:empty?2:3,duration_ms:4000}],
          activity:{review:{pending:id?{id,period:0}:null,reviewed_through:0,summary},children:{}}}
        testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{History:[btoa(JSON.stringify(delta)),false]}})})
      }
    })()`)
    const publish=async(id,summary='',empty=false)=>{
      await evaluate('publishReview('+[id,JSON.stringify(summary),empty].join(',')+')')
      await tick()
    }
    const brief='Preserved **drafts**.\nVerification: Reload passed.\nDeliverable: [Example](https://example.com)'
    await publish(41,brief)
    assert.equal(await evaluate('document.querySelector(".sessionReview p")?.textContent'),'Preserved drafts. Reload passed.')
    assert(await evaluate('document.querySelector("#sessionTasks .tasks").open'))
    await capture('web-review-'+provider)
    await evaluate('document.querySelector("#sessionTasks summary").click();document.querySelector(".reviewHeader button").click()')
    await publish(41,brief)
    assert(await evaluate('document.querySelector(".sessionReview p").hidden&&!document.querySelector("#sessionTasks .tasks").open'))
    await evaluate('window.oldMark=document.querySelector(".markReviewed")')
    await publish(42)
    assert.equal(await evaluate('document.querySelector(".sessionReview p").textContent'),'Recovered unsent messages.')
    assert(!await evaluate('document.querySelector("#sessionTasks .tasks").open'))
    assert(await evaluate('oldMark.click();!!testLink.reply.History'))
    await resize(320,568)
    await publish(43,'Verified '+('longword '.repeat(55)))
    assert(await evaluate(`(()=>{
      const review=document.querySelector('.sessionReview'),note=review.querySelector('p')
      const composer=document.querySelector('#composer')
      return review.scrollWidth<=review.clientWidth&&note.clientHeight<=36&&note.textContent.length<=240&&
        review.getBoundingClientRect().bottom<=composer.getBoundingClientRect().top+1&&
        !document.querySelector('#requests .tasks')
    })()`))
    await capture('mobile-review-'+provider)
    await publish(44,'',true)
    assert(!await evaluate('document.querySelector(".reviewHeader [aria-expanded]")!==null'))
    await evaluate('document.querySelector(".markReviewed").click()')
    assert.deepEqual(await evaluate('testLink.reply'),{Session:{MarkReviewed:44}})
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Error:"Review changed"}})})')
    assert(!await evaluate('document.querySelector(".markReviewed").disabled'))
    await evaluate('document.getElementById("notice").textContent="";document.querySelector(".markReviewed").click()')
    await evaluate('testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})')
    await publish(0)
    await evaluate('document.querySelector("#sessionTasks summary").click()')
    assert(await evaluate('!document.querySelector(".reviewHeader")'))
    await resize(1360,860)
    await evaluate('testLink.onmessage({data:JSON.stringify(sessionFixture)})')
    console.log('PASS '+provider+' review summary, legacy fallback, disclosure, stale action and acknowledgement')
  }
}

async function testReadingPosition({send,evaluate,capture}){
  const tick=()=>evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
  const resize=async(width,height)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
    await tick()
  }
  const pinned=()=>evaluate('(()=>{const p=document.getElementById("content");return p.scrollHeight-p.scrollTop-p.clientHeight<=1})()')
  for(const provider of ['codex','claude']){
    await evaluate(`(()=>{
      const m=structuredClone(sessionFixture)
      const c=m.response.State.conversation
      c.provider='${provider}'
      c.revision+=200
      c.items[2].text=Array.from({length:20},(_,i)=>'Paragraph '+i+' '+('Text that wraps on narrower screens. '.repeat(4))).join('\\n\\n')
      c.items.push({type:'plan',plan:[{step:'Check resizing',status:'in_progress'}]})
      testLink.onmessage({data:JSON.stringify(m)})
      const pane=document.getElementById('content')
      pane.scrollTop=pane.scrollHeight
    })()`)
    await tick()
    for(const [width,height] of [[390,844],[667,320],[320,568]]){
      await resize(width,height)
      assert(await pinned(),provider+' follows latest after rotating to '+width)
      await evaluate('document.querySelector(".tasks summary").click()')
      await tick()
      assert(await pinned(),provider+' follows latest when task height changes at '+width)
    }
    await capture('pinned-phone-'+provider)
    await evaluate('document.querySelectorAll("#feed .prose p")[9].scrollIntoView({block:"start"})')
    await tick()
    for(const [width,height] of [[667,320],[1360,860],[390,844]]){
      await resize(width,height)
      const offset=await evaluate('document.querySelectorAll("#feed .prose p")[9].getBoundingClientRect().top-document.querySelector("#content").getBoundingClientRect().top')
      assert(Math.abs(offset)<=1,provider+' reading anchor at '+width+' shifted '+offset)
    }
    await capture('reading-phone-'+provider)
    await resize(1360,860)
    await evaluate('testLink.onmessage({data:JSON.stringify(sessionFixture)})')
    console.log('PASS '+provider+' latest and earlier reading positions through rotation and task resizing')
  }
}

async function testNotices({send,evaluate,capture}){
  const resize=async(width,height)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
    await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
  }
  for(const provider of ['codex','claude']){
    await resize(320,568)
    await evaluate(`(()=>{
      const m=structuredClone(sessionFixture)
      const s=m.response.State
      s.turn='test-turn'
      const c=window.noticeSession=s.conversation
      c.provider='${provider}'
      c.epoch=123
      c.revision=400
      c.periods=[]
      const warning=(i,text)=>({type:'providerNotice',title:'MCP server Tool '+i+' is unavailable',text})
      c.items=[{type:'userMessage',text:'Check tools'},...Array.from({length:10},(_,i)=>warning(i,'<img src=x>')),
        warning(2,'Authenticate this MCP server with the CLI')]
      c.question={id:77,instance:3,source:'ServerRequest',questions:[{id:'q',text:'Which tree?',allow_custom:true,options:[{label:'Oak'},{label:'Maple'}]}]}
      window.publishNotice=()=>{c.revision++;testLink.onmessage({data:JSON.stringify(m)})}
      publishNotice()
    })()`)
    const run=body=>evaluate('(()=>{const c=noticeSession,get=s=>document.querySelector((s.startsWith(".questions")?"#questionTray ":"#feed ")+s);'+body+'})()')
    assert.equal(await run('get(".noticeToggle").focus();return get(".noticeToggle").textContent'),'10 tool connections unavailable · 1 needs sign-in')
    assert(await run('return get(".noticeDetails").hidden'))
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',text:'\r',windowsVirtualKeyCode:13})
    assert(await run(`const list=get(".affectedTools")
      list.focus()
      list.dispatchEvent(new KeyboardEvent('keydown',{key:'End'}))
      return list.scrollTop>0&&!get('.noticeDetails img')&&get('.diagnosticText').textContent==='<img src=x>'`))
    await run('get(".noticeToggle").scrollIntoView()')
    await capture('mobile-notices-'+provider)
    await run('get(".noticeConnections").click()')
    assert.equal(await evaluate('document.querySelectorAll(".reportedTools>div").length'),10)
    await evaluate('document.querySelector("#close").click()')
    assert(await run(`get(".questions input").click()
      c.items.push({type:'providerNotice',title:'Another warning',text:'network'})
      publishNotice()
      return get(".questions input").checked&&document.querySelectorAll("#feed .providerNotices").length===2&&!get(".noticeDetails").hidden`))
    await run('get(".questions .primary").click();get(".questions .primary").click()')
    assert.deepEqual(await evaluate('testLink.reply.ReplyQuestion'),[123,3,77,{q:['Oak']}])
    assert(await run(`testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})
      c.question=null
      c.requests.acknowledgements=[[1,77,"other-turn"]]
      publishNotice()
      return !get('.questionReceipt')`))
    assert(await run(`c.requests.acknowledgements.unshift([2,77,'test-turn'])
      publishNotice()
      get('.questionReceipt button').click()
      get('.questionReceipt').scrollIntoView({block:'center'})
      return get('.questionReceipt.expanded strong').textContent==='Oak'&&
        get('.questionReceipt').getBoundingClientRect().right<=innerWidth&&
        document.querySelectorAll("#feed .providerNotices").length===2`))
    await capture('mobile-receipt-'+provider)
    assert(await run(`c.items.push({type:'userMessage',text:'Tree?\\n楓',groveAnswerLayout:{pairs:[[5,3]]}},
        {type:'userMessage',text:'Tree?\\n楓',groveAnswerLayout:{pairs:[[5,2]]}})
      publishNotice()
      return get('.echoedAnswers strong').textContent==='楓'&&document.querySelectorAll('.echoedAnswers').length===1`))
    await run(`const question={id:78,instance:4,source:'AsyncMessage',questions:[{id:'x',text:'Tree?',options:[{label:'Elm'}]}]}
      c.question=question
      c.requests.questions=[{...question,id:79,instance:5}]
      publishNotice()
      get('.questions input').click()
      document.querySelectorAll('#questionTray .questions')[1].querySelector('.question-cancel').click()`)
    assert.deepEqual(await evaluate('testLink.reply.ReplyQuestion'),[123,5,79,null])
    assert(await run(`testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})
      c.requests.questions=[]
      publishNotice()
      return get('.questions input').checked`))
    await run(`get('.questions .primary').click()
      get('.questions .primary').click()
      testLink.onmessage({data:JSON.stringify({version:1,sequence:testLink.seq,response:{Done:""}})})
      c.question=null
      c.requests.acknowledgements.unshift([3,78,'next-turn'])
      publishNotice()`)
    assert.equal(await evaluate('document.querySelectorAll(".questionReceipt").length'),2)
    assert(await run(`c.items.push({type:'userMessage',text:'Tree?\\nElm',groveAnswerLayout:{pairs:[[5,3]]}})
      publishNotice()
      return document.querySelectorAll('.questionReceipt').length===1&&document.querySelectorAll('.echoedAnswers').length===2`))
    await resize(1360,860)
    await evaluate('testLink.onmessage({data:JSON.stringify(sessionFixture)})')
    console.log('PASS '+provider+' mobile warning groups, keyboard, literal diagnostics, question placement, confirmation and UTF-8 echoes')
  }
}
