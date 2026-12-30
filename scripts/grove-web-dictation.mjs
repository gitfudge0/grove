import assert from 'node:assert/strict'

// Exercise the real composer, AudioWorklet and browser edit history without
// requesting a physical microphone or requiring a model download in CI.
export async function testDictation({evaluate,send,until,capture}){
  const gesture=async expression=>{
    const {exceptionDetails}=await send('Runtime.evaluate',{expression,userGesture:true})
    assert(!exceptionDetails,exceptionDetails?.exception?.description)
  }
  const start=()=>gesture('document.getElementById("dictate").click()')
  const live='document.getElementById("dictationPreview").textContent.includes("and flag any missing tests")'
  const original='Review the changes'
  const words='and flag any missing tests.'
  const feedback=async (glyph,notice=null)=>{
    assert.deepEqual(await evaluate(`[
      !!document.querySelector('#dictate .${glyph}'),
      !!document.getElementById('dictationFeedback').getClientRects().length,
      !!document.querySelector('#dictationStatus .${notice||'icon'}'),
      !!document.getElementById('dictationStatus').textContent
    ]`),[true,!!notice,!!notice,!!notice])
  }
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
          if(fixture.prepare){
            fixture.ready=()=>this.onmessage({data:{ready:true}})
            return
          }
          return this.onmessage({data:{ready:true}})
        }
        if(samples&&!(samples instanceof Float32Array))throw Error('Invalid audio format')
        const text=fixture.silent?'':${JSON.stringify(words)}
        if(!samples&&fixture.finish){
          fixture.complete=()=>this.onmessage({data:{final:text}})
          return
        }
        if(!samples&&fixture.recognitionError)return this.onerror()
        this.onmessage({data:samples?{partial:text.replace(/\\.$/,'')}:{final:text}})
      }
    }
    const draft=document.getElementById('draft')
    draft.value=${JSON.stringify(original)}
    draft.dispatchEvent(new Event('input'))
  })()`)
  try{
    await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'dark'}]})
    await feedback('composer-mic')
    assert.deepEqual(await evaluate(`['#addContext .composer-paperclip','#dictate .composer-mic','#send .composer-send']
      .map(selector=>document.querySelector(selector)?.getBoundingClientRect().width)`),[14,14,14])
    await capture('dictation-ready')
    const prompt='!document.getElementById("downloadDictation").hidden'
    await start()
    await until(prompt)
    assert.deepEqual(await evaluate('[speechFixture.downloads,!!speechFixture.track,document.activeElement.id]'),[0,false,'declineDictation'])
    await feedback('composer-mic','status-warning')
    await capture('dictation-download')
    await send('Emulation.setDeviceMetricsOverride',{width:360,height:820,deviceScaleFactor:1,mobile:true})
    assert(await evaluate(`(()=>{
      const rect=id=>document.getElementById(id).getBoundingClientRect()
      return rect('dictationStatus').bottom<=rect('declineDictation').top&&
        rect('declineDictation').top===rect('downloadDictation').top&&rect('downloadDictation').right<=innerWidth
    })()`),'Narrow setup actions stay together below the warning')
    await capture('dictation-download-360')
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await gesture('document.getElementById("declineDictation").click();speechFixture.simulate=true')
    assert.deepEqual(await evaluate('[draft.value,draft.readOnly,speechFixture.downloads,document.activeElement.id]'),[original,false,0,'draft'])
    await start()
    await until(prompt)
    await gesture('document.getElementById("downloadDictation").click()')
    await until("speechDialog.open&&speechLanguage.value==='en'&&!speechInstall.hidden")
    assert.equal(await evaluate('speechFixture.downloads'),0)
    await capture('speech-settings-first')
    await gesture('speechInstall.click()')
    await until("speechState.textContent==='Ready'")
    await gesture('speechLanguage.click()')
    assert.equal(await evaluate('speechLanguages.childElementCount'),94)
    await gesture("speechSearch.value='Russian';speechSearch.dispatchEvent(new Event('input'))")
    assert.deepEqual(await evaluate("Array.from(speechLanguages.querySelectorAll('button'),b=>b.dataset.code)"),['ru','uz-Latin-Russian'])
    await gesture('speechLanguages.querySelector("button").click()')
    assert.equal(await evaluate('speechLanguage.value'),'ru')
    assert.equal(await evaluate('speechInstall.hidden'),true)
    await gesture("speechLanguage.click();speechLanguages.querySelector('[data-code=hi]').click();speechInstall.click()")
    await until("speechState.textContent==='Ready'&&speechPacks.childElementCount===2")
    await capture('speech-settings-multiple')
    await gesture('checkSpeech.click()')
    await until("!!speechPacks.querySelector('.primary')")
    await gesture("speechFixture.fail=true;speechPacks.querySelector('.primary').click()")
    assert.match(await evaluate('speechMessage.textContent'),/English installation failed/)
    assert.deepEqual(await evaluate('[speechState.textContent,speechInstall.hidden]'),['Ready',true])
    await gesture("speechRemove.click();speechConfirm.click()")
    assert.equal(await evaluate('speechPacks.childElementCount'),1)
    await gesture("speechLanguage.click();speechLanguages.querySelector('[data-code=en]').click()")
    await until("speechState.textContent==='Update available'")
    assert.equal(await evaluate("speechPacks.querySelectorAll('.primary').length"),0)
    assert.equal(await evaluate("speechTotal.textContent"),'34 MiB in this browser')
    await capture('speech-settings-update')
    assert.deepEqual(await evaluate('[speechFixture.downloads,speechFixture.checks,!!speechFixture.track]'),[3,1,false])
    await gesture("speechFixture.fail=true;speechInstall.click()")
    assert.equal(await evaluate('speechState.textContent'),'Update available')
    await gesture("speechFixture.fail=false;speechInstall.click();speechOn.click();speechOff.click()")
    assert.equal(await evaluate('speechState.textContent'),'Ready')
    await gesture('closeSpeech.click()')
    assert.deepEqual(await evaluate('[draft.value,!!speechFixture.track,speechFixture.checks]'),[original,false,1])
    await evaluate('speechFixture.prepare=true')
    await start()
    await until('!!speechFixture.ready')
    await feedback('status-working')
    await capture('dictation-preparing')
    await evaluate('speechFixture.prepare=false;speechFixture.ready()')
    await until(live)
    await feedback('check')
    assert.equal(await evaluate('speechFixture.code'),'en')
    assert.deepEqual(await evaluate(`[
      draft.value,draft.readOnly,document.getElementById('send').disabled,
      document.getElementById('dictate').getAttribute('aria-label'),
      Object.values(sessionStorage).some(s=>s.includes('and flag any missing tests'))
    ]`),[original,true,true,'Finish dictation',false])
    for(const width of [1360,768,640,520,420,360,320]){
      await send('Emulation.setDeviceMetricsOverride',{width,height:820,deviceScaleFactor:1,mobile:width<820})
      await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
      assert(await evaluate(`(()=>{
        const rect=id=>document.getElementById(id).getBoundingClientRect()
        const mic=rect('dictate'),cancel=rect('cancelDictation'),send=rect('send')
        const round=id=>{const b=rect(id),style=getComputedStyle(document.getElementById(id))
          const border=parseFloat(style.borderTopWidth)+parseFloat(style.borderBottomWidth)
          return b.width===b.height-border&&(!border||style.backgroundClip==='padding-box')}
        return round('dictate')&&round('send')&&!!mic.width&&mic.right<=send.left&&cancel.right<=mic.left&&
          rect('access').height<=40&&rect('dictationPreview').height>=40&&
          ['access','currentModel','addContext'].every(id=>Math.abs(rect(id).y+rect(id).height/2-mic.y-mic.height/2)<1)&&
          rect('currentModel').width>0&&rect('access').right<=rect('addContext').left&&
          cancel.y===mic.y&&send.right<=rect('composer').right&&document.documentElement.scrollWidth<=innerWidth
      })()`),'Recording controls fit at '+width)
      await capture('dictation-live-'+width)
    }
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('speechFixture.finish=true')
    await start()
    await until('!!speechFixture.complete')
    await feedback('status-working')
    assert(await evaluate(live),'Finishing keeps provisional text visible')
    await capture('dictation-finishing')
    await evaluate('speechFixture.finish=false;speechFixture.complete()')
    await until('!draft.readOnly')
    assert.deepEqual(await evaluate('[draft.value,speechFixture.track.readyState]'),[original+' '+words,'ended'])
    await feedback('composer-mic')
    await capture('dictation-finished')
    await evaluate("document.execCommand('undo')")
    assert.equal(await evaluate('draft.value'),original)
    await feedback('composer-mic')
    await capture('dictation-undone')
    await evaluate("draft.value='(draft)';draft.setSelectionRange(1,6);draft.dispatchEvent(new Event('input'))")
    await start()
    await until(live)
    await start()
    await until('!draft.readOnly')
    assert.equal(await evaluate('draft.value'),'('+words+')')
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'z',code:'KeyZ',modifiers:2,windowsVirtualKeyCode:90,commands:['Undo']})
    assert.equal(await evaluate('draft.value'),'(draft)')
    await evaluate("draft.value="+JSON.stringify(original)+";draft.setSelectionRange(0,3);draft.dispatchEvent(new Event('input'))")
    await start()
    await until(live)
    await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    assert.deepEqual(await evaluate('[draft.value,draft.selectionStart,draft.selectionEnd,speechFixture.track.readyState]'),[original,0,3,'ended'])
    await feedback('composer-mic')
    await capture('dictation-canceled')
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
      await feedback('mic-off','status-failed')
      if(error==='NotAllowedError')await capture('dictation-blocked')
      if(error==='NotFoundError')await capture('dictation-missing')
    }
    await evaluate('speechFixture.error=null;speechFixture.pending=true')
    await start()
    await until('!!speechFixture.grant')
    await feedback('status-working')
    await capture('dictation-opening')
    await evaluate("document.getElementById('cancelDictation').click();speechFixture.grant()")
    await until("speechFixture.track.readyState==='ended'")
    assert.equal(await evaluate('draft.value'),original)
    await evaluate('speechFixture.pending=false;speechFixture.silent=true')
    await start()
    await until('!document.getElementById("dictationMeter").hidden')
    await start()
    await until('document.getElementById("dictationStatus").textContent.includes("No speech")')
    assert.equal(await evaluate('draft.value'),original)
    await feedback('mic-off','status-warning')
    await capture('dictation-silent')
    await evaluate('speechFixture.silent=false;speechFixture.recognitionError=true')
    await start()
    await until(live)
    await feedback('check')
    await start()
    await until('!draft.readOnly')
    assert.equal(await evaluate('draft.value'),original)
    await feedback('mic-off','status-failed')
    await capture('dictation-recognition-error')
    console.log('PASS browser dictation with synthetic microphone, local preview, finish, undo, cancel, device loss and silence')
  }finally{
    await send('Emulation.setEmulatedMedia',{features:[]})
    await evaluate("speechFixture.close();draft.value='';draft.dispatchEvent(new Event('input'))")
  }
}
