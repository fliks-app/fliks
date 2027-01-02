import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { AuthService } from '../../../core/services/auth.service';
import { LiveTvRecordingsService } from '../../../core/services/live-tv-recordings.service';
import { TvService } from '../../../core/services/tv.service';
import { ProgrammeSheetComponent, type ProgrammeSelection } from './programme-sheet';

const selection = {
  channel: { id: 1, name: 'One' },
  program: { title: 'News', startsAt: '2999-01-01T10:00:00Z', endsAt: '2999-01-01T11:00:00Z' },
} as ProgrammeSelection;

HTMLDialogElement.prototype.showModal ??= () => undefined;
HTMLDialogElement.prototype.close ??= () => undefined;

async function open(opts: { tv?: boolean; recording?: object; library?: string } = {}) {
  const recording = opts.recording as { state: string } | undefined;
  TestBed.configureTestingModule({
    providers: [
      provideRouter([]),
      provideTranslateService(),
      { provide: AuthService, useValue: { user: signal({ isAdmin: true }) } },
      { provide: TvService, useValue: { isTv: () => !!opts.tv } },
      {
        provide: LiveTvRecordingsService,
        useValue: {
          supported: () => true,
          newFlag: () => false,
          recordingFor: () => recording,
          ruleFor: () => undefined,
          buttonFor: () => ({ active: recording, recorded: false, disabled: false, label: '' }),
          libraryState: () => opts.library ?? 'ok',
          setPadding: vi.fn(async () => true),
        },
      },
    ],
  });
  const fixture = TestBed.createComponent(ProgrammeSheetComponent);
  fixture.componentRef.setInput('selection', selection);
  await fixture.whenStable();
  const el = fixture.nativeElement as HTMLElement;
  const button = (text: string) => [...el.querySelectorAll('button')].find((b) => b.textContent?.trim() === text);
  return { fixture, el, button };
}

describe('ProgrammeSheetComponent', () => {
  it('links to the library setting, except on a TV', async () => {
    expect((await open({ library: 'unset' })).el.textContent).toContain('liveTv.recordings.set_library');
    TestBed.resetTestingModule();
    expect((await open({ library: 'unset', tv: true })).el.textContent).not.toContain('liveTv.recordings.set_library');
  });

  it('offers no options when no button would read them', async () => {
    const { button } = await open({ recording: { state: 'recording', mine: true, ruleId: 4 } });
    expect(button('liveTv.recordings.options')).toBeUndefined();
  });

  it('warns when the recording has no free tuner', async () => {
    const plan = { status: 'conflict', with: [] };
    const { el } = await open({ recording: { state: 'scheduled', mine: true, can: { edit: false }, plan } });
    expect(el.textContent).toContain('liveTv.recordings.conflict');
  });

  it('closes the options once the padding is saved', async () => {
    const { fixture, button } = await open({ recording: { id: 9, state: 'scheduled', mine: true, can: { edit: true } } });
    button('liveTv.recordings.options')!.click();
    await fixture.whenStable();
    button('common.save')!.click();
    await fixture.whenStable();
    expect(button('common.save')).toBeUndefined();
  });
});
