import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { type Attachment, countUnderWay, fileArrived, filesOf, keepFiles, keysWithFiles, showField, underWayFor, withLate } from './waiting-files.ts';

const file = (id: number) => ({ id, kind: 'file', name: `${id}.bin`, size: 1, uploadId: `u${id}` }) as Attachment;
/** A field as useAttachments keeps it: what it shows, and what it is told. */
function field(key: string, items: Attachment[] = [...filesOf(key)]) {
  const shown = { items, underWay: 0 };
  const open = () => {
    const late = filesOf(key);
    shown.items = withLate(shown.items, late);
    const close = showField(key, { place: (item) => { shown.items = withLate(shown.items, [item]); keepFiles(key, shown.items); }, remove: () => {}, underWay: (count) => { shown.underWay = count; } });
    keepFiles(key, shown.items);
    return close;
  };
  return { shown, open };
}

describe('the files waiting to go with a message', () => {
  it('one that arrives while its field is hidden is there when the field shows again, in its order', () => {
    const { shown, open } = field('s1');
    const hide = open();
    fileArrived('s1', file(2));
    hide();
    fileArrived('s1', file(1));
    open();
    assert.deepEqual(shown.items.map(({ id }) => id), [1, 2]);
    assert.deepEqual(filesOf('s1').map(({ id }) => id), [1, 2]);
  });

  it('those on their way are counted for a field that comes back, another one or the same', () => {
    const hide = field('s2').open();
    countUnderWay('s2', 1);
    countUnderWay('s2', 1);
    hide();
    countUnderWay('s2', -1);
    const again = field('s2');
    again.open();
    assert.equal(again.shown.underWay, 1);
    countUnderWay('s2', -1);
    assert.deepEqual([again.shown.underWay, underWayFor('s2'), underWayFor('s1')], [0, 0, 0]);
  });

  it('a list with nothing late is the same one, and an emptied field keeps nothing', () => {
    const list = [file(1)];
    assert.equal(withLate(list, [file(1)]), list);
    keepFiles('s3', list);
    assert.ok(keysWithFiles().includes('s3'));
    keepFiles('s3', []);
    assert.ok(!keysWithFiles().includes('s3'));
  });
});
