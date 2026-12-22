import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { askedQuality, usePictureQuality } from './picture-quality.ts';

describe('the picture of a simulator from far', () => {
  it('is sharp on the computer itself, whatever a phone would have', () => {
    assert.equal(askedQuality(false, { quality: 'light', late: true }), 'sharp');
  });

  it('turns light by itself once behind, and only when left to choose', () => {
    const asked = () => askedQuality(true, usePictureQuality.getState());
    assert.equal(asked(), 'auto');
    usePictureQuality.getState().fallBehind();
    assert.equal(asked(), 'light');
    usePictureQuality.getState().startAfresh();
    assert.equal(asked(), 'auto');
    usePictureQuality.getState().fallBehind();
    usePictureQuality.getState().choose('sharp');
    usePictureQuality.getState().fallBehind();
    assert.equal(asked(), 'sharp');
  });
});
