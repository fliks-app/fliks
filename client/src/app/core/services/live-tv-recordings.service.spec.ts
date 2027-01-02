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

  const listRecordings = vi.fn(async () => ({ items: [] }));
  const record = vi.fn();
  const createRecordingRule = vi.fn();
  const toast = { warning: vi.fn(), success: vi.fn() };

  function setup() {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        {
          provide: LiveTvApiService,
          useValue: {
            deleteRecordingRule,
            listRecordings,
            record,
            createRecordingRule,
            deleteRecording: async () => {},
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
        { provide: ToastService, useValue: toast },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    return TestBed.inject(LiveTvRecordingsService);
  }

  it('confirms only a removal that deletes something', async () => {
    const service = setup();
    confirm.mockClear();
    await service.remove({ id: 1, title: 'a', state: 'done' } as Recording);
    expect(confirm).not.toHaveBeenCalled();
    await service.remove({ id: 2, title: 'b', state: 'failed' } as Recording);
    expect(confirm).toHaveBeenCalledOnce();
  });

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

  it.each([
    ['nothing planned', undefined, 'record', false],
    ["another user's", { state: 'scheduled', mine: false }, 'record', false],
    ['scheduled', { state: 'scheduled', mine: true }, 'cancel', false],
    ['recording', { state: 'recording', mine: true }, 'cancel', false],
    ['done', { state: 'done', mine: true }, 'recorded', true],
  ])('gives the record button its state: %s', (_, recording, state, disabled) => {
    const service = setup();
    const at = '2026-01-01T10:00:00Z';
    service.items.set(recording ? ([{ channelId: 1, startsAt: at, ...recording }] as Recording[]) : []);
    expect(service.buttonFor({ id: 1 } as LiveChannel, at)).toMatchObject({ label: `liveTv.recordings.${state}`, disabled });
  });

  it('tells a failed read from an empty list', async () => {
    const service = setup();
    listRecordings.mockRejectedValueOnce(new Error('down'));
    await service.load();
    expect(service.failed()).toBe(true);
    await service.load();
    expect(service.failed()).toBe(false);
  });

  it.each([
    ['conflict', 1],
    ['ok', 0],
  ])('warns about a recording without a free tuner: %s', async (status, times) => {
    const service = setup();
    toast.warning.mockClear();
    record.mockResolvedValueOnce({ id: 1, plan: { status, with: [] } });
    await service.record(1, '2026-01-01T10:00:00Z');
    expect(toast.warning).toHaveBeenCalledTimes(times);
  });

  it('warns when the new recording takes the tuner of a later one', async () => {
    const service = setup();
    toast.warning.mockClear();
    record.mockResolvedValueOnce({ id: 1, plan: { status: 'ok', with: [] } });
    listRecordings.mockResolvedValueOnce({ items: [{ id: 2, plan: { status: 'conflict', with: [{ id: 1 }] } }] } as never);
    await service.record(1, '2026-01-01T10:00:00Z');
    expect(toast.warning).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['conflict', 1],
    ['ok', 0],
  ])('warns once for a series, in place of the success: %s', async (status, times) => {
    const service = setup();
    toast.warning.mockClear();
    toast.success.mockClear();
    createRecordingRule.mockResolvedValueOnce({
      upcoming: [1, 2].map((id) => ({ id, plan: { status, with: [] } })),
    });
    await service.recordSeries(1, '2026-01-01T10:00:00Z');
    expect(toast.warning).toHaveBeenCalledTimes(times);
    expect(toast.success).toHaveBeenCalledTimes(1 - times);
  });

  it('asks before deleting a rule that is recording', async () => {
    const service = setup();
    service.rules.set([{ id: 7, title: 'News', upcoming: [{ state: 'recording' }] }] as RecordingRule[]);
    await service.deleteRule(7);
    expect(confirm).toHaveBeenCalled();
    expect(deleteRecordingRule).not.toHaveBeenCalled();
  });
});
