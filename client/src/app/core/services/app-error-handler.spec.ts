import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { AppErrorHandler } from './app-error-handler';
import { NetworkService } from './network.service';
import { ToastService } from './toast.service';

describe('AppErrorHandler', () => {
  it('toasts an uncaught error once per burst', () => {
    const toast = { error: vi.fn() };
    TestBed.configureTestingModule({
      providers: [
        AppErrorHandler,
        { provide: ToastService, useValue: toast },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const h = TestBed.inject(AppErrorHandler);
    h.handleError(new TypeError('crypto.randomUUID is not a function'));
    h.handleError(new Error('again'));
    expect(toast.error).toHaveBeenCalledOnce();
    expect(toast.error).toHaveBeenCalledWith('common.unexpected_error');
  });

  it('leaves an unhandled HTTP failure to the error interceptor', () => {
    const toast = { error: vi.fn() };
    TestBed.configureTestingModule({
      providers: [
        AppErrorHandler,
        { provide: ToastService, useValue: toast },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    vi.spyOn(console, 'error').mockImplementation(() => {});
    TestBed.inject(AppErrorHandler).handleError(new HttpErrorResponse({ status: 0 }));
    expect(toast.error).not.toHaveBeenCalled();
  });

  describe('when the code of a page fails to download', () => {
    const chrome = new TypeError('Failed to fetch dynamically imported module: http://host/chunk-A.js');
    const deferred = Object.assign(new Error('NG0750'), { code: -750 });

    function toasts(error: unknown, state: (network: NetworkService) => void): number {
      const toast = { error: vi.fn() };
      TestBed.configureTestingModule({
        providers: [
          AppErrorHandler,
          { provide: ToastService, useValue: toast },
          { provide: TranslateService, useValue: { instant: (k: string) => k } },
        ],
      });
      vi.spyOn(console, 'error').mockImplementation(() => {});
      const network = TestBed.inject(NetworkService);
      network.linkUp.set(true);
      network.server.set('live');
      state(network);
      TestBed.inject(AppErrorHandler).handleError(error);
      return toast.error.mock.calls.length;
    }

    it('leaves a cut connection to its own signal', () => {
      for (const error of [chrome, deferred]) {
        expect(toasts(error, (n) => n.server.set('silent'))).toBe(0);
        TestBed.resetTestingModule();
        expect(toasts(error, (n) => n.linkUp.set(false))).toBe(0);
        TestBed.resetTestingModule();
      }
    });

    it('still says so while the server answers', () => {
      expect(toasts(chrome, () => {})).toBe(1);
    });

    it('still reports any other error while offline', () => {
      expect(toasts(new Error('boom'), (n) => n.server.set('silent'))).toBe(1);
    });
  });
});
