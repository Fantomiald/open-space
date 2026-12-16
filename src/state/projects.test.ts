import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { activeProject, inProject, projectDigit, projectOf, projectsOf } from './projects.ts';

const session = (id: string, cwd: string, extra: Partial<SessionInfo> = {}) => ({ id, cwd, state: 'wait', turns: 0, permissions: [], subagents: [], createdAt: 0, ...extra }) as unknown as SessionInfo;

describe('projects', () => {
  it('leaves out the sessions of a pipeline run that ended', () => {
    const member = session('m', '/code/tool', { team: { runId: 'r1', member: 'x' } } as unknown as Partial<SessionInfo>);
    assert.deepEqual(projectsOf([session('a', '/code/app'), member], {}, [{ id: 'r1', ended: true }]).map(({ name }) => name), ['app']);
    assert.deepEqual(projectsOf([session('a', '/code/app'), member], {}, [{ id: 'r1' }]).map(({ name }) => name), ['app', 'tool']);
  });
  it('leaves out a trigger run that is in no room', () => {
    const done = session('t', '/code/app', { state: 'done', trigger: 'nightly' } as unknown as Partial<SessionInfo>);
    assert.deepEqual(projectsOf([session('a', '/code/app'), done], {}).map(({ name, count }) => [name, count]), [['app', 1]]);
  });

  it('counts a session on a branch of its own in the folder it was asked for', () => {
    const branch = session('b', '/code/app/.claude/worktrees/x', { worktree: { home: '/code/app' } as SessionInfo['worktree'] });
    assert.equal(projectOf(branch), '/code/app');
    assert.deepEqual(projectsOf([session('a', '/code/app'), branch], {}).map(({ name, count }) => [name, count]), [['app', 2]]);
  });

  it('counts a session in a worktree made outside Open Space in its main checkout', () => {
    const outside = session('c', '/code/app-feature', { checkout: '/code/app' });
    assert.equal(projectOf(outside), '/code/app');
    assert.deepEqual(projectsOf([session('a', '/code/app'), outside], {}).map(({ name, count }) => [name, count]), [['app', 2]]);
  });

  it('sorts by name, tells same-named folders apart and flags the one waiting for the user', () => {
    const projects = projectsOf([session('a', '/web/app'), session('b', '/mobile/app', { state: 'perm', permissions: [{}] } as unknown as Partial<SessionInfo>), session('c', '/code/blog')], {});
    assert.deepEqual(projects.map(({ name, waiting }) => [name, waiting]), [['blog', false], ['mobile/app', true], ['web/app', false]]);
  });

  it('gives the first nine projects, by name, the digit of their shortcut', () => {
    const projects = projectsOf([session('a', '/code/site'), session('b', '/code/app')], {});
    assert.equal(projectDigit(projects, '/code/app'), 1);
    assert.equal(projectDigit(projects, '/code/site'), 2);
    assert.equal(projectDigit(projects, '/code/gone'), null);
    const many = projectsOf(Array.from({ length: 10 }, (_, index) => session(String(index), `/code/p${index}`)), {});
    assert.equal(projectDigit(many, '/code/p9'), null);
  });

  it('keeps every session in sight with no project picked, or only one project there', () => {
    const projects = projectsOf([session('a', '/code/app')], {});
    assert.equal(activeProject(projects, '/code/app'), '');
    assert.equal(activeProject(projectsOf([session('a', '/code/app'), session('b', '/code/blog')], {}), '/code/gone'), '');
    assert.equal(inProject(session('a', '/code/app'), ''), true);
    assert.equal(inProject(session('a', '/code/app'), '/code/blog'), false);
  });
});
