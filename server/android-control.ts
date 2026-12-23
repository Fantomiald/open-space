// The touches and keys sent to an Android emulator, by the gRPC service every emulator of the SDK holds
// (emulator/lib/emulator_controller.proto): unlike `adb shell input`, a finger is followed as it moves, and two at once.
// gRPC is HTTP/2 with small messages: the few used here are written by hand rather than by a library.
import http2 from 'node:http2';

const SERVICE = '/android.emulation.control.EmulatorController';
const ANSWER_MS = 5000;

type Field = [number: number, value: number | string | Buffer | readonly number[]];

function varint(value: number): Buffer {
  const bytes: number[] = [];
  let rest = BigInt.asUintN(64, BigInt(Math.trunc(value)));
  do { bytes.push(Number(rest & 127n) | (rest > 127n ? 128 : 0)); rest >>= 7n; } while (rest);
  return Buffer.from(bytes);
}

/** A protobuf message: whole numbers as varints, texts and messages by their length, a list of numbers as packed floats. */
export function message(...fields: Field[]): Buffer {
  return Buffer.concat(fields.flatMap(([number, value]) => {
    if (typeof value === 'number') return [varint(number << 3), varint(value)];
    const content = typeof value === 'string' ? Buffer.from(value) : Buffer.isBuffer(value) ? value : Buffer.concat(value.map((each) => { const float = Buffer.alloc(4); float.writeFloatLE(each); return float; }));
    return [varint(number << 3 | 2), varint(content.length), content];
  }));
}

/** A message as gRPC sends it: not compressed, its length first. */
export function framed(content: Buffer): Buffer {
  const head = Buffer.alloc(5);
  head.writeUInt32BE(content.length, 1);
  return Buffer.concat([head, content]);
}

export interface Finger { x: number; y: number; down: boolean }

/** `streamInputEvent`'s messages: a touch of one finger or two, a key by its name (keydown then keyup), a text. */
export const touchEvent = (fingers: readonly Finger[]) => message([2, message(...fingers.map(({ x, y, down }, identifier): Field => [1, message([1, x], [2, y], [3, identifier], [4, down ? 1024 : 0], [7, 1])]))]);
export const keyEvent = (key: string) => message([1, message([2, 2], [4, key])]);
export const textEvent = (text: string) => message([1, message([5, text])]);

/** How a device is held, in degrees about its screen's axis: turned a quarter, Android turns what it shows. */
const ROTATION = 1;

/** The connection to an emulator's service, with the token it writes for its user. */
export class EmulatorControl {
  private readonly session: http2.ClientHttp2Session;
  private readonly headers: http2.OutgoingHttpHeaders;
  private inputs: http2.ClientHttp2Stream | null = null;

  constructor(port: number, token: string) {
    this.session = http2.connect(`http://127.0.0.1:${port}`);
    this.session.on('error', () => {});
    this.headers = { ':method': 'POST', 'content-type': 'application/grpc', te: 'trailers', authorization: `Bearer ${token}` };
  }

  /** In the order given: all go by one stream. */
  input(event: Buffer) {
    if (!this.inputs || this.inputs.closed || this.inputs.destroyed) {
      this.inputs = this.session.request({ ...this.headers, ':path': `${SERVICE}/streamInputEvent` });
      this.inputs.on('error', () => {});
      this.inputs.resume();
    }
    this.inputs.write(framed(event));
  }

  turn(degrees: number) { return this.ask('setPhysicalModel', message([1, ROTATION], [3, message([1, [0, 0, degrees]])])); }

  paste(text: string) { return this.ask('setClipboard', message([1, text])); }

  /** One question; rejects unless it was done. */
  ask(method: string, content: Buffer): Promise<Buffer> {
    return new Promise((resolve, reject) => {
      const request = this.session.request({ ...this.headers, ':path': `${SERVICE}/${method}` });
      const answer: Buffer[] = [];
      let status: string | undefined, why = '';
      const read = (headers: http2.IncomingHttpHeaders) => { status = headers['grpc-status']?.toString() ?? status; why = headers['grpc-message']?.toString() ?? why; };
      request.setTimeout(ANSWER_MS, () => request.close(http2.constants.NGHTTP2_CANCEL));
      request.on('response', read);
      request.on('trailers', read);
      request.on('data', (piece: Buffer) => answer.push(piece));
      request.on('error', reject);
      request.on('close', () => { if (status === '0') resolve(Buffer.concat(answer).subarray(5)); else reject(new Error(why || `the emulator refused ${method}`)); });
      request.end(framed(content));
    });
  }

  close() { this.session.destroy(); }
}
