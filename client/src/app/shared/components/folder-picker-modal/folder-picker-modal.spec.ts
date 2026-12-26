import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { afterEach, expect, it, vi } from 'vitest';
import { FolderPickerService } from '../../../core/services/folder-picker.service';
import { FolderPickerModalComponent } from './folder-picker-modal';

afterEach(() => TestBed.resetTestingModule());

it('opens at the asked folder when it is created after the request', async () => {
  TestBed.configureTestingModule({
    providers: [provideHttpClient(), provideHttpClientTesting(), provideTranslateService()],
  });
  HTMLDialogElement.prototype.showModal ??= () => {};
  const showModal = vi.spyOn(HTMLDialogElement.prototype, 'showModal').mockImplementation(() => {});
  void TestBed.inject(FolderPickerService).open('/media');

  await TestBed.createComponent(FolderPickerModalComponent).whenStable();

  expect(showModal).toHaveBeenCalled();
  const requests = TestBed.inject(HttpTestingController).match((r) => r.urlWithParams.includes('media'));
  expect(requests).toHaveLength(1);
});
