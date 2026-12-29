import assert from 'node:assert/strict';
import test, { mock } from 'node:test';

mock.module('electron', { namedExports: { app: {}, net: {}, session: {} } });
const { MpvPlayer } = await import('./mpv-player.ts');

/** A player on a fake IPC socket: `change` is mpv's property-change, `answer` replies to its last get_property. */
function fake() {
  const player = new MpvPlayer({ baseArgs: [] });
  const sent: { command: unknown[]; request_id: number }[] = [];
  const states: string[] = [];
  const io = player as unknown as { sock: unknown; onData: (chunk: Buffer) => void };
  const reply = (msg: object) => io.onData(Buffer.from(JSON.stringify(msg) + '\n'));
  // Every command succeeds at once; a get_property waits for `answer`.
  io.sock = {
    write: (line: string) => {
      const msg = JSON.parse(line);
      sent.push(msg);
      if (msg.command[0] !== 'get_property')
        setImmediate(() => reply({ request_id: msg.request_id, error: 'success' }));
    },
  };
  player.on('stateChanged', (e) => states.push(e.state));
  const feed = async (msg: object) => {
    io.onData(Buffer.from(JSON.stringify(msg) + '\n'));
    await new Promise((r) => setImmediate(r));
  };
  const tick = () => new Promise((r) => setTimeout(r, 5));
  let frames = 0;
  player.on('firstFrame', () => frames++);
  return {
    states,
    frames: () => frames,
    player,
    tick,
    /** Starts a load without waiting for its commands. */
    load: () => {
      const result = { opened: false };
      void player.load({ url: 'http://host/a.mp4' }).then(() => (result.opened = true));
      return result;
    },
    restart: async () => {
      await feed({ event: 'playback-restart' });
      await tick();
    },
    change: (name: string, data: unknown) => feed({ event: 'property-change', name, data }),
    answer: (data: boolean) => feed({ request_id: sent.at(-1)!.request_id, error: 'success', data }),
  };
}

test("the pause mpv takes at the end of a file is not the viewer's", async () => {
  const { states, change, answer } = fake();
  await change('duration', 180);
  await change('time-pos', 173.5);
  await change('pause', true);
  await answer(true);
  await change('eof-reached', true);
  assert.deepEqual(states, ['ended']);
});

test('a pause anywhere else is reported', async () => {
  const { states, change, answer } = fake();
  await change('pause', true);
  await answer(false);
  assert.deepEqual(states, ['paused']);
});

test('a pause already lifted when mpv answers is not reported', async () => {
  const { states, change, answer } = fake();
  await change('pause', true);
  await change('pause', false);
  await answer(false);
  assert.deepEqual(states, ['playing']);
});

test('each load resolves on its first playback-restart, and only that one is a first frame', async () => {
  const { load, restart, tick, frames } = fake();
  for (const count of [1, 2]) {
    const next = load();
    await tick();
    assert.equal(next.opened, false);
    await restart();
    await restart();
    assert.equal(next.opened, true);
    assert.equal(frames(), count);
  }
});

test("a playback-restart that precedes loadfile is the previous file's", async () => {
  const { load, restart, tick, frames } = fake();
  load();
  await tick();
  const next = load();
  await restart();
  assert.equal(next.opened, false);
  assert.equal(frames(), 0);
  await restart();
  assert.equal(next.opened, true);
});

test('a stopped load reports no first frame', async () => {
  const { load, restart, tick, frames, player } = fake();
  load();
  await tick();
  await player.stop();
  await restart();
  assert.equal(frames(), 0);
});
