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
