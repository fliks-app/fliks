import { TestBed } from '@angular/core/testing';
import { signal } from '@angular/core';
import { Subject } from 'rxjs';
import { LyricsApiService } from './api/lyrics-api.service';
import { AudioPlayerService } from './audio-player/audio-player.service';
import { CastLyricsRelayService } from './cast-lyrics-relay.service';
import { CastService } from './cast.service';
import { KaraokeRequestsService } from './karaoke/karaoke-requests.service';
import { KaraokeService } from './karaoke/karaoke.service';

const main = (id: number, cued: boolean) => ({
  id, kind: 'main', lang: 'und', synced: true, offset: 0, source: 'sidecar',
  line: [{ start: 0, value: 'plain' }],
  ...(cued ? { cueLine: [{ index: 0, start: 0, end: 1, value: 'cued', cue: [] }] } : {}),
});

describe('CastLyricsRelayService', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('sends the word-synced document with the stage flag while the karaoke view is open, whatever the stem mode', async () => {
    const stage = signal(true);
    const sent: Array<{ kind: string; data?: string }> = [];
    TestBed.configureTestingModule({
      providers: [
        { provide: LyricsApiService, useValue: { get: async () => ({ structuredLyrics: [main(1, false), main(2, true)] }) } },
        { provide: AudioPlayerService, useValue: { musicMode: signal(true), track: signal({ itemId: 7 }), stemMode: signal('original') } },
        { provide: CastService, useValue: { isConnected: signal(true), sendFliks: (m: never) => sent.push(m) } },
        { provide: KaraokeRequestsService, useValue: { upNext: signal([]) } },
        { provide: KaraokeService, useValue: { stage, prepared: new Subject<number>() } },
      ],
    });
    TestBed.inject(CastLyricsRelayService);
    TestBed.tick();
    await vi.waitFor(() => expect(sent.some((m) => m.kind === 'lyrics')).toBe(true));
    const first = sent.find((m) => m.kind === 'lyrics')!;
    expect(JSON.parse(first.data!)).toMatchObject({ stage: true, rows: [{ text: 'cued' }] });
  });

  it('sends the lyrics again once a preparation of the playing track ends', async () => {
    const prepared = new Subject<number>();
    const get = vi.fn(async () => ({ structuredLyrics: [main(1, false)] }));
    const sent: Array<{ kind: string }> = [];
    TestBed.configureTestingModule({
      providers: [
        { provide: LyricsApiService, useValue: { get } },
        { provide: AudioPlayerService, useValue: { musicMode: signal(true), track: signal({ itemId: 7 }) } },
        { provide: CastService, useValue: { isConnected: signal(true), sendFliks: (m: never) => sent.push(m) } },
        { provide: KaraokeRequestsService, useValue: { upNext: signal([]) } },
        { provide: KaraokeService, useValue: { stage: signal(false), prepared } },
      ],
    });
    TestBed.inject(CastLyricsRelayService);
    TestBed.tick();
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(1));
    prepared.next(3);
    prepared.next(7);
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(2));
  });

  it('sends the lyrics again on resend', async () => {
    const get = vi.fn(async () => ({ structuredLyrics: [main(1, false)] }));
    TestBed.configureTestingModule({
      providers: [
        { provide: LyricsApiService, useValue: { get } },
        { provide: AudioPlayerService, useValue: { musicMode: signal(true), track: signal({ itemId: 7 }) } },
        { provide: CastService, useValue: { isConnected: signal(true), sendFliks: () => undefined } },
        { provide: KaraokeRequestsService, useValue: { upNext: signal([]) } },
        { provide: KaraokeService, useValue: { stage: signal(false), prepared: new Subject<number>() } },
      ],
    });
    const relay = TestBed.inject(CastLyricsRelayService);
    TestBed.tick();
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(1));
    relay.resend();
    await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(2));
  });

  it('sends the up next rows with the request state, and an empty list to clear', async () => {
    const upNext = signal<unknown[]>([{ title: 'A', singer: 'Bo', request: { state: 'downloading', progress: 40 } }, { title: 'B', singer: '' }]);
    const stage = signal(true);
    const sent: Array<{ kind: string; rows?: unknown[] }> = [];
    TestBed.configureTestingModule({
      providers: [
        { provide: LyricsApiService, useValue: { get: async () => ({ structuredLyrics: [] }) } },
        { provide: AudioPlayerService, useValue: { musicMode: signal(true), track: signal({ itemId: 7 }) } },
        { provide: CastService, useValue: { isConnected: signal(true), sendFliks: (m: never) => sent.push(m) } },
        { provide: KaraokeRequestsService, useValue: { upNext } },
        { provide: KaraokeService, useValue: { stage, prepared: new Subject<number>() } },
      ],
    });
    TestBed.inject(CastLyricsRelayService);
    TestBed.tick();
    expect(sent.find((m) => m.kind === 'up_next')?.rows).toEqual([
      { title: 'A', singer: 'Bo', state: 'downloading', progress: 40 },
      { title: 'B', singer: '' },
    ]);
    stage.set(false);
    TestBed.tick();
    expect(sent.filter((m) => m.kind === 'up_next').at(-1)?.rows).toEqual([]);
  });

  it('sends no up next rows while the karaoke stage is down', async () => {
    const upNext = signal<unknown[]>([{ title: 'A', singer: 'Bo', request: { state: 'downloading', progress: 40 } }, { title: 'B', singer: '' }]);
    const sent: Array<{ kind: string; rows?: unknown[] }> = [];
    TestBed.configureTestingModule({
      providers: [
        { provide: LyricsApiService, useValue: { get: async () => ({ structuredLyrics: [] }) } },
        { provide: AudioPlayerService, useValue: { musicMode: signal(true), track: signal({ itemId: 7 }) } },
        { provide: CastService, useValue: { isConnected: signal(true), sendFliks: (m: never) => sent.push(m) } },
        { provide: KaraokeRequestsService, useValue: { upNext } },
        { provide: KaraokeService, useValue: { stage: signal(false), prepared: new Subject<number>() } },
      ],
    });
    TestBed.inject(CastLyricsRelayService);
    TestBed.tick();
    expect(sent.find((m) => m.kind === 'up_next')?.rows).toEqual([]);
  });
});
