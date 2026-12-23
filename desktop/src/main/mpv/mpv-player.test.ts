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
  io.sock = { write: (line: string) => sent.push(JSON.parse(line)) };
  player.on('stateChanged', (e) => states.push(e.state));
  const feed = async (msg: object) => {
    io.onData(Buffer.from(JSON.stringify(msg) + '\n'));
    await new Promise((r) => setImmediate(r));
  };
  return {
    states,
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
