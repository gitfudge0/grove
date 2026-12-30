import assert from 'node:assert/strict'

// Exercise the real composer, AudioWorklet and browser edit history without
// requesting a physical microphone or requiring a model download in CI.
export async function testDictation({evaluate,send,until,capture}){
  const gesture=async expression=>{
    const {exceptionDetails}=await send('Runtime.evaluate',{expression,userGesture:true})
    assert(!exceptionDetails,exceptionDetails?.exception?.description)
  }
  const start=()=>gesture('document.getElementById("dictate").click()')
  const live='document.getElementById("dictationPreview").textContent.includes("how the draft survives")'
  const original='Yes, please check '
  const words='how the draft survives a reconnect and add a regression test.'
  await gesture(`(()=>{
    const media=navigator.mediaDevices,RealWorker=window.Worker,realFetch=window.fetch
    const context=new AudioContext()
    const oscillator=context.createOscillator()
    oscillator.start()
    const fixture=window.speechFixture={downloads:0,checks:0,close:()=>{
      context.close()
      window.Worker=RealWorker
      window.fetch=realFetch
      localStorage.removeItem("grove:speech")
      delete media.getUserMedia
      delete window.speechFixture
    }}
    window.fetch=async (...args)=>{
      if(args[0]!=='/speech/check')return realFetch(...args)
      fixture.checks++
      const data=await (await realFetch('/speech/catalog',{method:'POST'})).json()
      data.files.find(f=>f.name==='en-ru-uk.tzf.gz').blob='f'.repeat(40)
      return Response.json(data)
    }
    media.getUserMedia=async()=>{
      if(fixture.error)throw new DOMException('',fixture.error)
      const destination=context.createMediaStreamDestination()
      oscillator.connect(destination)
      fixture.track=destination.stream.getAudioTracks()[0]
      if(fixture.pending)await new Promise(resolve=>{fixture.grant=resolve})
      return destination.stream
    }
    window.Worker=class {
      constructor(url){
        if(url!=='/dictation-worker.js'||!fixture.simulate)return new RealWorker(url)

      }
      terminate(){this.closed=true}
      postMessage(samples){
        if(this.closed)return
        if(samples?.install){
          fixture.downloads++
          return this.onmessage({data:fixture.fail?{error:'invalid'}:{installed:true}})
        }
        if(samples?.code){
          fixture.code=samples.code
          return this.onmessage({data:{ready:true}})
        }
        if(samples&&!(samples instanceof Float32Array))throw Error('Invalid audio format')
        const text=fixture.silent?'':${JSON.stringify(words)}
        this.onmessage({data:samples?{partial:text}:{final:text}})
      }
    }
    const draft=document.getElementById('draft')
    draft.value=${JSON.stringify(original)}
    draft.dispatchEvent(new Event('input'))
  })()`)
  try{
    const prompt='!document.getElementById("downloadDictation").hidden'
    await start()
    await until(prompt)
    assert.deepEqual(await evaluate('[speechFixture.downloads,!!speechFixture.track,document.activeElement.id]'),[0,false,'declineDictation'])
    await capture('dictation-download')
    await gesture('document.getElementById("declineDictation").click();speechFixture.simulate=true')
    assert.deepEqual(await evaluate('[draft.value,draft.readOnly,speechFixture.downloads,document.activeElement.id]'),[original,false,0,'draft'])
    await start()
    await until(prompt)
    await gesture('document.getElementById("downloadDictation").click()')
    await until("speechDialog.open&&speechLanguage.value==='en'&&!speechInstall.hidden")
    assert.equal(await evaluate('speechFixture.downloads'),0)
    await capture('speech-settings-first')
    await gesture('speechInstall.click()')
    await until("speechState.textContent==='Installed'")
    await gesture("speechLanguage.value='ru';speechLanguage.dispatchEvent(new Event('change'))")
    assert.equal(await evaluate('speechInstall.hidden'),true)
    await gesture("speechLanguage.value='hi';speechLanguage.dispatchEvent(new Event('change'));speechInstall.click()")
    await until("speechState.textContent==='Installed'&&speechPacks.childElementCount===2")
    await capture('speech-settings-multiple')
    await gesture("speechRemove.click();speechConfirm.click()")
    assert.equal(await evaluate('speechPacks.childElementCount'),1)
    await gesture("speechLanguage.value='en';speechLanguage.dispatchEvent(new Event('change'));checkSpeech.click()")
    await until("speechState.textContent==='Update available'")
    await capture('speech-settings-update')
    assert.deepEqual(await evaluate('[speechFixture.downloads,speechFixture.checks,!!speechFixture.track]'),[2,1,false])
    await gesture("speechFixture.fail=true;speechInstall.click()")
    assert.equal(await evaluate('speechState.textContent'),'Update available')
    await gesture("speechFixture.fail=false;speechInstall.click();speechOn.click();speechOff.click()")
    assert.equal(await evaluate('speechState.textContent'),'Installed')
    await gesture('closeSpeech.click()')
    assert.deepEqual(await evaluate('[draft.value,!!speechFixture.track,speechFixture.checks]'),[original,false,1])
    await start()
    await until(live)
    assert.equal(await evaluate('speechFixture.code'),'en')
    assert.deepEqual(await evaluate(`[
      draft.value,draft.readOnly,document.getElementById('send').disabled,
      document.getElementById('dictate').getAttribute('aria-label'),
      Object.values(sessionStorage).some(s=>s.includes('how the draft survives'))
    ]`),[original,true,true,'Finish dictation',false])
    for(const width of [1360,360,320]){
      await send('Emulation.setDeviceMetricsOverride',{width,height:820,deviceScaleFactor:1,mobile:width<820})
      await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
      assert(await evaluate(`(()=>{
        const rect=id=>document.getElementById(id).getBoundingClientRect()
        const mic=rect('dictate'),cancel=rect('cancelDictation'),send=rect('send')
        return !!mic.width&&mic.right<=send.left&&cancel.right<=mic.left&&
          rect('access').height<=40&&rect('dictationPreview').height>=40&&
          (innerWidth>520||rect('access').bottom<=mic.top)&&
          (innerWidth!==360||rect('dictationWave').width>0)&&
          cancel.y===mic.y&&send.right<=rect('composer').right&&document.documentElement.scrollWidth<=innerWidth
      })()`),'Recording controls fit at '+width)
      await capture('dictation-live-'+width)
    }
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await start()
    await until('!draft.readOnly')
    assert.deepEqual(await evaluate('[draft.value,speechFixture.track.readyState]'),[original+words,'ended'])
    await evaluate("document.execCommand('undo')")
    assert.equal(await evaluate('draft.value'),original)
    await evaluate("draft.value='(draft)';draft.setSelectionRange(1,6);draft.dispatchEvent(new Event('input'))")
    await start()
    await until(live)
    await start()
    await until('!draft.readOnly')
    assert.equal(await evaluate('draft.value'),'('+words+')')
    await evaluate("document.getElementById('undoDictation').click()")
    assert.equal(await evaluate('draft.value'),'(draft)')
    await evaluate("draft.value="+JSON.stringify(original)+";draft.setSelectionRange(0,3);draft.dispatchEvent(new Event('input'))")
    await start()
    await until(live)
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    assert.deepEqual(await evaluate('[draft.value,draft.selectionStart,draft.selectionEnd,speechFixture.track.readyState]'),[original,0,3,'ended'])
    await start()
    await until(live)
    await evaluate("speechFixture.track.dispatchEvent(new Event('ended'))")
    await until('!draft.readOnly')
    assert.equal(await evaluate('draft.value'),original)
    for(const [error,expected] of [['NotAllowedError','blocked'],['NotFoundError','No microphone'],['NotReadableError','unavailable']]){
      await evaluate('speechFixture.error='+JSON.stringify(error))
      await start()
      await until('document.getElementById("dictationStatus").textContent.includes('+JSON.stringify(expected)+')')
      assert.equal(await evaluate('draft.value'),original)
      if(error==='NotFoundError')await capture('dictation-missing')
    }
    await evaluate('speechFixture.error=null;speechFixture.pending=true')
    await start()
    await until('!!speechFixture.grant')
    await evaluate("document.getElementById('cancelDictation').click();speechFixture.grant()")
    await until("speechFixture.track.readyState==='ended'")
    assert.equal(await evaluate('draft.value'),original)
    await evaluate('speechFixture.pending=false;speechFixture.silent=true')
    await start()
    await until('!document.getElementById("dictationMeter").hidden')
    await start()
    await until('document.getElementById("dictationStatus").textContent.includes("No speech")')
    assert.equal(await evaluate('draft.value'),original)
    console.log('PASS browser dictation with synthetic microphone, local preview, finish, undo, cancel, device loss and silence')
  }finally{
    await evaluate("speechFixture.close();draft.value='';draft.dispatchEvent(new Event('input'))")
  }
}
