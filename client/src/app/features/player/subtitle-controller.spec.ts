import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { AuthService } from '../../core/services/auth.service';
import { BrowserDeviceProfileService } from '../../core/services/browser-device-profile.service';
import { PlaybackSession } from '../../core/services/playback/playback-session';
import type { SubtitleOption } from '../../core/services/track-manager.service';
import { TrackManagerService } from '../../core/services/track-manager.service';
import { ToastService } from '../../core/services/toast.service';
import { ControlsVisibilityService } from './controls/controls-visibility';
import { SubtitleController } from './subtitle-controller';

const sub = (id: string, language: string, forced = false): SubtitleOption =>
  ({ id, label: id, url: `/s/${id}`, language, forced }) as SubtitleOption;

function controller(traits: object = {}, mode = 'direct'): SubtitleController {
  TestBed.configureTestingModule({
    providers: [
      SubtitleController,
      { provide: BrowserDeviceProfileService, useValue: { engineTraits: () => traits } },
      ...[PlaybackSession, AuthService, TrackManagerService, ToastService, TranslateService, ControlsVisibilityService]
        .map((provide) => ({ provide, useValue: {} })),
    ],
  });
  const ctl = TestBed.inject(SubtitleController);
  ctl.attach({ playbackMode: () => mode } as never);
  return ctl;
}

describe('SubtitleController.replaceAvailable', () => {
  it('moves a replaced active subtitle to its same-language successor', () => {
    const ctl = controller();
    ctl.availableSubtitles.set([sub('emb-2', 'en'), sub('ext-1', 'en'), sub('ext-2', 'fr')]);
    ctl.activeSubtitleId.set('ext-1');
    ctl.replaceAvailable([sub('emb-2', 'en'), sub('ext-9', 'en', true), sub('ext-7', 'en'), sub('ext-2', 'fr')]);
    expect(ctl.activeSubtitleId()).toBe('ext-7');
  });

  it("moves a downloaded pick to the server's same track", () => {
    const ctl = controller();
    const copy = (id: string, language: string, trackKey?: string) => ({ ...sub(id, language), trackKey });
    ctl.availableSubtitles.set([copy('offline-a', 'en', 'emb-4'), copy('offline-b', 'fr')]);
    ctl.activeSubtitleId.set('offline-a');
    ctl.replaceAvailable([sub('emb-3', 'en'), sub('emb-4', 'en'), sub('ext-2', 'fr')]);
    expect(ctl.activeSubtitleId()).toBe('emb-4');

    ctl.availableSubtitles.set([copy('offline-b', 'fr')]);
    ctl.activeSubtitleId.set('offline-b');
    ctl.replaceAvailable([sub('emb-3', 'en'), sub('ext-2', 'fr')]);
    expect(ctl.activeSubtitleId()).toBe('ext-2');
  });

  it('keeps a subtitle still listed and clears one with no successor', () => {
    const ctl = controller();
    ctl.availableSubtitles.set([sub('ext-1', 'en'), sub('ext-2', 'fr')]);
    ctl.activeSubtitleId.set('ext-2');
    ctl.replaceAvailable([sub('ext-2', 'fr')]);
    expect(ctl.activeSubtitleId()).toBe('ext-2');
    ctl.activeSubtitleId.set('ext-2');
    ctl.replaceAvailable([sub('ext-1', 'en')]);
    expect(ctl.activeSubtitleId()).toBeNull();
  });
});

describe('SubtitleController container subtitles', () => {
  async function load(id: string, traits: object, mode: string, styled = false) {
    const addTextTrack = vi.fn().mockResolvedValue({ language: 'en', forced: false, index: 0, source: null });
    const selectTextTrack = vi.fn();
    const engine = { addTextTrack, selectTextTrack, setTextVisibility: vi.fn() };
    const ctl = controller(traits, mode);
    ctl.attach({ playbackMode: () => mode, engine: () => engine } as never);
    await (ctl as never as { showSoftSubtitle(s: SubtitleOption, r: number): Promise<boolean> }).showSoftSubtitle(
      { ...sub(id, 'en'), styled } as SubtitleOption,
      ctl.subtitleRequest,
    );
    return { addTextTrack, selectTextTrack };
  }
  const desktop = { readsContainerSubtitles: true };

  it.each([false, true])('desktop direct play selects the container track (styled=%s)', async (styled) => {
    const { addTextTrack, selectTextTrack } = await load('emb-3', desktop, 'direct', styled);
    expect(addTextTrack.mock.calls[0][0]).toBe('');
    expect(selectTextTrack.mock.calls[0][0].embIndex).toBe(3);
  });

  it('desktop remux keeps the sidecar', async () => {
    const { addTextTrack } = await load('emb-3', desktop, 'remux');
    expect(addTextTrack.mock.calls[0][0]).toBe('/s/emb-3');
  });

  it('desktop external subtitle keeps the sidecar', async () => {
    const { addTextTrack } = await load('ext-3', desktop, 'direct');
    expect(addTextTrack.mock.calls[0][0]).toBe('/s/ext-3');
  });

  it('other engines keep the sidecar in direct play', async () => {
    const { addTextTrack } = await load('emb-3', {}, 'direct', true);
    expect(addTextTrack.mock.calls[0][0]).toBe('/s/emb-3');
  });
});
