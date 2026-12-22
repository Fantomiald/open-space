import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { parseEnvBlock, SECRET_TTL_MS } from '../shared/secrets.ts';
import { parseClientMessage } from './messages.ts';
import { answerSecrets, envFileAt, envValue, installScript, loginOf, SecretStore, withEnvLine, type SecretsApiDeps } from './secrets.ts';

let base: string;
before(() => { base = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'office-secrets-'))); });
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

describe('the keys given to a session', () => {
  it('keeps them by session, gives back their names only, and forgets them', () => {
    const changed: string[] = [];
    const store = new SecretStore((id) => changed.push(id));
    assert.deepEqual(store.set('a', [{ name: 'TOKEN', value: 'one' }, { name: 'bad name', value: 'x' }, { name: 'EMPTY', value: '' }, { name: 'TOKEN', value: 'two' }]), ['TOKEN']);
    assert.equal(store.get('a', 'TOKEN'), 'two', 'the later one wins');
    assert.equal(store.get('b', 'TOKEN'), null, 'another session has none');
    store.set('a', [{ name: 'API_KEY', value: 'k' }]);
    assert.deepEqual(store.names('a'), ['API_KEY', 'TOKEN']);
    store.drop('a', 'TOKEN');
    assert.deepEqual(store.names('a'), ['API_KEY']);
    store.drop('a');
    assert.deepEqual(store.names('a'), []);
    assert.deepEqual(changed, ['a', 'a', 'a', 'a']);
  });

  it('forgets them after their time', () => {
    let now = 0;
    const changed: string[] = [];
    const store = new SecretStore((id) => changed.push(id), () => now);
    store.set('a', [{ name: 'TOKEN', value: 'one' }]);
    now = SECRET_TTL_MS;
    assert.equal(store.get('a', 'TOKEN'), null);
    assert.deepEqual(store.names('a'), []);
    store.sweep();
    assert.deepEqual(changed, ['a', 'a'], 'the page is told when they go');
  });

  it('reads a pasted .env block, and nothing else as one', () => {
    assert.deepEqual(parseEnvBlock('# keys\nexport A=1\nB = "two words"\n\nC=\'x=y\''), [{ name: 'A', value: '1' }, { name: 'B', value: 'two words' }, { name: 'C', value: 'x=y' }]);
    assert.equal(parseEnvBlock('sk-abc123'), null, 'a lone value');
    assert.equal(parseEnvBlock('A=1\nnot a line'), null);
  });

  it('accepts keys from the page, with valid names only', () => {
    assert.deepEqual(parseClientMessage({ t: 'secrets', sessionId: 's1', requestId: 'secrets-1', entries: [{ name: 'TOKEN', value: ' padded ' }] }), { t: 'secrets', sessionId: 's1', requestId: 'secrets-1', entries: [{ name: 'TOKEN', value: ' padded ' }] });
    assert.equal(parseClientMessage({ t: 'secrets', sessionId: 's1', entries: [{ name: '1BAD', value: 'x' }] }), null);
    assert.equal(parseClientMessage({ t: 'secrets', sessionId: 's1', entries: [] }), null);
    assert.deepEqual(parseClientMessage({ t: 'forgetSecrets', sessionId: 's1' }), { t: 'forgetSecrets', sessionId: 's1' });
    assert.equal(parseClientMessage({ t: 'forgetSecrets', sessionId: 's1', names: ['a b'] }), null);
  });
});

describe('a key written into a .env file', () => {
  it('replaces its line where it is, keeps export, or adds it at the end', () => {
    assert.equal(withEnvLine('A=1\nTOKEN=old\nB=2\n', 'TOKEN', 'new'), 'A=1\nTOKEN=new\nB=2\n');
    assert.equal(withEnvLine('export TOKEN=old', 'TOKEN', 'new'), 'export TOKEN=new');
    assert.equal(withEnvLine('A=1', 'TOKEN', 'new'), 'A=1\nTOKEN=new\n');
    assert.equal(withEnvLine('MY_TOKEN=keep\n', 'TOKEN', 'new'), 'MY_TOKEN=keep\nTOKEN=new\n', 'another name ending the same is left alone');
    assert.equal(envValue('sk-abc_1.2'), 'sk-abc_1.2');
    assert.equal(envValue('a b"c\\'), '"a b\\"c\\\\"');
  });

  it('stays inside the folders sessions work in', () => {
    const root = path.join(base, 'projects');
    mkdirSync(path.join(root, 'app'), { recursive: true });
    mkdirSync(path.join(base, 'elsewhere'));
    writeFileSync(path.join(base, 'elsewhere', '.env'), '');
    symlinkSync(path.join(base, 'elsewhere', '.env'), path.join(root, 'app', '.env.link'));
    assert.equal(envFileAt(path.join(root, 'app'), '.env', [root]), path.join(root, 'app', '.env'));
    assert.equal(envFileAt(path.join(root, 'app'), '../../elsewhere/.env', [root]), null);
    assert.equal(envFileAt(path.join(root, 'app'), '.env.link', [root]), null, 'a link out');
    assert.equal(envFileAt(path.join(root, 'app'), 'missing/.env', [root]), null, 'its folder must exist');
  });
});

/** a fake Open Space: the store, a user who answers every box with `given`, and a browser that records cookies, logins and what is typed */
function deps(store: SecretStore, roots: string[], given: Record<string, string> | null, cookies: unknown[] = [], logins: unknown[] = [], typed: unknown[] = []): SecretsApiDeps {
  return {
    store, roots: () => roots,
    ask: async (sessionId, names) => {
      if (!given) return null;
      store.set(sessionId, names.flatMap((name) => (given[name] ? [{ name, value: given[name] }] : [])));
      return store.names(sessionId);
    },
    setCookie: async (_, cookie, shared) => { cookies.push({ ...cookie, shared }); },
    signIn: async (_, login) => { logins.push(login); },
    type: async (_, input) => { typed.push(input); return 'https://example.org/form'; },
  };
}

describe('what os-secret asks for', () => {
  const form = (fields: Record<string, string>) => new URLSearchParams(fields);

  it('asks with the whole reason, however long', async () => {
    const why = `${'because '.repeat(200)}end`;
    const reasons: string[] = [];
    const api = { ...deps(new SecretStore(() => {}), [base], null), ask: async (_: string, __: string[], given: string) => { reasons.push(given); return null; } };
    await answerSecrets({ sessionId: 's', action: 'ask', form: form({ names: 'NEW', why }) }, api);
    assert.deepEqual(reasons, [why]);
  });

  it('asks the user only for the keys missing, and says when they refuse', async () => {
    const store = new SecretStore(() => {});
    store.set('s', [{ name: 'HELD', value: 'h' }]);
    const asked: string[][] = [];
    const api = { ...deps(store, [base], { NEW: 'n' }), ask: async (id: string, names: string[]) => { asked.push(names); store.set(id, [{ name: 'NEW', value: 'n' }]); return store.names(id); } };
    const reply = await answerSecrets({ sessionId: 's', action: 'ask', form: form({ names: ' HELD NEW' }) }, api);
    assert.equal(reply.status, 200);
    assert.deepEqual(asked, [['NEW']]);
    assert.match(reply.text, /Ready: HELD \(pasted\), NEW \(pasted\)/);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'ask', form: form({ names: 'OTHER' }) }, deps(store, [base], null))).status, 409);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'ask', form: form({ names: 'not-a-name' }) }, api)).status, 400);
  });

  it('writes, sets as a cookie and forgets a key, never telling its value', async () => {
    const store = new SecretStore(() => {});
    store.set('s', [{ name: 'TOKEN', value: 'tok-123456' }]);
    const cookies: unknown[] = [];
    const api = deps(store, [base], null, cookies);
    const env = await answerSecrets({ sessionId: 's', action: 'env', form: form({ name: 'TOKEN', cwd: base, file: '.env.local', as: 'APP_TOKEN' }) }, api);
    assert.equal(env.status, 200);
    assert.doesNotMatch(env.text, /tok-123456/);
    assert.equal(readFileSync(path.join(base, '.env.local'), 'utf8'), 'APP_TOKEN=tok-123456\n');
    if (process.platform !== 'win32') assert.equal(statSync(path.join(base, '.env.local')).mode & 0o777, 0o600);
    const cookie = await answerSecrets({ sessionId: 's', action: 'cookie', form: form({ name: 'TOKEN', url: 'https://example.com', as: 'sid' }) }, api);
    assert.equal(cookie.status, 200);
    assert.deepEqual(cookies, [{ name: 'sid', value: 'tok-123456', url: 'https://example.com', shared: false }]);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'cookie', form: form({ name: 'TOKEN', url: 'file:///etc' }) }, api)).status, 400);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'list', form: form({}) }, api)).text, 'TOKEN');
    assert.equal((await answerSecrets({ sessionId: 's', action: 'forget', form: form({ name: 'TOKEN' }) }, api)).status, 200);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'env', form: form({ name: 'TOKEN', cwd: base }) }, api)).status, 404);
  });

  it('gives the filter around the session’s Playwright every key, by name, to hide them', async () => {
    const store = new SecretStore(() => {});
    store.set('s', [{ name: 'TOKEN', value: 'tok-123456' }, { name: 'PASSWORD', value: 'p"w' }]);
    const reply = await answerSecrets({ sessionId: 's', action: 'values', form: form({}) }, deps(store, [base], null));
    assert.equal(reply.status, 200);
    assert.deepEqual(JSON.parse(reply.text), { PASSWORD: 'p"w', TOKEN: 'tok-123456' });
    assert.deepEqual(JSON.parse((await answerSecrets({ sessionId: 'other', action: 'values', form: form({}) }, deps(store, [base], null))).text), {});
  });
});

describe('os-secret in the browser: auth and type', () => {
  const form = (fields: Record<string, string>) => new URLSearchParams(fields);

  it('reads a login as user:password, or as the password alone with a user', () => {
    assert.deepEqual(loginOf('qa:p@ss:w/rd'), { username: 'qa', password: 'p@ss:w/rd' });
    assert.deepEqual(loginOf('dev:'), { username: 'dev', password: '' });
    assert.deepEqual(loginOf('p@ss:w/rd', 'qa'), { username: 'qa', password: 'p@ss:w/rd' });
    assert.equal(loginOf('no-colon'), null);
    assert.equal(loginOf('pw', 'a:b'), null);
  });

  it('signs a browser in to a site, never telling the login', async () => {
    const store = new SecretStore(() => {});
    store.set('s', [{ name: 'STAGING_LOGIN', value: 'qa:pw-123456' }, { name: 'STAGING_PASSWORD', value: 'pw:123456' }, { name: 'TOKEN', value: 'tok-123456' }]);
    const logins: unknown[] = [];
    const api = deps(store, [base], null, [], logins);
    const signed = await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'STAGING_LOGIN', url: 'https://staging.example.org/en' }) }, api);
    assert.equal(signed.status, 200);
    assert.match(signed.text, /https:\/\/staging\.example\.org in your browser/);
    assert.doesNotMatch(signed.text, /pw-123456/);
    assert.deepEqual(logins, [{ url: 'https://staging.example.org/en', username: 'qa', password: 'pw-123456' }]);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'STAGING_PASSWORD', url: 'https://staging.example.org', user: 'qa' }) }, api)).status, 200);
    assert.deepEqual(logins[1], { url: 'https://staging.example.org', username: 'qa', password: 'pw:123456' });
    // Chrome keeps a login until it closes: in the shared browser, it would stay after the session
    const shared = await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'STAGING_LOGIN', url: 'https://staging.example.org', shared: '1' }) }, api);
    assert.equal(shared.status, 400);
    assert.match(shared.text, /your own browser only/);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'TOKEN', url: 'https://staging.example.org' }) }, api)).status, 400);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'TOKEN', url: 'https://staging.example.org', user: 'a:b' }) }, api)).status, 400);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'STAGING_LOGIN', url: 'file:///etc' }) }, api)).status, 400);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'MISSING', url: 'https://staging.example.org' }) }, api)).status, 404);
    const refused = await answerSecrets({ sessionId: 's', action: 'auth', form: form({ name: 'STAGING_LOGIN', url: 'https://staging.example.org' }) }, { ...api, signIn: async () => { throw new Error('the site refused this user and password'); } });
    assert.equal(refused.status, 409);
    assert.match(refused.text, /refused this user and password/);
    assert.equal(logins.length, 2);
  });

  it('types a key into a tab, telling the tab and never the key', async () => {
    const store = new SecretStore(() => {});
    store.set('s', [{ name: 'API_KEY', value: 'ak-123456' }]);
    const typed: unknown[] = [];
    const api = deps(store, [base], null, [], [], typed);
    const done = await answerSecrets({ sessionId: 's', action: 'type', form: form({ name: 'API_KEY', url: 'https://example.org/', shared: '1' }) }, api);
    assert.equal(done.status, 200);
    assert.equal(done.text, 'API_KEY typed into the field that has focus in https://example.org/form.');
    assert.deepEqual(typed, [{ value: 'ak-123456', url: 'https://example.org/', shared: true, anyField: false }]);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'type', form: form({ name: 'API_KEY', any: '1' }) }, api)).status, 200);
    assert.deepEqual(typed[1], { value: 'ak-123456', url: '', shared: false, anyField: true });
    assert.equal((await answerSecrets({ sessionId: 's', action: 'type', form: form({ name: 'API_KEY', url: 'javascript:alert(1)' }) }, api)).status, 400);
    assert.equal((await answerSecrets({ sessionId: 's', action: 'type', form: form({ name: 'MISSING' }) }, api)).status, 404);
    const unfocused = await answerSecrets({ sessionId: 's', action: 'type', form: form({ name: 'API_KEY' }) }, { ...api, type: async () => { throw new Error('no field to type in has focus in https://example.org/form: click in it first'); } });
    assert.equal(unfocused.status, 409);
    assert.match(unfocused.text, /no field to type in has focus/);
    assert.doesNotMatch(unfocused.text, /ak-123456/);
  });
});

describe('the os-secret command', { skip: process.platform === 'win32' }, () => {
  let server: http.Server;
  let url: string;
  const store = new SecretStore(() => {});
  const cookies: unknown[] = [];
  const logins: unknown[] = [];
  const typed: unknown[] = [];
  const run = (args: string[], cwd = base) => new Promise<{ code: number; out: string; err: string }>((resolve) => {
    const bin = installScript(path.join(base, 'office'));
    execFile(path.join(bin, 'os-secret'), args, { cwd, env: { PATH: process.env.PATH, OPEN_SPACE_SECRETS: url } }, (error, out, err) => resolve({ code: error ? Number(error.code) : 0, out, err }));
  });

  before(async () => {
    server = http.createServer(async (req, res) => {
      const chunks: Buffer[] = [];
      for await (const chunk of req as AsyncIterable<Buffer>) chunks.push(chunk);
      const action = req.url?.split('/').pop() ?? '';
      const reply = await answerSecrets({ sessionId: 's', action, form: new URLSearchParams(Buffer.concat(chunks).toString()) }, deps(store, [base], { GEMINI_KEY: 'gm-secret-value' }, cookies, logins, typed));
      res.writeHead(reply.status).end(reply.text);
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    const address = server.address();
    url = `http://127.0.0.1:${typeof address === 'object' && address ? address.port : 0}/secrets/s/key`;
  });
  after(() => new Promise<void>((resolve) => server.close(() => resolve())));

  it('asks, lists, and writes a key into a .env file of the folder it runs in', async () => {
    const asked = await run(['ask', 'GEMINI_KEY', '--why', 'the Gemini API']);
    assert.equal(asked.code, 0, asked.err);
    assert.match(asked.out, /Ready: GEMINI_KEY/);
    assert.equal((await run(['list'])).out.trim(), 'GEMINI_KEY');
    mkdirSync(path.join(base, 'web'), { recursive: true });
    const written = await run(['env', 'GEMINI_KEY', '--as', 'GEMINI_API_KEY'], path.join(base, 'web'));
    assert.equal(written.code, 0, written.err);
    assert.equal(readFileSync(path.join(base, 'web', '.env'), 'utf8'), 'GEMINI_API_KEY=gm-secret-value\n');
  });

  it('runs a command with the key, its value masked in what it prints, and its exit code kept', async () => {
    const used = await run(['run', 'GEMINI_KEY', '--', 'sh', '-c', 'echo "key=$GEMINI_KEY"; exit 3']);
    assert.equal(used.code, 3);
    assert.equal(used.out.trim(), 'key=[secret]');
    const unknown = await run(['run', 'NOPE', '--', 'true']);
    assert.equal(unknown.code, 1);
    assert.match(unknown.err, /No key named NOPE/);
  });

  it('masks every line of a key of several lines, a .p8 key, but its BEGIN and END lines', async () => {
    const p8 = '-----BEGIN PRIVATE KEY-----\nMIGTAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBHkwdwIBAQQg\nVd3kq8wY2Lr7cQe0b7uZ1kT9pXn8aB3cD4eF5gH6iJ7kL\nshort\n-----END PRIVATE KEY-----';
    store.set('s', [{ name: 'ASC_KEY', value: p8 }]);
    const printed = await run(['run', 'ASC_KEY', '--', 'sh', '-c', 'printf "%s\\n" "$ASC_KEY"']);
    assert.equal(printed.code, 0, printed.err);
    assert.doesNotMatch(printed.out, /MIGTAgEAMBMG|Vd3kq8wY2L/);
    assert.equal(printed.out.trim(), '-----BEGIN PRIVATE KEY-----\n[secret]\n[secret]\nshort\n-----END PRIVATE KEY-----');
  });

  it('hands a key as a file of its own, removed after the command, even when it fails', async () => {
    store.set('s', [{ name: 'ASC_KEY', value: 'line one of the key\nline two of the key' }]);
    const read = await run(['file', 'ASC_KEY', '--', 'sh', '-c', 'ls -l "$ASC_KEY_FILE" | cut -c1-10; cat "$ASC_KEY_FILE"; echo "$ASC_KEY_FILE" > used-path; exit 4']);
    assert.equal(read.code, 4, 'its exit code kept');
    assert.match(read.out, /^-rw-------/);
    assert.match(read.out, /\[secret\]\n\[secret\]/, 'its value masked in what it prints');
    const used = readFileSync(path.join(base, 'used-path'), 'utf8').trim();
    assert.equal(existsSync(used), false, 'removed');
    assert.equal((await run(['file', 'ASC_KEY'])).code, 2, 'a command is needed');
  });

  it('refuses to write a key into a .env git does not ignore', async () => {
    const repo = path.join(base, 'repo-env');
    mkdirSync(repo, { recursive: true });
    await new Promise((resolve) => execFile('git', ['-C', repo, 'init', '-q'], resolve));
    const refused = await run(['env', 'GEMINI_KEY'], repo);
    assert.equal(refused.code, 1);
    assert.match(refused.out, /not ignored by git/);
    assert.equal(existsSync(path.join(repo, '.env')), false);
    writeFileSync(path.join(repo, '.gitignore'), '.env\n');
    assert.equal((await run(['env', 'GEMINI_KEY'], repo)).code, 0);
  });

  it('passes the browser commands their flags, in any order', async () => {
    store.set('s', [{ name: 'STAGING_LOGIN', value: 'qa:pw-123456' }, { name: 'STAGING_PASSWORD', value: 'pw-123456' }]);
    const signed = await run(['auth', 'STAGING_LOGIN', 'https://staging.example.org']);
    assert.equal(signed.code, 0, signed.err);
    assert.equal((await run(['auth', 'STAGING_PASSWORD', '--user', 'qa', 'https://staging.example.org'])).code, 0);
    assert.deepEqual(logins, [
      { url: 'https://staging.example.org', username: 'qa', password: 'pw-123456' },
      { url: 'https://staging.example.org', username: 'qa', password: 'pw-123456' },
    ]);
    assert.equal((await run(['auth', 'STAGING_LOGIN', 'https://staging.example.org', '--shared'])).code, 1);
    assert.equal((await run(['cookie', 'STAGING_PASSWORD', '--shared', 'https://staging.example.org', '--as', 'sid'])).code, 0);
    assert.deepEqual(cookies, [{ name: 'sid', value: 'pw-123456', url: 'https://staging.example.org', shared: true }]);
    const done = await run(['type', 'STAGING_PASSWORD', '--shared']);
    assert.equal(done.code, 0, done.err);
    assert.match(done.out, /typed into the field that has focus in https:\/\/example\.org\/form/);
    assert.equal((await run(['type', '--any-field', 'STAGING_PASSWORD', 'https://example.org/'])).code, 0);
    assert.deepEqual(typed, [{ value: 'pw-123456', url: '', shared: true, anyField: false }, { value: 'pw-123456', url: 'https://example.org/', shared: false, anyField: true }]);
  });

  it('fails outside Atrium and on a refused request', async () => {
    const outside = await new Promise<number>((resolve) => execFile(path.join(base, 'office', 'bin', 'os-secret'), ['list'], { env: { PATH: process.env.PATH } }, (error) => resolve(error ? Number(error.code) : 0)));
    assert.equal(outside, 2);
    assert.equal((await run(['forget', 'MISSING'])).code, 1);
  });
});
