import { HttpClient } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { throwError } from 'rxjs';
import { NetworkService } from '../../core/services/network.service';
import { ToastService } from '../../core/services/toast.service';
import { AnnotationsApiService } from './annotations-api.service';

describe('AnnotationsApiService', () => {
  it.each([
    ['no_network', 1],
    // The interceptor answers while the server still counts as reachable.
    ['online', 0],
  ])('says a change was not saved when %s: %i times', async (reach, times) => {
    const error = vi.fn();
    TestBed.configureTestingModule({
      providers: [
        { provide: HttpClient, useValue: { post: () => throwError(() => new Error('offline')) } },
        { provide: NetworkService, useValue: { isOnline: () => false, reach: () => reach } },
        { provide: ToastService, useValue: { error } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    await expect(TestBed.inject(AnnotationsApiService).create(7, { kind: 'highlight', locator: {} })).rejects.toThrow('offline');
    expect(error.mock.calls).toEqual(Array(times).fill(['reader.not_saved_offline']));
  });
});
