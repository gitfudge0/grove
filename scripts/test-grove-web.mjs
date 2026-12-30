import {testDictation} from './grove-web-dictation.mjs'
import {checkMobile} from './grove-web-mobile.mjs'
// Run with Node 22+, Chromium, Git and the unified executable. No shared user data.
import {spawn,execFileSync} from 'node:child_process'
import {realpathSync,mkdirSync,mkdtempSync,writeFileSync,readFileSync,rmSync,existsSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {resolve,join} from 'node:path'
import {setTimeout as sleep} from 'node:timers/promises'
import {once} from 'node:events'
import assert from 'node:assert/strict'
import {testWebAccess} from './grove-web-access.mjs'
import {instrumentSocket,testInteractions,testLayout,testHomeModels} from './grove-web-interactions.mjs'

// Keep the test checkout path identical to Git’s physical path on macOS.
const root=realpathSync(mkdtempSync(join(tmpdir(),'grove-web-')))
const bin=resolve(process.argv[2]||'target/debug/grove')
const handoff=process.argv[3]==='--handoff'
const project=handoff?join(process.env.HOME,'desktop-project'):join(root,'qa')
const env={...process.env,GROVE_CONFIG_DIR:join(root,'private'),HOME:root,SHELL:'/bin/sh'}
delete env.DISPLAY
delete env.WAYLAND_DISPLAY
const cli=(...args)=>execFileSync(bin,['server',...args],{env,encoding:'utf8',timeout:10000}).trim()
// Live mode is explicit and uses existing provider accounts only on the server.
const provider=process.env.GROVE_LIVE_PROVIDER
const liveScope=provider&&process.env.GROVE_TEST_SCOPE==='1'
const replies=liveScope?['BIRCH CEDAR MAPLE','MAPLE CEDAR BIRCH']:['MAPLE','CEDAR']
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
const until=expr=>wait(()=>evaluate(expr)).catch(error=>{throw Error(expr+' · '+error.message)})
const click=label=>evaluate('[...document.querySelectorAll("button")].find(b=>b.textContent==='+JSON.stringify(label)+'&&b.getClientRects().length).click()')
async function checkAttachments(){
  const {root:doc}=await send('DOM.getDocument')
  const {nodeId}=await send('DOM.querySelector',{nodeId:doc.nodeId,selector:'#attachments'})
  const png=await evaluate(`(()=>{
    const canvas=document.createElement('canvas')
    canvas.width=240;canvas.height=140
    const c=canvas.getContext('2d')
    c.fillStyle='#3269ae';c.fillRect(0,0,240,140)
    c.font='36px sans-serif';c.fillStyle='white';c.fillText('Grove',60,85)
    return canvas.toDataURL()
  })()`)
  writeFileSync(join(root,'preview.png'),Buffer.from(png.split(',')[1],'base64'))
  await evaluate('draft.value="Image 1 is prose";draft.dispatchEvent(new Event("input"))')
  for(const file of [join(project,'sample.txt'),join(root,'preview.png')])
    await send('DOM.setFileInputFiles',{nodeId,files:[file]})
  await until('document.querySelector("#fileList img")?.naturalWidth===240')
  assert.equal(await evaluate('draft.value'),'Image 1 is prose Image 1 ')
  await evaluate(`(()=>{
    const transfer=new DataTransfer()
    const bytes=Uint8Array.from(atob('${png.split(',')[1]}'),c=>c.charCodeAt(0))
    transfer.items.add(new File([bytes],'paste.png',{type:'image/png'}))
    draft.dispatchEvent(new ClipboardEvent('paste',{clipboardData:transfer,bubbles:true,cancelable:true}))
    const drop=new DataTransfer()
    drop.items.add(new File(['notes'],'long-report-'.repeat(12)+'.md',{type:'text/plain'}))
    draft.dispatchEvent(new DragEvent('drop',{dataTransfer:drop,bubbles:true,cancelable:true}))
  })()`)
  await until('document.querySelectorAll("#fileList .attachment").length===4')
  assert.equal(await evaluate('draft.value'),'Image 1 is prose Image 1 Image 2 ')
  assert.equal(await evaluate('document.querySelectorAll("#writing .image-token").length'),2)
  for(const [width,height] of [[1360,860],[320,568],[667,320]]){
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
    await sleep(120)
    assert(await evaluate(`(()=>{
      const tray=document.querySelector('#fileList')
      tray.scrollLeft=0;tray.scrollTop=0
      const img=tray.querySelector('img'),rect=img.getBoundingClientRect()
      return rect.width===56&&rect.height===56&&rect.bottom<=tray.getBoundingClientRect().bottom+1&&
        document.documentElement.scrollWidth<=innerWidth&&document.querySelector('#send').getBoundingClientRect().bottom<=innerHeight
    })()`),'attachment preview geometry at '+width)
    await capture('composer-files-'+width)
  }
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  await evaluate('document.querySelector("#fileList .image button").focus()')
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Enter',code:'Enter',windowsVirtualKeyCode:13,text:'\r'})
  assert.equal(await evaluate('draft.value'),'Image 1 is prose  Image 1 ')
  assert.equal(await evaluate('document.querySelector("#fileList img").alt'),'Image 1')
  await evaluate('document.querySelector("#fileList .image button").click();document.querySelector("#fileList .attachment:last-child button").click()')
  assert.equal(await evaluate('draft.value.trim()'),'Image 1 is prose')
  await evaluate('draft.value="retained text";draft.dispatchEvent(new Event("input"))')
  console.log('PASS file picker append, image paste, drop, label ownership, keyboard removal and mobile previews')
}
// Exercise the same instants as the native Home tests. Only replace the
// current date during the synchronous refresh; retain date arithmetic and
// the browser's own time zone handling, including daylight saving time.
async function checkHomeSky(){
  await until('document.querySelector("#sessionCanvas.home.campfire #campfire")?.offsetWidth>0')
  await evaluate('document.getElementById("campfire").shadowRoot.querySelector("#worker image").decode().then(()=>true)')
  const motion='document.getElementById("campfire").shadowRoot.querySelector("svg").getAnimations({subtree:true})'
  try{
    await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]})
    await until(motion+'.length>0&&'+motion+'.every(a=>a.playState==="paused")')
    await until(`(()=>{
      const root=document.getElementById('campfire').shadowRoot
      const frame=root.querySelector('#worker image')
      return frame?.x.baseVal.value===0&&frame.y.baseVal.value===0&&
        root.querySelectorAll('.pine').length===41&&!root.querySelector('#flight use')&&
        getComputedStyle(root.getElementById('visitor')).display==='none'
    })()`)
    for(const [zone,seconds,sun,moon,label] of [
      ['Asia/Kolkata',1798620120,true,false,'afternoon'],
      ['Asia/Kolkata',1798645380,false,false,'before-moonrise'],
      ['Asia/Kolkata',1798576200,false,true,'moonlight'],
      ['America/New_York',1782815400,true,false,'summer-morning'],
      ['Australia/Sydney',1782817200,false,true,'winter-night']
    ]){
      await send('Emulation.setTimezoneOverride',{timezoneId:zone})
      const actual=await evaluate(`(()=>{
        const Original=Date
        try{
          window.Date=class extends Original{
            constructor(...args){super(...(args.length?args:[${seconds*1000}]))}
          }
          document.dispatchEvent(new Event("visibilitychange"))
          const sky=document.getElementById('campfire')
          const visible=id=>Number(sky.shadowRoot.getElementById(id).style.opacity)>0
          return [visible('daylight'),visible('moon'),sky.offsetWidth===document.getElementById('composer').offsetWidth]
        }finally{window.Date=Original}
      })()`)
      assert.deepEqual(actual,[sun,moon,true],label)
      await capture('web-campfire-'+label)
    }
    await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'no-preference'}]})
    await until(motion+'.some(a=>a.playState==="running")')
    await checkRidgeMotion()
  }finally{
    await send('Emulation.setTimezoneOverride',{timezoneId:''})
    await send('Emulation.setEmulatedMedia',{features:[]})
    await evaluate('document.dispatchEvent(new Event("visibilitychange"))')
  }
  console.log('PASS local Home sky, moon visibility, reduced motion and time zones')
}
// Drive only the synchronous refresh; no mocked clock or randomness survives
// the call. Suppress the next interval until each exact frame is captured.
async function checkRidgeMotion(){
  await send('Emulation.setTimezoneOverride',{timezoneId:'Asia/Kolkata'})
  // Advance beyond any cooldown that began while pairing on a slow host.
  const base=await evaluate('Math.ceil(performance.now()/4000)*4000')
  const sample=(hour,seconds)=>evaluate(`(()=>{
    const Original=Date,random=Math.random,interval=window.setInterval
    try{
      window.Date=class extends Original{
        constructor(...args){super(...(args.length?args:[2026,11,30,${hour},0,0]))}
      }
      performance.now=()=>${base+seconds*1000}
      Math.random=()=>.02
      window.setInterval=()=>0
      document.dispatchEvent(new Event('visibilitychange'))
      const scene=document.getElementById('campfire').shadowRoot
      const flying=scene.querySelector('#flight use')
      const frame=scene.querySelector('#worker image')
      return {
        flying:flying?.getAttribute('href').slice(1,-1),
        visible:flying?.getBBox().width>0&&+flying.getAttribute('opacity')>0,
        visitor:getComputedStyle(scene.getElementById('visitor')).display!=='none',
        scan:+scene.getElementById('beam').getAttribute('opacity'),
        trees:Array.from(scene.querySelectorAll('.pine'),pine=>{
          const {a,b,c,d,e,f}=pine.getCTM()
          const x=+pine.dataset.x,base=+pine.dataset.base,top=pine.getBBox().y
          return {rootX:a*x+c*base+e,rootY:b*x+d*base+f,tipX:a*x+c*top+e,tipY:b*x+d*top+f,width:a}
        }),
        frame:[frame.x.baseVal.value,frame.y.baseVal.value]
      }
    }finally{
      window.Date=Original;Math.random=random;window.setInterval=interval;delete performance.now
    }
  })()`)
  await sample(14,59)
  const day=await sample(14,60)
  assert.equal(day.flying,'bird')
  assert(day.visible&&!day.visitor)
  await capture('web-campfire-birds')
  assert.equal((await sample(2,61)).flying,'owl')
  const night=await sample(2,63)
  assert(night.visitor&&night.scan===1&&night.visible)
  assert.equal(day.trees.length,41)
  assert.notDeepEqual(day.frame,night.frame)
  await capture('web-campfire-visitor')
  assert(!(await sample(2,66)).visitor)
  await sample(2,70)
  const later=await sample(2,71.5)
  assert(later.flying==='bat'&&later.visible&&!later.visitor)
  await capture('web-campfire-bats')
  assert(!(await sample(4,120)).visitor)
  const moving=new Set()
  for(let i=0;i<16;i++){
    const {trees}=await sample(14,124+i/4)
    assert.equal(trees.length,41)
    trees.forEach((tree,j)=>{
      const start=day.trees[j]
      for(const key of ['rootX','rootY','tipY','width']){
        assert(Math.abs(tree[key]-start[key])<.001, 'Pine '+j+' changed '+key+' at pose '+i)
      }
      if(Math.abs(tree.tipX-start.tipX)>.1)moving.add(j)
    })
  }
  assert.equal(moving.size,41)
  console.log('PASS all 41 crowns sway with fixed roots and heights throughout 16 poses')
}
async function capture(name){
  if(!process.env.GROVE_CAPTURE_DIR)return
  const result=await send('Page.captureScreenshot')
  writeFileSync(join(process.env.GROVE_CAPTURE_DIR,name+'.png'),Buffer.from(result.data,'base64'))
}
try{
  await wait(()=>existsSync(join(env.GROVE_CONFIG_DIR,'runtime.sock')))
  if(!handoff){
    execFileSync('git',['init','-q',project])
    if((!provider||liveScope)&&!network){
      execFileSync('git',['-C',project,'-c','user.name=Test','-c','user.email=test@example.invalid','commit','-qm','Base','--allow-empty'])
      execFileSync('git',['-C',project,'worktree','add','-qb','secondary',join(root,'secondary')])
    }
    if(liveScope){
      const third=join(root,'third')
      execFileSync('git',['init','-q',third])
      for(const [i,path] of [project,join(root,'secondary'),third].entries()){
        writeFileSync(join(path,'marker.txt'),['MAPLE','CEDAR','BIRCH'][i])
      }
      cli('add',third)
    }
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
  if(!provider&&!handoff&&!network)await checkMobile({send,evaluate,capture},'pair')
  await evaluate('document.querySelector("#code").value='+JSON.stringify(cli('web-code'))+';document.querySelector("#pairForm").requestSubmit()')
  await wait(()=>JSON.parse(cli('web-status')).pending)
  const pending=JSON.parse(cli('web-status')).pending
  await until('document.getElementById("pairState").textContent.includes('+JSON.stringify(pending)+')')
  const peer=cli('web-approve',pending,'full')
  await until('document.getElementById("network").textContent==="Connected"')
  if(!provider&&!handoff&&!network){
    await checkHomeSky()
    // Pairing completes before the new Home pane's checkout and model requests.
    await until('document.querySelector("#changesPage .localSummary .fileCount")?.textContent==="1"&&!document.getElementById("access").disabled')
  }
  await evaluate('document.fonts.ready.then(()=>true)')
  await capture('web-home')
  if(!provider&&!handoff&&!network){
    await send('Emulation.setDeviceMetricsOverride',{width:1440,height:738,deviceScaleFactor:1,mobile:false})
    await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'dark'}]})
    await capture('web-home-dark')
    await send('Emulation.setEmulatedMedia',{features:[]})
    await checkMobile({send,evaluate,capture},'home')
  }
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
      const prompt=liveScope
        ? 'Read marker.txt in each of the three selected worktrees. Do not modify anything. Reply only with the three values sorted '+(answer.startsWith('B')?'ascending':'descending')+' alphabetically, separated by spaces.'
        : decline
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
        const deny=['Decline and continue','Ask for another approach','Decline and stop'].find(choice=>choices.includes(choice))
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
        const option='[...document.querySelectorAll(".questions label")].find(l=>l.textContent.includes("MAPLE"))'
        await until('!!'+option)
        const followsPrompt=selector=>evaluate(`(()=>{
          const prompt=document.querySelector('#feed .user:not(.pending)')
          const next=document.querySelector(${JSON.stringify(selector)})
          return !!(prompt&&next&&prompt.compareDocumentPosition(next)&Node.DOCUMENT_POSITION_FOLLOWING)
        })()`)
        await until('!!document.querySelector("#feed .question-source")')
        assert(await followsPrompt('#feed .question-source'),'question follows its prompt')
        await evaluate(option+'.querySelector("input").click()')
        await capture('live-question-'+provider)
        await click('Review response')
        await click('Send answers')
        await until('!document.querySelector(".questions")')
        await until('[...document.querySelectorAll(".questionReceipt,.echoedAnswers")].some(row=>row.textContent.includes("MAPLE"))')
        assert(await followsPrompt('#feed .questionReceipt,#feed .echoedAnswers'),'answer follows its prompt')
        await capture("live-receipt-"+provider)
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
    if(liveScope){
      await evaluate('document.querySelector("#project-picker").click();document.querySelector("#project-picker-options .across").click()')
      await until('document.querySelectorAll("#scopeList input").length===3')
      for(let i=0;i<3;i++)await evaluate('document.querySelector("#scopeList input:not(:checked)")?.click()')
      await evaluate('document.querySelector("#applyScope").click()')
      await until('document.querySelector("#project-picker").textContent==="3 worktrees"')
    }
    await ask(replies[0])
    const sessions=JSON.parse(cli('list')).State.sessions
    assert.equal(sessions.length,1)
    await send('Page.reload')
    await until('document.querySelector("#feed")?.innerText.includes("MAPLE")')
    await sleep(5200)
    await ask(replies[1])
    if(process.env.GROVE_TEST_SESSION_REVIEW==='1'){
      await until('!!document.querySelector(".sessionReview .markReviewed")')
      await capture('live-review-'+provider)
      await click('Mark reviewed')
      await until('!document.querySelector(".sessionReview .markReviewed")&&document.querySelector("#sessions .session[aria-current=true] .status")?.textContent.includes("Ready")')
      console.log('PASS live '+provider+' session review acknowledgement')
    }
    await capture('live-'+provider)
    assert.equal(JSON.parse(cli('list')).State.sessions[0][0],sessions[0][0])
    assert.deepEqual(errors,[])
    console.log('PASS live '+provider+' first prompt, confirmation, reload, follow-up, same session')
  }else{
  await evaluate('const draft=document.getElementById("draft"); draft.focus();draft.value="@sam";draft.dispatchEvent(new Event("input"))')
  await until('document.querySelector("#references button")?.textContent==="@sample.txt"')
  await evaluate('document.querySelector("#references button").click()')
  assert.equal(await evaluate('draft.value'),'@sample.txt ')
  await evaluate('draft.value="retained text";draft.dispatchEvent(new Event("input"))')
  console.log('PASS Home file suggestions scoped to the selected checkout')
  if(!network){
    await testDictation({evaluate,send,until,capture})
    assert(!existsSync(join(env.GROVE_CONFIG_DIR,'speech')),'Declining dictation must leave the host model cache empty')
    await checkAttachments()
    const initial=JSON.parse(readFileSync(join(env.GROVE_CONFIG_DIR,'projects.json'))).workspaces
    const other={...initial,rows:[...initial.rows,{id:2,name:'Research'}],active:2,mru:[2,1],next_id:3}
    const change=(workspaces)=>JSON.stringify({workspaces})
    cli('settings',change(initial),change(other))
    await evaluate('document.getElementById("workspaceButton").click()')
    await click('Connect workspace')
    await evaluate('document.getElementById("code").value='+JSON.stringify(cli('web-code'))+';document.getElementById("pairForm").requestSubmit()')
    await wait(()=>JSON.parse(cli('web-status')).pending)
    const second=cli('web-approve',JSON.parse(cli('web-status')).pending,'view')
    await until('document.getElementById("workspaceName").textContent==="Research" && document.getElementById("network").textContent==="Connected"')
    assert(await evaluate('document.getElementById("composer").hidden && document.getElementById("checkoutPanel").hidden'))
    assert(await evaluate('document.querySelector("#project-picker").textContent==="No project" && document.getElementById("draft").value===""'))
    await evaluate('document.getElementById("workspaceButton").click()')
    assert(await evaluate('document.getElementById("switchScope").textContent.includes("All workspaces")'))
    await evaluate('document.getElementById("switchScope").click()')
    await until('document.getElementById("switchResults").innerText.includes("Grove")')
    assert.equal(await evaluate('document.querySelectorAll("#fileList .attachment").length'),0)
    await capture('web-workspaces')
    assert(await evaluate('!document.querySelector("#switchResults .newSession")'),'view-only workspace cannot create a session')
    await evaluate('document.querySelector("#switchQuery").value="ve gro";document.querySelector("#switchQuery").dispatchEvent(new Event("input"))')
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Tab',code:'Tab',windowsVirtualKeyCode:9})
    await until('document.activeElement.classList.contains("newSession")')
    assert(await evaluate('!document.querySelector("#switchQuery").value && document.querySelector("#switchResults").innerText.includes("No sessions in Grove") && document.getElementById("workspaceName").textContent==="Research"'))
    await send('Emulation.setDeviceMetricsOverride',{width:320,height:568,deviceScaleFactor:1,mobile:true})
    await send('Emulation.setTouchEmulationEnabled',{enabled:true})
    for(const id of [second,peer]){
      await evaluate('document.getElementById("switchScope").click()')
      const point=await evaluate('(()=>{const r=document.getElementById("workspace-'+id+'").getBoundingClientRect();return {x:r.left+r.width/2,y:r.top+r.height/2}})()')
      await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]})
      await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
      const name=id===second?'Research':'Grove'
      await until('document.getElementById("switchScope").innerText.includes("'+name+'")')
      assert(await evaluate('document.querySelector("#workspaceName").textContent==="Research" && document.querySelector("#switchResults").scrollWidth<=document.querySelector("#switchResults").clientWidth'))
    }
    await capture('mobile-workspace-preview')
    await send('Emulation.setTouchEmulationEnabled',{enabled:false})
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('document.querySelector("#switchResults .newSession").click()')
    await until('document.getElementById("workspaceName")?.textContent==="Grove" && document.getElementById("draft")?.value==="retained text"')
    cli('web-revoke',second)
    cli('settings',change(other),change(initial))
    assert.equal(await evaluate('fetch("/api/v1/session",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({peer:"'+second+'"})}).then(r=>r.status)'),403)
    console.log('PASS switching approved workspaces, grant isolation, revocation and draft restoration')
  }
  await evaluate('document.querySelector("#project-picker").click()')
  await until('document.querySelector("#project-picker").ariaExpanded==="true"')
  await capture('web-project-picker')
  await evaluate(`(()=>{
    const select=document.querySelector('#project')
    for(let i=0;i<35;i++)select.add(new Option((i===34?'Zebra':'Extra')+' long-project-name-'.repeat(10)+i,'fixture-'+i))
  })()`)
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'z',code:'KeyZ',windowsVirtualKeyCode:90})
  await until('document.querySelector("#project-picker-options .highlight")?.textContent.startsWith("Zebra")')
  await evaluate('document.querySelector("#project").add(new Option("Late entry","fixture-last"))')
  for(const [width,height] of [[1360,860],[320,568],[667,320]]){
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:width<820})
    await sleep(150)
    assert(await evaluate(`(()=>{
      const list=document.querySelector('#project-picker-options')
      const row=list.querySelector('.highlight')
      const r=row.getBoundingClientRect(),b=list.getBoundingClientRect()
      const label=row.querySelector('span')
      return (innerWidth>=820||label.scrollWidth<=label.clientWidth)&&
        row.textContent.startsWith('Zebra')&&list.scrollWidth<=list.clientWidth&&
        r.top>=b.top-1&&r.bottom<=b.bottom+1&&b.bottom<=innerHeight&&b.top>=0
    })()`),'destination highlight follows long list resize at '+width)
    await capture('project-long-'+width)
  }
  await evaluate('document.querySelectorAll("#project option[value^=fixture-]").forEach(o=>o.remove())')
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
  await until('document.activeElement.id==="project-picker"&&!document.querySelector(":popover-open")')
  await send('Emulation.setDeviceMetricsOverride',{width:320,height:568,deviceScaleFactor:1,mobile:true})
  await evaluate('document.querySelector("#project-picker").click();document.querySelector("#project-picker-options [role=option]").click()')
  const homeReady='document.getElementById("network")?.textContent==="Connected" && document.querySelector("#project-picker").textContent==="No project" && document.querySelector("#checkout-picker").hidden && document.getElementById("draft").value==="retained text"'
  await until(homeReady)
  if(!network){
    assert.equal(await evaluate('document.querySelector("#fileList .attachment span")?.textContent'),'sample.txt')
    await evaluate('document.querySelector("#fileList button").click()')
    assert.equal(await evaluate('document.querySelector("#fileList").childElementCount'),0)
    console.log('PASS attachment isolation and restoration through workspace and project changes')
    const choose=async files=>{
      const {root:doc}=await send('DOM.getDocument')
      const {nodeId}=await send('DOM.querySelector',{nodeId:doc.nodeId,selector:'#attachments'})
      await send('DOM.setFileInputFiles',{nodeId,files})
    }
    await choose([join(root,'preview.png'),join(project,'sample.txt')])
    await until('Object.keys(sessionStorage).some(k=>k.startsWith("grove:images:"))')
    await send('Page.reload')
    await until('document.querySelector("#fileList img")?.naturalWidth===240')
    assert.equal(await evaluate('document.querySelector("#attachmentWarning").textContent'),'Reattach 1 file after reload.')
    assert.equal(await evaluate('document.querySelector("#draft").value.trim()'),'retained text Image 1')
    await capture('mobile-recovered-image')
    await evaluate('document.querySelector("#fileList button").click()')
    assert(await evaluate('!Object.keys(sessionStorage).some(k=>k.startsWith("grove:images:"))'))
    await choose([join(root,'preview.png')])
    await until('Object.keys(sessionStorage).some(k=>k.startsWith("grove:images:"))')
    await evaluate('Object.keys(sessionStorage).filter(k=>k.startsWith("grove:images:")).forEach(k=>sessionStorage.removeItem(k))')
    await send('Page.reload')
    await until('document.querySelector("#attachmentWarning")?.textContent.includes("Reattach")')
    assert.equal(await evaluate('document.querySelector("#draft").value.trim()'),'retained text')
    await evaluate('const restored=document.querySelector("#draft");restored.value=restored.value.trim();restored.dispatchEvent(new Event("input"))')
    // The attachment warning comes from local storage. Wait for the host's
    // current subscription before the model fixture takes over the socket.
    await until(homeReady+' && testLink.snapshot?.sequence===testLink.subscription')
    console.log('PASS tab image reload, local file notice, thumbnail cleanup and missing image recovery')
  }
  await capture('web-mobile-projectless')
  assert.deepEqual(await evaluate(`(()=>{
    const select=document.getElementById('theme'),before=select.value
    const colors=['grove-light','grove-dark','nord',before].map(id=>{
      select.value=id
      select.dispatchEvent(new Event('change'))
      return getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()
    })
    localStorage.removeItem("grove:theme")
    return colors.slice(0,3)
  })()`),['#ffffff','#111111','#2e3440'])
  if(!network)await testHomeModels({evaluate,capture})
  assert(await evaluate('!document.querySelector("#composer").hidden && document.querySelector("#checkoutPanel").hidden && document.getElementById("referenceFile").hidden && document.documentElement.scrollWidth<=320'))
  await send('Page.reload')
  await until(homeReady)
  await evaluate('document.getElementById("menu").click()')
  await click('History')
  await until('document.getElementById("historyList").innerText.includes("No closed sessions")')
  await evaluate('document.getElementById("historyClose").click()')
  if(!network){
    const archive=join(env.GROVE_CONFIG_DIR,'session-history')
    mkdirSync(archive,{recursive:true})
    for(const provider of ['codex','claude','other']){
      const key='closed-'+provider
      const row={key,provider:provider==='other'?'codex':provider,project:provider==='codex'?'qa':'',
        cwd:provider==='codex'?project:root,projectless_workspace:provider==='other'?2:provider==='claude'?1:null,
        label:'History',title:'Recover '+provider+' draft',roots:[],thread_id:null,
        items:[{type:'userMessage',id:'q',content:[{type:'text',text:'How do I keep the original selection?'}]},
          {type:'agentMessage',id:'progress',phase:'commentary',text:'Checking the saved draft.'},
          {type:'commandExecution',id:'command',command:'echo restored',status:'inProgress',aggregatedOutput:'restored'},
          {type:'commandExecution',id:'test',command:'echo ready',status:'completed',aggregatedOutput:'ready'},
          {type:'agentMessage',id:'a',text:'Restore the **maple** selection in '+provider+'.'}]}
      writeFileSync(join(archive,key+'.json'),JSON.stringify(row))
    }
    await click('History')
    await until('document.querySelectorAll(".historyRow").length===2')
    await evaluate('document.querySelector("#historyQuery").value="maple";document.querySelector("#historyQuery").dispatchEvent(new Event("input"))')
    await until('document.querySelectorAll(".historyRow mark").length===2')
    await capture('mobile-history-results')
    for(const provider of ['codex','claude']){
      await evaluate('[...document.querySelectorAll(".historyRow")].find(b=>b.textContent.includes("'+provider+'")).click()')
      await until('document.querySelector("#historyFeed strong")?.textContent==="maple"')
      assert(await evaluate('document.querySelector("#historyFeed .prompt")?.textContent==="How do I keep the original selection?" && document.querySelector("#historyFeed").innerText.includes("'+provider+'") && !document.querySelector("#reopen").disabled && document.documentElement.scrollWidth<=320'))
      assert.equal(JSON.parse(cli('list')).State.sessions.length,0)
      assert(await evaluate(`(()=>{
        const feed=document.querySelector('#historyFeed'),work=feed.querySelector('.work')
        if(work?.open!==false||work.querySelector('summary').textContent!=='Worked'||
          feed.innerText.includes('Checking the saved draft.')||feed.querySelector('.running,.history-controls,.edit-message'))return false
        work.querySelector('summary').click()
        work.querySelector('.activity summary').click()
        return work.innerText.includes('Checking the saved draft.')&&work.innerText.includes('Tool outcome unknown')&&
          !!work.querySelector('.terminal')&&feed.scrollWidth<=feed.clientWidth
      })()`),'saved work is expandable without replaying a stale tool as live')
      await capture('mobile-history-work-'+provider)
      await evaluate('document.querySelector("#historyFeed .work summary").click()')
      await capture('mobile-history-'+provider)
      await evaluate('document.getElementById("historyBack").click()')
    }
    await evaluate('document.getElementById("historyClose").click()')
    console.log('PASS Codex and Claude archive search, grant filtering and read-only mobile previews')
  }
  await evaluate('document.getElementById("dismiss").click()')
  await until(homeReady)
  await evaluate('document.querySelector("#project-picker").click();document.querySelector("#project-picker-options [role=option]:not(.no-project):not(.project-action)").click()')
  await until('document.getElementById("network").textContent==="Connected" && !document.querySelector("#checkout-picker").hidden && document.getElementById("draft").value==="retained text"')
  await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
  console.log('PASS No project on mobile, retained Home draft, reload and return to checkout')
  if(!network){
    const scope='document.querySelector("#project-picker").click();document.querySelector("#project-picker-options .across").click()'
    await evaluate(scope)
    await until('document.querySelectorAll("#scopeList input").length===2')
    assert.equal(await evaluate('document.querySelectorAll("#scopeList :checked").length'),1)
    await capture('desktop-worktree-scope')
    await evaluate('document.querySelector("#scopeList input:not(:checked)").click();document.querySelector("#cancelScope").click()')
    assert.equal(await evaluate('document.querySelector("#project-picker").textContent'),'qa')
    await send('Emulation.setDeviceMetricsOverride',{width:320,height:568,deviceScaleFactor:1,mobile:true})
    await evaluate(scope)
    await evaluate('document.querySelector("#scopeSearch").value="secondary";document.querySelector("#scopeSearch").dispatchEvent(new Event("input"))')
    assert.equal(await evaluate('document.querySelectorAll("#scopeList input").length'),1)
    await evaluate('document.querySelector("#scopeList input").click()')
    assert(await evaluate('document.querySelector("#scopeCount").textContent==="2 selected" && document.querySelector("#worktreeScope").getBoundingClientRect().right<=320'))
    await capture('mobile-worktree-scope')
    await evaluate('document.querySelector("#applyScope").click()')
    const selected='document.querySelector("#project-picker")?.textContent==="2 worktrees" && document.querySelector("#checkout-picker").hidden && document.querySelector("#draft").value==="retained text"'
    await until(selected)
    await evaluate('testLink.fixture=true;document.getElementById("composer").requestSubmit()')
    assert.deepEqual(await evaluate('testLink.reply.Start.roots'),[project,join(root,'secondary')])
    assert.equal(await evaluate('testLink.reply.Start.prompt'),'retained text')
    await send('Page.reload')
    await until(selected)
    await evaluate(scope)
    await evaluate('document.querySelector("#scopeList input:checked").click();document.querySelector("#applyScope").click()')
    await until('document.querySelector("#project-picker").textContent==="1 worktree" && document.querySelector("#checkout-picker").hidden')
    await evaluate(scope)
    await evaluate('document.querySelector("#cancelScope").click()')
    await evaluate('document.querySelector("#project-picker").click();document.querySelector("#project-picker-options [role=option]:not(.no-project):not(.project-action)").click()')
    await until('document.getElementById("network").textContent==="Connected" && !document.querySelector("#checkout-picker").hidden')
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    console.log('PASS desktop and phone worktree scope, cancel, filter, apply and reload')
  }
  await until('document.querySelector("#checkoutPanel").offsetWidth===336')
  await evaluate('document.querySelector("#paneHide").click()')
  await until('document.querySelector("#checkoutPanel").offsetWidth===0')
  assert(await evaluate('document.activeElement.id==="toggleCheckout"&&document.querySelector("#checkoutPanel").inert'))
  await evaluate('document.querySelector("#toggleCheckout").click()')
  await until('document.querySelector("#checkoutPanel").offsetWidth===336')
  await until('document.querySelector(".category .additions")?.textContent==="+1"')
  await evaluate('document.querySelector(".category button:last-child").click()')
  await evaluate('document.querySelector("#pane button.file").click()')
  await until('document.getElementById("pane")?.innerText.includes("+Grove web QA")')
  await capture('web-category-diff')
  await evaluate('document.getElementById("panel").close()')
  console.log('PASS categorized file totals and working diff')
  await evaluate('document.querySelector("#filesTab").click()')
  // The stem and suffix truncate independently, so innerText can include a newline.
  const visibleFile=name=>until(`[...document.querySelectorAll('#filesPage .treeLabel')].some(label=>
    label.textContent===${JSON.stringify(name)} && label.offsetWidth>0 &&
    label.parentElement.getAttribute('aria-label')===label.textContent)`)
  await visibleFile('sample.txt')
  assert(!await evaluate('document.querySelector("#filesPage").innerText.includes(".git")'))
  if(!network){
    const dir=join(project,'sources')
    mkdirSync(dir)
    for(let i=0;i<51;i++)writeFileSync(join(dir,'entry-'+i+'.txt'),'Entry '+i)
    const longName='conversation_draft_restoration_restart.rs'
    writeFileSync(join(dir,longName),'fixture')
    writeFileSync(join(dir,'file_browser.rs'),'fixture')
    const source='<h1>Display as source</h1>\n'+'楓'.repeat(34000)+'\nLast line'
    writeFileSync(join(dir,'source.html'),source)
    writeFileSync(join(dir,'image.png'),readFileSync(join(root,'preview.png')))
    await until('!!document.querySelector(".treeRow[title=sources]")')
    await click('sources')
    await visibleFile('source.html')
    await visibleFile(longName)
    for(const [name,suffix] of [[longName,'_restart.rs'],['file_browser.rs','_browser.rs']]){
      const bounds=await evaluate(`(()=>{
        const row=document.querySelector(${JSON.stringify('[title="sources/'+name+'"]')})
        const tail=row.querySelector('.treeTail')
        return [tail.textContent,tail.scrollWidth<=tail.clientWidth,
          tail.getBoundingClientRect().right<=row.getBoundingClientRect().right]
      })()`)
      assert.deepEqual(bounds,[suffix,true,true])
    }
    await evaluate('document.querySelector(".treeRow[title=sources]").focus()')
    writeFileSync(join(dir,'added.txt'),'Changed outside the browser')
    await visibleFile('added.txt')
    assert(await evaluate('document.activeElement.title==="sources" && document.activeElement.ariaExpanded==="true"'))
    await capture('web-expanded-directory')
    await click('source.html')
    await until('document.querySelector("#fileViewer pre")?.textContent.endsWith("Last line")')
    assert.equal(await evaluate('document.querySelector("#fileViewer pre").textContent'),source)
    assert(await evaluate('document.querySelector("#fileViewer h1")===null'))
    await click('image.png')
    await until('document.querySelector("#fileViewer img")?.naturalWidth>0')
    assert(await evaluate('document.querySelector("#fileViewer img").naturalWidth<=320'))
    await capture('web-image-viewer')
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    assert(await evaluate('document.getElementById("fileViewer").hidden && document.activeElement.id==="changesTab"'))
    await evaluate('document.querySelector("#filesTab").click()')
    assert(await evaluate('document.querySelector(".treeRow[title=sources]").ariaExpanded==="true"'))
    rmSync(dir,{recursive:true})
    await until('!document.querySelector(".treeRow[title=sources]")')
    console.log('PASS directory polling, retained expansion, file removal, paged UTF-8 source and Escape focus')
  }
  await capture('web-files')
  await click('sample.txt')
  await until('document.querySelector("#fileViewer")?.innerText.includes("Grove web QA")')
  await capture('web-file-viewer')
  await evaluate('document.querySelector("#fileViewer button").click()')
  assert(await evaluate('document.getElementById("fileViewer").hidden&&!document.querySelector("#changesPage").hidden'))
  await click('Git actions')
  await until('document.querySelector("#pane")?.innerText.includes("sample.txt")')
  assert(await evaluate('document.querySelector("#pane .gitLocation .laptop").getBoundingClientRect().width===12'))
  if(!network){
    const staged=()=>execFileSync('git',['-C',project,'diff','--cached','--name-only'],{encoding:'utf8'}).trim()
    await click('Stage')
    await until('document.querySelector("#pane .reviewScope")?.textContent==="sample.txt"')
    assert(await evaluate('document.querySelector("#pane .gitLocation").textContent.startsWith(document.querySelector("#host span").textContent+" · ")'))
    await capture('web-git-review')
    assert.equal(staged(),'')
    writeFileSync(join(project,'additional.txt'),'This file came later')
    await click('Stage file')
    await until('document.querySelector("#pane [role=alert]")?.innerText.includes("changed")')
    assert.equal(staged(),'')
    rmSync(join(project,'additional.txt'))
    await click('Refresh checkout')
    await until('!!document.querySelector("#pane button[title=Stage]")')
    await click('Stage')
    await click('Stage file')
    await until('!!document.querySelector("#pane button[title=Unstage]")')
    assert.equal(staged(),'sample.txt')
    await click('Unstage')
    await click('Unstage file')
    await until('!!document.querySelector("#pane button[title=Stage]")')
    assert.equal(staged(),'')
    assert.equal(readFileSync(join(project,'sample.txt'),'utf8'),'Grove web QA')
    console.log('PASS reviewed single-file staging, stale checkout rejection and unstaging')
  }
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
  await evaluate('document.getElementById("byWorktree").click()')
  assert.match(await evaluate('document.querySelector("#sessions small").innerText'),/qa \/ /)
  await evaluate('document.getElementById("byActivity").click();document.getElementById("grid").click()')
  assert.equal(await evaluate('document.querySelectorAll(".sessionGrid .session").length'),1)
  await evaluate('document.getElementById("panel").close();document.getElementById("railResize").focus()')
  const press=key=>send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,windowsVirtualKeyCode:{ArrowRight:39,Home:36,Escape:27,Tab:9}[key]})
  await press('ArrowRight')
  assert.equal(await evaluate('document.getElementById("rail").offsetWidth'),268)
  await press('Home')
  await evaluate('document.getElementById("workspaceButton").click()')
  assert.match(await evaluate('document.getElementById("switchQuery").getAttribute("aria-activedescendant")'),/^session-/)
  const arrow=(key,modifiers=0)=>send('Input.dispatchKeyEvent',{type:'keyDown',key,code:key,modifiers,windowsVirtualKeyCode:key==='ArrowRight'?39:37})
  const filter=()=>evaluate('document.querySelector("#switchFilters [aria-pressed=true]").textContent')
  await arrow('ArrowRight',8)
  assert.match(await filter(),/^Needs you/)
  await arrow('ArrowRight')
  assert(await evaluate('document.querySelector("#switchScope").textContent.includes("Grove")'))
  assert.match(await filter(),/^Needs you/)
  await arrow('ArrowRight',8)
  assert.match(await filter(),/^Unread/)
  await arrow('ArrowLeft')
  assert(await evaluate('document.querySelector("#switchScope").textContent.includes("All workspaces")'))
  assert.match(await filter(),/^Unread/)
  await arrow('ArrowRight',8)
  assert.match(await filter(),/^All/)
  await send('Input.insertText',{text:'@gro'})
  await arrow('ArrowLeft',8)
  assert.equal(await evaluate('document.getElementById("switchQuery").selectionStart'),3)
  assert.match(await filter(),/^All/)
  await press('Tab')
  assert(await evaluate('document.querySelector("#switchScope").textContent.includes("Grove")'))
  await press('Escape')
  assert.equal(await evaluate('document.getElementById("switchQuery").value'),'@gro')
  await press('Escape')
  await press('Escape')
  await press('ArrowUp')
  assert.match(await evaluate('document.getElementById("switchQuery").getAttribute("aria-activedescendant")'),/^session-/)
  assert(await evaluate('!!document.querySelector("#switchResults [id^=session-] .status")'))
  await capture('switcher-session')
  await evaluate(`(()=>{
    const query=document.querySelector('#switchQuery')
    const title=document.querySelector('#switchResults [id^=session-] .switchTitle').textContent
    query.value='QA '+title+' Grove'
    query.dispatchEvent(new Event('input'))
  })()`)
  assert.equal(await evaluate('document.querySelectorAll("#switchResults [id^=session-]").length'),1,'multi-word context and title search')
  await evaluate('document.getElementById("switchQuery").value="qa";document.getElementById("switchQuery").dispatchEvent(new Event("input"))')
  assert.equal(await evaluate('document.querySelectorAll("#switchResults [id^=session-]").length'),1)
  assert.equal(await evaluate('document.querySelectorAll("#switchResults [data-peer]").length'),0)
  await press('Escape')
  assert.equal(await evaluate('document.getElementById("switchQuery").value'),'')
  await press('Escape')
  await until('document.activeElement.id==="workspaceButton"')
  await evaluate('document.getElementById("railResize").focus()')
  // The workspace switcher uses Command-S on Apple platforms and
  // Control-Shift-S elsewhere, including when the browser runs headless.
  const apple=await evaluate('/Mac|iPad|iPhone/.test(navigator.platform)')
  await send('Input.dispatchKeyEvent',{type:'keyDown',key:apple?'s':'S',code:'KeyS',windowsVirtualKeyCode:83,modifiers:apple?4:10})
  await until('document.activeElement.id==="switchQuery"')
  await press('Escape')
  await until('document.activeElement.id==="railResize"')
  console.log('PASS worktree grouping, session grid, sidebar resizing, shortcut focus and workspace preview')
  await testInteractions({evaluate,click,capture})
  await testLayout({send,evaluate,capture,until})
  await checkMobile({send,evaluate,capture},'chat')
  await send('Page.reload')
  await wait(async()=>await evaluate('document.querySelector("#termBar input")!=null && document.getElementById("network").textContent==="Connected"'))
  assert.deepEqual(JSON.parse(cli('list')).State.sessions,before.sessions)
  assert.deepEqual(await evaluate(`(()=>{
    const select=document.getElementById('theme')
    const canvas=document.querySelector('#terminal canvas'),ctx=canvas.getContext('2d')
    const colors=['grove-light','nord'].map(id=>{
      select.value=id
      select.dispatchEvent(new Event('change'))
      return Array.from(ctx.getImageData(canvas.width-2,canvas.height-2,1,1).data)
    })
    localStorage.removeItem('grove:theme')
    return colors
  })()`),[[255,255,255,255],[46,52,64,255]])
  await capture('web-terminal')
  if(!provider&&!handoff&&!network)await checkMobile({send,evaluate,capture},'terminal')
  await evaluate('document.getElementById("home").click()')
  await until('document.getElementById("draft").value==="retained text"')
  await send('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
  await sleep(200)
  assert(await evaluate('document.documentElement.scrollWidth<=390'))
  await capture('web-mobile')
  if(!network){
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await click('History')
    await until('document.querySelectorAll(".historyRow").length===2')
    await evaluate('[...document.querySelectorAll(".historyRow")].find(b=>b.textContent.includes("claude")).click()')
    await until('document.querySelector("#historyFeed strong")?.textContent==="maple"')
    await capture('web-history')
    await click('Reopen')
    await until('document.querySelector("#historyCanvas").hidden && document.querySelector("#feed").innerText.includes("maple")')
    const opened=JSON.parse(cli('list')).State.sessions.filter(row=>!row[3])
    assert.equal(opened.length,1)
    assert.equal(opened[0][2],root)
    console.log('PASS explicit reopen of a projectless Claude record from a project')
    await evaluate('document.querySelector("#sessions .session[aria-current=true]+.sessionDone").click()')
    await until('document.getElementById("home").getAttribute("aria-current")==="true" && !document.querySelector("#sessions .session[aria-current=true]")')
    assert.deepEqual(JSON.parse(cli('list')).State.sessions,before.sessions)
    assert(!await evaluate('document.querySelector("#notice").textContent.includes("no longer available")'))
    console.log('PASS host-confirmed Done on the reopened QA session returned to Home')
    const added=join(root,'another-repo')
    execFileSync('git',['init','-q',added])
    const registration=async()=>{
      await evaluate('document.querySelector("#project-picker").click()')
      await until('!!document.querySelector("#project-picker-options .add-project")')
      await evaluate('document.querySelector("#project-picker-options .add-project").click()')
      await until('!!document.querySelector("#panel[open] .registration")')
    }
    await registration()
    await click('Cancel')
    assert.deepEqual(JSON.parse(cli('list')).State.projects,[project])
    await registration()
    await evaluate('document.querySelector(".registration input").value="relative";document.querySelector(".registration").requestSubmit()')
    await until('document.querySelector(".registration [role=alert]")?.textContent.includes("absolute checkout path")')
    await capture('web-registration-error')
    assert.deepEqual(JSON.parse(cli('list')).State.projects,[project])
    await evaluate('document.querySelector(".registration input").value='+JSON.stringify(added)+';document.querySelectorAll(".registration input")[1].value="Second project";document.querySelector(".registration").requestSubmit()')
    await until('document.querySelector("#project-picker").textContent==="Second project" && document.querySelector("#network").textContent==="Connected"')
    assert.deepEqual(JSON.parse(cli('list')).State.projects.sort(),[project,added].sort())
    assert.equal(await evaluate('document.querySelector("#checkout").value'),added)
    await capture('web-registered-project')
    console.log('PASS host project registration, cancellation, validation and checkout selection')
  }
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
    const [session,,checkout,primaryProject]=recovered.sessions[0]
    const target={generation:recovered.generation,session,project:primaryProject,checkout,turn:null,revision:''}
    const result=execFileSync(bin,['server','request'],{env,encoding:'utf8',timeout:10000,
      input:JSON.stringify({target,op:'Inspect',id:''})})
    const rows=JSON.parse(result).State.conversation.items
    if(liveScope){
      const paths=[checkout,...recovered.session_roots[session]]
      assert.deepEqual(paths.map(path=>realpathSync(path)).sort(),
        [project,join(root,'secondary'),join(root,'third')].map(path=>realpathSync(path)).sort())
    }
    for(const word of replies)assert(rows.some(row=>row.type==='agentMessage'&&row.text?.split('<grove-review-summary>')[0].trim()===word))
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
