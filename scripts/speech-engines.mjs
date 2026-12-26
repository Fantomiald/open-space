import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const { packages } = JSON.parse(readFileSync(path.join(root, 'package-lock.json'), 'utf8'));
const WINDOWS = ['win-x64', 'win-arm64'];
// the systems named as arguments (the server's archive), else those the app is packaged for from this computer
const named = process.argv.slice(2);
const packaged = process.platform === 'darwin' ? ['darwin-arm64', 'darwin-x64', ...WINDOWS] : WINDOWS;
const platforms = named.length ? named : packaged;

const versionIn = (folder) => {
  const manifest = path.join(folder, 'package.json');
  return existsSync(manifest) ? JSON.parse(readFileSync(manifest, 'utf8')).version : null;
};

for (const platform of platforms) {
  const name = `node_modules/sherpa-onnx-${platform}`;
  const { version, resolved, integrity } = packages[name];
  const folder = path.join(root, name);
  if (versionIn(folder) === version) continue;
  const response = await fetch(resolved);
  if (!response.ok) throw new Error(`${resolved}: ${response.status}`);
  const archive = Buffer.from(await response.arrayBuffer());
  if (`sha512-${createHash('sha512').update(archive).digest('base64')}` !== integrity) throw new Error(`${resolved} is not the expected package`);
  const unpacked = path.join(root, 'node_modules', `.speech-${platform}`);
  rmSync(unpacked, { recursive: true, force: true });
  mkdirSync(unpacked, { recursive: true });
  writeFileSync(path.join(unpacked, 'package.tgz'), archive);
  execFileSync('tar', ['-xzf', 'package.tgz'], { cwd: unpacked });
  rmSync(folder, { recursive: true, force: true });
  renameSync(path.join(unpacked, 'package'), folder);
  rmSync(unpacked, { recursive: true, force: true });
}
