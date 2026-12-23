import { app, BrowserWindow } from 'electron';
import { existsSync, promises as fsp } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import {
  DOWNLOAD_IPC,
  type DesktopDownloadItem,
  type DesktopPartialCopy,
  type DesktopDownloadRequest,
  type DesktopDownloadStatus,
} from '../shared/contract';
import { originalCopy, type Copy } from './copy';
import { httpUrl, parseDownloadRequest, parseManifest } from './download-parse';
import { failureOf, fetchFile } from './fetch-file';
import { mirrorCopy } from './hls-mirror';
import { handle, none, str } from './ipc-handle';
import { appendLog, redactUrls } from './log-file';
import { localFileUrl } from './protocol';

// Offline downloads for the desktop client: fetch a media file to disk under
// userData and hand mpv a local file:// URL on playback. Sidecar subtitle files
// are fetched the same way (mpv can only sub-add a real path, not a blob URL).
// The download URL carries the ?token= stream JWT. A pinned self-signed server is accepted by
// the default session's certificate verify proc (index.ts).

const PROGRESS_MIN_INTERVAL_MS = 400;
const PLAYABLE_INTERVAL_MS = 5000;

type Manifest = Record<string, DesktopDownloadItem>;

function baseDir(): string {
  return path.join(app.getPath('userData'), 'downloads');
}
function filesDir(): string {
  return path.join(baseDir(), 'files');
}
function manifestPath(): string {
  return path.join(baseDir(), 'manifest.json');
}
/** Collapse anything that isn't a safe filename char to a single flat segment,
 *  so an id/key can never resolve outside the downloads dir. `.` is excluded
 *  from the allowed set too — otherwise `.`/`..` would pass through and
 *  `path.join(baseDir(), '..')` would escape to userData. */
function safe(name: string): string {
  return name.replace(/[^a-zA-Z0-9_-]/g, '_') || '_';
}

let manifestLoad: Promise<Manifest> | null = null;
/** The running transfers, by id. */
const tasks = new Map<string, Task>();

function logError(what: string, e: unknown): void {
  appendLog(redactUrls(`[download] ${what}: ${(e as Error)?.message ?? e}`));
}

function loadManifest(): Promise<Manifest> {
  manifestLoad ??= readManifest();
  return manifestLoad;
}
async function readManifest(): Promise<Manifest> {
  let text: string;
  try {
    text = await fsp.readFile(manifestPath(), 'utf8');
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== 'ENOENT') logError('manifest unreadable', e);
    return {};
  }
  try {
    return parseManifest(text);
  } catch (e) {
    // Keep the bytes: the next save would otherwise replace them with an empty manifest.
    const aside = `${manifestPath()}.corrupt-${Date.now()}`;
    await fsp.rename(manifestPath(), aside).catch(() => {});
    logError(`manifest unparsable, moved to ${path.basename(aside)}`, e);
    return {};
  }
}

let saving: Promise<void> = Promise.resolve();
let tmpSeq = 0;
/** Saves run one after the other, each writing the manifest as it is when its turn comes. */
function saveManifest(): Promise<void> {
  const run = async (): Promise<void> => {
    await fsp.mkdir(baseDir(), { recursive: true });
    // Write-then-rename so a reader can't observe a truncated file.
    const tmp = `${manifestPath()}.${++tmpSeq}.tmp`;
    try {
      await fsp.writeFile(tmp, JSON.stringify(await loadManifest()));
      await fsp.rename(tmp, manifestPath());
    } catch (e) {
      await fsp.rm(tmp, { force: true }).catch(() => {});
      throw e;
    }
  };
  saving = saving.then(run, run);
  return saving;
}

function broadcast(status: DesktopDownloadStatus): void {
  for (const win of BrowserWindow.getAllWindows()) {
    if (!win.isDestroyed()) win.webContents.send(DOWNLOAD_IPC.status, status);
  }
}

interface Task {
  copy: Copy;
  abort: AbortController;
  paused: boolean;
  done: Promise<void>;
}

/** A `.m3u8` source is a transcoded stream; after a restart of the app the bundle on disk says so. */
function copyOf(id: string, req?: DesktopDownloadRequest): Copy {
  const base = path.join(baseDir(), safe(id));
  const mirrored = req ? /\.m3u8(\?|$)/i.test(req.url) : existsSync(base);
  return mirrored
    ? mirrorCopy(base, { masterUrl: req?.url ?? '', quality: req?.quality })
    : originalCopy(req?.url ?? '', base);
}

/** Registers the id synchronously, so a second `start` while one runs is a no-op. */
function start(req: DesktopDownloadRequest): Promise<void> {
  if (tasks.has(req.id)) return Promise.resolve();
  const task: Task = { copy: copyOf(req.id, req), abort: new AbortController(), paused: false, done: Promise.resolve() };
  tasks.set(req.id, task);
  task.done = transfer(req, task);
  return Promise.resolve();
}

async function transfer(req: DesktopDownloadRequest, task: Task): Promise<void> {
  const { id } = req;
  const { signal } = task.abort;
  let lastEmit = 0;
  let lastMeasure = 0;
  let playableUntilS: number | undefined;
  let measuring = false;
  // Released before the last status, so a `start` answering it is not ignored.
  const settle = (status: DesktopDownloadStatus): void => {
    tasks.delete(id);
    broadcast(status);
  };
  try {
    const done = (await loadManifest())[id];
    if (done?.complete && existsSync(done.path)) return settle({ id, state: 'done', item: done });
    await fsp.mkdir(baseDir(), { recursive: true });
    const landed = await task.copy.run(signal, (received, total) => {
      const now = Date.now();
      if (now - lastMeasure >= PLAYABLE_INTERVAL_MS && !measuring) {
        lastMeasure = now;
        measuring = true;
        void task.copy
          .partial()
          .then((p) => (playableUntilS = p?.playableUntilS))
          .catch((e) => logError('playable length', e))
          .finally(() => (measuring = false));
      }
      if (now - lastEmit < PROGRESS_MIN_INTERVAL_MS && received !== total) return;
      lastEmit = now;
      broadcast({ id, state: 'progress', received, total, playableUntilS });
    });
    const item: DesktopDownloadItem = {
      id,
      filename: req.filename ?? path.basename(landed.path),
      path: landed.path,
      size: landed.size,
      received: landed.size,
      complete: true,
    };
    (await loadManifest())[id] = item;
    await saveManifest();
    settle({ id, state: 'done', item });
  } catch (e) {
    if (task.paused) return settle({ id, state: 'paused' });
    if (signal.aborted) return void tasks.delete(id);
    logError('transfer failed', e);
    settle({ id, state: 'error', message: (e as Error).message, failure: failureOf(e) });
  }
}

/** Aborts a running transfer and waits for it to let go of its files. */
async function stop(id: string, paused: boolean): Promise<void> {
  const task = tasks.get(id);
  if (!task) return;
  task.paused = paused;
  task.abort.abort();
  await task.done;
}

/** Stop the transfer, keep the data on disk; `start` again resumes it. */
const pause = (id: string): Promise<void> => stop(id, true);

async function cancel(id: string): Promise<void> {
  const running = tasks.get(id)?.copy;
  await stop(id, false);
  // A paused copy has no running task to say what it left.
  if (!(await loadManifest())[id]?.complete) {
    await (running ?? copyOf(id)).discard().catch((e) => logError('discard failed', e));
  }
}

async function remove(id: string): Promise<void> {
  await cancel(id);
  const m = await loadManifest();
  const item = m[id];
  if (item) {
    await fsp.rm(item.path, { force: true }).catch(() => {});
    delete m[id];
    await saveManifest();
  }
  // An HLS download lives in a per-id directory alongside the manifest entry.
  await fsp.rm(path.join(baseDir(), safe(id)), { recursive: true, force: true }).catch(() => {});
}

async function getPartialCopy(id: string): Promise<DesktopPartialCopy | null> {
  if ((await loadManifest())[id]?.complete) return null;
  const partial = await (tasks.get(id)?.copy ?? copyOf(id)).partial();
  return partial && { url: pathToFileURL(partial.path).toString(), playableUntilS: partial.playableUntilS };
}

async function getLocalUrl(id: string): Promise<string | null> {
  const item = (await loadManifest())[id];
  if (item?.complete && existsSync(item.path)) {
    return pathToFileURL(item.path).toString();
  }
  return null;
}

/** Fetch a small sidecar file (a subtitle) to disk under `key`. */
async function saveFile(key: string, url: string): Promise<boolean> {
  const dest = path.join(filesDir(), safe(key));
  try {
    await fetchFile({ url, part: `${dest}.part`, dest: () => dest });
    return true;
  } catch (e) {
    logError('sidecar failed', e);
    return false;
  }
}

/** The sidecar file saved under `key`, or null. */
export function localFilePath(key: string): string | null {
  const p = path.join(filesDir(), safe(key));
  return existsSync(p) ? p : null;
}

async function fileUrl(key: string): Promise<string | null> {
  return localFilePath(key) ? localFileUrl(key) : null;
}

async function filePlayerUrl(key: string): Promise<string | null> {
  const p = localFilePath(key);
  return p ? pathToFileURL(p).toString() : null;
}

async function deleteFile(key: string): Promise<void> {
  await fsp.rm(path.join(filesDir(), safe(key)), { force: true }).catch(() => {});
}

async function freeSpace(): Promise<{ freeBytes: number; totalBytes: number }> {
  const dir = baseDir();
  await fsp.mkdir(dir, { recursive: true });
  const st = await fsp.statfs(dir);
  return { freeBytes: st.bavail * st.bsize, totalBytes: st.blocks * st.bsize };
}

/** Wire the renderer→main download channels. Registered once on app ready. */
export function registerDownloadIpc(): void {
  const id = (a: unknown[]): [string] => [str(a[0], 200)];
  handle(DOWNLOAD_IPC.start, (a): [DesktopDownloadRequest] => [parseDownloadRequest(a[0])], (req) => start(req));
  handle(DOWNLOAD_IPC.pause, id, (i) => pause(i));
  handle(DOWNLOAD_IPC.cancel, id, (i) => cancel(i));
  handle(DOWNLOAD_IPC.remove, id, (i) => remove(i));
  handle(DOWNLOAD_IPC.list, none, async () => Object.values(await loadManifest()));
  handle(DOWNLOAD_IPC.getLocalUrl, id, (i) => getLocalUrl(i));
  handle(DOWNLOAD_IPC.getPartialCopy, id, (i) => getPartialCopy(i));
  handle(DOWNLOAD_IPC.saveFile, (a): [string, string] => [str(a[0], 200), httpUrl(a[1])], (key, url) => saveFile(key, url));
  handle(DOWNLOAD_IPC.fileUrl, id, (key) => fileUrl(key));
  handle(DOWNLOAD_IPC.filePlayerUrl, id, (key) => filePlayerUrl(key));
  handle(DOWNLOAD_IPC.deleteFile, id, (key) => deleteFile(key));
  handle(DOWNLOAD_IPC.freeSpace, none, () => freeSpace());
}
