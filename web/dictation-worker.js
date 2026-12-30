// Only public, pinned model bytes are cached. Neither audio nor recognized
// words leave this worker except for the text sent to its owning composer.
const decoder=new TextDecoder()
// Both asset checks share one decision, scoped to this worker and draft.
let consent
function approveDownload(){
  if(!consent)consent=new Promise(resolve=>{
    self.onmessage=({data})=>{if(data?.download===true)resolve()}
    postMessage({needsDownload:true})
  })
  return consent
}
async function asset(path,sha256){
  const cache=await self.caches?.open('grove-english-v1').catch(()=>null)
  const valid=async bytes=>{
    const hash=await crypto.subtle.digest('SHA-256',bytes)
    return Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,'0')).join('')===sha256
  }
  const cached=await cache?.match(path).catch(()=>null)
  if(cached){
    const bytes=await cached.arrayBuffer().catch(()=>null)
    if(bytes&&await valid(bytes))return bytes
  }
  await approveDownload()
  const response=await fetch(path,{method:'POST',headers:{'X-Grove-Download':'english'},redirect:'error',signal:AbortSignal.timeout(150000)})
  if(!response.ok)throw Error()
  const bytes=await response.arrayBuffer()
  if(!await valid(bytes))throw Error()
  await cache?.put(path,new Response(bytes)).catch(()=>{})
  return bytes
}
async function load(){
  const [compressed,vad]=await Promise.all([
    asset('/english.tzf.gz','5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53'),
    asset('/silero.onnx','f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31')
  ])
  const {instance}=await WebAssembly.instantiateStreaming(fetch('/speech.wasm'))
  const model=await new Response(new Response(compressed).body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer()
  const api=instance.exports
  function copy(bytes){
    const ptr=api.alloc(bytes.byteLength)
    new Uint8Array(api.memory.buffer,ptr,bytes.byteLength).set(new Uint8Array(bytes))
    return ptr
  }
  if(!api.init(copy(model),model.byteLength,copy(vad),vad.byteLength))throw Error()
  const input=api.alloc(1600*4)
  const text=ptr=>decoder.decode(new Uint8Array(api.memory.buffer,ptr,api.text_len()))
  self.onmessage=({data})=>{
    if(!data){
      postMessage({final:text(api.finish())})
      return
    }
    new Float32Array(api.memory.buffer,input,1600).set(data)
    postMessage({partial:text(api.push(input,data.length))})
  }
  postMessage({ready:true})
}
load().catch(()=>postMessage({error:'Could not load the English speech model. Check the host connection and try again.'}))
