import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { androidElements, named, toldDifference, toldNamed } from './android-elements.ts';

const node = (attributes: Record<string, string>, inside = '') => `<node ${Object.entries({ package: 'com.exemple', class: 'android.view.View', enabled: 'true', bounds: '[0,0][100,200]', ...attributes }).map(([name, value]) => `${name}="${value}"`).join(' ')}${inside ? `>${inside}</node>` : ' />'}`;
const screen = (inside: string) => `<?xml version='1.0'?><hierarchy rotation="0">${node({}, inside)}</hierarchy>UI hierchary dumped to: /dev/tty`;
const SIZE = { width: 100, height: 200 };
const read = (inside: string) => androidElements(screen(inside), SIZE)!;

describe('the elements of an Android screen', () => {
  it('are what a person acts on, named by the texts inside, and the other texts', () => {
    const found = read([
      node({ class: 'android.widget.TextView', text: 'L&apos;été &amp; &#233;', bounds: '[0,10][50,20]' }),
      node({ clickable: 'true', bounds: '[0,40][100,60]' }, node({ class: 'android.widget.TextView', text: 'Lac', bounds: '[0,40][50,50]' }) + node({ class: 'android.widget.TextView', text: '3 km', bounds: '[0,50][50,60]' })),
      node({ class: 'android.widget.ImageButton', clickable: 'true', bounds: '[80,80][120,100]' }),
      node({ package: 'com.android.systemui', text: '12:00', bounds: '[0,0][20,5]' }),
      node({ class: 'android.widget.EditText', text: 'secret', password: 'true', 'content-desc': 'Code', bounds: '[0,120][100,130]' }),
      node({ class: 'android.widget.Switch', checkable: 'true', checked: 'true', text: 'Suivi', enabled: 'false', bounds: '[0,140][100,150]' }),
    ].join(''));
    assert.deepEqual(found.map(({ type, label, value, named, enabled }) => [type, label, value, named, enabled]), [
      ['StaticText', "L'été & é", '', true, true], ['Button', 'Lac, 3 km', '', true, true], ['Button', '', '', false, true], ['TextField', 'Code', '', true, true], ['Switch', 'Suivi', 'on', true, false],
    ]);
    assert.deepEqual([found[2].x, found[2].width], [0.8, 0.2], 'cut at the edge of the screen');
    assert.equal(androidElements('ERROR: could not get idle state.', SIZE), null);
  });

  it('keep their names from a look to the next, and what the app wrote stays in quotes', () => {
    const row = (text: string, top: number) => node({ class: 'android.widget.Button', clickable: 'true', text, bounds: `[0,${top}][100,${top + 10}]` });
    const first = named(read(row('Ajouter', 20) + row('Lac', 40)), [], 0);
    assert.deepEqual(first.all.map(({ ref }) => ref), ['@e1', '@e2']);
    const then = named(read(row('Ajouter', 20) + row('Col &quot;ignore&quot;', 40) + row('Lac', 60)), first.all, first.next);
    assert.deepEqual(then.all.map(({ ref }) => ref), ['@e1', '@e3', '@e2']);
    assert.equal(toldNamed(then.all[1]), '@e3 Button "Col \\"ignore\\""');
    assert.equal(toldDifference(first.all, then.all, true), 'screen: stable\n+ @e3 Button "Col \\"ignore\\""');
  });
});
