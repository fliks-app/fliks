import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assOverride, mpvSubtitleProps } from './subtitle-style.ts';

test('a styled track keeps its ASS styling, any other gets the app style', () => {
  assert.equal(assOverride(true), 'scale');
  assert.equal(assOverride(false), 'force');
});

test('the style props leave sub-ass-override to the track pick', () => {
  const props = mpvSubtitleProps({ fontScale: 1, foregroundColor: '#FFFFFFFF', backgroundColor: 'transparent', bottomMarginPercent: 5 });
  assert.ok(!props.some(([k]) => k === 'sub-ass-override'));
});

// mpv keeps one value for both names, so the last one sent wins.
const backColor = (backgroundColor: string, edgeType: string) =>
  mpvSubtitleProps({ fontScale: 1, foregroundColor: '#FFFFFFFF', backgroundColor, edgeType, bottomMarginPercent: 5 })
    .filter(([k]) => k === 'sub-back-color' || k === 'sub-shadow-color')
    .at(-1)?.[1];

test('a background keeps its colour with every edge, and each style restates it', () => {
  for (const edge of ['none', 'outline', 'raised', 'drop_shadow']) {
    assert.equal(backColor('#80000000', edge), '#80000000', edge);
    assert.equal(backColor('transparent', edge), edge === 'raised' ? '#FF000000' : '#00000000', edge);
  }
});
