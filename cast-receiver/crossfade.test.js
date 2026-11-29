// Run: node --test cast-receiver/crossfade.test.js
const test = require('node:test');
const assert = require('node:assert');
const { due, gains, preload } = require('./crossfade.js');

test('a fade is due in the N seconds before the end, not earlier', () => {
  assert.equal(due(6, 100, 200), 0);
  assert.equal(due(6, 193.9, 200), 0);
  assert.equal(due(6, 194, 200), 6);
  assert.equal(due(6, 195.4, 200), 6);
});

test('no fade when off or after a seek into the last seconds', () => {
  assert.equal(due(0, 199, 200), 0);
  assert.equal(due(NaN, 199, 200), 0);
  assert.equal(due(6, 7, 11), 0);
  assert.equal(due(6, 3.5, 10), 0);
  assert.equal(due(6, 195.6, 200), 0);
  assert.equal(due(6, 199.9, 200), 0);
});

test('N is clamped to half of a short track', () => {
  assert.equal(due(12, 5, 10), 5);
  assert.equal(due(12, 4, 10), 0);
});

test('N is capped at 12 seconds and bounds the preload', () => {
  assert.equal(due(30, 188.5, 200), 12);
  assert.equal(preload(30), 20);
  assert.equal(preload(0), 15);
});

test('the weights keep constant power and follow the endpoints', () => {
  assert.deepEqual(gains(0), { out: 1, in: 0 });
  assert.ok(Math.abs(gains(1).out) < 1e-12 && gains(1).in === 1);
  const g = gains(0.37);
  assert.ok(Math.abs(g.out ** 2 + g.in ** 2 - 1) < 1e-12);
  assert.equal(gains(-1).in, 0);
});
