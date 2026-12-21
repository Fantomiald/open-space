import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { parseCustomCommand } from './custom-command.ts';

const ok = (line: string) => {
  const result = parseCustomCommand(line);
  assert.ok(result.ok, line);
  return result.command;
};

describe('parseCustomCommand', () => {
  it('splits a program and its arguments', () => {
    assert.deepEqual(ok('goose acp'), { env: {}, program: 'goose', args: ['acp'] });
    assert.deepEqual(ok('  copilot   --acp --stdio '), { env: {}, program: 'copilot', args: ['--acp', '--stdio'] });
  });

  it('takes leading NAME=value words as environment', () => {
    assert.deepEqual(ok('MODEL_PROVIDER=ollama OPENAI_BASE_URL="http://localhost:11434/v1" npx @acme/acp-agent --flag'), {
      env: { MODEL_PROVIDER: 'ollama', OPENAI_BASE_URL: 'http://localhost:11434/v1' },
      program: 'npx',
      args: ['@acme/acp-agent', '--flag'],
    });
    assert.deepEqual(ok('agent mode=fast').args, ['mode=fast']);
  });

  it('honours quotes and keeps spaces inside them', () => {
    assert.deepEqual(ok(`agent --root "/work/my app" --name 'it''s' --empty ""`).args, ['--root', '/work/my app', '--name', 'its', '--empty', '']);
    assert.deepEqual(ok(String.raw`agent a\ b "say \"hi\""`).args, ['a b', 'say "hi"']);
    assert.deepEqual(ok(String.raw`'C:\Program Files\acme\agent.exe' acp`), { env: {}, program: String.raw`C:\Program Files\acme\agent.exe`, args: ['acp'] });
  });

  it('expands nothing', () => {
    assert.deepEqual(ok('agent $HOME ~/x *.ts $KEY').args, ['$HOME', '~/x', '*.ts', '$KEY']);
  });

  it('refuses a line that is empty, unclosed or has no program', () => {
    assert.deepEqual(parseCustomCommand('  '), { ok: false, error: 'empty' });
    assert.deepEqual(parseCustomCommand('agent "oops'), { ok: false, error: 'unclosed' });
    assert.deepEqual(parseCustomCommand('KEY=value'), { ok: false, error: 'noProgram' });
  });

  it('refuses unquoted shell operators and accepts them inside quotes', () => {
    for (const line of ['a | b', 'a && b', 'a; b', 'a > out', 'a < in', 'a $(b)', 'a `b`', '(a)', 'a\nb']) assert.deepEqual(parseCustomCommand(line), { ok: false, error: 'operator' }, line);
    assert.deepEqual(ok(`agent "a | b" 'c; d'`).args, ['a | b', 'c; d']);
  });
});
