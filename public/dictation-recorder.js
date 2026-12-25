const CHUNK_SECONDS = 0.064;

class DictationRecorder extends AudioWorkletProcessor {
  constructor() {
    super();
    this.chunk = new Float32Array(Math.round(sampleRate * CHUNK_SECONDS));
    this.filled = 0;
  }

  process([input]) {
    const samples = input[0];
    if (!samples) return true;
    for (let index = 0; index < samples.length; index++) {
      this.chunk[this.filled++] = samples[index];
      if (this.filled === this.chunk.length) {
        this.port.postMessage(this.chunk);
        this.filled = 0;
      }
    }
    return true;
  }
}

registerProcessor('dictation-recorder', DictationRecorder);
