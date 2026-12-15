import { describe, it, expect, vi } from 'vitest';
import { CopyFallbackController, type CopyFallbackHost } from './copy-fallback-controller';
import { StartTimeoutError } from '../../core/services/playback-engine/playback-error';

const UNDECODABLE = { source: 'shaka' as const, code: 4032 };
const RECOVERABLE = { source: 'shaka' as const, code: 1002 };

function deferred<T = void>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function createHost(overrides: Partial<CopyFallbackHost> = {}): CopyFallbackHost {
  return {
    isDestroyed: () => false,
    playbackMode: () => 'remux',
    currentSid: () => 'sid-1',
    currentMediaFileId: () => 1,
    hasServerFeature: () => true,
    reloadStream: vi.fn(async (): Promise<'done' | 'superseded' | 'failed'> => 'done'),
    fail: vi.fn(),
    ...overrides,
  };
}

function createController(host: CopyFallbackHost): CopyFallbackController {
  const controller = new CopyFallbackController();
  controller.attach(host);
  return controller;
}

async function flush(times = 20) {
  for (let i = 0; i < times; i++) await Promise.resolve();
}

describe('CopyFallbackController: gating', () => {
  it('ignores a destroyed host', () => {
    const host = createHost({ isDestroyed: () => true });
    const controller = createController(host);
    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });

  it('ignores a delivery that is not DirectPlay/remux', () => {
    const host = createHost({ playbackMode: () => 'transcode' });
    const controller = createController(host);
    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });

  it('is skipped entirely when the server lacks deviceProfileExtensions', () => {
    const host = createHost({ hasServerFeature: () => false });
    const controller = createController(host);
    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });

  it('lets a recoverable error through unclaimed', () => {
    const host = createHost();
    const controller = createController(host);
    expect(controller.maybeFallback(RECOVERABLE, 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });

  it('classifies a rejected load(): a recoverable Error stays unclaimed, a 4032 is claimed', () => {
    const host = createHost();
    const controller = createController(host);
    const network = Object.assign(new Error('net'), { category: 1, code: 1002 });
    expect(controller.fallBackFromLoadError(network, 0)).toBe(false);
    expect(controller.fallBackFromLoadError({ category: 4, code: 4032 }, 0)).toBe(true);
  });

  it('ignores a failure with no session id', () => {
    const host = createHost({ currentSid: () => undefined });
    const controller = createController(host);
    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });
});

describe('CopyFallbackController: one-shot-per-sid reload', () => {
  it('reloads once, marks the file rejected, then runs onRecovered', async () => {
    const host = createHost();
    const controller = createController(host);
    const onRecovered = vi.fn();

    expect(controller.maybeFallback(UNDECODABLE, 42, onRecovered)).toBe(true);
    // rejectCopyFileIds is written synchronously, before the reload even starts.
    expect(controller.shouldForceRejectCopy(1)).toBe(true);

    await flush();
    expect(host.reloadStream).toHaveBeenCalledExactlyOnceWith(42, expect.objectContaining({ reason: 'remux_fallback' }));
    expect(onRecovered).toHaveBeenCalledTimes(1);
    expect(host.fail).not.toHaveBeenCalled();
  });

  it('absorbs a second report of the same sid while the reload is in flight, keeping either onRecovered', async () => {
    const reload = deferred<'done' | 'superseded' | 'failed'>();
    const host = createHost({ reloadStream: vi.fn(() => reload.promise) });
    const controller = createController(host);
    const onRecovered = vi.fn();

    // The engine's `error` event arrives first, with no onRecovered of its own.
    expect(controller.maybeFallback(UNDECODABLE, 12)).toBe(true);
    // Shaka's rejected load() reports the same failure a tick later, carrying
    // the post-load setup its own catch skipped.
    expect(controller.maybeFallback(UNDECODABLE, 12, onRecovered)).toBe(true);

    reload.resolve('done');
    await flush();

    expect(host.reloadStream).toHaveBeenCalledTimes(1);
    expect(onRecovered).toHaveBeenCalledTimes(1);
  });

  it('cards normally once the in-flight fallback has settled, even for the same sid', async () => {
    const host = createHost();
    const controller = createController(host);

    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(true);
    await flush();

    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(false);
    expect(host.reloadStream).toHaveBeenCalledTimes(1);
  });

  it('re-arms for a fresh sid', async () => {
    let sid = 'sid-1';
    const host = createHost({ currentSid: () => sid });
    const controller = createController(host);

    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(true);
    await flush();

    sid = 'sid-2';
    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(true);
    await flush();

    expect(host.reloadStream).toHaveBeenCalledTimes(2);
  });
});

describe('CopyFallbackController: reload outcome', () => {
  it('asks for the reload at once, with no wait of its own', () => {
    const reload = deferred<'done' | 'superseded' | 'failed'>();
    const host = createHost({ reloadStream: vi.fn(() => reload.promise) });
    const controller = createController(host);
    expect(controller.maybeFallback(UNDECODABLE, 7)).toBe(true);
    expect(host.reloadStream).toHaveBeenCalledExactlyOnceWith(7, expect.objectContaining({ reason: 'remux_fallback' }));
  });

  it('runs onRecovered only when the reload is done', async () => {
    for (const outcome of ['superseded', 'failed'] as const) {
      const host = createHost({ reloadStream: vi.fn(async () => outcome) });
      const onRecovered = vi.fn();
      createController(host).maybeFallback(UNDECODABLE, 0, onRecovered);
      await flush();
      expect(onRecovered).not.toHaveBeenCalled();
    }
  });

  it('a superseded reload leaves the card to the load that took over', async () => {
    const host = createHost({ reloadStream: vi.fn(async () => 'superseded' as const) });
    createController(host).maybeFallback(UNDECODABLE, 0);
    await flush();
    expect(host.fail).not.toHaveBeenCalled();
  });

  it('cards when the reload fails', async () => {
    const host = createHost({ reloadStream: vi.fn(async () => 'failed' as const) });
    createController(host).maybeFallback(UNDECODABLE, 0);
    await flush();
    expect(host.fail).toHaveBeenCalledExactlyOnceWith(expect.any(Error));
  });
});

describe('CopyFallbackController: shouldForceRejectCopy', () => {
  it('is per file: another file still negotiates its copy', () => {
    const host = createHost();
    const controller = createController(host);
    controller.maybeFallback(UNDECODABLE, 0);
    expect(controller.shouldForceRejectCopy(1)).toBe(true);
    expect(controller.shouldForceRejectCopy(2)).toBe(false);
  });

  it('is gated on deviceProfileExtensions: never sent to a server that would 400 on it', () => {
    let hasFeature = true;
    const host = createHost({ hasServerFeature: () => hasFeature });
    const controller = createController(host);
    controller.maybeFallback(UNDECODABLE, 0);
    hasFeature = false;
    expect(controller.shouldForceRejectCopy(1)).toBe(false);
  });
});

describe('CopyFallbackController: audio decoder failure', () => {
  const AUDIO = { source: 'native' as const, code: 4003, audioCodec: 'EAC3' };

  it('drops the failed codec in any mode and reloads once per codec', async () => {
    let sid = 'sid-1';
    const host = createHost({ playbackMode: () => 'transcode', currentSid: () => sid });
    const controller = createController(host);
    expect(controller.maybeFallback(AUDIO, 12)).toBe(true);
    await flush();
    expect(host.reloadStream).toHaveBeenCalledWith(12, expect.objectContaining({ reason: 'audio_fallback', from: 'eac3' }));
    expect([...controller.rejectedAudioCodecs(1)]).toEqual(['eac3']);
    expect(controller.shouldForceRejectCopy(1)).toBe(false);
    sid = 'sid-2';
    expect(controller.maybeFallback(AUDIO, 12)).toBe(false);
    expect(controller.maybeFallback({ ...AUDIO, audioCodec: 'ac3' }, 12)).toBe(true);
  });
});

describe('CopyFallbackController: DirectPlay steps down to a remux', () => {
  it('renegotiates without DirectPlay first, keeping the copy', async () => {
    const host = createHost({ playbackMode: () => 'direct', hasServerFeature: () => false });
    const controller = createController(host);
    expect(controller.maybeFallback({ source: 'media', code: 4 }, 5)).toBe(true);
    expect(controller.shouldForceRemux(1)).toBe(true);
    expect(controller.shouldForceRejectCopy(1)).toBe(false);
    await flush();
    expect(host.reloadStream).toHaveBeenCalledExactlyOnceWith(5, {
      reason: 'direct_fallback',
      error: { code: 4, message: undefined, category: 'media' },
    });
  });

  it('rejects the copy once the remux fails in turn', async () => {
    let mode: 'direct' | 'remux' = 'direct';
    let sid = 'sid-1';
    const host = createHost({ playbackMode: () => mode, currentSid: () => sid });
    const controller = createController(host);
    controller.maybeFallback(UNDECODABLE, 0);
    await flush();
    mode = 'remux';
    sid = 'sid-2';
    expect(controller.maybeFallback(UNDECODABLE, 0)).toBe(true);
    await flush();
    expect(controller.shouldForceRejectCopy(1)).toBe(true);
    expect(host.reloadStream).toHaveBeenLastCalledWith(0, expect.objectContaining({ reason: 'remux_fallback' }));
  });
});

describe('CopyFallbackController: slow or dropped direct play', () => {
  it('steps a direct-play start timeout down to a remux', () => {
    const host = createHost({ playbackMode: () => 'direct' });
    const controller = createController(host);
    expect(controller.fallBackFromLoadError(new StartTimeoutError(), 12)).toBe(true);
    expect(host.reloadStream).toHaveBeenCalledWith(12, expect.objectContaining({ reason: 'direct_fallback' }));
    expect(controller.shouldForceRemux(1)).toBe(true);
  });

  it('leaves a start timeout outside direct play to the error card', () => {
    const host = createHost({ playbackMode: () => 'remux' });
    const controller = createController(host);
    expect(controller.fallBackFromLoadError(new StartTimeoutError(), 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });

  it('does not reject a raw file over a network MediaError', () => {
    const host = createHost({ playbackMode: () => 'direct' });
    const controller = createController(host);
    expect(controller.maybeFallback({ source: 'media', code: 2 }, 955)).toBe(false);
    expect(controller.fallBackFromLoadError({ source: 'media', code: 2 }, 0)).toBe(false);
    expect(host.reloadStream).not.toHaveBeenCalled();
  });
});
