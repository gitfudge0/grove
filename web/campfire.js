// Home only. The browser's local calendar and time zone determine the sky;
// the connected host, project and provider never receive this information.
const colors={
  dawn:   'ffc3bd 201b2c 714359 30232f c27879 99596b 63394f 382737 ffe6bc',
  morning:'a1ebdb 112526 3d7676 1b3433 69b7ac 447977 295153 1a3438 fff3ad',
  day:    'a0dbff 0e1c29 306589 1b2e3b 5094bc 386b86 244559 142e40 fffde4',
  sunset: 'ffac74 171313 603026 28201c d17a4a 904a37 552d28 30201f ffde87',
  dusk:   'cfb4ff 161421 4c3862 292337 8559a0 664777 412c55 271e38 ffd6a4',
  night:  'aebdff 0c1020 242d57 1b2136 485988 37446a 232d50 141c35 ffffea'
}
const roles=['accent','base','horizon','panel','rim','far','mid','near','disk']
const daylight={far:[90,159,147],mid:[45,118,104],near:[21,75,73],disk:[255,255,217]}
const stars={night:1,dawn:.38,morning:.05,day:0,sunset:.6,dusk:.87}
// Each stop is a solar altitude in degrees. Different morning and evening
// stops keep sunrise and sunset distinct without fixed civil-time cutoffs.
const morning=[[-12,'night'],[-3,'dawn'],[12,'morning'],[38,'day']]
const evening=[[-12,'night'],[-5,'dusk'],[2,'sunset'],[23,'day']]
const clamp=x=>Math.max(0,Math.min(1,x))
const smooth=x=>x*x*(3-2*x)
const mix=(a,b,t)=>a+(b-a)*t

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
      const base=mix(start,stop,t)
      return Math.round(daylight[name]?mix(base,daylight[name][channel],day):base)
    })
    prop(name,'rgb('+rgb.join(',')+')')
  })
  prop('light',day*100+'%')
  prop('stars',mix(stars[a],stars[b],t))
  prop('day',day)
  prop('fire',1-clamp(altitude/9))
  prop('sunlight','rgb(255,'+Math.round(146+43*day)+','+Math.round(80-26*day)+')')
  // Keep both halves readable while the sky crosses the middle tones.
  const twilight=day>=.34&&day<=.76
  const title=day>.5?'#041726':'#fff'
  prop('title',twilight?title:day>.5?'#0c2c42':'#f6f6f7')
  prop('second',twilight?title:day>.5?'#16506b':'var(--sky-accent)')
  prop('cloud',day>.5?'#fff':'var(--sky-accent)')
  return day
}

function paint(canvas,svg,zones,calc){
  const now=new Date(),offset=-now.getTimezoneOffset()
  // Fixed-offset zones have no representative city. Use their central meridian.
  const [lat,lon]=zones[Intl.DateTimeFormat().resolvedOptions().timeZone]||[0,offset/4]
  const {altitude}=calc.getPosition(now,lat,lon)
  const rising=calc.getPosition(new Date(+now+60000),lat,lon).altitude>altitude
  const day=palette(canvas,altitude,rising)
  const extra=Math.round(55*day)
  svg.setAttribute('viewBox','0 '+(-extra)+' 760 '+(82+extra))

  const events=calc.getTimes(now,lat,lon,0,offset)
  const span=rising?events.sunrise:events.sunset
  const progress=span&&+span!==+events.solarNoon?clamp(Math.abs((now-events.solarNoon)/(span-events.solarNoon))):.5
  const x=380+(rising?-1:1)*(112+78*day)*progress
  const y=76-48*clamp(altitude/16)-38*clamp(altitude/35)
  const sun=svg.querySelector('#daylight')
  sun.setAttribute('transform',`translate(${x} ${y}) scale(${1-.43*clamp(altitude/23)}) translate(-380 -78)`)
  sun.style.opacity=clamp((altitude+1)/1.5)
  sun.querySelector('#bands').style.opacity=clamp(1-altitude/12)

  const moon=svg.querySelector('#moon')
  const pos=calc.getMoonPosition(now,lat,lon),{fraction,waxing}=calc.getMoonIllumination(now)
  moon.style.opacity=clamp((pos.altitude+.3)/4)*clamp((7-altitude)/10)
  moon.setAttribute('transform',`translate(${120+490*pos.azimuth/360} ${69-40*clamp(pos.altitude/48)})`)
  const lit=svg.querySelector('#lit'),curve=1-2*fraction
  lit.setAttribute('d',`M0 -18 A18 18 0 0 1 0 18 A${Math.max(.001,18*Math.abs(curve))} 18 0 0 ${curve<0?1:0} 0 -18Z`)
  lit.setAttribute('transform',`scale(${(waxing?1:-1)*(lat<0?-1:1)} 1)`)
  svg.querySelector('#phaseGlow').style.opacity=Math.sqrt(fraction)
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
  return canvas=>paint(canvas,svg,zones,calc)
}

export function setupCampfire(canvas,host){
  const root=host.attachShadow({mode:'open'})
  let active=false,render,timer,loading=false
  function refresh(){
    clearTimeout(timer)
    if(!active||document.hidden||!render)return
    render(canvas)
    canvas.classList.add('campfire')
    timer=setTimeout(refresh,60000-Date.now()%60000)
  }
  document.addEventListener('visibilitychange',refresh)
  return async visible=>{
    if(visible===active)return
    active=visible
    if(!active){
      clearTimeout(timer)
      canvas.classList.remove('campfire')
      return
    }
    if(loading)return
    if(!render){
      loading=true
      try{render=await loadScene(root)}
      catch{active=false;return} // Fall back to the standard composer until the next state refresh.
      finally{loading=false}
    }
    refresh()
  }
}
