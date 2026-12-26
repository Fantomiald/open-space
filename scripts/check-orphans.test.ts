import assert from 'node:assert/strict';
import { test } from 'node:test';
import { unreadServerTexts } from './check-orphans.ts';

const WORDS = `pub struct Ask<'a> {
    pub branch: &'a str,
}

pub struct News {
    pub failed: &'static str,
}

impl News {
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key { "failed" => Some(self.failed), _ => None }
    }
}

pub struct Terminal {
    pub failed: &'static str,
    pub too_many: fn(f64) -> String,
    pub gone: &'static str,
}

pub struct ServerDictionary {
    pub news: News,
    pub terminal: Terminal,
    pub forgotten: Terminal,
}
`;

test('a text of the server that no source reads is told, with its group when none of it is read', () => {
  const sources = ['say(st().news.get(kind)); say(st().terminal.failed); (st()\n    .terminal\n    .too_many)(4.0);'];
  assert.deepEqual(unreadServerTexts(WORDS, sources), ['st.terminal.gone', 'st.forgotten']);
});
