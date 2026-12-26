import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { ToastService } from '../../../../core/services/toast.service';
import { ReaderSession } from '../../reader-session';
import { EpubBook } from './epub-book';
import { EpubNotes } from './epub-notes';
import { EpubSearch } from './epub-search';
import { EpubSelectionComponent } from './epub-selection';

describe('EpubSelectionComponent', () => {
  it('keeps the toolbar and its draft until the highlight is saved', async () => {
    const highlight = vi.fn(async () => false);
    TestBed.configureTestingModule({
      providers: [
        { provide: EpubBook, useValue: {} },
        { provide: EpubNotes, useValue: { highlight } },
        { provide: EpubSearch, useValue: {} },
        { provide: ReaderSession, useValue: {} },
        { provide: ToastService, useValue: {} },
        { provide: TranslateService, useValue: {} },
      ],
    });
    const toolbar = TestBed.runInInjectionContext(() => new EpubSelectionComponent()) as unknown as {
      selection: { set(s: unknown): void };
      active: boolean;
      writing: { set(v: boolean): void; (): boolean };
      highlight(c: string, note: string): Promise<void>;
    };
    toolbar.selection.set({ locator: {}, text: 't', frame: null });
    toolbar.writing.set(true);
    await toolbar.highlight('yellow', 'a long note');
    expect([toolbar.active, toolbar.writing()]).toEqual([true, true]);
    highlight.mockResolvedValue(true);
    await toolbar.highlight('yellow', 'a long note');
    expect(toolbar.active).toBe(false);
  });
});
