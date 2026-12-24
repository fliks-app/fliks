import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { LiveChannel, LiveTvApiService, Recording, RecordingRule } from './api/livetv-api.service';
import { LiveTvAvailabilityService } from './live-tv-availability.service';
import { AuthService } from './auth.service';
import { LiveTvRecordingsService } from './live-tv-recordings.service';
import { ConfirmationService } from './confirmation.service';
import { ServerVersionService } from './server-version.service';
import { SseService } from './sse.service';
import { ToastService } from './toast.service';
import { of } from 'rxjs';

describe('LiveTvRecordingsService', () => {
  const confirm = vi.fn().mockResolvedValue(false);
  const deleteRecordingRule = vi.fn().mockResolvedValue(undefined);

  function setup() {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        {
          provide: LiveTvApiService,
          useValue: {
            deleteRecordingRule,
            listRecordings: async () => ({ items: [] }),
            listRecordingRules: async () => ({ items: [] }),
          },
        },
        { provide: ConfirmationService, useValue: { confirm } },
        { provide: AuthService, useValue: { user: signal(null) } },
        {
          provide: LiveTvAvailabilityService,
          useValue: { recording: signal({ series: 'ok', movie: 'unset', restricted: 'no_access' }) },
        },
        { provide: ServerVersionService, useValue: { supports: () => true } },
        { provide: SseService, useValue: { on: () => of() } },
        { provide: ToastService, useValue: {} },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    return TestBed.inject(LiveTvRecordingsService);
  }

  it('asks the restricted library for a restricted channel, else the one of the kind', () => {
    const service = setup();
    expect(service.libraryState({ restricted: true } as LiveChannel, 'series')).toBe('no_access');
    expect(service.libraryState({} as LiveChannel, 'movie')).toBe('unset');
    expect(service.libraryState({} as LiveChannel)).toBe('ok');
  });

  it('finds an airing whatever the date spelling, and leaves a failed one free', () => {
    const service = setup();
    service.items.set([
      { channelId: 1, startsAt: '2026-01-01T10:00:00.000Z', state: 'scheduled' },
      { channelId: 2, startsAt: '2026-01-01T10:00:00.000Z', state: 'failed' },
    ] as Recording[]);
    expect(service.recordingFor(1, '2026-01-01T10:00:00Z')?.state).toBe('scheduled');
    expect(service.recordingFor(2, '2026-01-01T10:00:00Z')).toBeUndefined();
  });

  it('offers no cancel for a recording that is over', () => {
    const service = setup();
    const at = '2026-01-01T10:00:00Z';
    service.items.set([
      { channelId: 1, startsAt: at, state: 'done', mine: true },
      { channelId: 2, startsAt: at, state: 'recording', mine: true },
    ] as Recording[]);
    expect(service.buttonFor(1, at)).toEqual({ recorded: true });
    expect(service.buttonFor(2, at).active?.channelId).toBe(2);
  });

  it('asks before deleting a rule that is recording', async () => {
    const service = setup();
    service.rules.set([{ id: 7, title: 'News', upcoming: [{ state: 'recording' }] }] as RecordingRule[]);
    await service.deleteRule(7);
    expect(confirm).toHaveBeenCalled();
    expect(deleteRecordingRule).not.toHaveBeenCalled();
  });
});
