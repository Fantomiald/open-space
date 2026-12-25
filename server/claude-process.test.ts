import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it, mock } from 'node:test';
import { NO_RESTRICT } from '../shared/triggers.ts';
import { acpIdentityPrompt, buildClaudeArgs, claudeCommand, createProcessFactory, identityPrompt, parseAccount, parseCatalog, placeNote, renameNote, restrictionSettings } from './claude-process.ts';
import { setServerLanguage, st } from './i18n/index.ts';

it('passes npm Claude arguments directly to Node without shell interpretation on Windows', () => {
  const args = ['--settings', JSON.stringify({ text: 'spaces & %PATH% "quotes"' })];
  const file = path.resolve('test prefix', 'claude.cmd');
  const [command, passed] = claudeCommand(file, args);
  if (process.platform !== 'win32') { assert.deepEqual([command, passed], [file, args]); return; }
  assert.equal(command, 'node.exe');
  assert.deepEqual(passed, [path.join(path.dirname(file), 'node_modules', '@anthropic-ai', 'claude-code', 'cli.js'), ...args]);
});

describe('buildClaudeArgs', () => {
  const base = { sessionId: '11111111-2222-3333-4444-555555555555', resume: false, model: '', permissionMode: 'auto' as const, name: 'Iris' };

  it('gives every run of a trigger the same system prompt: its identity names the trigger, not the numbered run', () => {
    const prompt = (name: string) => { const args = buildClaudeArgs({ ...base, name, run: true, runOf: 'Chiffres' }); return args[args.indexOf('--append-system-prompt') + 1]; };
    assert.equal(prompt('Chiffres 12'), prompt('Chiffres 13'), 'two runs share the prompt, so the second reuses the cache of the first');
    assert.equal(prompt('Chiffres 12'), identityPrompt('Chiffres', '', '', undefined, false, false, false, true));
    const args = buildClaudeArgs({ ...base, name: 'Chiffres 12', run: true, runOf: 'Chiffres' });
    assert.equal(args[args.indexOf('--name') + 1], 'Chiffres 12', 'the session keeps its own name');
  });

  it('starts a new session with --session-id, asking for permissions through stdio', () => {
    const args = buildClaudeArgs(base);
    assert.deepEqual(args, ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--include-partial-messages', '--forward-subagent-text', '--permission-prompt-tool', 'stdio', '--permission-mode', 'auto', '--session-id', base.sessionId, '--name', 'Iris', '--append-system-prompt', identityPrompt('Iris')]);
    assert.match(identityPrompt('Iris'), /« Iris »/);
    assert.doesNotMatch(identityPrompt('Iris'), /finish_run/);
    assert.match(identityPrompt('Iris', '', '', undefined, false, false, false, true), /rename_session[\s\S]*finish_run/, 'a trigger\'s run names itself and says when it is done');
    assert.doesNotMatch(identityPrompt('Iris'), /set_pending/);
    assert.match(identityPrompt('Iris', '', '', undefined, false, false, false, false, true), /set_pending/, 'a session with the open-space tools says what is left pending');
    const chef = identityPrompt('Iris', '', '', undefined, false, false, false, false, true, ['codex', 'gemini']);
    assert.match(chef, /delegate/);
    assert.match(chef, /Codex/);
    assert.match(chef, /Gemini/);
    assert.doesNotMatch(identityPrompt('Iris', '', '', undefined, false, false, false, false, true), /delegate/, 'no worker, no word of them');
    const withTools = buildClaudeArgs({ ...base, openSpaceMcp: '{}' });
    assert.match(withTools[withTools.indexOf('--append-system-prompt') + 1], /set_pending/);
    assert.match(identityPrompt('Iris'), /sois concis/);
    assert.match(identityPrompt('Iris', 'Max', 'tutoie-moi'), /Atrium de Max[\s\S]*Ce que Max demande à tous ses agents: tutoie-moi$/);
    assert.ok(!identityPrompt('Iris', 'Max').includes('demande à tous'));
  });

  it('tells a session on another agent the ways of its agent, without the Claude Code skills', () => {
    const ways = { prompt: 'Relis avant de pousser.', skills: ['kit:design'] };
    assert.match(acpIdentityPrompt('Iris', 'codex', '', '', false, ways), /Comment tu travailles:\nRelis avant de pousser\.$/);
    assert.doesNotMatch(acpIdentityPrompt('Iris', 'codex', '', '', false, ways), /kit:design/);
    assert.doesNotMatch(acpIdentityPrompt('Iris', 'codex'), /Comment tu travailles/);
  });

  it('tells a session on another agent of its browsers, never of Claude Code\'s own tools', () => {
    const told = acpIdentityPrompt('Iris', 'codex', 'Max', '', true, undefined, { browser: true, shared: true, run: true, role: 'Tu relis les PR.' });
    assert.match(told, /^Tu relis les PR\.\n\n/);
    assert.match(told, /Playwright[\s\S]*shared-browser/);
    assert.match(told, /finish_run/);
    for (const claudeOnly of [/browser-tester/, /SendUserFile/, /Artifact/, /claude-in-chrome/, /sous-agent/]) assert.doesNotMatch(told, claudeOnly);
    assert.doesNotMatch(acpIdentityPrompt('Iris', 'codex', 'Max', '', true), /Playwright/, 'no browser, no word of it');
  });

  it('gives the open-space MCP server after the browser\'s, and the role with --agent', () => {
    const browser = JSON.stringify({ mcpServers: { playwright: { command: 'npx' } } });
    const openSpace = JSON.stringify({ mcpServers: { 'open-space': { type: 'http', url: 'http://127.0.0.1:1/mcp/s/k' } } });
    const args = buildClaudeArgs({ ...base, mcpConfig: browser, openSpaceMcp: openSpace, agent: 'security-reviewer' });
    const at = args.indexOf('--mcp-config');
    assert.deepEqual(args.slice(at, at + 3), ['--mcp-config', browser, openSpace]);
    assert.equal(args[args.indexOf('--agent') + 1], 'security-reviewer');
    const allowed = buildClaudeArgs({ ...base, allowedTools: ['Edit', 'Bash(git push *)'] });
    assert.equal(allowed[allowed.indexOf('--allowedTools') + 1], 'Edit,Bash(git push *)');
    assert.equal(args[args.indexOf('--allowedTools') + 1], 'mcp__open-space__pull_request_points,mcp__open-space__review_points,mcp__open-space__set_pending,mcp__open-space__show_result,mcp__open-space__tag_session,mcp__open-space__move_to_section,mcp__open-space__list_section,mcp__open-space__link_pull_request,mcp__open-space__watch_pull_request,mcp__open-space__unwatch_pull_request,Bash(os-secret ask *),Bash(os-secret list)', 'a session with the open-space server says what is left pending and links its PRs without a prompt');
    assert.ok(!buildClaudeArgs(base).includes('--allowedTools'));
    const run = buildClaudeArgs({ ...base, allowedTools: ['Edit'], run: true });
    assert.equal(run[run.indexOf('--allowedTools') + 1], 'Edit,mcp__open-space__rename_session,mcp__open-space__finish_run,mcp__open-space__pull_request_points,mcp__open-space__review_points,mcp__open-space__set_pending,mcp__open-space__show_result,mcp__open-space__tag_session,mcp__open-space__move_to_section,mcp__open-space__list_section,mcp__open-space__link_pull_request,mcp__open-space__watch_pull_request,mcp__open-space__unwatch_pull_request,Bash(os-secret ask *),Bash(os-secret list)');
    // the open-space server alone does not tell the session it has a browser
    const alone = buildClaudeArgs({ ...base, openSpaceMcp: openSpace });
    assert.equal(alone[alone.indexOf('--append-system-prompt') + 1], identityPrompt('Iris', '', '', undefined, false, false, false, false, true));
    // switch_browser always waits for the user's yes, even in auto mode or allowed by the trigger
    assert.deepEqual(JSON.parse(alone[alone.indexOf('--settings') + 1]).permissions, { ask: ['mcp__open-space__switch_browser', 'mcp__open-space__keep_signed_in', 'mcp__open-space__with_approval', 'mcp__open-space__use_mac_apps', 'mcp__open-space__connect_tool'] });
    assert.ok(!buildClaudeArgs(base).includes('--settings'), 'no open-space server, no rule');
  });

  it('tells a session with the shared browser what it is for, and only then', () => {
    const withShared = identityPrompt('Iris', 'Max', '', undefined, true, true);
    assert.match(withShared, /shared-browser/);
    assert.match(withShared, /mot de passe/);
    assert.doesNotMatch(identityPrompt('Iris', 'Max', '', undefined, true), /shared-browser/);
    const config = JSON.stringify({ mcpServers: { playwright: { command: 'npx' }, 'shared-browser': { command: 'npx' } } });
    const args = buildClaudeArgs({ sessionId: 's1', resume: false, model: '', permissionMode: 'auto', name: 'Iris', mcpConfig: config });
    assert.match(args[args.indexOf('--append-system-prompt') + 1], /shared-browser/);
    const untrusted = buildClaudeArgs({ ...base, untrusted: true });
    assert.equal(untrusted[untrusted.indexOf('--setting-sources') + 1], 'user', 'a folder not trusted: its settings stay out');
    const reading = buildClaudeArgs({ ...base, addDirs: ['/data/uploads'] });
    assert.equal(reading[reading.indexOf('--add-dir') + 1], '/data/uploads', 'the files the user sends are readable');
  });

  it('lets a session drive the user’s own Chrome through Claude in Chrome, and tells it what for', () => {
    const args = buildClaudeArgs({ ...base, chrome: true });
    assert.ok(args.includes('--chrome'));
    const prompt = args[args.indexOf('--append-system-prompt') + 1];
    assert.match(prompt, /claude-in-chrome/);
    assert.match(prompt, /mot de passe/);
    assert.doesNotMatch(prompt, /shared-browser/);
    assert.ok(!buildClaudeArgs(base).includes('--chrome'));
    assert.doesNotMatch(identityPrompt('Iris', 'Max'), /claude-in-chrome/);
  });

  it('asks Claude Code for the next message it predicts, only when the user wants suggestions', () => {
    assert.ok(buildClaudeArgs({ ...base, promptSuggestions: true }).includes('--prompt-suggestions'));
    assert.ok(!buildClaudeArgs(base).includes('--prompt-suggestions'));
  });

  it('passes the session permission mode', () => {
    const args = buildClaudeArgs({ ...base, permissionMode: 'manual' });
    assert.equal(args[args.indexOf('--permission-mode') + 1], 'manual');
  });

  it('resumes with --resume, never both flags', () => {
    const args = buildClaudeArgs({ ...base, resume: true });
    assert.ok(args.includes('--resume') && !args.includes('--session-id'));
    assert.equal(args[args.indexOf('--resume') + 1], base.sessionId);
    // the name was recorded with the conversation; a resume keeps it as is
    assert.ok(!args.includes('--append-system-prompt'));
    assert.equal(args[args.indexOf('--name') + 1], 'Iris', 'other sessions still find it by its name');
  });

  it('adds the model only when asked, and never --tools, --restricted or the unsafe permission flags', () => {
    assert.ok(!buildClaudeArgs(base).includes('--model'));
    const args = buildClaudeArgs({ ...base, model: 'haiku' });
    assert.equal(args[args.indexOf('--model') + 1], 'haiku');
    for (const forbidden of ['--tools', '--restricted', '--dangerously-skip-permissions', '--allowedTools', '--permission-prompts']) assert.ok(!args.includes(forbidden));
  });
});

describe('parseAccount', () => {
  it('reads who `claude auth status --json` says is signed in, and nothing else', () => {
    const status = { loggedIn: true, authMethod: 'claude.ai', email: 'ada@example.com', orgId: 'org-1', orgName: 'Example', subscriptionType: 'team', configDirectory: '/x' };
    assert.deepEqual(parseAccount(status), { loggedIn: true, email: 'ada@example.com', org: 'Example', orgId: 'org-1', plan: 'team', via: 'claude.ai' });
    assert.equal(parseAccount({ ...status, loginExpiresAt: '2027-01-13T23:24:08.695Z' })?.signedInUntil, '2027-01-13T23:24:08.695Z');
    assert.equal(parseAccount({ ...status, apiProvider: 'bedrock' })?.via, 'bedrock', 'the cloud it goes through, when not Anthropic');
  });

  it('says signed out, and null for an answer it does not know', () => {
    assert.deepEqual(parseAccount({ loggedIn: false, authMethod: 'none' }), { loggedIn: false });
    assert.equal(parseAccount({ authMethod: 'none' }), null);
    assert.equal(parseAccount('Not logged in'), null);
  });
});

describe('parseCatalog', () => {
  it('reads the commands and the models of the initialize answer (shape of Claude Code 2.1.303)', () => {
    const catalog = parseCatalog({
      commands: [
        { name: 'impeccable:impeccable', description: 'Design work', argumentHint: '[shape · polish] [target]', aliases: ['impeccable'] },
        { name: 'compact', description: 'Free up context', argumentHint: '', builtin: true },
        { description: 'no name' },
      ],
      models: [
        { value: 'default', displayName: 'Default (recommended)', description: 'Opus 5.5', supportsEffort: true, supportedEffortLevels: ['low', 'medium', 'high', 'xhigh', 'max', 'turbo'] },
        { value: 'haiku', displayName: 'Haiku 5.5', supportsEffort: false },
        { value: 'opus', displayName: 'Opus', supportsEffort: false, supportsFastMode: true },
      ],
    });
    assert.deepEqual(catalog.commands, [
      { name: 'impeccable:impeccable', description: 'Design work', argumentHint: '[shape · polish] [target]', aliases: ['impeccable'] },
      { name: 'compact', description: 'Free up context' },
    ]);
    assert.deepEqual(catalog.models, [
      { value: 'default', label: 'Default (recommended)', description: 'Opus 5.5', efforts: ['low', 'medium', 'high', 'xhigh', 'max'] },
      { value: 'haiku', label: 'Haiku 5.5', efforts: [] },
      { value: 'opus', label: 'Opus', efforts: [], fast: true },
    ]);
  });

  it('passes the effort at launch', () => {
    const args = buildClaudeArgs({ sessionId: 'id', resume: true, model: 'opus', effort: 'high', permissionMode: 'auto', name: 'Ana' });
    assert.deepEqual(args.slice(args.indexOf('--effort'), args.indexOf('--effort') + 2), ['--effort', 'high']);
  });

  it('starts a duplicate as a fork of the conversation it comes from, under its own id', () => {
    const args = buildClaudeArgs({ sessionId: 'copy', resume: false, model: '', permissionMode: 'auto', name: 'Ana', forkOf: 'original' });
    assert.deepEqual(args.slice(args.indexOf('--resume'), args.indexOf('--resume') + 5), ['--resume', 'original', '--fork-session', '--session-id', 'copy']);
    assert.ok(!args.includes('--append-system-prompt'), 'the conversation has its prompt already; the new name is told in the next message');
  });

  it('hands the Claude Code settings chosen in Atrium over as --settings, with ultracode', () => {
    const base = { sessionId: 'id', resume: false, model: '', permissionMode: 'auto' as const, name: 'Ana' };
    const args = buildClaudeArgs({ ...base, ultracode: true, settings: { alwaysThinkingEnabled: false, outputStyle: 'Concis' } });
    assert.deepEqual(JSON.parse(args[args.indexOf('--settings') + 1]), { alwaysThinkingEnabled: false, outputStyle: 'Concis', ultracode: true });
    assert.ok(!buildClaudeArgs({ ...base, settings: {} }).includes('--settings'), 'nothing chosen: Claude Code’s own files');
  });

  it('passes fast mode as a setting: in claude -p, its own opt-in', () => {
    const args = buildClaudeArgs({ sessionId: 'id', resume: true, model: 'opus', fastMode: true, ultracode: true, permissionMode: 'auto', name: 'Ana' });
    assert.deepEqual(JSON.parse(args[args.indexOf('--settings') + 1]), { ultracode: true, fastMode: true });
  });

  it('passes ultracode as a setting, next to the effort', () => {
    const args = buildClaudeArgs({ sessionId: 'id', resume: true, model: 'opus', effort: 'high', ultracode: true, permissionMode: 'auto', name: 'Ana' });
    assert.deepEqual(args.slice(args.indexOf('--settings'), args.indexOf('--settings') + 2), ['--settings', '{"ultracode":true}']);
    assert.ok(args.includes('--effort'));
    assert.ok(!buildClaudeArgs({ sessionId: 'id', resume: true, model: 'opus', permissionMode: 'auto', name: 'Ana' }).includes('--settings'));
  });
});

describe('a trigger\'s restrictions', () => {
  const base = { sessionId: 'id', resume: false, model: '', permissionMode: 'auto' as const, name: 'Ana' };
  // a home whose Claude Code settings turn two plugins on and one off
  const home = mkdtempSync(path.join(os.tmpdir(), 'restrict-home-'));
  after(() => rmSync(home, { recursive: true, force: true, maxRetries: 10 }));
  mkdirSync(path.join(home, '.claude'));
  writeFileSync(path.join(home, '.claude', 'settings.json'), JSON.stringify({ enabledPlugins: { 'docs@market': true, 'old@market': false, 'review@market': true }, model: 'opus' }));
  const settingsOf = (args: string[]) => JSON.parse(args[args.indexOf('--settings') + 1]);

  it('merges what they turn off into the --settings Atrium already gives, keeping its keys', () => {
    const restrict = { plugins: ['*', 'review@market', 'extra@market'], mcpServers: ['github', 'plugin:ecc:chrome-devtools'], claudeMd: ['/tmp/work/CLAUDE.md', '/tmp/notes/**'], skills: ['deploy', 'anthropic-skills:pdf'], autoMemoryOff: true };
    const args = buildClaudeArgs({ ...base, home, settings: { autoCompactEnabled: false }, fastMode: true, openSpaceMcp: '{"mcpServers":{"open-space":{}}}', restrict });
    assert.deepEqual(settingsOf(args), {
      autoCompactEnabled: false,
      enabledPlugins: { 'docs@market': false, 'review@market': false, 'extra@market': false },
      deniedMcpServers: [{ serverName: 'github' }, { serverName: 'plugin:ecc:chrome-devtools' }],
      claudeMdExcludes: ['/tmp/work/CLAUDE.md', '/tmp/notes/**'],
      skillOverrides: { deploy: 'off', 'anthropic-skills:pdf': 'off' },
      autoMemoryEnabled: false,
      permissions: { ask: ['mcp__open-space__switch_browser', 'mcp__open-space__keep_signed_in', 'mcp__open-space__with_approval', 'mcp__open-space__use_mac_apps', 'mcp__open-space__connect_tool'] },
      fastMode: true,
    });
    assert.equal(args.filter((arg) => arg === '--settings').length, 1);
  });

  it('expands "*" to the plugins the home\'s settings turn on, and never turns one on', () => {
    const all = restrictionSettings({ ...NO_RESTRICT, plugins: ['*'] }, home);
    assert.deepEqual(all, { enabledPlugins: { 'docs@market': false, 'review@market': false } }, 'one already off is left alone');
    assert.deepEqual(restrictionSettings({ ...NO_RESTRICT, plugins: ['*'] }, path.join(home, 'nobody')), {}, 'no settings file: nothing to turn off');
    assert.deepEqual(restrictionSettings({ ...NO_RESTRICT, plugins: ['solo@market'] }, path.join(home, 'nobody')), { enabledPlugins: { 'solo@market': false } }, 'named plugins need no file');
  });

  it('gives no --settings for nothing restricted, and never denies a server of the session\'s own --mcp-config', () => {
    assert.ok(!buildClaudeArgs({ ...base, home, restrict: NO_RESTRICT }).includes('--settings'));
    // the session's browser takes the name of the user's Playwright server: denying it would cut the run off its browser
    const mcpConfig = JSON.stringify({ mcpServers: { 'playwright-bridge': { command: 'npx' } } });
    const args = buildClaudeArgs({ ...base, home, mcpConfig, restrict: { ...NO_RESTRICT, mcpServers: ['playwright-bridge', 'github'] } });
    assert.deepEqual(settingsOf(args).deniedMcpServers, [{ serverName: 'github' }]);
  });

  it('adds the servers its account does not see to those of the trigger, and never the session\'s own', () => {
    const openSpaceMcp = '{"mcpServers":{"open-space":{}}}';
    const denied = (extra: object) => settingsOf(buildClaudeArgs({ ...base, home, openSpaceMcp, ...extra })).deniedMcpServers;
    assert.deepEqual(denied({ hiddenServers: ['linear', 'open-space'] }), [{ serverName: 'linear' }]);
    assert.deepEqual(denied({ restrict: { ...NO_RESTRICT, mcpServers: ['github', 'linear'] }, hiddenServers: ['linear', 'notion'] }), [{ serverName: 'github' }, { serverName: 'linear' }, { serverName: 'notion' }]);
    assert.equal(denied({ hiddenServers: [] }), undefined, 'nothing hidden, nothing denied');
  });
});

describe('isolated sessions', () => {
  const worktree = { branch: 'os/lina-pay', base: 'main', root: '/w/garden/.claude/worktrees/os-lina-pay', mainRoot: '/w/garden' };
  it('tells a new conversation its branch, its folder and the main folder it must not write in', () => {
    const prompt = identityPrompt('Lina', 'Sam', '', worktree);
    assert.match(prompt, /« os\/lina-pay »/);
    assert.match(prompt, /\/w\/garden\/.claude\/worktrees\/os-lina-pay/);
    assert.match(prompt, /\/w\/garden, est celui des autres sessions: n’y écris jamais/);
    assert.match(prompt, /second Metro/);
    assert.doesNotMatch(identityPrompt('Lina', 'Sam', ''), /worktree/);
  });
  it('tells a conversation where it moved: into its worktree, or back to the main folder', () => {
    assert.match(placeNote(worktree.root, worktree), /changé de dossier[\s\S]*os\/lina-pay/);
    assert.match(placeNote('/w/garden', undefined), /dossier principal du projet, \/w\/garden/);
  });
});

describe('server language', () => {
  it('gives new agents their instructions in the language of the settings', () => {
    setServerLanguage('en');
    try {
      assert.match(identityPrompt('Iris', 'Max', 'call me Max'), /^In Max's Atrium, you are the agent "Iris"[\s\S]*be concise[\s\S]*What Max asks of all their agents: call me Max$/);
      assert.equal(renameNote('Iris'), '(Note from Atrium: your name is now "Iris". Keep this name.)\n\n');
    } finally {
      setServerLanguage('fr');
    }
    assert.match(identityPrompt('Iris'), /sois concis/);
  });
});

describe('the picture tool in a session prompt', () => {
  it('is told only when the settings have an agent draw', () => {
    const prompt = (images: readonly ('codex' | 'kimi')[]) => identityPrompt('Nova', '', '', undefined, false, false, false, false, false, ['codex', 'kimi'], undefined, images);
    assert.match(prompt(['codex']), /generate_image[^.]*Codex/);
    assert.doesNotMatch(prompt([]), /generate_image/);
  });
});

describe('control requests', () => {
  it('gives up on one Claude Code never answers, after a minute', { skip: process.platform === 'win32' }, async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'claude-silent-'));
    const binary = path.join(folder, 'claude');
    writeFileSync(binary, '#!/bin/sh\nexec cat > /dev/null\n');
    chmodSync(binary, 0o755);
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      let exit: (value: unknown) => void = () => {};
      const exited = new Promise((resolve) => { exit = resolve; });
      const handle = createProcessFactory({ path: binary, version: '0' }, { PATH: process.env.PATH })({ cwd: folder, sessionId: '11111111-2222-3333-4444-555555555555', resume: false, model: '', permissionMode: 'auto', name: 'Iris' }, { onMessage: () => {}, onExit: exit });
      const outcome = handle.control({ subtype: 'generate_session_title', description: 'hi' }).then(() => 'answered', (error: Error) => error.message);
      const settled = () => Promise.race([outcome, new Promise((resolve) => setImmediate(() => resolve('waiting')))]);
      mock.timers.tick(59_999);
      assert.equal(await settled(), 'waiting');
      mock.timers.tick(1);
      assert.equal(await settled(), st.process.timedOut);
      void handle.stop(0);
      await exited;
    } finally {
      mock.timers.reset();
      rmSync(folder, { recursive: true, force: true });
    }
  });
});
