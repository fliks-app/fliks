import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test, { mock } from 'node:test';

const userData = fs.mkdtempSync(path.join(os.tmpdir(), 'fliks-notify-'));
const app = Object.assign(new EventEmitter(), {
  getPath: () => userData,
  getName: () => 'Fliks',
  setBadgeCount: () => true,
  quit: mock.fn(),
});
const handlers = new Map<string, (...a: unknown[]) => unknown>();
let menu: { label: string; click: () => void }[] = [];
let tooltip = '';
class Tray {
  setToolTip(t: string) {
    tooltip = t;
  }
  setContextMenu(m: typeof menu) {
    menu = m;
  }
  on() {}
  destroy() {}
}
mock.module('electron', {
  namedExports: {
    app,
    autoUpdater: new EventEmitter(),
    ipcMain: { handle: (ch: string, fn: (...a: unknown[]) => unknown) => handlers.set(ch, fn) },
    Menu: { buildFromTemplate: (t: unknown) => t },
    nativeImage: { createFromPath: () => ({ resize: () => ({}) }), createFromBitmap: () => ({}) },
    net: {},
    Notification: class {
      static isSupported = () => false;
    },
    Tray,
    shell: { openExternal: async () => undefined },
  },
});
const { Notifier } = await import('./index.ts');

const setPrefs = (patch: object) => handlers.get('notify:setPrefs')!({}, patch) as Promise<{ background: boolean }>;
const host = () => {
  const calls: string[] = [];
  return { calls, show: () => calls.push('show'), hide: () => calls.push('hide'), sendToPage: () => {} };
};

test('background needs a tray: no icon or no tray host keeps it off', async () => {
  const noIcon = new Notifier(undefined, async () => true);
  await noIcon.attach(host());
  assert.equal((await setPrefs({ background: true })).background, false);
  assert.equal(noIcon.hideOnClose(), false);

  const noHost = new Notifier('/icon.png', async () => false);
  await noHost.attach(host());
  assert.equal((await setPrefs({ background: true })).background, false);
  assert.equal(noHost.hideOnClose(), false);
});

test('with a tray, closing hides, until the app really quits', async () => {
  const n = new Notifier('/icon.png', async () => true);
  const h = host();
  await n.attach(h);
  assert.equal((await setPrefs({ background: true })).background, true);
  assert.equal(n.hideOnClose(), true);
  n.requestClose();
  assert.deepEqual(h.calls, ['hide']);
  app.emit('before-quit');
  assert.equal(n.hideOnClose(), false);
});

test('quit on close is kept on macOS only', async () => {
  const set = (on: boolean) => setPrefs({ quitOnClose: on }) as Promise<{ quitOnClose?: boolean }>;
  const real = process.platform;
  try {
    Object.defineProperty(process, 'platform', { value: 'linux' });
    await new Notifier('/icon.png', async () => true).attach(host());
    assert.equal((await set(true)).quitOnClose, undefined);
    Object.defineProperty(process, 'platform', { value: 'darwin' });
    const mac = new Notifier('/icon.png', async () => true);
    await mac.attach(host());
    assert.equal((await set(true)).quitOnClose, true);
    assert.equal(mac.quitOnClose(), true);
  } finally {
    Object.defineProperty(process, 'platform', { value: real });
  }
});

test('a second launch brings the window back', async () => {
  const n = new Notifier('/icon.png', async () => true);
  const h = host();
  await n.attach(h);
  app.emit('second-instance');
  assert.ok(h.calls.includes('show'));
});

test('the downloads summary reaches the bar, the tooltip and one menu entry', async () => {
  const notifier = new Notifier('icon.png', async () => true);
  const sent: unknown[] = [];
  const bar: unknown[] = [];
  await notifier.attach({ ...host(), setProgress: (v: number, mode: string) => bar.push([v, mode]), sendToPage: (_: string, p: unknown) => sent.push(p) });
  await setPrefs({ background: true });
  const set = (d: object) => handlers.get('notify:setDownloads')!({}, d);
  set({ progress: 0.5, paused: false, tooltip: '1 download', toggle: { label: 'Pause all', action: 'pause' } });
  assert.equal(tooltip, '1 download');
  menu.find((i) => i.label === 'Pause all')!.click();
  assert.deepEqual(sent, ['pause']);
  set({ progress: null, paused: false, tooltip: '' });
  assert.equal(tooltip, 'Fliks');
  assert.equal(menu.length, 2);
  assert.deepEqual(bar, [[0.5, 'normal'], [-1, 'normal']]);
});
