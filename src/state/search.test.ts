import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { SessionInfo } from '../../shared/protocol.ts';
import { filterCounts, launchablePipelines, searchResults } from './search.ts';

const pipelines = [{ id: 'a', name: 'Release', agents: 3 }, { id: 'b', name: 'Ticket', agents: 4 }];
const empty = { sessions: [], hits: [], commands: [], actions: [], settings: [] };

test('the pipeline the query names comes first, its name left out of the request', () => {
  assert.deepEqual(launchablePipelines(pipelines, 'ticket gift card email'), [
    { pipeline: pipelines[1], request: 'gift card email' },
    { pipeline: pipelines[0], request: 'ticket gift card email' },
  ]);
});

test('everything shows one pipeline to launch, the Pipelines filter all of them', () => {
  const all = searchResults({ ...empty, query: 'gift card email', filter: 'all', pipelines });
  assert.deepEqual(all.map((group) => [group.id, group.results.length]), [['pipeline', 1]]);
  const only = searchResults({ ...empty, query: 'gift card', filter: 'pipeline', pipelines });
  assert.equal(only[0].results.length, 2);
  assert.equal(filterCounts(all).pipeline, 1);
});

test('a short search never puts a pipeline to launch first', () => {
  assert.deepEqual(searchResults({ ...empty, query: 'theme', filter: 'all', pipelines }), []);
  const settings = [{ section: 'appearance' as const, row: 'theme', label: 'Theme', sectionLabel: 'Appearance', words: '' }];
  assert.deepEqual(searchResults({ ...empty, settings, query: 'theme', filter: 'all', pipelines }).map((group) => group.id), ['setting']);
  assert.equal(searchResults({ ...empty, query: 'ticket fix', filter: 'all', pipelines })[0].results.length, 1);
});

test('nothing typed: the pipelines only under their filter', () => {
  assert.deepEqual(searchResults({ ...empty, query: '', filter: 'all', pipelines }), []);
  assert.equal(searchResults({ ...empty, query: '', filter: 'pipeline', pipelines })[0].results.length, 2);
});

test('the request is only what looks like one: a name alone or a short search leaves it empty', () => {
  const request = (query: string, filter: 'all' | 'pipeline' = 'all') => (searchResults({ ...empty, query, filter, pipelines })[0].results[0] as { request: string }).request;
  assert.equal(request('rev', 'pipeline'), '');
  assert.equal(request('Review', 'pipeline'), '');
  assert.equal(request(' release ', 'pipeline'), '');
  assert.equal(request('release ajoute le mail'), 'ajoute le mail');
  assert.equal(request('gift card email'), 'gift card email');
});

test('the sessions of a machine are found by its name', () => {
  const session = (id: string, machine?: string) => ({ id, name: id, cwd: '/work/app', stateSince: 0, lastMessage: '', command: '', ...(machine ? { machine } : {}) }) as SessionInfo;
  const sessions = [session('here'), session('abcd1234_s1', 'abcd1234')];
  const found = (query: string, machines?: Record<string, { name: string }>) => searchResults({ ...empty, sessions, machines, query, filter: 'session' })
    .flatMap((group) => group.results).map((result) => (result.kind === 'session' ? result.session.id : ''));
  assert.deepEqual(found('studio', { abcd1234: { name: 'Studio' } }), ['abcd1234_s1']);
  assert.deepEqual(found('studio app', { abcd1234: { name: 'Studio' } }), ['abcd1234_s1']);
  assert.deepEqual(found('studio'), []);
});
