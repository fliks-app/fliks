import { signal } from '@angular/core';
import { PlaybackAccess } from '../playback/playback-access';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { Subject } from 'rxjs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { KaraokeApiService } from '../api/karaoke-api.service';
import type { KaraokeItemState } from '../api/karaoke.models';
import { AudioPlayerService } from '../audio-player/audio-player.service';
import { RemoteAudioOutput } from '../audio-player/remote-audio-output';
import { AuthService } from '../auth.service';
import { SseService } from '../sse.service';
import { KaraokeRelayService } from './karaoke-relay.service';
import { KaraokeService } from './karaoke.service';

const stem = { size: 1, durationMs: 1, contentType: 'audio/ogg' };
const state = (s: Partial<KaraokeItemState> = {}): KaraokeItemState => ({ state: 'none', fileId: 9, stems: {}, lyrics: false, melody: false, cdg: false, stale: [], ...s });
const ready = state({ state: 'ready', stems: { instrumental: stem, vocals: stem } });

function setup(opts: { status?: object; item?: KaraokeItemState; library?: boolean } = {}) {
  const events = new Subject<{ type: string }>();
  const track = signal<{ itemId: number } | null>({ itemId: 1 });
  const pitch = signal(0);
  const remoteView = signal(false);
  const can = signal(true);
  const stageOf = () => {
    const karaokeStage = signal(false);
    return { karaokeStage, setKaraokeStage: vi.fn((on: boolean) => karaokeStage.set(on)) };
  };
  const queue = signal<{ itemId: number }[]>([{ itemId: 1 }, { itemId: 2 }, { itemId: 3 }]);
  const queueIndex = signal(0);
  const repeat = signal<'off' | 'all' | 'one'>('off');
  const transport = () => ({ queue, queueIndex, repeat, setVocalLevel: vi.fn() });
  const remote = {
    ...stageOf(), ...transport(),
    expanded: remoteView, musicMode: signal(true), track: signal({ itemId: 1 }), position: signal(90), playing: signal(true), rate: signal(1), pitch: signal(5),
    supports: () => can(), stageable: signal(true), setStemMode: vi.fn(), neighbour: () => null,
  };
  const local = {
    ...stageOf(), ...transport(),
    track, musicMode: signal(true), position: signal(0), playing: signal(false), rate: signal(1), pitch, stemsAvailable: signal(false),
    setStemMode: vi.fn(), refreshStems: vi.fn(), neighbour: vi.fn((): { itemId: number } | null => null),
  };
  const api = {
    status: vi.fn(async () => ({ enabled: true, ready: true, pitchShift: true, ...opts.status })),
    itemState: vi.fn(async () => opts.item ?? state()),
    prepare: vi.fn(async (_id: number, _b: object, _q?: boolean) => opts.item ?? state({ state: 'queued' })),
    remove: vi.fn(async () => undefined),
  };
  TestBed.configureTestingModule({
    providers: [
      KaraokeService,
      ...(opts.library === false ? [{ provide: PlaybackAccess, useValue: { allows: () => ({ library: false }) } }] : []),
      { provide: AudioPlayerService, useValue: local },
      { provide: RemoteAudioOutput, useValue: remote },
      { provide: KaraokeApiService, useValue: api },
      { provide: SseService, useValue: { karaokeEvents: events } },
      { provide: KaraokeRelayService, useValue: { open: vi.fn(), close: vi.fn() } },
      { provide: AuthService, useValue: { user: signal({ id: 1, username: 'me' }), hasPermission: () => true } },
      { provide: TranslateService, useValue: { instant: (k: string, p: { n: number }) => `${k}${p?.n ?? ''}` } },
    ],
  });
  return { karaoke: TestBed.inject(KaraokeService), track, pitch, remoteView, remote, local, api, events, can, queue, queueIndex, repeat };
}

/** Lets the status and the item state land. */
async function settle(k: KaraokeService) {
  TestBed.tick();
  await vi.waitFor(() => expect(k.status()).not.toBeNull());
  TestBed.tick();
  await vi.waitFor(() => expect(k.itemState()).not.toBeNull());
}

describe('KaraokeService', () => {
  afterEach(() => vi.restoreAllMocks());

  it('asks the account nothing for a source outside the library', () => {
    const { api } = setup({ library: false });
    TestBed.tick();
    expect(api.status).not.toHaveBeenCalled();
  });

  it('follows the displayed output for the media time', () => {
    const { karaoke, remoteView } = setup();
    remoteView.set(true);
    TestBed.tick();
    expect(Math.round(karaoke.mediaMs() / 1000)).toBe(90);
  });

  describe('media clock', () => {
    function clock() {
      const t = { now: 1000 };
      vi.spyOn(performance, 'now').mockImplementation(() => t.now);
      const s = setup();
      s.remoteView.set(true);
      TestBed.tick();
      const report = (wall: number, seconds: number) => {
        t.now = wall;
        s.remote.position.set(seconds);
        TestBed.tick();
      };
      return { ...s, t, report };
    }

    it('keeps free-running through 200 ms position steps at irregular wall times', () => {
      const { karaoke, t, report } = clock();
      report(1000, 90);
      let last = karaoke.mediaMs();
      [[1178, 90.2], [1380, 90.4], [1560, 90.6], [1774, 90.8]].forEach(([wall, pos]) => {
        report(wall, pos);
        t.now = wall;
        const now = karaoke.mediaMs();
        expect(now).toBeGreaterThanOrEqual(last);
        expect(now - last).toBeLessThan(250);
        last = now;
      });
      // Slewed toward the reported 90.8 s, never snapped to it.
      expect(karaoke.mediaMs()).toBeGreaterThan(90774);
      expect(karaoke.mediaMs()).toBeLessThan(90790);
    });

    it('re-anchors on a seek', () => {
      const { karaoke, t, report } = clock();
      report(1000, 90);
      report(1500, 30);
      t.now = 1600;
      expect(karaoke.mediaMs()).toBeCloseTo(30100, 0);
    });

    it('re-anchors on pause and resume', () => {
      const { karaoke, remote, t, report } = clock();
      report(1000, 90);
      remote.playing.set(false);
      report(1100, 90.1);
      t.now = 2000;
      expect(karaoke.mediaMs()).toBeCloseTo(90100, 0);
    });
  });

  describe('track state', () => {
    it('prepares an unprepared track from the Sing button', async () => {
      const { karaoke, api } = setup();
      await settle(karaoke);
      expect(karaoke.singKind()).toBe('prepare');
      karaoke.sing();
      expect(api.prepare).toHaveBeenCalledWith(1, {});
    });

    it('enters with a quiet preparation that marks the stems sung, and leaves through the stage alone', async () => {
      const { karaoke, api, local } = setup({ item: ready });
      await settle(karaoke);
      expect(karaoke.singKind()).toBe('enter');
      karaoke.sing();
      TestBed.tick();
      expect(local.setKaraokeStage).toHaveBeenCalledWith(true);
      expect(local.setStemMode).toHaveBeenCalledWith('instrumental');
      expect(api.prepare).toHaveBeenCalledWith(1, {}, true);
      expect(karaoke.singKind()).toBe('exit');
      karaoke.sing();
      TestBed.tick();
      expect(local.setKaraokeStage).toHaveBeenLastCalledWith(false);
      expect(karaoke.stage()).toBe(false);
      // The player ends the stage's mix with it: no second command.
      expect(local.setStemMode).toHaveBeenCalledTimes(1);
    });

    it('applies this browser preset only on the device that enters', async () => {
      localStorage.setItem('fliks.karaoke.mix', JSON.stringify({ mode: 'guide', guide: 0.4 }));
      const { karaoke, local } = setup({ item: ready });
      await settle(karaoke);
      local.karaokeStage.set(true);
      TestBed.tick();
      expect(local.setStemMode).not.toHaveBeenCalled();
      karaoke.enter();
      expect(local.setStemMode).toHaveBeenCalledWith('guide');
      expect(local.setVocalLevel).toHaveBeenCalledWith(0.4);
      localStorage.removeItem('fliks.karaoke.mix');
    });

    it('follows the stage of the displayed output', async () => {
      const { karaoke, local, remote, remoteView } = setup({ item: ready });
      remote.karaokeStage.set(true);
      expect(karaoke.stage()).toBe(false);
      remoteView.set(true);
      expect(karaoke.stage()).toBe(true);
      remoteView.set(false);
      local.karaokeStage.set(true);
      expect(karaoke.stage()).toBe(true);
    });

    it('offers the exit of an open stage while its track has no stems, and closes it', async () => {
      const { karaoke, local } = setup({ item: state({ state: 'queued' }) });
      await settle(karaoke);
      local.karaokeStage.set(true);
      expect(karaoke.singKind()).toBe('exit');
      karaoke.sing();
      expect(local.setKaraokeStage).toHaveBeenLastCalledWith(false);
    });

    it('enters as soon as both stems exist while the lyrics steps still run', async () => {
      const { karaoke } = setup({ item: state({ state: 'running', stage: 'align', progress: 10, stems: ready.stems }) });
      await settle(karaoke);
      expect(karaoke.singKind()).toBe('enter');
    });

    it('drives the displayed device in remote view, and hides Sing where it cannot apply stems', async () => {
      const { karaoke, remote, local, remoteView, can } = setup({ item: ready });
      remoteView.set(true);
      await settle(karaoke);
      karaoke.sing();
      TestBed.tick();
      karaoke.sing();
      TestBed.tick();
      expect(remote.setKaraokeStage).toHaveBeenLastCalledWith(false);
      expect(remote.setStemMode).not.toHaveBeenCalledWith('original');
      expect(local.setStemMode).not.toHaveBeenCalled();
      can.set(false);
      expect(karaoke.singKind()).toBeNull();
      can.set(true);
      remote.stageable.set(false);
      expect(karaoke.singKind()).toBeNull();
    });

    it("pokes the local player at each step of its track's job but the separation's progress", async () => {
      const { karaoke, local, events } = setup({ item: ready });
      await settle(karaoke);
      local.refreshStems.mockClear();
      const job = (state: string, stage?: string) => events.next({ type: 'karaoke.job_changed', itemId: 1, state, stage, progress: 10 } as never);
      job('running', 'separate');
      expect(local.refreshStems).not.toHaveBeenCalled();
      for (const s of ['queued', 'failed', 'none', 'ready']) job(s);
      job('running', 'align');
      expect(local.refreshStems).toHaveBeenCalledTimes(5);
    });

    describe('upcoming', () => {
      it('lists the next five distinct entries, wraps with repeat all, none with repeat one', async () => {
        const { karaoke, local, queue, queueIndex, repeat } = setup({ item: ready });
        await settle(karaoke);
        expect(karaoke.upcoming()).toEqual([]);
        local.karaokeStage.set(true);
        queue.set([1, 2, 3, 4, 5, 6, 7, 8].map((itemId) => ({ itemId })));
        expect(karaoke.upcoming()).toEqual([2, 3, 4, 5, 6]);
        queueIndex.set(6);
        expect(karaoke.upcoming()).toEqual([8]);
        repeat.set('all');
        expect(karaoke.upcoming()).toEqual([8, 1, 2, 3, 4]);
        repeat.set('one');
        expect(karaoke.upcoming()).toEqual([]);
        // A queue the wire cuts to a window does not wrap, like the server's list.
        repeat.set('all');
        queue.set(Array.from({ length: 500 }, (_, i) => ({ itemId: i + 1 })));
        queueIndex.set(499);
        expect(karaoke.upcoming()).toEqual([]);
      });

      it('loads their state and follows their jobs', async () => {
        const { karaoke, local, api, events } = setup({ item: ready });
        await settle(karaoke);
        api.itemState.mockResolvedValue(state({ state: 'queued' }));
        local.karaokeStage.set(true);
        TestBed.tick();
        await vi.waitFor(() => expect(karaoke.upcomingBadge().get(2)).toEqual({ kind: 'queued', pct: 0 }));
        events.next({ type: 'karaoke.job_changed', itemId: 2, state: 'running', stage: 'separate', progress: 50 } as never);
        expect(karaoke.upcomingBadge().get(2)?.kind).toBe('preparing');
        api.itemState.mockResolvedValue(ready);
        events.next({ type: 'karaoke.job_changed', itemId: 2, state: 'running', stage: 'align', progress: 0 } as never);
        await vi.waitFor(() => expect(karaoke.upcomingBadge().get(2)?.kind).toBe('ready'));
      });
    });

    it('draws the MP3+G graphics without a separation model', async () => {
      const { karaoke } = setup({ status: { ready: false }, item: state({ cdg: true }) });
      await settle(karaoke);
      expect(karaoke.cdgFile()).toBe(9);
      expect(karaoke.singKind()).toBeNull();
      expect(karaoke.needsModel()).toBe(true);
    });

    it('follows the job: progress in place, a new stage reloads, stems flash ready and the local player looks them up', async () => {
      const { karaoke, api, events, local } = setup({ item: state({ state: 'running', stage: 'separate', progress: 0 }) });
      await settle(karaoke);
      api.itemState.mockClear();
      events.next({ type: 'karaoke.job_changed', itemId: 1, state: 'running', stage: 'separate', progress: 40 } as never);
      events.next({ type: 'karaoke.job_changed', itemId: 1, state: 'running', stage: 'separate', progress: 60 } as never);
      expect(karaoke.itemState()?.progress).toBe(60);
      expect(api.itemState).toHaveBeenCalledTimes(1);
      api.itemState.mockResolvedValue(state({ state: 'running', stage: 'align', stems: ready.stems }));
      events.next({ type: 'karaoke.job_changed', itemId: 1, state: 'running', stage: 'align', progress: 0 } as never);
      await vi.waitFor(() => expect(karaoke.readyFlash()).toBe(true));
      expect(local.refreshStems).toHaveBeenCalled();
    });
  });
});
