const SPEECH_RATE = 16_000;

export interface Microphone { rate: number; close: () => void }

function openContext(stream: MediaStream): { audio: AudioContext; source: MediaStreamAudioSourceNode } {
  const matched = new AudioContext({ sampleRate: SPEECH_RATE });
  try {
    return { audio: matched, source: matched.createMediaStreamSource(stream) };
  } catch {
    void matched.close();
    const native = new AudioContext();
    return { audio: native, source: native.createMediaStreamSource(stream) };
  }
}

export async function openMicrophone(stream: MediaStream, onSamples: (samples: Float32Array) => void, onLost: () => void): Promise<Microphone> {
  const tracks = stream.getTracks();
  const { audio, source } = openContext(stream);
  const close = () => {
    for (const track of tracks) { track.removeEventListener('ended', onLost); track.stop(); }
    void audio.close();
  };
  try {
    await audio.audioWorklet.addModule('/dictation-recorder.js');
    const recorder = new AudioWorkletNode(audio, 'dictation-recorder', { numberOfInputs: 1, channelCount: 1, channelCountMode: 'explicit' });
    recorder.port.onmessage = ({ data }: MessageEvent<Float32Array>) => onSamples(data);
    source.connect(recorder).connect(audio.destination);
    for (const track of tracks) track.addEventListener('ended', onLost);
    await audio.resume();
    return { rate: audio.sampleRate, close };
  } catch (error) {
    close();
    throw error;
  }
}
