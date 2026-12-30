// One browser recording belongs to one draft and selection. Never write
// provisional speech into the textarea, draft storage or a provider command.
function insertion({text,start,end},words){
  const left=start&&!/[\s([{]/.test(text[start-1])?' ':''
  const right=end<text.length&&!/[\s.,;:!?)\]}]/.test(text[end])?' ':''
  return left+words.trim()+right
}
function microphoneError(error){
  switch(error.name){
    case 'NotAllowedError':
    case 'SecurityError':return 'Microphone access blocked. Allow access in settings, then try again.'
    case 'NotFoundError':return 'No microphone found. Connect a microphone and try again.'
    case 'NotReadableError':return 'Microphone unavailable. Check the input or close other audio apps and retry.'
    default:return 'Could not open the microphone. Check your audio settings and retry.'
  }
}

export function setupDictation({$,icon,owner,updateSend,speechSettings}){
  const draft=$('draft'),mic=$('dictate'),form=$('composer')
  const preview=$('dictationPreview'),status=$('dictationStatus'),cancel=$('cancelDictation')
  const levels=Array.from({length:15},()=>document.createElement('i'))
  $('dictationWave').replaceChildren(...levels)
  const download=$('downloadDictation'),decline=$('declineDictation')
  let active
  function setMode(mode,message=''){
    const recording=mode==='listening',prompting=mode==='consent'
    const retry=mode==='error'||mode==='warning'
    const busy=mode==='preparing'||mode==='finishing'
    download.hidden=decline.hidden=!prompting
    mic.replaceChildren(icon(recording?'check':busy?'status-working':retry?'mic-off':'composer-mic'))
    mic.setAttribute('aria-label',recording?'Finish dictation':mode==='preparing'?'Preparing dictation':
      mode==='finishing'?'Finishing dictation':retry?'Retry dictation':'Start dictation')
    mic.disabled=!!active&&!recording
    cancel.hidden=!active||prompting
    $('dictationMeter').hidden=!recording
    form.classList.toggle('dictating',!!active)
    status.replaceChildren()
    if(message)status.append(icon(mode==='error'?'status-failed':'status-warning'),message)
    draft.readOnly=!!active
    $('addContext').disabled=!!active
    if(!active){
      preview.replaceChildren()
      preview.hidden=true
    }
  }
  function releaseAudio(run){
    run.stream?.getTracks().forEach(track=>track.stop())
    run.stream=null
    run.input?.disconnect()
    run.input=null
    run.context?.close().catch(()=>{})
    run.context=null
    clearInterval(run.timer)
  }
  function end(run,{message='',warning='',words='',focus=true}={}){
    if(!run||active!==run)return
    active=null
    clearTimeout(run.timeout)
    releaseAudio(run)
    run.worker?.terminate()
    const valid=owner()===run.owner&&draft.value===run.text
    if(valid&&(message||warning))setMode(warning?'warning':'error',warning||message)
    else setMode('idle')
    if(valid&&focus){
      draft.focus({preventScroll:true})
      draft.setSelectionRange(run.start,run.end,run.direction)
      if(words.trim()){
        const value=insertion(run,words)
        // Like newline.js, preserve the browser's own one-edit undo stack.
        if(!document.execCommand?.('insertText',false,value)){
          draft.setRangeText(value,run.start,run.end,'end')
          draft.dispatchEvent(new Event('input',{bubbles:true}))
        }
      }
    }
    updateSend()
  }
  function reset(){
    if(active)end(active,{focus:false})
    else setMode('idle')
  }
  function paint(run,words){
    if(run.shown===words)return
    run.shown=words
    preview.hidden=!words.trim()
    if(preview.hidden)return
    const mark=document.createElement('span')
    mark.textContent=insertion(run,words)
    preview.replaceChildren(run.text.slice(0,run.start),mark,run.text.slice(run.end))
    const box=preview.getBoundingClientRect(),line=mark.getBoundingClientRect()
    if(line.bottom>box.bottom)preview.scrollTop+=line.bottom-box.bottom
    else if(line.bottom<box.top)preview.scrollTop=0
  }
  function audio(run,samples){
    if(active!==run)return
    if(!samples){
      releaseAudio(run)
      run.worker.postMessage(null)
      return
    }
    // Bound the queue if decoding cannot keep up with the input device.
    if(++run.pending>30){
      end(run,{message:'Dictation fell behind. Try a shorter recording.'})
      return
    }
    let energy=0
    for(const value of samples)energy+=value*value
    levels.push(levels.shift())
    levels.at(-1).style.height=Math.min(18,2+Math.sqrt(energy/samples.length)*180)+'px'
    $('dictationWave').append(levels.at(-1))
    run.worker.postMessage(samples,[samples.buffer])
  }
  async function listen(run){
    try{
      // Enumeration can be empty before permission is granted. The actual
      // capture request distinguishes an absent input from denied permission.
      mic.setAttribute('aria-label','Opening microphone')
      const stream=await navigator.mediaDevices.getUserMedia({audio:true})
      if(active!==run){
        stream.getTracks().forEach(track=>track.stop())
        return
      }
      run.stream=stream
      const track=stream.getAudioTracks()[0]
      if(!track||track.readyState==='ended')throw new DOMException('','NotFoundError')
      track.onended=()=>end(run,{message:'Microphone disconnected. Reconnect it and retry.'})
      const context=run.context
      const source=context.createMediaStreamSource(stream)
      const input=run.input=new AudioWorkletNode(context,'dictation-input',{channelCount:1,channelCountMode:'explicit'})
      input.onprocessorerror=()=>end(run,{message:'Audio input failed. Try recording again.'})
      input.port.onmessage=event=>audio(run,event.data)
      // Keep native sample rates for browsers that cannot join streams
      // across contexts. Low-pass before the worklet converts to 16 kHz.
      let node=source
      if(context.sampleRate>16000){
        for(const q of [0.5412,1.3066]){
          const filter=context.createBiquadFilter()
          filter.frequency.value=7000
          filter.Q.value=20*Math.log10(q)
          node=node.connect(filter)
        }
      }
      node.connect(input)
      // The processor writes no output, so the speaker remains silent.
      input.connect(context.destination)
      context.onstatechange=()=>{
        if(run.context&&context.state!=='running'&&!run.finishing)
          end(run,{message:'Audio was interrupted. Start dictation again.'})
      }
      const started=performance.now()
      const clock=()=>{
        const seconds=Math.floor((performance.now()-started)/1000)
        $('dictationTime').textContent=Math.floor(seconds/60)+':'+String(seconds%60).padStart(2,'0')
      }
      clock()
      run.timer=setInterval(clock,500)
      for(const bar of levels)bar.style.height='2px'
      setMode('listening')
      mic.focus({preventScroll:true})
    }catch(error){end(run,{message:microphoneError(error)})}
  }
  function loadingTimeout(run){
    run.timeout=setTimeout(()=>end(run,{message:'Model loading timed out. Try dictation again.'}),160000)
  }
  decline.onclick=()=>end(active)
  download.onclick=()=>speechSettings.open(!!active?.repair)
  async function start(){
    const id=owner()
    if(!id||document.hidden)return
    if(!isSecureContext||!navigator.mediaDevices?.getUserMedia||!window.AudioWorkletNode||
        !window.AudioContext||!window.WebAssembly||!window.DecompressionStream){
      setMode('error',!isSecureContext?'Dictation requires HTTPS or localhost.':'This browser does not support local dictation.')
      return
    }
    const run=active={owner:id,text:draft.value,start:draft.selectionStart,end:draft.selectionEnd,
      direction:draft.selectionDirection,pending:0}
    const model=speechSettings.configuration()
    if(!model?.files){
      setMode('consent','Download a language model to dictate.')
      decline.focus({preventScroll:true})
      updateSend()
      return
    }
    setMode('preparing')
    loadingTimeout(run)
    cancel.focus({preventScroll:true})
    updateSend()
    try{
      const context=run.context=new AudioContext()
      // Resume during the click, before waiting on model or worklet I/O.
      await Promise.all([context.resume(),context.audioWorklet.addModule('/dictation-audio.js')])
      if(active!==run)return
      const worker=run.worker=new Worker('/dictation-worker.js')
      worker.onerror=()=>end(run,{message:'Couldn’t transcribe the recording. Try dictating again.'})
      worker.onmessage=({data})=>{
        if(active!==run)return
        if(data.error){
          releaseAudio(run)
          clearTimeout(run.timeout)
          worker.terminate()
          run.repair=true
          setMode('consent',data.error)
          decline.focus({preventScroll:true})
        }
        else if(data.ready){clearTimeout(run.timeout);listen(run)}
        else if(data.final!==undefined){
          if(!data.final.trim())end(run,{warning:'No speech detected. Try speaking closer to the microphone.'})
          else end(run,{words:data.final})
        }else{
          run.pending--
          paint(run,data.partial)
        }
      }
      worker.postMessage({code:model.code,files:model.files})
    }catch{end(run,{message:'Could not prepare audio. Check your browser settings and retry.'})}
  }
  mic.onclick=()=>{
    if(!active)return start()
    const run=active
    run.finishing=true
    setMode('finishing')
    cancel.focus({preventScroll:true})
    // Flush the last partial audio quantum before asking TinyASR to finish.
    run.stream.getTracks().forEach(track=>track.stop())
    run.input.port.postMessage('finish')
    run.timeout=setTimeout(()=>end(run,{message:'Dictation timed out. Try recording again.'}),10000)
  }
  cancel.onclick=()=>end(active)
  document.addEventListener('keydown',event=>{
    if(active&&event.key==='Escape'&&!event.isComposing){
      event.preventDefault()
      event.stopImmediatePropagation()
      end(active)
    }
  },true)
  document.addEventListener('visibilitychange',()=>{if(document.hidden&&active)reset()})
  window.addEventListener('pagehide',reset)
  draft.addEventListener('input',()=>{if(active||status.textContent)reset()})
  new ResizeObserver(()=>{if(active&&!form.getClientRects().length)reset()}).observe(form)
  return {
    reset,
    busy:()=>!!active,
    sync(){
      if(active&&(owner()!==active.owner||draft.value!==active.text))reset()
      if(!active)mic.disabled=!owner()
    }
  }
}
