import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { redactor } from '../shared/redact.ts';
import { maskPatch, secretPath } from './review-mask.ts';

const mask = redactor();
const masked = (file: string, ...lines: string[]) => maskPatch(file, lines.join('\n'), mask);

describe('the files that never go to a reviewer', () => {
  it('those whose name or folder says they hold keys', () => {
    for (const file of [
      '.env', 'app/.env.production', 'prod.env', '.envrc', '.dev.vars', 'certs/server.pem', 'app.p12', 'release.keystore', 'infra/prod.tfvars', 'terraform.tfstate', 'terraform.tfstate.backup',
      'keys/id_ed25519', 'id_rsa', 'credentials.json', '.npmrc', '.netrc', '.git-credentials', 'config/secrets.yml', 'app-secret.json', 'service-account-prod.json', 'gcp_service_account.json',
      'home/.ssh/config', '.aws/config', '.kube/config', '.docker/config.json', 'AuthKey_ABC.P8',
    ]) assert.ok(secretPath(file), file);
  });

  it('not the code that handles them, nor a public key', () => {
    for (const file of ['server/secrets.ts', 'src/token.ts', 'environment.ts', 'id_rsa.pub', 'keyboard.tsx', 'docs/secrets.md', 'package.json', 'docker/config.json']) assert.ok(!secretPath(file), file);
  });
});

describe('the keys left in a diff', () => {
  it('a private key goes whole, over all its lines, and what follows it stays', () => {
    const out = masked('a.ts', '@@ -0,0 +1,6 @@', '+const pem = `-----BEGIN RSA PRIVATE KEY-----', '+MIIEpAIBAAKCAQEA', '+abc=', '+-----END RSA PRIVATE KEY-----`;', '+const next = 1;');
    assert.equal(out, '@@ -0,0 +1,6 @@\n+•••\n+•••\n+•••\n+•••\n+const next = 1;');
  });

  it('a private key the hunk only shows the end of, or never closes', () => {
    assert.equal(masked('a.txt', '@@ -5,3 +5,3 @@', ' c2hvcnQ', '-YWJj', ' -----END PRIVATE KEY-----', ' after'), '@@ -5,3 +5,3 @@\n •••\n-•••\n •••\n after');
    assert.equal(masked('a.txt', '+-----BEGIN OPENSSH PRIVATE KEY-----', '+b3Blbn', '@@ -9 +9 @@', '+after'), '+•••\n+•••\n@@ -9 +9 @@\n+after');
  });

  it('a password written in the code, whatever the quotes, the spaces or the type', () => {
    for (const line of ["+const apiKey = 'hunter2';", '+  password: "hunter2",', '+let clientSecret: string = `hunter2`;', "+  'db-password' => 'hunter2',", '+token := "hunter2"', "+config['auth_token'] = 'hunter2'", '+const PASSPHRASE = "it\\"s hunter2";']) {
      const out = masked('a.ts', line);
      assert.ok(!out.includes('hunter2') && out.includes('•••'), out);
    }
  });

  it('a password without quotes in a configuration file, and the value under its name', () => {
    assert.equal(masked('compose.yml', '+    password: hunter2', '+    image: app'), '+    password: •••\n+    image: app');
    assert.equal(masked('app.properties', '+db.password = hunter2'), '+db.password = •••');
    assert.equal(masked('pod.yaml', '+  - name: DB_PASSWORD', '+    value: hunter2', '+  - name: PORT', '+    value: 8080'), '+  - name: DB_PASSWORD\n+    value: •••\n+  - name: PORT\n+    value: 8080');
  });

  it('the code around stays readable: types, calls, and where a key is read from', () => {
    for (const line of ['+  password: string;', '+const token = readToken(request);', '+function resetPassword(password: string) {', "+const title = 'Tokens';", "+  sortKey: 'name',"]) assert.equal(masked('a.ts', line), line);
    for (const line of ['+  token: ${{ secrets.NPM }}', '+  password: ${DB_PASSWORD}', '+  password: "$DB_PASSWORD"']) assert.equal(masked('ci.yml', line), line);
  });

  it('stays fast on a long line made to backtrack', () => {
    const started = performance.now();
    masked('a.yml', `+${'token'.repeat(40_000)}`, `+${'password: '.repeat(20_000)}`, `+secret = "${'\\a'.repeat(40_000)}`);
    assert.ok(performance.now() - started < 1000);
  });
});
