// Browser-side provider fixtures. Only the isolated non-provider QA run loads
// this hook. Never forward a synthetic answer or permission to the real server.
import assert from 'node:assert/strict'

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
        this.reply=message.request.op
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
    {name:'items',title:'Trees',kind:{MultiSelect:{options:[{title:'Oak',value:'oak'}]}}}
  ]}}}
  const question={id:77,instance:3,questions:[{id:'q',text:'Which tree?',allow_custom:true,options:[{label:'Oak'},{label:'Maple'}]}]}
  for(const provider of ['codex','claude']){
    const approval=provider==='codex'?{id:10,params:{command:'echo example'}}:
      {id:10,claudeRequest:{tool_name:'Bash',input:{command:'echo example'}},claudeInput:{command:'echo example'}}
    const choices=[['deny','Decline and continue',false]]
    if(provider==='claude')choices.push(['allow_once','Allow once',false])
    const c={provider,epoch:12,approval,question,queued:[],revision:1,queue:{},
      items:[{type:'agentMessage',text:'Visible<grove-review-summary>Hidden</grove-review-summary>'},
        {type:'agentMessage',text:'<grove-review-summary>Hidden'},
        {type:'agentMessage',text:'Streaming<grove-rev'}],
      requests:{questions:[],approvals:[],forms:[form]}}
    const controls={approval:{title:'Allow command?',details:'Command requested\necho example\n'+'Example detail\n'.repeat(20),choices,fingerprint},form:fingerprint}
    await evaluate(`(()=>{
      const link=window.testLink
      link.fixture=true
      const message=structuredClone(link.snapshot)
      message.controls=${JSON.stringify(controls)}
      Object.assign(message.response.State,{terminal:false,conversation:${JSON.stringify(c)}})
      link.onmessage({data:JSON.stringify(message)})
    })()`)
    assert.deepEqual(await evaluate('[...document.querySelectorAll("#feed article")].map(row=>row.lastChild.textContent)'),['Visible','Streaming'])
    assert.equal(await evaluate('document.querySelector("#interact").innerText.includes("Allow once")'),provider==='claude')
    assert(await evaluate('document.querySelector("#interact button").getBoundingClientRect().bottom<=document.getElementById("interact").getBoundingClientRect().bottom'))
    await click('Decline and continue')
    assert.deepEqual(await evaluate('testLink.reply.Respond.Approval'),{epoch:12,id:10,choice:'deny',feedback:null,input:null,fingerprint})
    await evaluate(`(()=>{
      const form=document.querySelector("#interact form:last-of-type")
      const option=form.querySelector("input[type=radio]")
      option.click()
      const custom=form.querySelector("input[placeholder]")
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
    await evaluate(`(()=>{
      const form=document.querySelector("#interact form")
      form.querySelector("select").value="false"
      form.querySelector("input").value="2"
      form.querySelector("select[multiple]").value="oak"
    })()`)
    await capture('web-requests-'+provider)
    await click('Submit form')
    assert.deepEqual(await evaluate('testLink.reply.Respond.Form'),{epoch:12,id:9,action:'accept',content:{enabled:false,count:2,items:['oak']},fingerprint})
  }
  console.log('PASS Codex and Claude browser fixtures for approvals, questions and typed forms')
}

// Mirror the native remote_composer_native_qa conversation on the isolated
// terminal subscription. No fixture message may reach the host.
export async function testLayout({send,evaluate,capture}) {
  await evaluate(`(()=>{
    const link=window.testLink
    link.fixture=true
    const message=structuredClone(link.snapshot)
    const state=message.response.State
    const id=state.selected
    const card=state.session_cards[id]
    Object.assign(card,{project:'Grove',branch:'drafts',title:'Restore unsent messages',agent:'Codex',status:'Done'})
    state.sessions.push([id+1,'Filter archived sessions','/Grove/search','/Grove'])
    state.session_cards[id+1]={...card,title:'Filter archived sessions',branch:'search',agent:'Claude'}
    state.computer='Office Mac'
    state.workspace='Grove'
    state.terminal=false
    state.conversation={
      provider:'codex',epoch:13,revision:2,queue:{},queued:[],periods:[[0,3,84000]],
      catalog:{model:'gpt-5.4',effort:'high',reported_speed:'Standard',models:[{model:'gpt-5.4',displayName:'GPT-5.4'}]},
      context:{used:32000,window:100000},requests:{questions:[],approvals:[],forms:[]},
      items:[
        {type:'userMessage',text:'If I switch sessions while typing, my draft disappears. Can you fix that and add a regression test?'},
        {type:'agentMessage',text:'I traced the reset to the session switch. The composer was clearing its input before saving the previous draft.'},
        {type:'agentMessage',text:'I fixed the draft loss. Each session now keeps its own text, cursor position and attachments when you switch away.\\n\\n**All 12 tests passed.** The new test switches from one session to another and back, then checks that the original draft is intact.'}
      ]
    }
    link.onmessage({data:JSON.stringify(message)})
  })()`)
  assert.equal(await evaluate('document.querySelector(".work summary").textContent'),'Worked for 1m 24s')
  assert.equal(await evaluate('document.querySelector(".prose strong").textContent'),'All 12 tests passed.')
  for(const [width,height] of [[1440,738],[1440,900],[1280,800],[768,1024],[390,844]]){
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<800})
    for(const value of ['light','dark']){
      await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value}]})
      await evaluate('document.fonts.ready.then(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true)))))')
      const dimensions=await evaluate(`(()=>{
        const rect=id=>document.getElementById(id).getBoundingClientRect()
        return [rect('rail').width,rect('send').height,rect('composer').width,document.documentElement.scrollWidth]
      })()`)
      assert.equal(dimensions[0],width>800?260:0)
      assert.equal(dimensions[1],24)
      assert(dimensions[2]>0&&dimensions[2]<=760)
      assert.equal(dimensions[3],width)
      if(width===1440&&height===738){
        const bounds=await evaluate('document.querySelector("#composer").getBoundingClientRect().toJSON()')
        assert.deepEqual([bounds.x,bounds.y,bounds.width,bounds.height],[342,574,760,126])
      }
      await capture('web-session-'+width+'x'+height+'-'+value)
    }
  }
  await evaluate('document.getElementById("menu").click()')
  assert.equal(await evaluate('document.querySelector("main").inert'),true)
  assert.equal(await evaluate('document.querySelector("#rail .title").innerText'),'Restore unsent messages')
  await capture('web-drawer')
  await evaluate('document.getElementById("dismiss").click()')
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  await send('Emulation.setEmulatedMedia',{features:[]})
  console.log('PASS native session fixture, both themes, desktop, tablet and mobile geometry')
}
