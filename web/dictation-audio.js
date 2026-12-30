// The context downmixes the selected input to one channel and filters it
// before this processor. Keep fractional sample positions across render quanta.
class DictationInput extends AudioWorkletProcessor {
  constructor(){
    super()
    this.position=0
    this.samples=new Float32Array(1600)
    this.used=0
    this.port.onmessage=()=>{
      this.flush()
      this.port.postMessage(null)
      this.done=true
    }
  }
  flush(){
    if(!this.used)return
    const samples=this.samples.subarray(0,this.used)
    this.port.postMessage(samples,[samples.buffer])
    this.samples=new Float32Array(1600)
    this.used=0
  }
  process(inputs){
    if(this.done)return false
    const channel=inputs[0]?.[0]
    if(!channel?.length)return true
    // Interpolate between the previous and current sample, including the
    // boundary of the previous quantum. Do not assume a 48 kHz device.
    const step=sampleRate/16000
    for(const current of channel){
      this.previous??=current
      while(this.position<1){
        this.samples[this.used++]=this.previous+(current-this.previous)*this.position
        if(this.used===this.samples.length)this.flush()
        this.position+=step
      }
      this.previous=current
      this.position--
    }
    return true
  }
}
registerProcessor('dictation-input',DictationInput)
