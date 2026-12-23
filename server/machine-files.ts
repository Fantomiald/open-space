// The files of a linked machine (server/machines.ts), for the pages and the phones of this computer: /machines/<id>/…,
// once http.ts has let the caller in. Only the paths read here exist. The request to the machine is made from what was
// checked and carries nothing of the one received but a single range and the file sent. What comes back is another
// computer's content shown under this computer's address: its headers are written here from the name asked, only its
// status (200, 206, 304, 404), length and range are copied, and its bytes are passed on as they come, never kept.
import type http from 'node:http';
import https from 'node:https';
import { pipeline } from 'node:stream';
import { machineOf } from '../shared/machines.ts';
import { PREVIEW_TYPES } from '../shared/protocol.ts';
import { ATTACHMENT_NAME } from './attachments.ts';
import { BOUNDARY } from './browser.ts';
import { attachmentAnswer, previewAnswer, uploadAnswer, type MachineCaller, type Served } from './http.ts';
import { st } from './i18n/index.ts';
import { isJson } from './json.ts';
import { reach, type Dial, type Machine } from './machines.ts';
import { relativePath } from './messages.ts';
import { DEVICE_COOKIE } from './security.ts';
import { MAX_UPLOAD_BYTES, UPLOAD_ID } from './uploads.ts';

type Linked = Pick<Machine, 'name' | 'address' | 'cookie'> & { online: boolean };

export interface MachineFilesOptions {
  /** the machine of that id, `online` while its standing link is */
  find: (id: string) => Linked | undefined;
  /** how it is reached, for the tests (see Dial) */
  dial?: Dial;
  /** how long it may take to answer */
  answerMs?: number;
}

/** What is asked of the machine, and how its answer is told. */
type Wanted = Served & { path: string };

const MACHINE_PATH = /^\/machines\/([a-z0-9]{8})\/(.*)$/;
const RANGE = /^bytes=(\d+-\d*|-\d+)$/;
const CONTENT_RANGE = /^bytes (\d+-\d+|\*)\/\d+$/;
/** the longest answer read about an upload */
const MAX_ANSWER = 4096;
const NO_STORE = { 'X-Content-Type-Options': 'nosniff', 'Cache-Control': 'no-store' };

const decoded = (text: string): string | null => {
  try { return decodeURIComponent(text); } catch { return null; }
};

/** A session of that machine, named as the pages know it (`<machine>_<id>`) or as the machine does; null for any other. */
function sessionThere(machine: string, raw: string): string | null {
  const id = raw.startsWith(`${machine}_`) ? raw.slice(machine.length + 1) : raw;
  return /^[\w-]{1,100}$/.test(id) && !machineOf(id) ? id : null;
}

function attachment(rest: string, query: URLSearchParams): Wanted | null {
  if (!ATTACHMENT_NAME.test(rest)) return null;
  const title = query.get('name');
  const asked = title === null ? '' : `?name=${encodeURIComponent(title)}`;
  return { ...attachmentAnswer(rest, title), path: `/attachments/${rest}${asked}` };
}

function uploadedFile(rest: string, query: URLSearchParams): Wanted | null {
  const id = decoded(rest);
  if (!id || !UPLOAD_ID.test(id)) return null;
  const [folder = '', name = ''] = id.split('/');
  if (name === '.' || name === '..') return null;
  const download = query.has('download');
  return { ...uploadAnswer(name, download), path: `/uploads/${folder}/${encodeURIComponent(name)}${download ? '?download' : ''}` };
}

function sessionFile(machine: string, rest: string): Wanted | null {
  const [first, ...names] = rest.split('/').map(decoded);
  const session = sessionThere(machine, first ?? '');
  const relative = names.includes(null) ? null : relativePath(names.join('/'));
  const type = relative ? PREVIEW_TYPES[relative.slice(relative.lastIndexOf('.') + 1).toLowerCase()] : undefined;
  if (!session || !relative || !type) return null;
  return { ...previewAnswer(type), path: `/files/${session}/${relative.split('/').map(encodeURIComponent).join('/')}` };
}

/**
 * The picture of a session's browser, to a picture of the page only: opened on its own, a browser may render each part
 * as what it claims to be.
 */
function browserView(machine: string, rest: string, req: http.IncomingMessage, query: URLSearchParams): Wanted | null {
  const [first = '', view, ...more] = rest.split('/');
  const session = sessionThere(machine, first);
  if (!session || view !== 'view' || more.length || (req.headers['sec-fetch-dest'] ?? 'image') !== 'image') return null;
  const lane = Number(query.get('lane') ?? 0);
  return {
    headers: { 'Content-Type': `multipart/x-mixed-replace; boundary=${BOUNDARY}`, 'Cache-Control': 'no-store' },
    path: `/browser/${session}/view?lane=${Number.isInteger(lane) && lane >= 0 && lane < 100 ? lane : 0}`,
  };
}

function wantedFile(machine: string, route: string, req: http.IncomingMessage, query: URLSearchParams, may: MachineCaller): Wanted | null {
  const slash = route.indexOf('/');
  const rest = route.slice(slash + 1);
  switch (route.slice(0, slash + 1)) {
    case 'attachments/': return attachment(rest, query);
    case 'uploads/': return uploadedFile(rest, query);
    case 'files/': return may.files ? sessionFile(machine, rest) : null;
    case 'browser/': return browserView(machine, rest, req, query);
    default: return null;
  }
}

function unreachable(res: http.ServerResponse, name: string) {
  if (!res.destroyed) res.writeHead(502, { ...NO_STORE, 'Content-Type': 'text/plain; charset=utf-8' }).end(st.machines.offline(name));
}

/** Tells the reader what the machine answered for a file: our headers, its bytes. */
function passOn(answer: http.IncomingMessage, res: http.ServerResponse, name: string, { headers, ranged }: Served) {
  const status = answer.statusCode ?? 0;
  if (status !== 200 && status !== 206) {
    if (status === 304 || status === 404) res.writeHead(status, NO_STORE).end();
    else unreachable(res, name);
    answer.destroy();
    return;
  }
  const length = answer.headers['content-length'], range = answer.headers['content-range'];
  res.writeHead(status, {
    'X-Content-Type-Options': 'nosniff',
    // opened on its own, whatever the bytes are runs nothing; the browser's PDF viewer does not open in a sandbox
    ...(headers['Content-Type'] === 'application/pdf' ? {} : { 'Content-Security-Policy': 'sandbox' }),
    ...(ranged ? { 'Accept-Ranges': 'bytes' } : {}),
    ...headers,
    ...(length ? { 'Content-Length': length } : {}),
    ...(range && CONTENT_RANGE.test(range) ? { 'Content-Range': range } : {}),
  });
  // one side failing ends the other: a file cut short never passes for a whole one
  pipeline(answer, res, () => {});
}

/** The id and size the machine gave an upload, and nothing else of what it said; null when that is not what it said. */
async function uploadedAs(answer: http.IncomingMessage): Promise<{ id: string; size: number } | null> {
  if (answer.statusCode !== 200) return null;
  try {
    let text = '';
    for await (const chunk of answer) {
      text += String(chunk);
      if (text.length > MAX_ANSWER) return null;
    }
    const raw: unknown = JSON.parse(text);
    if (!isJson(raw) || typeof raw.id !== 'string' || !UPLOAD_ID.test(raw.id) || !Number.isSafeInteger(raw.size)) return null;
    return { id: raw.id, size: raw.size as number };
  } catch {
    return null;
  }
}

export function machineFiles({ find, dial, answerMs = 20_000 }: MachineFilesOptions) {
  /** A request to the machine, with nothing but what is given and the cookie it gave this computer. */
  function call(machine: Linked, res: http.ServerResponse, method: string, path: string, headers: http.OutgoingHttpHeaders) {
    const { hostname } = new URL(machine.address);
    const request = https.request({
      ...reach(hostname), host: hostname, method, path, ...(dial ? { createConnection: dial } : { agent: false }),
      headers: { ...headers, Cookie: `${DEVICE_COOKIE}=${machine.cookie}` },
    });
    // a silent machine is given up on until it answers; after that, a still browser view may send nothing for long
    request.setTimeout(answerMs, () => request.destroy());
    request.on('response', () => request.setTimeout(0));
    request.on('error', () => {});
    request.on('close', () => { if (!res.headersSent) unreachable(res, machine.name); });
    // the reader left (a view closed, a download cancelled): the machine is let go at once
    res.on('close', () => request.destroy());
    return request;
  }

  /** POST /machines/<id>/upload?name=: a file of the page sent on to the machine as it arrives (see POST /upload). */
  function upload(req: http.IncomingMessage, res: http.ServerResponse, url: URL, machine: Linked, ownPage: boolean) {
    const refuse = (status: number) => { res.writeHead(status, NO_STORE).end(); req.resume(); };
    if (req.method !== 'POST') { refuse(405); return; }
    if (!ownPage) { refuse(403); return; }
    const declared = Number(req.headers['content-length']);
    if (!Number.isFinite(declared) || declared > MAX_UPLOAD_BYTES) { refuse(413); return; }
    if (!machine.online) { unreachable(res, machine.name); req.resume(); return; }
    const request = call(machine, res, 'POST', `/upload?name=${encodeURIComponent(url.searchParams.get('name') ?? '')}`, {
      Origin: machine.address, 'Content-Type': 'application/octet-stream', 'Content-Length': declared,
    });
    request.on('response', (answer) => {
      void uploadedAs(answer).then((found) => {
        if (!found) unreachable(res, machine.name);
        else if (!res.destroyed) res.writeHead(200, { ...NO_STORE, 'Content-Type': 'application/json' }).end(JSON.stringify(found));
        answer.destroy();
      });
    });
    // what is left of a file the machine will not take is read and dropped
    request.on('close', () => { req.unpipe(request); req.resume(); });
    req.pipe(request);
  }

  return (req: http.IncomingMessage, res: http.ServerResponse, url: URL, may: MachineCaller) => {
    // the address as written only: dot segments, spelled out or encoded, are not resolved but refused
    const [, id = '', route = ''] = (req.url?.split('?')[0] === url.pathname && MACHINE_PATH.exec(url.pathname)) || [];
    const machine = id ? find(id) : undefined;
    if (machine && route === 'upload') { upload(req, res, url, machine, may.ownPage); return; }
    const wanted = machine ? wantedFile(id, route, req, url.searchParams, may) : null;
    if (!machine || !wanted) { res.writeHead(404, NO_STORE).end(); req.resume(); return; }
    if (req.method !== 'GET' && req.method !== 'HEAD') { res.writeHead(405, { ...NO_STORE, Allow: 'GET, HEAD' }).end(); req.resume(); return; }
    if (!machine.online) { unreachable(res, machine.name); return; }
    const { range } = req.headers;
    const request = call(machine, res, req.method, wanted.path, range && RANGE.test(range) ? { Range: range } : {});
    request.on('response', (answer) => passOn(answer, res, machine.name, wanted));
    request.end();
  };
}
