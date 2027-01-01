import assert from 'node:assert/strict';
import test from 'node:test';
import { toolAsk } from './tool-ask.ts';

const OWN = [{ key: 'server:my-shop', name: 'my-shop' }];

test('a tool is found by its name, in a sentence or begun', () => {
  for (const asked of ['Stripe', 'Connecte Stripe', 'strip']) assert.deepEqual(toolAsk(asked, OWN), { is: 'tool', key: 'stripe' });
  assert.deepEqual(toolAsk('les tickets Jira', OWN), { is: 'tool', key: 'atlassian' });
  assert.deepEqual(toolAsk('my-shop', OWN), { is: 'tool', key: 'server:my-shop' });
});

test('an address is a server to add, or the tool it is the one of', () => {
  assert.deepEqual(toolAsk('ajoute https://mcp.example.com/mcp', OWN), { is: 'server', name: 'example', url: 'https://mcp.example.com/mcp' });
  assert.deepEqual(toolAsk('https://mcp.notion.com/mcp', OWN), { is: 'tool', key: 'notion' });
});

test('a command is a server to add, named by its package', () => {
  for (const [command, name] of [['npx @playwright/mcp@latest', 'playwright'], ['KEY=a npx -y weather-server', 'weather'], ['docker run -i acme/stock', 'stock'], ['uvx mcp-server-git', 'git']]) {
    assert.deepEqual(toolAsk(command, OWN), { is: 'server', name, command });
  }
});

test('the rest is looked for', () => {
  for (const query of ['Trello', 's', 'node']) assert.deepEqual(toolAsk(` ${query} `, OWN), { is: 'search', query });
});
