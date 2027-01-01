import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import postcss from 'postcss';

const config = fileURLToPath(new URL('../.postcssrc.json', import.meta.url));
const styles = fileURLToPath(new URL('../src/styles.css', import.meta.url));
// Plugin names resolve from the config file, as in Angular's build.
const require = createRequire(config);

test('no built rule lists a recent open selector next to another one', async () => {
  const { plugins } = JSON.parse(readFileSync(config, 'utf8'));
  const { root } = await postcss(Object.entries(plugins).map(([name, options]) => require(name)(options))).process(
    readFileSync(styles, 'utf8'),
    { from: styles },
  );
  const rules = [];
  root.walkRules((rule) => rules.push(rule.selectors));
  const recent = (selector) => /:(popover-)?open\b/.test(selector);
  assert.ok(rules.some((selectors) => selectors.some((s) => s.includes('[open]'))));
  assert.ok(rules.some((selectors) => selectors.some(recent)));
  assert.deepEqual(rules.filter((selectors) => selectors.some(recent) && !selectors.every(recent)), []);
});
