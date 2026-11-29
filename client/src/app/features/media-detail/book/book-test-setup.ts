import { provideZonelessChangeDetection, type EnvironmentProviders, type Provider } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { signal } from '@angular/core';
import { ReleaseGrabController } from '../release-grab-controller';
import { MEDIA_DETAIL_HOST } from '../media-detail-host';
import type { RequestFlowController } from '../request-flow-controller';
import { SseService } from '../../../core/services/sse.service';
import { sseStub } from '../../../testing/sse.stub';
import { fakeHost } from '../video-work-test-setup';

const requestFlow = { titleState: signal(null), canRequest: () => false, canManage: () => false, canApprove: () => false } as unknown as RequestFlowController;

/** Providers shared by the book work page specs: missing keys render as themselves. */
export function bookSpecProviders(...extra: Provider[]): (Provider | EnvironmentProviders)[] {
  return [
    provideZonelessChangeDetection(),
    provideRouter([]),
    provideHttpClient(),
    provideHttpClientTesting(),
    provideTranslateService({
      lang: 'en',
      loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
    }),
    { provide: SseService, useValue: sseStub() },
    { provide: ReleaseGrabController, useValue: { grabBusy: () => null } },
    { provide: MEDIA_DETAIL_HOST, useValue: fakeHost({ requestFlow }) },
    ...extra,
  ];
}
