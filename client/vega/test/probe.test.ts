import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { readIndex } from '../src/probe.ts';

test("accepts this repo's own web client", () => {
  assert.equal(readIndex(readFileSync(new URL('../../src/index.html', import.meta.url), 'utf8')), 'ok');
});

test('tells an older Fliks from another site', () => {
  assert.equal(readIndex('<body><app-root></app-root></body>'), 'outdated');
  assert.equal(readIndex('<title>Router login</title>'), 'unreachable');
});
