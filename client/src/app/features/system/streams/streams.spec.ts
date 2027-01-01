import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { StreamsApiService } from '../../../core/services/api/streams-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';
import { SystemStreamsComponent } from './streams';

const row = (sessionId: string, userId: number | null) => ({
  sessionId, userId, username: 'x', mediaTitle: 'Dune', mediaType: 'movie', mediaId: 1, download: false, durationSeconds: 0, positionSeconds: 0,
  mode: 'directplay', audioMode: 'direct', containerReasons: [], videoReasons: [], audioReasons: [],
});

describe('SystemStreamsComponent', () => {
  it('offers a share guest Stop only', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideRouter([]),
        provideTranslateService({ lang: 'en' }),
        { provide: StreamsApiService, useValue: { live$: of([row('user', 1), row('guest', null)]) } },
        { provide: ConfirmationService, useValue: {} },
        { provide: ToastService, useValue: {} },
      ],
    });
    const fixture = TestBed.createComponent(SystemStreamsComponent);
    await fixture.whenStable();
    const cards = [...(fixture.nativeElement as HTMLElement).querySelectorAll('.card')];
    expect(cards.map((c) => [...c.querySelectorAll('button')].map((b) => b.title))).toEqual([
      ['system.stream_pause', 'system.stream_message_btn', 'system.stream_stop'],
      ['system.stream_stop'],
    ]);
  });
});
