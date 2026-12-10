import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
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

function controller(): SubtitleController {
  TestBed.configureTestingModule({
    providers: [
      SubtitleController,
      { provide: BrowserDeviceProfileService, useValue: { engineTraits: () => ({}) } },
      ...[PlaybackSession, AuthService, TrackManagerService, ToastService, TranslateService, ControlsVisibilityService]
        .map((provide) => ({ provide, useValue: {} })),
    ],
  });
  const ctl = TestBed.inject(SubtitleController);
  ctl.attach({ playbackMode: () => 'direct' } as never);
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
