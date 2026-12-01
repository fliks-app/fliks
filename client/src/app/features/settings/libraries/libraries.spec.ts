import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { LibrariesSettingsComponent } from './libraries';
import { LibrariesApiService, Library } from '../../../core/services/api/libraries-api.service';
import { MyLibrariesService } from '../../../core/services/my-libraries.service';

const lib = (id: number, name: string, path: string, free = 1, size = 10): Library =>
  ({
    id,
    name,
    mediaTypes: [],
    userIds: [],
    folders: [{ id, path, position: 0, disk: { freeSpace: free, totalSpace: 100, accessible: true }, mediaCount: 2, size }],
  }) as unknown as Library;

function setup(updateFails = false) {
  let server = [lib(1, 'Films', '/m/movies'), lib(2, 'Kids', '/m/kids'), lib(3, 'Books', '/b/ebooks', 50)];
  const calls: string[] = [];
  const api = {
    list: () => Promise.resolve(server),
    update: (id: number, body: { position: number }) => {
      calls.push(`update ${id} ${JSON.stringify(body)}`);
      if (updateFails) return Promise.reject(new Error('x'));
      const moved = server.find((l) => l.id === id)!;
      server = server.filter((l) => l !== moved);
      server.splice(body.position, 0, moved);
      return Promise.resolve(moved);
    },
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: LibrariesApiService, useValue: api },
      { provide: MyLibrariesService, useValue: { refresh: () => { calls.push('refresh'); return Promise.resolve(); } } },
    ],
  });
  const cmp = TestBed.createComponent(LibrariesSettingsComponent).componentInstance;
  return { cmp, calls };
}

describe('LibrariesSettingsComponent', () => {
  it('moves a library, then refreshes the sidebar', async () => {
    const { cmp, calls } = setup();
    await cmp.reload();
    await cmp.reorder(2, 0);
    expect(calls).toEqual(['update 3 {"position":0}', 'refresh']);
    expect(cmp.libraries().map((l) => l.id)).toEqual([3, 1, 2]);
  });

  it('restores the server order when a move fails', async () => {
    const { cmp, calls } = setup(true);
    await cmp.reload();
    await cmp.reorder(0, 2);
    expect(calls).toEqual(['update 1 {"position":2}']);
    expect(cmp.libraries().map((l) => l.id)).toEqual([1, 2, 3]);
  });

  it('filters by name or path and lists each volume once', async () => {
    const { cmp } = setup();
    await cmp.reload();
    cmp.query.set('ebook');
    expect(cmp.shown().map((l) => l.id)).toEqual([3]);
    expect(cmp.volumes()).toEqual([{ free: 1, total: 100 }, { free: 50, total: 100 }]);
    expect(cmp.size(cmp.libraries()[0])).toBe(10);
  });
});
