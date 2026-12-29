import { mock, test } from 'node:test';
import assert from 'node:assert/strict';

mock.module('electron', { exports: { app: {} } });
const { LibmpvAddonPlayer } = await import('./libmpv-addon-player.ts');

/** A player on an addon that numbers its loads; `emit` stands for the addon's event thread. */
async function fake() {
  let emit!: (event: object) => void;
  let loads = 0;
  const player = new LibmpvAddonPlayer(
    {
      onEvent: (cb) => (emit = (event) => cb(JSON.stringify(event))),
      load: () => ++loads,
      command() {},
      getProperty: () => null,
      setProperty() {},
      stop() {},
    },
    { start() {}, destroy() {} },
  );
  await player.start();
  const seen: string[] = [];
  player.on('firstFrame', () => seen.push('firstFrame'));
  player.on('error', () => seen.push('error'));
  return { player, emit, seen };
}

test("a previous load's events neither open the next one nor reach the client", async () => {
  const { player, emit, seen } = await fake();
  void player.load({ url: 'http://host/a.mp4' });
  let opened = false;
  const next = player.load({ url: 'http://host/b.mp4' }).then(() => (opened = true));
  emit({ type: 'firstFrame', load: 1 });
  emit({ type: 'error', load: 1 });
  await new Promise((r) => setImmediate(r));
  assert.equal(opened, false);
  assert.deepEqual(seen, []);
  emit({ type: 'firstFrame', load: 2 });
  await next;
  assert.deepEqual(seen, ['firstFrame']);
});

test('a stopped load reports no first frame', async () => {
  const { player, emit, seen } = await fake();
  void player.load({ url: 'http://host/a.mp4' });
  await player.stop();
  emit({ type: 'firstFrame', load: 1 });
  assert.deepEqual(seen, []);
});
