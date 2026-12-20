const ROOT = 146.83;
const PAD = [1, 1.5, 2, 2.5198, 3];
const GLINTS = [1174.66, 1318.51, 1479.98, 1760, 1975.53];
const LEVEL = 0.55;
const WAKE_MS = 250;

export interface IntroSound {
  cue: (phase: 'rise' | 'draw' | 'bloom' | 'name' | 'tagline' | 'lift') => void;
  stop: (fadeSeconds: number) => void;
}

const silent: IntroSound = { cue: () => {}, stop: () => {} };

function reverbOf(sound: AudioContext) {
  const seconds = 2.8, rate = sound.sampleRate;
  const impulse = sound.createBuffer(2, seconds * rate, rate);
  for (let channel = 0; channel < 2; channel++) {
    const data = impulse.getChannelData(channel);
    for (let at = 0; at < data.length; at++) data[at] = (Math.random() * 2 - 1) * (1 - at / data.length) ** 3.2;
  }
  const reverb = sound.createConvolver();
  reverb.buffer = impulse;
  return reverb;
}

function noiseOf(sound: AudioContext, seconds: number) {
  const buffer = sound.createBuffer(1, seconds * sound.sampleRate, sound.sampleRate);
  const data = buffer.getChannelData(0);
  for (let at = 0; at < data.length; at++) data[at] = Math.random() * 2 - 1;
  const source = sound.createBufferSource();
  source.buffer = buffer;
  return source;
}

export function introSound(enabled: boolean): IntroSound {
  if (!enabled || typeof AudioContext === 'undefined') return silent;
  const sound = new AudioContext({ latencyHint: 'playback' });
  const master = sound.createGain();
  const dry = sound.createGain();
  const wet = sound.createGain();
  const reverb = reverbOf(sound);
  master.gain.value = LEVEL;
  wet.gain.value = 0.42;
  dry.connect(master);
  wet.connect(reverb).connect(master);
  master.connect(sound.destination);
  let running = false, closed = false;
  const pad: { gain: GainNode; tones: OscillatorNode[] }[] = [];
  const waking = sound.resume().then(() => { running = sound.state === 'running'; }, () => {});
  const timeout = new Promise<void>((resolve) => { window.setTimeout(resolve, WAKE_MS); });
  void Promise.race([waking, timeout]).then(() => { if (!running) close(); });

  function close() {
    if (closed) return;
    closed = true;
    void sound.close().catch(() => {});
  }

  const out = (node: AudioNode, reverbShare: number) => {
    const send = sound.createGain();
    send.gain.value = reverbShare;
    node.connect(dry);
    node.connect(send).connect(wet);
  };

  const tone = (frequency: number, at: number, level: number, decay: number, type: OscillatorType = 'sine', reverbShare = 0.6) => {
    const oscillator = sound.createOscillator();
    const gain = sound.createGain();
    oscillator.type = type;
    oscillator.frequency.value = frequency;
    gain.gain.setValueAtTime(0.0001, at);
    gain.gain.exponentialRampToValueAtTime(level, at + 0.012);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + decay);
    oscillator.connect(gain);
    out(gain, reverbShare);
    oscillator.start(at);
    oscillator.stop(at + decay + 0.05);
  };

  const sweep = (at: number, seconds: number, from: number, to: number, level: number) => {
    const noise = noiseOf(sound, seconds + 0.1);
    const band = sound.createBiquadFilter();
    const gain = sound.createGain();
    band.type = 'bandpass';
    band.Q.value = 1.4;
    band.frequency.setValueAtTime(from, at);
    band.frequency.exponentialRampToValueAtTime(to, at + seconds);
    gain.gain.setValueAtTime(0.0001, at);
    gain.gain.exponentialRampToValueAtTime(level, at + seconds * 0.8);
    gain.gain.exponentialRampToValueAtTime(0.0001, at + seconds);
    noise.connect(band).connect(gain);
    out(gain, 0.5);
    noise.start(at);
    noise.stop(at + seconds + 0.1);
  };

  const rise = (now: number) => {
    sweep(now + 0.15, 1.35, 220, 2600, 0.05);
    const oscillator = sound.createOscillator();
    const gain = sound.createGain();
    oscillator.frequency.setValueAtTime(ROOT / 2, now);
    oscillator.frequency.exponentialRampToValueAtTime(ROOT, now + 1.4);
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(0.07, now + 1.3);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 1.6);
    oscillator.connect(gain);
    out(gain, 0.2);
    oscillator.start(now);
    oscillator.stop(now + 1.7);
  };

  const ignite = (now: number) => {
    const oscillator = sound.createOscillator();
    const gain = sound.createGain();
    oscillator.frequency.setValueAtTime(ROOT / 1.5, now);
    oscillator.frequency.exponentialRampToValueAtTime(ROOT / 3, now + 0.5);
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(0.32, now + 0.01);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.7);
    oscillator.connect(gain);
    out(gain, 0.3);
    oscillator.start(now);
    oscillator.stop(now + 0.75);
    GLINTS.forEach((frequency, strand) => { tone(frequency, now + 0.03 + strand * 0.11, 0.016, 0.5); });
  };

  const bloom = (now: number) => {
    const gain = sound.createGain();
    const filter = sound.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(500, now);
    filter.frequency.exponentialRampToValueAtTime(2200, now + 1.6);
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.exponentialRampToValueAtTime(0.11, now + 0.7);
    gain.gain.exponentialRampToValueAtTime(0.06, now + 2.4);
    filter.connect(gain);
    out(gain, 0.7);
    const tones = PAD.flatMap((ratio) => [-4, 4].map((cents) => {
      const oscillator = sound.createOscillator();
      oscillator.type = ratio === 1 ? 'triangle' : 'sine';
      oscillator.frequency.value = ROOT * ratio;
      oscillator.detune.value = cents;
      const voice = sound.createGain();
      voice.gain.value = 1 / PAD.length / 2;
      oscillator.connect(voice).connect(filter);
      oscillator.start(now);
      return oscillator;
    }));
    pad.push({ gain, tones });
    tone(ROOT * 4, now + 0.04, 0.07, 2.6);
    tone(ROOT * 8, now + 0.04, 0.018, 1.8);
  };

  const release = (now: number, seconds: number) => {
    for (const { gain, tones } of pad.splice(0)) {
      gain.gain.cancelScheduledValues(now);
      gain.gain.setValueAtTime(Math.max(gain.gain.value, 0.0001), now);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + seconds);
      for (const oscillator of tones) oscillator.stop(now + seconds + 0.05);
    }
  };

  const actions = {
    rise,
    draw: ignite,
    bloom,
    name: (now: number) => { [0, 2, 4].forEach((step, at) => { tone(GLINTS[step] * 2, now + at * 0.09, 0.006, 0.6, 'sine', 0.9); }); },
    tagline: (now: number) => { tone(ROOT * 3, now, 0.035, 2.2); tone(ROOT * 6, now + 0.02, 0.01, 1.6); },
    lift: (now: number) => { release(now, 1.1); sweep(now, 0.9, 1800, 380, 0.025); },
  };

  return {
    cue: (phase) => {
      void waking.then(() => { if (running && !closed) actions[phase](sound.currentTime + 0.01); });
    },
    stop: (fadeSeconds) => {
      if (closed) return;
      if (!running) { close(); return; }
      const now = sound.currentTime;
      master.gain.cancelScheduledValues(now);
      master.gain.setValueAtTime(master.gain.value, now);
      master.gain.linearRampToValueAtTime(0, now + fadeSeconds);
      window.setTimeout(close, fadeSeconds * 1000 + 3000);
    },
  };
}
