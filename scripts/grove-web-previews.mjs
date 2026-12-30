import assert from 'node:assert/strict'

// Exercise the actual renderer and transfer verifier on the isolated fixture socket.
async function fixture(){
  const canvas=document.createElement('canvas')
  canvas.width=980;canvas.height=400
  const c=canvas.getContext('2d')
  c.fillStyle='#f1f5ef';c.fillRect(0,0,980,400)
  c.font='bold 32px sans-serif';c.fillStyle='#16473c';c.fillText('Weekly signups',43,62)
  for(const [i,v] of [180,240,210,260,320,480].entries()){
    c.fillStyle=i===5?'#166856':'#a8ccbf'
    c.fillRect(48+i*153,350-v/2,110,v/2)
    c.fillStyle='#16473c';c.font='23px sans-serif';c.fillText(String(v),81+i*153,332-v/2)
  }
  const data=canvas.toDataURL().split(',')[1]
  const bytes=Uint8Array.from(atob(data),c=>c.charCodeAt(0))
  const sha256=[...new Uint8Array(await crypto.subtle.digest('SHA-256',bytes))]
  window.previewReads=0
  const original=testLink.send,oldDraft=draft.value
  testLink.send=function(message){
    const {sequence,request}=JSON.parse(message),id=request.op.Artifacts?.Read?.id
    const respond=response=>queueMicrotask(()=>this.onmessage({data:JSON.stringify({version:1,sequence,response})}))
    if(id?.startsWith('preview:')){
      window.previewReads++
      if(id.endsWith('retry')&&!window.readyPreview)return respond({Error:'Image missing'})
      return respond({Artifacts:{Chunk:{id,offset:0,total:bytes.length,sha256,data}}})
    }
    if(request.op.Repository?.Browse?.[0]?.File==='signups.csv'){
      return respond({Repository:[JSON.stringify({text:'Week,Count',next:null}),'',[]]})
    }
    return original.call(this,message)
  }
  window.restorePreviewSocket=()=>{testLink.send=original;draft.value=oldDraft}
  window.showPreviewSamples=(provider,gallery=false)=>{
    const m=structuredClone(sessionFixture),c=m.response.State.conversation
    const text='🌱 **Signups rose 50%** in week six.\n\n[![Chart](chart.png)](signups.csv)\n\nThe previous week had 320 signups.'
    const start=text.indexOf('[!'),end=text.indexOf('\n',start)
    const reply={type:'agentMessage',id:'result',text,grovePreviews:[{start,end,alt:'Weekly signups',id:'preview:'+provider,source:'signups.csv'}]}
    draft.value='Preserve this draft'
    window.readyPreview=false
    if(gallery){
      reply.text='';reply.grovePreviews=[]
      for(const name of ['a','b','c','retry','private']){
        const start=reply.text.length
        reply.text+='![Chart]('+name+'.png)'
        const span={start,end:reply.text.length,alt:name}
        if(name==='private')span.restricted=true
        else span.id='preview:'+provider+':'+name
        reply.grovePreviews.push(span);reply.text+='\n'
      }
    }
    Object.assign(c,{provider,epoch:77,revision:gallery?980:978,periods:[],items:[
      {type:'userMessage',id:'ask',text:'How did signups change?'},reply]})
    window.refreshPreviewReply=()=>{
      reply.text+=' More details.'
      c.revision++
      testLink.onmessage({data:JSON.stringify(m)})
    }
    testLink.onmessage({data:JSON.stringify(m)})
  }
}

export async function testPreviews({send,evaluate,capture,until}){
  assert(await evaluate('testLink.fixture'))
  const act=expr=>evaluate('(()=>{const $=s=>document.querySelector(s);'+expr+'})()')
  await evaluate('('+fixture.toString()+')()')
  try{
    for(const provider of ['codex','claude']){
      const width=provider==='codex'?1360:360
      await send('Emulation.setDeviceMetricsOverride',{width,height:820,deviceScaleFactor:1,mobile:width===360})
      await evaluate('showPreviewSamples("'+provider+'")')
      await until('!!document.querySelector("#feed .previewOpen img")')
      assert(await act("return $('#feed .prose strong').textContent==='Signups rose 50%'&&!$('#feed .prose').textContent.includes('![')&&$('#feed .previewOpen').getBoundingClientRect().right<=innerWidth"))
      await capture('web-agent-preview-'+provider)
      const reads=await evaluate('previewReads')
      await evaluate('refreshPreviewReply()')
      await until('document.querySelector("#feed .prose")?.textContent.includes("More details.")&&document.querySelector("#feed .previewOpen img")?.naturalWidth===980')
      assert.equal(await evaluate('previewReads'),reads,'streaming prose must reuse the preview')
      await act("$('#feed .previewOpen').click()")
      await until('document.querySelector(".previewStage img")?.naturalWidth===980')
      await act("$('.previewControls button:last-child').click()")
      assert(await act("return $('.previewControls').textContent.includes('2×')"))
      await capture('web-agent-preview-zoom-'+provider)
      await send('Input.dispatchKeyEvent',{type:'keyDown',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
      await send('Input.dispatchKeyEvent',{type:'keyUp',key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
      await until('!document.querySelector(".previewViewer")')
      assert(await act("return document.activeElement===$('.previewOpen')&&draft.value==='Preserve this draft'"))
      await act("$('.previewSource').click()")
      await until('document.querySelector("#fileViewer pre")?.textContent==="Week,Count"')
      await act("$('#fileViewer button').click()")
      await evaluate('showPreviewSamples("'+provider+'",true)')
      await until('document.querySelectorAll("#feed .previewOpen").length===3')
      await act("$('.previewToggle').click()")
      await until('!!document.querySelector(".previewSlot button:not(.previewOpen)")')
      assert(await act("return $('.previewGroup').textContent.includes('full checkout access')"))
      await act("window.readyPreview=true;$('.previewSlot button:not(.previewOpen)').click()")
      await until('document.querySelectorAll("#feed .previewOpen").length===4')
      await act("$('.previewOpen').click();$('.previewControls button:nth-of-type(2)').click()")
      assert(await act("return $('.previewControls').textContent.includes('2 / 5')"))
      await act("$('.previewViewer').close()")
      await until('!document.querySelector(".previewViewer")')
    }
    console.log('PASS Codex and Claude agent previews, gallery, retry, source, modal focus and draft preservation')
  }finally{
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('restorePreviewSocket();testLink.onmessage({data:JSON.stringify(sessionFixture)})')
  }
}
