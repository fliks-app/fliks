import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { Subject, of } from 'rxjs';
import { describe, expect, it, vi } from 'vitest';
import { OptimizeService } from '../../../core/services/api/optimize.service';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { SseService } from '../../../core/services/sse.service';
import { sseStub } from '../../../testing/sse.stub';
import { ToastService } from '../../../core/services/toast.service';
import { OptimizeWorkersComponent } from './optimize-workers';

const token = (id: number) => ({
  id,
  name: `t${id}`,
  enabled: true,
  pathAccess: 'none',
  pathMappings: [],
  role: 'jobs',
  playbackUrl: null,
  maxSessions: null,
  maxTranscodes: null,
  nodeSettings: {},
  node: null,
  lastSeenAt: null,
});

function setup(clipboard: () => Promise<void>, tokens: unknown[] = [token(1), token(2)]) {
  const optimizeEvents = new Subject<unknown>();
  const sse = sseStub({ optimizeEvents });
  const api = {
    workerTokens: vi.fn(async () => tokens),
    workers: vi.fn(async () => []),
    patchWorkerToken: vi.fn(async () => undefined),
    settings: vi.fn(async () => ({
      cpuWeight: 2,
      paused: false,
      gpuPlaybackBeforePause: 1,
      deviceMaxJobs: { gpu0: 2 },
      deviceGpuPlaybackBeforePause: {},
    })),
    saveSettings: vi.fn(async (b: unknown) => b),
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: OptimizeService, useValue: api },
      { provide: SseService, useValue: sse },
      { provide: SettingsApiService, useValue: { getAll: async () => ({}) } },
      { provide: ToastService, useValue: { success: vi.fn(), error: vi.fn() } },
      { provide: ConfirmationService, useValue: {} },
    ],
  });
  Object.defineProperty(navigator, 'clipboard', {
    value: { writeText: clipboard },
    configurable: true,
  });
  return { c: TestBed.createComponent(OptimizeWorkersComponent).componentInstance, api, optimizeEvents };
}

describe('OptimizeWorkersComponent', () => {
  it('keeps the unsaved edit of a token when another one is toggled', async () => {
    const { c } = setup(async () => undefined);
    await c.ngOnInit();
    c.setAccess(c.tokens()[0], 'shared');
    await c.toggle(c.tokens()[1]);
    expect(c.dirty(c.tokens()[0])).toBe(true);
    expect(c.publicUrlSet()).toBe(false);
  });

  it('saves a device value under its worker scope and leaves blank fields out', async () => {
    const { c, api } = setup(async () => undefined);
    await c.ngOnInit();
    const gpu = { id: 'gpu0', encoders: [], decoders: [], maxJobs: 1 };
    expect(c.capDefault(gpu)).toBe('2');
    expect(c.reserveDefault(gpu)).toBe('1');
    c.setCap('local/gpu0', '3');
    c.setReserve('local/gpu0', ' ');
    expect(c.devicesDirty()).toBe(true);
    await c.saveDevices();
    expect(api.saveSettings).toHaveBeenCalledWith({
      cpuWeight: 2,
      gpuPlaybackBeforePause: 1,
      deviceMaxJobs: { gpu0: 2, 'local/gpu0': 3 },
      deviceGpuPlaybackBeforePause: {},
    });
    expect(c.devicesDirty()).toBe(false);
    c.setCap('local/gpu0', '1.5');
    await c.saveDevices();
    expect(api.saveSettings).toHaveBeenCalledTimes(1);
  });

  it('does not throw when the clipboard is unavailable', async () => {
    const { c } = setup(async () => {
      throw new Error('no clipboard');
    });
    c.issued.set({ id: 1, name: 'x', token: 'fkw_x' } as never);
    await expect(c.copyIssued()).resolves.toBeUndefined();
  });

  it('saves a playback node with its caps and typed settings, and a jobs token without them', async () => {
    const { c, api } = setup(async () => undefined);
    await c.ngOnInit();
    const t = c.tokens()[0];
    c.setRole(t, 'both');
    c.setField(t, 'playbackUrl', ' https://gpu.lan:8443 ');
    c.setField(t, 'maxSessions', '3');
    c.setSetting(t, 'ffmpegSlots', '6');
    c.setSetting(t, 'gpuRenderNode', '/dev/dri/renderD129');
    c.setSetting(t, 'optimizePauseRestart', 'false');
    await c.save(t);
    expect(api.patchWorkerToken).toHaveBeenCalledWith(1, {
      pathAccess: 'none',
      pathMappings: [],
      role: 'both',
      playbackUrl: 'https://gpu.lan:8443',
      maxSessions: 3,
      maxTranscodes: null,
      nodeSettings: { ffmpegSlots: 6, gpuRenderNode: '/dev/dri/renderD129', optimizePauseRestart: false },
    });
    c.setRole(t, 'jobs');
    await c.save(t);
    expect(api.patchWorkerToken).toHaveBeenLastCalledWith(1, {
      pathAccess: 'none',
      pathMappings: [],
      role: 'jobs',
      playbackUrl: null,
      maxSessions: null,
      maxTranscodes: null,
      nodeSettings: {},
    });
  });

  it('refuses a node without URL or with a bad cap', async () => {
    const { c, api } = setup(async () => undefined);
    await c.ngOnInit();
    const t = c.tokens()[0];
    c.setRole(t, 'playback');
    await c.save(t);
    c.setField(t, 'playbackUrl', 'https://gpu.lan');
    c.setField(t, 'maxTranscodes', '0');
    await c.save(t);
    expect(api.patchWorkerToken).not.toHaveBeenCalled();
  });

  it('follows the node state live and names the fix of an incompatible node', async () => {
    const node = { id: 't1', name: 't1', state: 'up', sessions: 1, transcodes: 0, devices: [] };
    const { c, optimizeEvents } = setup(async () => undefined, [{ ...token(1), role: 'playback', node }]);
    await c.ngOnInit();
    optimizeEvents.next({ type: 'optimize.node_state', tokenId: 1, state: 'incompatible', error: 'not_writable' });
    expect(c.tokens()[0].node?.state).toBe('incompatible');
    const n = { ...node, state: 'incompatible', error: 'version_mismatch', update: { target: '1.2.3', state: 'off', reason: 'container' } } as never;
    expect(c.reasonOf(n)).toBe('container');
    expect(c.fixKey('container')).toBe('settings.optimize.workers.node_fix_container');
    expect(c.fixKey('weird')).toBeNull();
    expect(c.listenOf(c.tokens()[0])).toBe('<addr:port>');
    c.setField(c.tokens()[0], 'playbackUrl', 'https://gpu.lan:8443');
    expect(c.listenOf(c.tokens()[0])).toBe('0.0.0.0:8443');
  });
});
