import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {join} from 'node:path'

// Exercise the actual renderer and transfer verifier on the isolated fixture socket.
async function fixture(samples){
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
  // Geometry fixtures can also use the exact native capture inputs.
  const shapes={sunrise:[1200,600],dusk:[1200,600],terrain:[900,900],paper:[900,900],
    night:[900,900],elevation:[1200,800],route:[900,900],phone:[1024,2048]}
  for(const [name,[w,h]] of Object.entries(shapes)){
    if(samples[name])continue
    canvas.width=w;canvas.height=h
    c.fillStyle='#38554c';c.fillRect(0,0,w,h)
    c.fillStyle='#fff';c.font='44px sans-serif';c.fillText(name,40,80)
    samples[name]=canvas.toDataURL().split(',')[1]
  }
  const pictures={}
  for(const [name,data] of Object.entries(samples)){
    const png=Uint8Array.from(atob(data),c=>c.charCodeAt(0))
    pictures[name]={data,total:png.length,sha256:[...new Uint8Array(await crypto.subtle.digest('SHA-256',png))]}
  }
  window.previewReads=0
  const original=testLink.send,oldDraft=draft.value
  testLink.send=function(message){
    const {sequence,request}=JSON.parse(message),id=request.op.Artifacts?.Read?.id
    const respond=response=>queueMicrotask(()=>this.onmessage({data:JSON.stringify({version:1,sequence,response})}))
    if(id?.startsWith('preview:')){
      window.previewReads++
      if(id.endsWith('retry')&&!window.readyPreview)return respond({Error:'Image missing'})
      const picture=pictures[id.split(':').at(-1)]||{total:bytes.length,sha256,data}
      return respond({Artifacts:{Chunk:{id,offset:0,...picture}}})
    }
    if(request.op.Repository?.Browse?.[0]?.File==='signups.csv'){
      return respond({Repository:[JSON.stringify({text:'Week,Count',next:null}),'',[]]})
    }
    return original.call(this,message)
  }
  window.restorePreviewSocket=()=>{testLink.send=original;draft.value=oldDraft}
  let revision=975
  window.showPreviewSamples=(provider,gallery=false)=>{
    const m=structuredClone(sessionFixture),c=m.response.State.conversation
    const text='🌱 **Signups rose 50%** in week six.\n\n[![Chart](chart.png)](signups.csv)\n\nThe previous week had 320 signups.'
    const start=text.indexOf('[!'),end=text.indexOf('\n',start)
    const reply={type:'agentMessage',id:'result',text,grovePreviews:[{start,end,alt:'Weekly signups',id:'preview:'+provider,source:'signups.csv'}]}
    draft.value='Preserve this draft'
    window.readyPreview=false
    if(typeof gallery==='string'){
      const examples={
        single:['Branch actions now live under the branch name. Local changes stay visible while the menu is open.',
          ['branch','Checkout · Branch menu']],
        pair:['The clean state takes one line. Edit a file and staging appears where you need it.',
          ['clean','Clean'],['dirty','3 files changed']],
        covers:['Here’s the ridge at **sunrise and dusk** in the two cover options.',['sunrise','Sunrise'],['dusk','Dusk']],
        maps:['The same trail in **three map styles**. The river is easier to follow in the first two.',
          ['terrain','Terrain'],['paper','Paper'],['night','Night']],
        mixed:['The hike overview brings together the **elevation profile, route and phone preview**.',
          ['elevation','Elevation'],['route','Route'],['phone','Phone']],
        series:['Compare the four Checkout menus.',
          ['clean','Clean'],['dirty','3 files changed'],['branch','Branch menu'],['more','Local changes menu']],
        chart:['',['chart','Chart · Median load time | Median load time fell from 760 ms to 420 ms this week.']],
        related:['Staging is directly below the changed files.',['dirty','Local changes'],['branch','Related · Branch menu']],
        invalid:['',['clean','Chart · | Incomplete'],['dirty','chart · Changes | Test'],['more','Related · ']]
      }
      const [intro,...shots]=examples[gallery]
      reply.text=intro+'\n\n'
      reply.grovePreviews=[]
      for(const [name,alt] of shots){
        const start=reply.text.length
        reply.text+='!['+alt+']('+name+'.png)'
        reply.grovePreviews.push({start,end:reply.text.length,id:'preview:'+provider+':'+gallery+':'+name,alt,source:name+'.png'})
        reply.text+='\n'
      }
    }else if(gallery){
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
    Object.assign(c,{provider,epoch:77,revision:++revision,periods:[],items:[
      {type:'userMessage',id:'ask',text:typeof gallery==='string'?
        ['covers','maps','mixed'].includes(gallery)?'Can you compare the designs for the trail guide?':
        gallery==='chart'?'How did load time change?':'Show me the Checkout sidebar.':'How did signups change?'},reply]})
    window.refreshPreviewReply=()=>{
      reply.text+=' More details.'
      c.revision=++revision
      testLink.onmessage({data:JSON.stringify(m)})
    }
    testLink.onmessage({data:JSON.stringify(m)})
  }
}

export async function testPreviews({send,evaluate,capture,until}){
  assert(await evaluate('testLink.fixture'))
  const act=expr=>evaluate('(()=>{const $=s=>document.querySelector(s);'+expr+'})()')
  const samples={}
  if(process.env.GROVE_GALLERY_DIR)for(const file of ['clean','dirty','branch','more','chart'])
    samples[file]=readFileSync(join(process.env.GROVE_GALLERY_DIR,file+'.png')).toString('base64')
  if(process.env.GROVE_PREVIEW_ROWS_DIR)for(const file of ['sunrise','dusk','terrain','paper','night','elevation','route','phone'])
    samples[file]=readFileSync(join(process.env.GROVE_PREVIEW_ROWS_DIR,file+'.png')).toString('base64')
  await evaluate('('+fixture.toString()+')('+JSON.stringify(samples)+')')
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
      await until('document.querySelectorAll(".previewTile").length===5')
      await until('!!document.querySelector(".previewSlot button:not(.previewOpen)")')
      await act("window.readyPreview=true;$('.previewSlot button:not(.previewOpen)').click()")
      await until('!!document.querySelector(".previewOpen img[alt=retry]")')
      assert(await act("return $('.previewGroup').textContent.includes('full checkout access')"))
      await until('document.querySelector(".previewOpen img")?.alt==="a"')
      await act("$('.previewOpen').click();$('.previewControls button:nth-of-type(2)').click()")
      assert(await act("return $('.previewControls').textContent.includes('2 / 5')"))
      await act("$('.previewViewer').close()")
      await until('!document.querySelector(".previewViewer")')
      await send('Emulation.setDeviceMetricsOverride',{width,height:1100,deviceScaleFactor:1,mobile:width===360})
      for(const layout of ['single','pair','series','chart','related','invalid']){
        await evaluate('showPreviewSamples("'+provider+'","'+layout+'")')
        const expected=layout==='invalid'?'series':layout
        await until('!!document.querySelector(".previewGroup[data-layout='+expected+'] .previewOpen img")')
        if(layout==='invalid'){
          assert(await act("return $('.previewCaption strong').textContent==='Chart · | Incomplete'&&document.querySelectorAll('.previewTile').length===3"))
          continue
        }
        if(layout==='pair'||layout==='related')await until('document.querySelectorAll("#feed .previewOpen").length===2')
        if(layout==='series'){
          await until('document.querySelectorAll(".previewOpen img").length===4')
          await act("$('.previewTile:last-child .previewOpen').click()")
          await until('document.querySelector(".previewStage img")?.alt==="Local changes menu"')
          assert(await act("return $('.previewControls').textContent.includes('4 / 4')"))
          await act("$('.previewViewer').close()")
          await until('!document.querySelector(".previewViewer")')
          assert(await act("return document.activeElement===$('.previewTile:last-child .previewOpen')"))
        }
        if(layout==='chart')assert(await act(`
          const shot=$('.previewTile').getBoundingClientRect(),text=$('.previewFinding').getBoundingClientRect()
          return innerWidth<570?text.bottom<shot.top:shot.right<text.left
        `))
        assert(await act("return [...document.querySelectorAll('.previewTile')].every(card=>card.scrollWidth<=card.clientWidth+1)"))
        await capture('web-gallery-'+layout+'-'+width)
        await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'dark'}]})
        await until('document.getElementById("theme").value==="grove-dark"')
        await capture('web-gallery-'+layout+'-'+width+'-dark')
        await send('Emulation.setEmulatedMedia',{features:[]})
        await until('document.getElementById("theme").value==="grove-light"')
      }
      await send('Emulation.setEmulatedMedia',{features:[{name:'prefers-color-scheme',value:'dark'}]})
      await until('document.getElementById("theme").value==="grove-dark"')
      for(const layout of ['covers','maps','mixed']){
        await evaluate('showPreviewSamples("'+provider+'","'+layout+'")')
        await until('document.querySelectorAll("#feed .previewOpen img").length==='+(layout==='covers'?2:3))
        for(const viewport of [1600,368,360]){
          await send('Emulation.setDeviceMetricsOverride',{width:viewport,height:1100,deviceScaleFactor:1,mobile:viewport<570})
          await until('document.querySelector(".previewGrid").clientWidth'+(viewport<570?'<570':'>=570'))
          await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
          const boxes=await act(`
            const grid=$('.previewGrid').getBoundingClientRect()
            return Array.from(document.querySelectorAll('.previewOpen img'),img=>{
              const box=img.getBoundingClientRect()
              const tile=img.closest('.previewTile')
              const caption=tile.querySelector('.previewCaption')
              const title=caption.querySelector('strong').getBoundingClientRect()
              const source=caption.querySelector('.previewSource')
              const action=source.getBoundingClientRect()
              return {top:box.top,left:box.left,right:box.right,width:box.width,height:box.height,
                fits:box.right<=grid.right+1&&Math.abs(box.height*img.naturalWidth/img.naturalHeight-box.width)<1,
                overlay:!!tile.querySelector('.previewOpen .zen'),
                caption:caption.textContent.trim()===img.alt&&!!source.getAttribute('aria-label')&&
                  title.right<=action.left&&Math.abs(action.right-box.right)<1&&
                  Math.abs(title.top+title.height/2-action.top-action.height/2)<1}
            })
          `)
          const [a,b,c]=boxes
          const aligned=(a,b)=>a.top===b.top&&Math.abs(a.height-b.height)<1&&Math.abs(b.left-a.right-12)<1
          assert(boxes.every(b=>b.fits&&b.overlay&&b.caption),JSON.stringify(boxes))
          if(viewport===1600)assert(aligned(a,b)&&(!c||aligned(b,c)),JSON.stringify(boxes))
          else if(layout==='covers')assert(a.top<b.top&&a.left===b.left)
          else if(layout==='maps')assert(aligned(a,b)&&c.top>b.top&&a.left===c.left&&Math.abs(a.width-c.width)<1)
          else assert(a.top<b.top&&aligned(b,c))
          await capture('web-rows-'+provider+'-'+layout+'-'+viewport)
        }
      }
      await send('Emulation.setEmulatedMedia',{features:[]})
      await until('document.getElementById("theme").value==="grove-light"')
    }
    console.log('PASS Codex and Claude single, pair, equal and mixed rows, series, chart, related, retry, source, modal focus and draft preservation')
  }finally{
    await send('Emulation.setEmulatedMedia',{features:[]})
    await send('Emulation.setDeviceMetricsOverride',{width:1360,height:860,deviceScaleFactor:1,mobile:false})
    await evaluate('restorePreviewSocket();testLink.onmessage({data:JSON.stringify(sessionFixture)})')
  }
}
