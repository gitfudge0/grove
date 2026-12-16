// Run with Node 22+, Chromium, Git and the unified executable. No shared user data.
import {spawn,execFileSync} from 'node:child_process'
import {mkdtempSync,writeFileSync,readFileSync,rmSync,existsSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {resolve,join} from 'node:path'
import {setTimeout as sleep} from 'node:timers/promises'
import {once} from 'node:events'
import assert from 'node:assert/strict'
import {testWebAccess} from './grove-web-access.mjs'
import {instrumentSocket,testInteractions,testLayout} from './grove-web-interactions.mjs'

const root=mkdtempSync(join(tmpdir(),'grove-web-'))
const bin=resolve(process.argv[2]||'target/debug/grove')
const handoff=process.argv[3]==='--handoff'
const project=handoff?join(process.env.HOME,'desktop-project'):join(root,'qa')
const env={...process.env,GROVE_CONFIG_DIR:join(root,'private'),HOME:root,SHELL:'/bin/sh'}
delete env.DISPLAY
delete env.WAYLAND_DISPLAY
const cli=(...args)=>execFileSync(bin,['server',...args],{env,encoding:'utf8',timeout:10000}).trim()
// Live mode is explicit and uses existing provider accounts only on the server.
const provider=process.env.GROVE_LIVE_PROVIDER
if(provider)assert(['Codex','Claude'].includes(provider))
const startHost=()=>spawn(bin,['server','serve','--web','127.0.0.1:0'],{env:provider?{...env,HOME:process.env.HOME,SHELL:process.env.SHELL}:env,cwd:root,stdio:['ignore','ignore','inherit']})
if(handoff){
  assert.equal(process.env.GROVE_ISOLATED_QA,'1')
  assert.equal(provider,undefined)
  assert.equal(process.env.GROVE_CONFIG_DIR,join(process.env.HOME,'private'))
  env.GROVE_CONFIG_DIR=process.env.GROVE_CONFIG_DIR
  assert.equal(JSON.parse(cli('status')).generation,process.env.GROVE_QA_GENERATION)
  assert.deepEqual(JSON.parse(cli('list')).State.projects,[project])
}
const network=process.argv[3]==='--network'
const tlsArgs=[]
if(network){
  assert.equal(provider,undefined)
  assert.equal(process.env.GROVE_ISOLATED_QA,'1')
  assert.equal(process.env.HOME,join(process.env.GROVE_NETWORK_FIXTURE,'home'))
  assert.equal(process.env.GROVE_CONFIG_DIR,join(process.env.GROVE_NETWORK_FIXTURE,'web'))
  env.GROVE_CONFIG_DIR=process.env.GROVE_CONFIG_DIR
  assert.equal(cli('web-url'),'https://10.52.1.1:47221')
  assert.deepEqual(JSON.parse(cli('list')).State.projects,[])
  assert.match(process.env.GROVE_TEST_WEB_PIN,/^[A-Za-z0-9+/]{43}=$/)
  tlsArgs.push('--ignore-certificate-errors-spki-list='+process.env.GROVE_TEST_WEB_PIN)
}
let server=handoff||network?null:startHost()
const browser=spawn(process.env.CHROMIUM||'chromium',[...tlsArgs,'--headless','--disable-gpu','--disable-background-networking','--disable-extensions','--disable-sync','--no-first-run','--no-default-browser-check','--user-data-dir='+join(root,'chrome'),'--remote-debugging-pipe','about:blank'],{env,stdio:['ignore','ignore','pipe','pipe','pipe']})
browser.stderr.on('data',data=>{if(process.env.DEBUG)process.stderr.write(data)})
let buffer='',seq=0,sessionId
const jobs=new Map()
const errors=[]
browser.stdio[4].setEncoding('utf8')
browser.stdio[4].on('data',str=>{
  const frames=(buffer+str).split('\0')
  buffer=frames.pop()
  for(const frame of frames){
    const m=JSON.parse(frame)
    if(m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails.exception?.description)
    const job=jobs.get(m.id)
    if(job){jobs.delete(m.id);job(m)}
  }
})
function send(method,params={}){
  return new Promise((resolve,reject)=>{
    const id=++seq
    const timer=setTimeout(()=>reject(Error('Timed out '+method)),12000)
    jobs.set(id,m=>{clearTimeout(timer);if(m.error)reject(Error(m.error.message));else resolve(m.result)})
    browser.stdio[3].write(JSON.stringify({id,method,params,sessionId})+'\0')
  })
}
async function evaluate(expression){
  const result=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true})
  if(result.exceptionDetails)throw Error(result.exceptionDetails.exception?.description)
  return result.result.value
}
async function wait(test){
  for(let n=0;n<160;n++){
    if(await test())return
    await sleep(100)
  }
  throw Error('Timed out '+test+' '+errors.join(','))
}
const until=expr=>wait(()=>evaluate(expr))
const click=label=>evaluate('[...document.querySelectorAll("button")].find(b=>b.textContent==='+JSON.stringify(label)+'&&b.getClientRects().length).click()')
async function capture(name){
  if(!process.env.GROVE_CAPTURE_DIR)return
  const result=await send('Page.captureScreenshot')
  writeFileSync(join(process.env.GROVE_CAPTURE_DIR,name+'.png'),Buffer.from(result.data,'base64'))
}
try{
  await wait(()=>existsSync(join(env.GROVE_CONFIG_DIR,'runtime.sock')))
  if(!handoff){
    execFileSync('git',['init','-q',project])
    writeFileSync(join(project,'sample.txt'),'Grove web QA')
    cli('add',project)
  }
  const url=cli('web-url')
  const {targetId}=await send('Target.createTarget',{url:'about:blank'})
  sessionId=(await send('Target.attachToTarget',{targetId,flatten:true})).sessionId
  await send('Runtime.enable')
  await send('Page.enable')
  if(!provider&&!handoff)await testWebAccess({network,cli,evaluate,send,until,wait})
  if(!provider&&!handoff)await send('Page.addScriptToEvaluateOnNewDocument',{source:'('+instrumentSocket.toString()+')()'})
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  await send('Page.navigate',{url})
  await until('document.querySelector("#code")!==null && document.readyState==="complete"')
  await capture('web-pair')
  await evaluate('document.querySelector("#code").value='+JSON.stringify(cli('web-code'))+';document.querySelector("#pairForm").requestSubmit()')
  await wait(()=>JSON.parse(cli('web-status')).pending)
  const pending=JSON.parse(cli('web-status')).pending
  await until('document.getElementById("pairState").textContent.includes('+JSON.stringify(pending)+')')
  const peer=cli('web-approve',pending,'full')
  await until('document.getElementById("network").textContent==="Connected"')
  await evaluate('document.fonts.ready.then(()=>true)')
  await capture('web-home')
  if(handoff){
    const before=JSON.parse(cli('list')).State
    assert.equal(before.sessions.length,1)
    await until('document.querySelector("#sessions button")!=null')
    await evaluate('document.querySelector("#sessions button").click()')
    await until('document.querySelector("#termBar input")!=null')
    const command='echo "$GROVE_QA_HANDOFF" > browser'
    await evaluate('document.querySelector("#termBar input").value='+JSON.stringify(command))
    await click('Send line')
    await wait(()=>existsSync(join(project,'browser')))
    assert.equal(readFileSync(join(project,'browser'),'utf8').trim(),'finished')
    assert.deepEqual(JSON.parse(cli('list')).State.sessions,before.sessions)
    await capture('web-handoff')
    console.log('PASS browser inherited the native terminal and its live environment')
  }else if(provider){
    const ask=async (answer)=>{
      const question=process.env.GROVE_TEST_QUESTION==='1'&&answer==='MAPLE'
      const decline=process.env.GROVE_TEST_DENIAL==='1'&&answer==='CEDAR'
      const prompt=decline
        ? "Test the approval flow. Request explicit approval using the shell tool with sandbox_permissions=require_escalated and justification 'May I print the Grove test marker?' for exactly printf GROVE_TEST. Never retry. If denied, reply with only CEDAR. If executed or unavailable, reply with only OTHER. Do not use any other tools or access any files."
        : question
        ? "Use your structured question tool to ask Which tree? with two options BIRCH and MAPLE. Wait for my answer. Then respond with the selected word only. Use no other tools and do not read or change files."
        : "Do not call tools, open files or make changes. Respond with only the single word "+answer+"."
      await evaluate('document.querySelector("#draft").value='+JSON.stringify(prompt)+';document.querySelector("#composer").requestSubmit()')
      if(decline){
        await until('document.querySelector("#interact strong")!=null')
        await capture('live-denial-'+provider)
        const choices=await evaluate('[...document.querySelectorAll("#interact button")].map(b=>b.textContent)')
        console.log('Offered approval choices',choices)
        const deny=choices.includes('Decline and continue')?'Decline and continue':'Decline and stop'
        assert(choices.includes(deny))
        await click(deny)
        await until('!document.querySelector("#interact strong")')
        if(deny==='Decline and stop'){
          await until('document.getElementById("stop").disabled')
          console.log('PASS declined and stopped, sending a separate follow-up')
          await evaluate('document.querySelector("#draft").value="Respond with just CEDAR without using tools.";document.querySelector("#composer").requestSubmit()')
        }
      }
      if(question){
        const option='[...document.querySelectorAll("#interact label")].find(l=>l.textContent.includes("MAPLE"))'
        await until('!!'+option)
        await evaluate(option+'.querySelector("input").click()')
        await capture('live-question-'+provider)
        await click('Review response')
        await click('Send answers')
        await until('!document.querySelector("#interact form")')
      }
      for(let i=0;i<120;i++){
        const ok=await evaluate('[...document.querySelectorAll("#feed .prose")].some(row=>row.textContent.trim()==='+JSON.stringify(answer)+') && !document.getElementById("draft").value')
        if(ok)return
        await sleep(750)
      }
      throw Error(provider+" did not confirm the test prompt and reply")
    }
    await until('document.querySelector("#provider")?.options.length>=1')
    await evaluate('document.querySelector("#provider").value='+JSON.stringify(provider)+';document.querySelector("#provider").dispatchEvent(new Event("change"))')
    assert.equal(await evaluate('document.querySelector("#provider").value'),provider)
    await ask("MAPLE")
    const sessions=JSON.parse(cli('list')).State.sessions
    assert.equal(sessions.length,1)
    await send('Page.reload')
    await until('document.querySelector("#feed")?.innerText.includes("MAPLE")')
    await sleep(5200)
    await ask("CEDAR")
    await capture('live-'+provider)
    assert.equal(JSON.parse(cli('list')).State.sessions[0][0],sessions[0][0])
    assert.deepEqual(errors,[])
    console.log('PASS live '+provider+' first prompt, confirmation, reload, follow-up, same session')
  }else{
  await evaluate('const draft=document.getElementById("draft"); draft.value="retained text";draft.dispatchEvent(new Event("input"))')
  await evaluate('document.querySelector("#project-picker").click()')
  await until('document.querySelector("#project-picker").ariaExpanded==="true"')
  await capture('web-project-picker')
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
  await until('document.activeElement.id==="project-picker"&&!document.querySelector(":popover-open")')
  await evaluate('document.querySelector("#toggleCheckout").click()')
  assert.equal(await evaluate('document.querySelector("#checkoutPanel").offsetWidth'),0)
  await evaluate('document.querySelector("#toggleCheckout").click()')
  await click('Files')
  await until('document.querySelector("#pane")?.innerText.includes("sample.txt")')
  await capture('web-files')
  await click('sample.txt')
  await until('document.querySelector("#pane")?.innerText.includes("Grove web QA")')
  await evaluate('document.querySelector("#panel").close()')
  await click('Checkout')
  await until('document.querySelector("#pane")?.innerText.includes("sample.txt")')
  await evaluate('document.querySelector("#panel").close()')
  await click('Terminal')
  await until('document.querySelector("#termBar input")!=null')
  await evaluate('document.querySelector("#termBar input").value="echo browser > marker"')
  await click('Send line')
  await wait(()=>existsSync(join(project,'marker')))
  assert.equal(readFileSync(join(project,'marker'),'utf8').trim(),'browser')
  const before=JSON.parse(cli('list')).State
  assert.equal(before.sessions.length,1)
  await evaluate('window.previousSocket=testLink;testLink.close()')
  await until('testLink!==previousSocket && testLink.snapshot?.response.State.selected && document.getElementById("network").textContent==="Connected"')
  assert.equal(await evaluate('testLink.snapshot.response.State.selected'),before.sessions[0][0])
  console.log('PASS automatic socket reconnect to the original running terminal')
  await testInteractions({evaluate,click,capture})
  await testLayout({send,evaluate,capture})
  await send('Page.reload')
  await wait(async()=>await evaluate('document.querySelector("#termBar input")!=null && document.getElementById("network").textContent==="Connected"'))
  assert.deepEqual(JSON.parse(cli('list')).State.sessions,before.sessions)
  await capture('web-terminal')
  await evaluate('document.getElementById("home").click()')
  await until('document.getElementById("draft").value==="retained text"')
  await send('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
  await sleep(200)
  assert(await evaluate('document.documentElement.scrollWidth<=390'))
  await capture('web-mobile')
  }
  cli('web-revoke',peer)
  await until('!document.getElementById("pair").hidden')
  assert.deepEqual(errors,[])
  if(provider){
    const before=JSON.parse(cli('list')).State
    await until('!document.querySelector("#pair").hidden')
    const stopped=once(server,'exit')
    cli('stop')
    assert.equal((await stopped)[0],0)
    server=startHost()
    await wait(()=>existsSync(join(env.GROVE_CONFIG_DIR,'runtime.sock')))
    const recovered=JSON.parse(cli('list')).State
    assert.notEqual(before.generation,recovered.generation)
    assert.equal(recovered.sessions.length,1)
    const [session,,checkout,project]=recovered.sessions[0]
    const target={generation:recovered.generation,session,project,checkout,turn:null,revision:''}
    const result=execFileSync(bin,['server','request'],{env,encoding:'utf8',timeout:10000,
      input:JSON.stringify({target,op:'Inspect',id:''})})
    const rows=JSON.parse(result).State.conversation.items
    for(const word of ['MAPLE','CEDAR'])assert(rows.some(row=>row.type==='agentMessage'&&row.text?.split('<grove-review-summary>')[0].trim()===word))
    console.log('PASS '+provider+' recovered both replies after explicit server restart')
  }
  if(!provider&&!handoff)console.log('PASS pairing, Files, Checkout, terminal input, reload, draft, mobile width, revocation')
}catch(error){
  console.error(errors)
  if(sessionId)console.error(await evaluate('document.body.innerText.slice(0,600)').catch(()=>null))
  throw error
}finally{
  if(server&&server.exitCode===null){
    try{cli('stop')}catch{server.kill()}
  }
  for(const child of [server,browser].filter(Boolean)){
    if(child.exitCode===null&&child.signalCode===null){
      const exit=once(child,'exit')
      if(child===browser)child.kill()
      await exit
    }
  }
  rmSync(root,{recursive:true,force:true,maxRetries:5,retryDelay:200})
}
