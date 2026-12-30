// One worker per installation or recording. Only an explicit installation
// may fetch model bytes. Recording uses the installed snapshot exclusively.
const decoder=new TextDecoder()
const digest=async (algorithm,bytes)=>{
  const hash=await crypto.subtle.digest(algorithm,bytes)
  return Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,'0')).join('')
}
async function valid(file,bytes){
  if(!bytes||bytes.byteLength!==file.size)return false
  if(file.sha256)return await digest('SHA-256',bytes)===file.sha256
  const object=await new Blob(['blob '+file.size+'\0',bytes]).arrayBuffer()
  return await digest('SHA-1',object)===file.blob
}
async function asset(cache,file,install){
  const path='/speech/cache/'+file.blob+(file.raw?'.raw':'')
  const cached=await cache.match(path)
  const bytes=await cached?.arrayBuffer()
  if(await valid(file,bytes))return {bytes}
  if(!install)throw Error()
  const response=await fetch('/speech/file/'+encodeURIComponent(file.name),{
    method:'POST',headers:{'X-Grove-Download':file.blob},redirect:'error',signal:AbortSignal.timeout(150000)
  })
  if(!response.ok)throw Error()
  const downloaded=await response.arrayBuffer()
  if(!await valid(file,downloaded))throw Error()
  return {bytes:downloaded,path}
}
async function load({code,files,install}){
  const cache=await caches.open('grove-speech-v2')
  const entries=[]
  for(const file of files){
    if(install)postMessage({progress:file.name})
    entries.push(await asset(cache,file,install))
  }
  if(install)postMessage({verifying:true})
  const {instance}=await WebAssembly.instantiateStreaming(fetch('/speech.wasm'))
  const api=instance.exports
  function copy(bytes){
    const ptr=api.alloc(bytes.byteLength)
    new Uint8Array(api.memory.buffer,ptr,bytes.byteLength).set(new Uint8Array(bytes))
    return [ptr,bytes.byteLength]
  }
  async function unpack({bytes},file){
    if(file.raw)return copy(bytes)
    const stream=new Response(bytes).body.pipeThrough(new DecompressionStream('gzip'))
    return copy(await new Response(stream).arrayBuffer())
  }
  if(!api.init(...await unpack(entries[0],files[0]),...await unpack(entries[1],files[1]),
    ...copy(new TextEncoder().encode(code))))throw Error()
  if(install){
    // Content-addressed writes cannot overwrite a working revision. The
    // settings owner switches its pointer only after both writes succeed.
    for(const {path,bytes} of entries)if(path)await cache.put(path,new Response(bytes))
    postMessage({installed:true})
    return
  }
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
self.onmessage=({data})=>{
  self.onmessage=null
  load(data).catch(()=>postMessage({error:'Could not load the speech model. Download it again in dictation settings.'}))
}
