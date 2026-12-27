import assert from 'node:assert/strict';
import { test } from 'node:test';
import { assertDownlevelled, downlevelCss } from './downlevel-css.mjs';

test('math functions get a plain value, the original only behind @supports', async () => {
  const css = await downlevelCss('.a{top:max(1.5rem,var(--safe-top));width:min(90%,28rem);height:clamp(1rem,2rem,3rem)}', 'a.css');
  const [plain, modern] = css.split('@supports');
  assert.match(plain, /top:calc\(1\.5rem\)/);
  assert.match(plain, /width:calc\(28rem\)/);
  assert.match(plain, /height:calc\(2rem\)/);
  assert.match(modern, /top:max\(1\.5rem,var\(--safe-top\)\)/);
  assertDownlevelled(css, 'a.css');
});

test('the guard refuses a math function without a fallback', () => {
  assert.throws(() => assertDownlevelled('.a{width:min(1px,2px)}', 'a.css'), /min\(\)/);
});

test("Tailwind's defaults reach a Chromium without @property", async () => {
  const css = await downlevelCss(
    '@supports ((-webkit-hyphens: none) and (not (margin-trim: inline))) or ((-moz-orient: inline) and (not (color:rgb(from red r g b)))){*{--tw-translate-x:0}}',
    'a.css',
  );
  assert.match(css, /@supports not \(content-visibility: visible\)\{\*\{--tw-translate-x:0\}\}/);
});
