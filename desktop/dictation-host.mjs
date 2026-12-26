// A process of its own for the dictation: sherpa-onnx's native module runs here, so that a crash of it never takes the
// sessions down. Started by the app's main process (desktop/main.ts) as a utility process, since the packaged app cannot
// run as plain Node, else by the server with the computer's own Node (server/src/dictation/). The model is in the folder
// DICTATION_MODEL names.
//
// It listens on 127.0.0.1 behind an address nobody else knows, and only hears raw speech (audio/l16) posted there.
import { randomBytes } from 'node:crypto';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import sherpa from 'sherpa-onnx-node';

const model = process.env.DICTATION_MODEL ?? '';
const base = `/${randomBytes(24).toString('hex')}`;
const file = (name) => path.join(model, name);

const recognizer = new sherpa.OfflineRecognizer({
  featConfig: { sampleRate: 16_000, featureDim: 80 },
  modelConfig: {
    transducer: { encoder: file('encoder.int8.onnx'), decoder: file('decoder.int8.onnx'), joiner: file('joiner.int8.onnx') },
    tokens: file('tokens.txt'),
    numThreads: Math.min(4, Math.max(1, Math.floor(os.availableParallelism() / 2))),
    provider: 'cpu',
    modelType: 'nemo_transducer',
  },
});

/** The rate the server gives (`audio/l16;rate=16000`, checked there), or null. */
const rateOf = (type) => Number(/^audio\/l16;rate=(\d{4,6})$/.exec(type ?? '')?.[1]) || null;

function hear(bytes, sampleRate) {
  const samples = new Float32Array(bytes.length >> 1);
  for (let index = 0; index < samples.length; index++) samples[index] = bytes.readInt16LE(index * 2) / 32_768;
  const stream = recognizer.createStream();
  stream.acceptWaveform({ samples, sampleRate });
  recognizer.decode(stream);
  return recognizer.getResult(stream).text.trim();
}

const server = http.createServer(async (req, res) => {
  const rate = rateOf(req.headers['content-type']);
  if (req.method !== 'POST' || req.url !== base || !rate) { res.writeHead(404).end(); req.resume(); return; }
  try {
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    if (res.destroyed) return;
    const text = hear(Buffer.concat(chunks), rate);
    res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ text }));
  } catch (error) {
    console.error('dictation host:', error);
    if (!res.headersSent) res.writeHead(500);
    res.end();
  }
});

const { parentPort } = process;
server.listen(0, '127.0.0.1', () => {
  const address = `http://127.0.0.1:${server.address().port}${base}`;
  if (parentPort) parentPort.postMessage({ address });
  else console.log(JSON.stringify({ address }));
});
// without the app: the server holds stdin open for as long as it wants to be heard, and its end is the end of this one
if (!parentPort) {
  const over = () => process.exit(0);
  process.stdin.on('end', over).on('error', over).resume();
}
