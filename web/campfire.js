// Home only. The browser's local calendar and time zone determine the sky;
// the connected host, project and provider never receive this information.
const colors={
  dawn:   '684d98 995e87 565393 f98572 ffd49e ff9486 865471 533b5e 2a223d ffc8b3 30232f c27879 ffe6bc',
  morning:'57a3bd 8bd6cc 7abaec ffaa70 ffedb4 ffca72 54878a 31535d 122934 a7eadf 1b3433 69b7ac fff3ad',
  day:    '468de3 80d5ef 78c3f7 ffb071 ffedb3 ffc381 437984 1d4753 0c242e a0dbff 1b2e3b 5094bc fffde4',
  sunset: '5b448e 965477 914e67 ff5728 ffc674 ff864a 994f49 612f41 301929 ffb47f 28201c d17a4a ffde87',
  dusk:   '4e3381 624491 563884 934869 d97787 8253bb 604672 382c55 1b1734 dcb7ff 292337 8559a0 ffd6a4',
  night:  '24234b 283568 253664 253664 5867a4 7686cc 323f65 202a4d 11162c bbc9ff 1b2136 485988 ffffea'
}
const roles=['g0','g1','g2','g3','g4','g5','far','mid','near','accent','panel','rim','disk']
const stars={night:1,dawn:.38,morning:.05,day:0,sunset:.6,dusk:.87}
// Each stop is a solar altitude in degrees. Different morning and evening
// stops keep sunrise and sunset distinct without fixed civil-time cutoffs.
const morning=[[-12,'night'],[-3,'dawn'],[12,'morning'],[38,'day']]
const evening=[[-12,'night'],[-5,'dusk'],[2,'sunset'],[23,'day']]
const clamp=x=>Math.max(0,Math.min(1,x))
const smooth=x=>x*x*(3-2*x)
const mix=(a,b,t)=>a+(b-a)*t
const random=(a,b)=>mix(a,b,Math.random())

function palette(canvas,altitude,rising){
  const ramp=rising?morning:evening
  const i=ramp.findIndex(([angle],i)=>i>0&&altitude<=angle)
  const end=i<0?ramp.length-1:i
  const [lo,a]=ramp[end-1],[hi,b]=ramp[end]
  const t=smooth(clamp((altitude-lo)/(hi-lo)))
  const day=smooth(clamp((altitude-2)/13))
  const prop=(name,value)=>canvas.style.setProperty('--sky-'+name,value)
  const from=colors[a].split(' '),to=colors[b].split(' ')
  roles.forEach((name,j)=>{
    const rgb=[0,2,4].map((offset,channel)=>{
      const start=parseInt(from[j].slice(offset,offset+2),16)
      const stop=parseInt(to[j].slice(offset,offset+2),16)
      const color=mix(start,stop,t)
      return Math.round(name==='disk'?mix(color,[255,255,217][channel],day):color)
    })
    prop(name,'rgb('+rgb.join(',')+')')
  })
  prop('stars',mix(stars[a],stars[b],t))
  prop('clouds',.02+.10*day)
  prop('day',day)
  prop('sunlight','rgb(255,'+Math.round(146+43*day)+','+Math.round(80-26*day)+')')
}

function paint(canvas,svg,zones,calc,now){
  const offset=-now.getTimezoneOffset()
  // Fixed-offset zones have no representative city. Use their central meridian.
  const [lat,lon]=zones[Intl.DateTimeFormat().resolvedOptions().timeZone]||[0,offset/4]
  const {altitude}=calc.getPosition(now,lat,lon)
  const rising=calc.getPosition(new Date(+now+60000),lat,lon).altitude>altitude
  palette(canvas,altitude,rising)
  const events=calc.getTimes(now,lat,lon,0,offset)
  const span=rising?events.sunrise:events.sunset
  const progress=span&&+span!==+events.solarNoon?clamp(Math.abs((now-events.solarNoon)/(span-events.solarNoon))):.5
  const x=380+(rising?-231:231)*progress
  const y=60-84*clamp(altitude/35)
  const sun=svg.querySelector('#daylight')
  sun.setAttribute('transform',`translate(${x} ${y}) scale(.46) translate(-380 -78)`)
  sun.style.opacity=clamp((altitude+1)/1.5)
  sun.querySelector('#bands').style.opacity=clamp(1-altitude/12)

  const moon=svg.querySelector('#moon')
  const pos=calc.getMoonPosition(now,lat,lon),{fraction,waxing}=calc.getMoonIllumination(now)
  const mx=120+490*pos.azimuth/360,my=51-76*clamp(pos.altitude/48)
  moon.style.opacity=clamp((pos.altitude+.3)/4)*clamp((7-altitude)/10)
  moon.setAttribute('transform',`translate(${mx} ${my}) scale(.87)`)
  const lit=svg.querySelector('#lit'),curve=1-2*fraction
  lit.setAttribute('d',`M0 -18 A18 18 0 0 1 0 18 A${Math.max(.001,18*Math.abs(curve))} 18 0 0 ${curve<0?1:0} 0 -18Z`)
  lit.setAttribute('transform',`scale(${(waxing?1:-1)*(lat<0?-1:1)} 1)`)
  svg.querySelector('#phaseGlow').style.opacity=Math.sqrt(fraction)
  for(const light of svg.querySelectorAll('#light3,#light4,#light5')){
    light.setAttribute('cx',altitude>=0?x:mx)
    if(light.id==='light5')light.setAttribute('cy',altitude>=0?y:my)
  }
}

function flights(layer){
  let previous='',next=0,flock=[]
  function release(t,night){
    const kind=!night?'bird':previous==='owl'?'bat':previous==='bat'?'owl':Math.random()<.5?'owl':'bat'
    const count=kind==='owl'?1:kind==='bat'?2:Math.floor(random(2,5))
    const dir=Math.random()<.5?-1:1,seconds=kind==='owl'?random(8,10):random(5,7)
    const start=previous?t:t-seconds*.27,lane=random(-19,-9),slope=random(-11,11)
    for(let i=0;i<count;i++){
      const el=document.createElementNS(layer.namespaceURI,'use')
      layer.append(el)
      flock.push({kind,el,seconds,dir,start:start+i*.25,lane:lane+[0,10,-9,16][i],slope,
        phase:random(0,2*Math.PI),scale:random(.98,1.18),speed:kind==='bat'?random(4,5):kind==='owl'?1.25:random(2.6,3.6)})
    }
    previous=kind
    next=start+seconds+(night?random(1.1,3.7):random(2.5,6))
  }
  return (t,minute,moving)=>{
    const night=minute<330||minute>=1110
    const changed=night?previous==='bird':previous==='owl'||previous==='bat'
    if(!moving||changed){
      previous=''
      next=0
      flock=[]
      layer.replaceChildren()
    }
    if(!moving)return
    if(t>=next)release(t,night)
    flock=flock.filter(({el,kind,seconds,dir,start,lane,slope,phase,scale,speed})=>{
      const age=t-start,u=age/seconds
      if(u>=1){el.remove();return false}
      const bat=kind==='bat',glide=kind==='owl'&&Math.sin(age*1.65+phase)>.05
      const x=380+dir*(clamp(u)-.5)*640+(bat?6*Math.sin(5*age):0)
      const y=lane+slope*(u-.5)+(bat?8:3)*Math.sin(age*(bat?4:1.6)+phase)+4*Math.sin(2*Math.PI*u+phase)
      const wing=glide?1:1-Math.round(Math.sin(2*Math.PI*age*speed+phase))
      el.setAttribute('href','#'+kind+wing)
      el.setAttribute('opacity',clamp(Math.min(u,1-u)*7))
      el.setAttribute('transform',`translate(${x} ${Math.max(-44,Math.min(5,y))}) scale(${dir*scale} ${scale})`)
      return true
    })
  }
}

function encounters(craft){
  const beam=craft.querySelector('#beam'),lights=craft.querySelector('#portholes')
  let encounter,next=0
  return (t,minute,moving)=>{
    if(!moving||minute>=240||(encounter&&t-encounter.start>=4.5)){
      craft.setAttribute('display','none')
      encounter=null
      return
    }
    if(!encounter){
      if(t<next)return
      next=t+10
      if(Math.random()>=.05)return
      const left=Math.random()<.5
      encounter={start:t,target:random(158,245),from:left?38:722,to:left?722:38,level:random(-34,-23)}
      next=t+45
    }
    const {start,target,from,to,level}=encounter,u=t-start
    const a=Math.min(u/1.55,1),b=Math.max(0,(u-3.55)/.95)
    const x=target+(from-target)*(1-a)**3+(to-target)*b**3
    const y=level+Math.sin(u*4)*2.1-13*(1-a)**2-22*b*b
    craft.removeAttribute('display')
    craft.setAttribute('transform',`translate(${x} ${y})`)
    craft.setAttribute('opacity',clamp(Math.min(u,4.5-u)*3))
    beam.setAttribute('opacity',clamp(Math.min(u-1.46,3.44-u)*5))
    beam.setAttribute('transform',`rotate(${Math.sin((u-2.4)*2)*12})`)
    lights.setAttribute('fill',Math.floor(u*6)%2?'#ff9471':'#f9ffe8')
  }
}

function motion(svg){
  const worker=document.createElementNS(svg.namespaceURI,'svg')
  worker.id='worker'
  worker.setAttribute('x',302)
  worker.setAttribute('y',5)
  worker.setAttribute('width',184)
  worker.setAttribute('height',77)
  const image=document.createElementNS(svg.namespaceURI,'image')
  image.setAttribute('href','/worker.png')
  image.setAttribute('width',1840)
  image.setAttribute('height',688)
  worker.append(image)
  svg.append(worker)
  const trees=Array.from(svg.querySelectorAll('.pine'),el=>({el,x:+el.dataset.x,b:+el.dataset.base}))
  const fly=flights(svg.querySelector('#flight')),visit=encounters(svg.querySelector('#visitor'))
  let lastTreeFrame
  return (t,minute,moving)=>{
    const n=moving?Math.floor(t*20)%80:0
    image.setAttribute('x',-184*(n%10))
    image.setAttribute('y',-86*Math.floor(n/10))
    // The native forest has twelve poses over four seconds. Only touch
    // the tree paths when the pose changes, separately from the fire.
    const pose=moving?Math.floor(t*3)%12:0
    if(pose!==lastTreeFrame){
      const phase=pose*Math.PI/6
      for(const {el,x,b} of trees){
        const angle=4*Math.sin(phase-x*.014)+1.5*Math.sin(2*phase-x*.027)
        el.setAttribute('transform',`rotate(${angle} ${x} ${b})`)
      }
      lastTreeFrame=pose
    }
    fly(t,minute,moving)
    visit(t,minute,moving)
  }
}

async function loadScene(root){
  const css=document.createElement('link')
  css.rel='stylesheet'
  css.href='/sky.css'
  const styled=new Promise((resolve,reject)=>{css.onload=resolve;css.onerror=reject})
  root.replaceChildren(css)
  const [calc,zones,source]=await Promise.all([
    import('./suncalc.js'),fetch('/zones.json').then(r=>r.json()),
    fetch('/campfire.svg').then(r=>r.text()),styled
  ])
  // Only the fixed bundled artwork is imported, never workspace or agent data.
  const svg=new DOMParser().parseFromString(source,'image/svg+xml').documentElement
  if(svg.localName!=='svg')throw Error('Invalid Campfire artwork')
  for(const element of svg.querySelectorAll('[data-motion]'))element.style.cssText=element.dataset.motion
  root.append(svg)
  const draw=motion(svg)
  return {draw,paint:(canvas,now)=>paint(canvas,svg,zones,calc,now)}
}

export function setupCampfire(canvas,host){
  const root=host.attachShadow({mode:'open'})
  const reduced=matchMedia('(prefers-reduced-motion: reduce)')
  let active=false,scene,timer,loading=false,frames
  function refresh(){
    clearTimeout(timer)
    clearInterval(frames)
    if(!active||document.hidden||!scene)return
    const now=new Date()
    scene.paint(canvas,now)
    canvas.classList.add('campfire')
    const minute=now.getHours()*60+now.getMinutes()
    const draw=()=>scene.draw(performance.now()/1000,minute,!reduced.matches)
    draw()
    if(!reduced.matches)frames=setInterval(draw,50)
    timer=setTimeout(refresh,60000-Date.now()%60000)
  }
  reduced.addEventListener('change',refresh)
  document.addEventListener('visibilitychange',refresh)
  return async visible=>{
    if(visible===active)return
    active=visible
    if(!active){
      canvas.classList.remove('campfire')
      refresh()
      return
    }
    if(loading)return
    if(!scene){
      loading=true
      try{scene=await loadScene(root)}
      catch{active=false;return} // Fall back to the standard composer until the next state refresh.
      finally{loading=false}
    }
    refresh()
  }
}
