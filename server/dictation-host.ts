import { randomBytes } from 'node:crypto';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import sherpa from 'sherpa-onnx-node';
import { speechRate } from '../shared/dictation.ts';

const model = process.env.DICTATION_MODEL ?? '';
const base = `/${randomBytes(24).toString('hex')}`;
const file = (name: string) => path.join(model, name);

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

function hear(bytes: Buffer, sampleRate: number): string {
  const samples = new Float32Array(bytes.length >> 1);
  for (let index = 0; index < samples.length; index++) samples[index] = bytes.readInt16LE(index * 2) / 32_768;
  const stream = recognizer.createStream();
  stream.acceptWaveform({ samples, sampleRate });
  recognizer.decode(stream);
  return recognizer.getResult(stream).text.trim();
}

const server = http.createServer(async (req, res) => {
  const rate = speechRate(req.headers['content-type']);
  if (req.method !== 'POST' || req.url !== base || !rate) { res.writeHead(404).end(); req.resume(); return; }
  try {
    const chunks: Buffer[] = [];
    for await (const chunk of req as AsyncIterable<Buffer>) chunks.push(chunk);
    if (res.destroyed) return;
    const text = hear(Buffer.concat(chunks), rate);
    res.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ text }));
  } catch (error) {
    console.error('dictation host:', error);
    if (!res.headersSent) res.writeHead(500);
    res.end();
  }
});

const parentPort = (process as { parentPort?: { postMessage(message: unknown): void } }).parentPort;
server.listen(0, '127.0.0.1', () => {
  const address = `http://127.0.0.1:${(server.address() as AddressInfo).port}${base}`;
  if (parentPort) parentPort.postMessage({ address });
  else process.send?.({ address });
});
process.on('disconnect', () => process.exit(0));
