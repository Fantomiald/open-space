import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, describe, test } from 'node:test';
import { AGENT_FILES } from '../shared/agent-protocol.ts';
import { TestHub } from './fixtures/hub.ts';
import { setupCommand } from './setup.ts';
import { agentVersion } from './version.ts';

const KEY = 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGZha2VrZXlmb3J0ZXN0c29ubHk= open-space@hub';
const repo = path.resolve(import.meta.dirname, '..');
const read = (file: string) => readFileSync(path.join(repo, file), 'utf8');

test('the setup lets the key run the gate only, and refuses anything but an ed25519 public key', () => {
  assert.ok(setupCommand(KEY).includes(`restrict,command=\\"sh $dir/gate\\" ${KEY}`));
  for (const bad of ['ssh-rsa AAAAB3Nza', `${KEY}"; rm -rf ~`, `${KEY}\nssh-ed25519 AAAA`, 'ssh-ed25519 AAAA $(id)']) {
    assert.throws(() => setupCommand(bad), bad);
  }
});

const hasSh = spawnSync('sh', ['-c', 'exit 0']).status === 0;

describe('the pasted setup and its gate', { skip: !hasSh && 'no sh here', timeout: 60_000 }, () => {
  const home = mkdtempSync(path.join(tmpdir(), 'agent-setup-')).replaceAll(path.sep, '/');
  const dir = `${home}/.open-space-agent`;
  const env = { ...process.env, HOME: home, OPEN_SPACE_AGENT_DIR: '' };
  after(() => {
    // the daemon attach started
    try { process.kill(JSON.parse(readFileSync(`${dir}/run/daemon.json`, 'utf8')).pid); } catch { /* none */ }
    rmSync(home, { recursive: true, force: true, maxRetries: 10 });
  });
  const gate = (command: string, input?: string) => spawnSync('sh', [`${dir}/gate`], { env: { ...env, SSH_ORIGINAL_COMMAND: command }, input, encoding: 'utf8', timeout: 30_000 });

  test('adds the key once, however many times it is pasted', () => {
    for (let paste = 0; paste < 2; paste++) assert.equal(spawnSync('sh', ['-c', setupCommand(KEY)], { env, encoding: 'utf8' }).status, 0);
    const lines = readFileSync(`${home}/.ssh/authorized_keys`, 'utf8').split('\n').filter(Boolean);
    // Git Bash spells the home its own way (/tmp/… for C:/Users/…/Temp/…)
    assert.equal(lines.length, 1);
    assert.match(lines[0], new RegExp(`^restrict,command="sh /\\S+/\\.open-space-agent/gate" ${KEY.replaceAll('+', '\\+')}$`));
  });

  test('says nothing is installed, installs what the hub sends, then reports the same version as the hub', () => {
    assert.equal(JSON.parse(gate('info').stdout).installed, false);
    const files = AGENT_FILES.map((file) => ({ path: file, data: Buffer.from(read(file)).toString('base64') }));
    assert.equal(gate('install', JSON.stringify({ files })).stdout.trim(), 'ok');
    const info = JSON.parse(gate('info').stdout);
    assert.equal(info.installed, true);
    assert.equal(info.agentVersion, agentVersion(read));
  });

  test('refuses to install a file outside the agent layout', () => {
    const result = gate('install', JSON.stringify({ files: [{ path: '../.ssh/authorized_keys', data: '' }] }));
    assert.notEqual(result.status, 0);
  });

  test('attach reaches a daemon it starts', async () => {
    const child = spawn('sh', [`${dir}/gate`], { env: { ...env, SSH_ORIGINAL_COMMAND: 'attach' } });
    const hub = new TestHub(child.stdout, child.stdin);
    try {
      hub.send({ t: 'hello', protocol: 1 });
      const welcome = await hub.next((frame) => frame.t === 'welcome', 30_000);
      assert.equal(welcome.t === 'welcome' && welcome.facts.agentVersion, agentVersion(read));
    } finally {
      child.stdin.end();
      await hub.closed;
    }
  });

  test('runs nothing else', () => {
    assert.equal(gate('sh -c id').status, 1);
  });
});
