// Exercise actual browser geometry and input on the isolated web listener.
import assert from 'node:assert/strict'
import {setTimeout as sleep} from 'node:timers/promises'

export async function checkMobile({send,evaluate,capture},screen) {
  const size=async(width,height,mobile=true)=>{
    await send('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile})
    await sleep(100)
  }
  async function tap(selector){
    const point=await evaluate(`(()=>{
      const control=document.querySelector(${JSON.stringify(selector)})
      control.scrollIntoView({block:'nearest'})
      const r=control.getBoundingClientRect()
      return {x:r.x+r.width/2,y:r.y+r.height/2}
    })()`)
    await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]})
    await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
    await sleep(220)
  }
  async function inspect(name,selector){
    const issues=await evaluate(`(()=>{
      const issues=[]
      for(const el of document.querySelectorAll('html,#workspace,main,#center,#content,footer,#interact,#checkoutPanel,#panePages,#feed,#targets,#choices,#composer,#tools,#termBar,#panel[open],#pane,#switcher[open],:popover-open')){
        if(!el.clientWidth)continue
        if(el.scrollWidth>el.clientWidth+1)issues.push((el.id||el.localName)+' overflows '+(el.scrollWidth-el.clientWidth))
      }
      const el=document.querySelector(${JSON.stringify(selector)})
      if(!el||!el.offsetWidth)issues.push('missing '+${JSON.stringify(selector)})
      else{
        const r=el.getBoundingClientRect()
        if(r.left<0||r.right>innerWidth+1||r.top<0||r.bottom>innerHeight+1)issues.push([el.id,r.x,r.y,r.width,r.height])
      }
      return issues
    })()`)
    await capture('mobile-'+screen+'-'+name)
    assert.deepEqual(issues,[],screen+' '+name+' '+JSON.stringify(issues))
  }
  await send('Emulation.setTouchEmulationEnabled',{enabled:true})
  const controls=screen==='home'?['#project-picker','#checkout-picker','#currentModel','#access','#addContext']:screen==='chat'?['#currentModel','#access','#addContext']:[]
  for(const [w,h] of [[320,568],[667,320],[390,340],[768,1024]]){
    await size(w,h)
    await inspect(w,screen==='terminal'?'#termBar':screen==='pair'?'#digits':'#send')
    if(screen==='chat'){
      assert(await evaluate('document.getElementById("content").offsetHeight>=48'))
      assert(await evaluate('document.querySelector(".queued span").offsetWidth>=180'))
    }
    if(w===768)continue
    if(screen==='home'&&w===320){
      const previous=await evaluate(`(()=>{
        const project=document.querySelector('#project-picker span')
        const old=project.textContent
        project.textContent='long-project-name-'.repeat(12)
        const input=document.getElementById('draft')
        input.focus()
        input.value='A long draft with multiple lines. '.repeat(35)
        input.dispatchEvent(new Event('input'))
        return old
      })()`)
      await inspect('long-draft','#send')
      await evaluate(`(()=>{
        document.querySelector('#project-picker span').textContent=${JSON.stringify(previous)}
        const input=document.getElementById('draft')
        input.value=''
        input.dispatchEvent(new Event('input'))
        input.blur()
      })()`)
    }
    for(const id of controls){
      await tap(id)
      await inspect(w+id.slice(1),':popover-open')
      if(id==='#currentModel'&&screen==='home'&&w===320){
        await tap('#model-picker')
        await inspect(w+'-catalog','#model-picker-options')
      }
      await evaluate('document.querySelectorAll(":popover-open").forEach(p=>p.hidePopover())')
    }
    if(screen==='home'){
      await tap('#toggleCheckout')
      await inspect(w+'-tools','#checkoutPanel')
      await tap('#filesTab')
      await inspect(w+'-files','#filesPage')
      await tap('#paneBack')
      assert(await evaluate('!document.getElementById("changesPage").hidden'))
      await tap('#paneBack')
      assert(await evaluate('!document.getElementById("sessionCanvas").inert'))
      await tap('#menu')
      await tap('#workspaceButton')
      await inspect(w+'-workspace','#switcher')
      await evaluate('document.getElementById("switcher").close();document.getElementById("dismiss").click()')
    }
  }
  await send('Emulation.setTouchEmulationEnabled',{enabled:false})
  await size(1360,860,false)
  console.log('PASS mobile '+screen+' in Chromium portrait, landscape, reduced height and tablet')
}
