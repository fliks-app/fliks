import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { LiveTvRecordingsService } from '../../../core/services/live-tv-recordings.service';
import { LiveTvRecordingsComponent } from './recordings';

describe('LiveTvRecordingsComponent', () => {
  it('puts a series switch back when the change is refused', async () => {
    const updateRule = vi.fn(async () => false);
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        provideTranslateService(),
        {
          provide: LiveTvRecordingsService,
          useValue: {
            load: vi.fn(),
            loaded: signal(true),
            failed: signal(false),
            items: signal([]),
            rules: signal([{ id: 1, title: 'News', enabled: false, anyChannel: true, mine: true, upcoming: [] }]),
            updateRule,
          },
        },
      ],
    });
    const fixture = TestBed.createComponent(LiveTvRecordingsComponent);
    await fixture.whenStable();
    const toggle = (fixture.nativeElement as HTMLElement).querySelector<HTMLInputElement>('input.toggle')!;
    toggle.click();
    await fixture.whenStable();
    expect(updateRule).toHaveBeenCalledWith(1, { enabled: true });
    expect(toggle.checked).toBe(false);
  });
});
