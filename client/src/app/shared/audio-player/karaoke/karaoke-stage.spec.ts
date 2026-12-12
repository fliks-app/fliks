import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { StructuredLyrics } from '../../../core/services/api/lyrics.models';
import { AudioPlayerService } from '../../../core/services/audio-player/audio-player.service';
import { DeviceService } from '../../../core/services/device.service';
import { KaraokeRelayService } from '../../../core/services/karaoke/karaoke-relay.service';
import { KaraokeRequestsService } from '../../../core/services/karaoke/karaoke-requests.service';
import { KaraokeService } from '../../../core/services/karaoke/karaoke.service';
import { PartyService } from '../../../core/services/party/party.service';
import { KaraokeStageComponent } from './karaoke-stage';

function remoteOutput(mode: string, level: number) {
  return { stemMode: signal(mode), vocalLevel: signal(level), stemsAvailable: signal(true), pitch: signal(0), position: signal(0), duration: signal(0), playing: signal(false), buffering: signal(false), rate: signal(1), setStemMode: vi.fn(), setVocalLevel: vi.fn(), setPitch: vi.fn() };
}

function create(output?: ReturnType<typeof remoteOutput>, opts: { canShiftKey?: boolean; party?: object; item?: object; voice?: object; canEdit?: boolean; pending?: object[]; tv?: boolean } = {}) {
  const audio = {
    canShiftKey: signal(opts.canShiftKey ?? true),
    stemMode: signal('original'),
    vocalLevel: signal(0),
    stemsAvailable: signal(true),
    pitch: signal(0),
    position: signal(0),
    duration: signal(0),
    playing: signal(false),
    buffering: signal(false),
    rate: signal(1),
    setStemMode: vi.fn(),
    setVocalLevel: vi.fn(),
    setPitch: vi.fn(),
  };
  const karaoke = {
    canSing: true,
    singing: signal(false),
    prepPct: signal(40),
    starting: signal(false),
    micIssue: signal(null),
    difficulty: signal('medium'),
    showLane: signal(true),
    latencyMs: signal(0),
    status: signal({ pitchShift: true }),
    store: { singers: () => [], frames: () => [] },
    mediaMs: () => 0,
    results: () => [],
    finish: vi.fn(),
    stopSinging: vi.fn(),
    startSinging: vi.fn(),
    setDifficulty: vi.fn(),
    nudgeLatency: vi.fn(),
    setLatency: vi.fn(),
    itemState: signal(opts.item ?? null),
    voiceRange: signal(opts.voice ?? null),
    prepare: vi.fn(),
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({ lang: 'en', loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({ karaoke: { tonics_major: 'C Db D Eb E F F# G Ab A Bb B', tonics_minor: 'Cm C#m Dm Ebm Em Fm F#m Gm G#m Am Bbm Bm' } }) } } }),
      { provide: AudioPlayerService, useValue: audio },
      { provide: KaraokeService, useValue: karaoke },
      { provide: KaraokeRequestsService, useValue: { pending: signal(opts.pending ?? []), enabled: signal(true), canApprove: signal(true), refresh: vi.fn(), openSearch: vi.fn(), approve: vi.fn() } },
      { provide: KaraokeRelayService, useValue: { open: vi.fn(), close: vi.fn() } },
      { provide: PartyService, useValue: { active: signal(false), isHost: signal(false), programme: signal([]), item: signal(null), userName: () => '', ...opts.party } },
      { provide: DeviceService, useValue: { isTv: signal(opts.tv ?? false), isTouch: signal(false), isPhone: signal(false) } },
    ],
  });
  const f = TestBed.createComponent(KaraokeStageComponent);
  f.componentRef.setInput('doc', { id: 1, synced: true, offset: 0, line: [], cueLine: [] } as unknown as StructuredLyrics);
  if (opts.canEdit) f.componentRef.setInput('canEdit', true);
  if (output) f.componentRef.setInput('output', output);
  f.detectChanges();
  return { f, audio, karaoke, el: f.nativeElement as HTMLElement };
}

describe('KaraokeStageComponent mix bar', () => {
  beforeEach(() => localStorage.removeItem('fliks.karaoke.mix'));
  afterEach(() => {
    vi.useRealTimers();
    TestBed.resetTestingModule();
  });

  it('plays the original mix on Original and the stems on the other presets', () => {
    const { el, audio } = create();
    (el.querySelector('[data-testid="karaoke-mode-instrumental"]') as HTMLButtonElement).click();
    expect(audio.setStemMode).toHaveBeenLastCalledWith('instrumental');
    (el.querySelector('[data-testid="karaoke-mode-original"]') as HTMLButtonElement).click();
    expect(audio.setStemMode).toHaveBeenLastCalledWith('original');
  });

  it('selects Guide at the dragged level, and Guide restores the last level', () => {
    const { el, audio } = create();
    const slider = el.querySelector('[data-testid="karaoke-vocal-level"]') as HTMLInputElement;
    slider.value = '60';
    slider.dispatchEvent(new Event('input'));
    expect(audio.setStemMode).toHaveBeenLastCalledWith('guide');
    expect(audio.setVocalLevel).toHaveBeenLastCalledWith(0.6);
    (el.querySelector('[data-testid="karaoke-mode-instrumental"]') as HTMLButtonElement).click();
    (el.querySelector('[data-testid="karaoke-mode-guide"]') as HTMLButtonElement).click();
    expect(audio.setVocalLevel).toHaveBeenLastCalledWith(0.6);
  });

  it('rests the slider at the end of the preset and returns to the guide level on Guide', () => {
    const { f, el, audio } = create();
    const slider = el.querySelector('[data-testid="karaoke-vocal-level"]') as HTMLInputElement;
    const at = (mode: string) => {
      (audio.stemMode as unknown as { set(v: string): void }).set(mode);
      f.detectChanges();
      return slider.value;
    };
    slider.value = '60';
    slider.dispatchEvent(new Event('input'));
    expect(at('instrumental')).toBe('0');
    expect(at('original')).toBe('100');
    expect(at('guide')).toBe('60');
  });

  it('reads and drives the displayed output in remote view', () => {
    const { f, el, audio } = create();
    audio.setStemMode.mockClear();
    const out = { stemMode: signal('guide'), vocalLevel: signal(0.3), stemsAvailable: signal(true), pitch: signal(2), position: signal(0), duration: signal(0), playing: signal(false), buffering: signal(false), rate: signal(1), setStemMode: vi.fn(), setVocalLevel: vi.fn(), setPitch: vi.fn() };
    f.componentRef.setInput('output', out);
    f.detectChanges();
    el.querySelector<HTMLButtonElement>('[data-testid="karaoke-mode-instrumental"]')!.click();
    expect(out.setStemMode).toHaveBeenCalledWith('instrumental');
    expect(audio.setStemMode).not.toHaveBeenCalled();
    expect(el.textContent).toContain('+2');
  });

  it("shows the remote device's guide level on the slider and follows it", () => {
    const out = remoteOutput('guide', 0.3);
    const { f, el } = create(out);
    const slider = el.querySelector('[data-testid="karaoke-vocal-level"]') as HTMLInputElement;
    expect(slider.value).toBe('30');
    out.vocalLevel.set(0.7);
    f.detectChanges();
    expect(slider.value).toBe('70');
  });

  it('gathers quick taps on the key into one reopen at the target key', () => {
    vi.useFakeTimers();
    const { f, el, audio } = create();
    const up = el.querySelector<HTMLButtonElement>('[aria-label="karaoke.key_up"]')!;
    up.click();
    up.click();
    f.detectChanges();
    expect(el.querySelector('[data-testid="karaoke-key"]')!.textContent).toContain('+2');
    expect(audio.setPitch).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1000);
    expect(audio.setPitch).toHaveBeenCalledTimes(1);
    expect(audio.setPitch).toHaveBeenCalledWith(2);
  });

  it('disables the key with its reason on an output that cannot shift it', () => {
    const { el } = create(undefined, { canShiftKey: false });
    expect(el.querySelector<HTMLButtonElement>('[aria-label="karaoke.key_up"]')!.disabled).toBe(true);
    expect(el.querySelector('[data-testid="karaoke-key-hint"]')!.textContent).toContain('karaoke.key_not_here');
  });

  it('lists the next programme rows with their singers on the party display', () => {
    const row = (itemId: number, title: string, addedBy: number) => ({ mediaId: 1, itemId, title, addedBy, hidden: false });
    const { el } = create(undefined, {
      party: {
        active: signal(true),
        isHost: signal(true),
        item: signal({ mediaId: 1, itemId: 1 }),
        programme: signal([row(1, 'Now', 5), row(2, 'Next', 6), row(3, 'Later', 5)]),
        userName: (id: number) => (id === 6 ? 'Bo' : 'Ana'),
      },
    });
    const text = el.querySelector('[data-testid="karaoke-up-next"]')!.textContent!;
    expect(text).toContain('Next');
    expect(text).toContain('Bo');
    expect(text).not.toContain('Now');
  });

  it('shows the pending requests after the programme with their state, and Approve for a manager', () => {
    const request = { id: 1, state: 'approval', progress: null, title: 'Wanted', by: { userId: 2, username: 'Bo' }, approvalId: 9 };
    const { el } = create(undefined, { pending: [request, { ...request, id: 2, state: 'downloading', progress: 40, title: 'Coming' }] });
    const text = el.querySelector('[data-testid="karaoke-up-next"]')!.textContent!;
    expect(text).toContain('Wanted');
    expect(text).toContain('karaoke.request.state.approval');
    expect(text).toContain('karaoke.request.state.downloading');
    expect(el.querySelectorAll('[data-testid="karaoke-request-approve"]')).toHaveLength(1);
  });

  it('shows the invite QR on the TV display of a party, and no add button', () => {
    const { el } = create(undefined, { tv: true, party: { active: signal(true), party: signal({ inviteToken: 'tok' }), inviteLink: (t: string) => `https://x/party/${t}` } });
    expect(el.querySelector('[data-testid="karaoke-invite-qr"] img')).not.toBeNull();
    expect(el.querySelector('[data-testid="karaoke-add-song"]')).toBeNull();
  });

  it('offers the add button off the TV', () => {
    const { el } = create();
    expect(el.querySelector('[data-testid="karaoke-add-song"]')).not.toBeNull();
  });

  it('shows what a key shift lands on, its doubt and whether it fits the voice', () => {
    vi.useFakeTimers();
    const analysis = { tuningCents: 0, lowMidi: 57, highMidi: 69, key: { key: { tonic: 9, mode: 'minor' }, confidence: 0.3, alternative: { tonic: 0, mode: 'major' } } };
    const { f, el } = create(undefined, { item: { stale: [], analysis }, voice: { lo: 45, hi: 56 } });
    expect(el.querySelector('[data-testid="karaoke-key-estimate"]')!.textContent).toContain('karaoke.key_uncertain');
    expect(el.querySelector('[data-testid="karaoke-range-fit"]')!.textContent).toContain('karaoke.range_fits');
    el.querySelector<HTMLButtonElement>('[aria-label="karaoke.key_up"]')!.click();
    el.querySelector<HTMLButtonElement>('[aria-label="karaoke.key_up"]')!.click();
    f.detectChanges();
    expect(el.querySelector('[data-testid="karaoke-range-fit"]')!.textContent).toContain('karaoke.range_outside');
  });

  it('shows nothing of the analysis when the server sent none', () => {
    const { el } = create(undefined, { item: { stale: [] } });
    expect(el.querySelector('[data-testid="karaoke-analysis"]')).toBeNull();
  });

  it('nudges the lyrics offset of an editor', () => {
    const { f, el } = create(undefined, { canEdit: true });
    const emitted: number[] = [];
    f.componentInstance.offset.subscribe((v) => emitted.push(v));
    el.querySelector<HTMLButtonElement>('[data-testid="karaoke-offset-sooner"]')!.click();
    el.querySelector<HTMLButtonElement>('[data-testid="karaoke-offset-later"]')!.click();
    expect(emitted).toEqual([100, -100]);
  });
});
