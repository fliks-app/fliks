import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import type { AcquisitionQueueRow } from '../../../core/services/api/acquisition-api.service';
import { TransferFactsComponent } from './transfer-facts';

const row = (o: Partial<AcquisitionQueueRow> = {}): AcquisitionQueueRow => ({
  id: 1,
  state: 'active',
  sourceTitle: 'Show.S01.1080p.WEB',
  size: null,
  statusMessage: null,
  quality: '',
  source: 'Indexer',
  method: 'manual',
  infoUrl: null,
  date: '2026-12-06T10:00:00Z',
  ...o,
});

function render(r: AcquisitionQueueRow): string {
  TestBed.configureTestingModule({ imports: [TransferFactsComponent], providers: [provideTranslateService()] });
  const fixture = TestBed.createComponent(TransferFactsComponent);
  fixture.componentRef.setInput('row', r);
  fixture.detectChanges();
  return (fixture.nativeElement as HTMLElement).textContent ?? '';
}

describe('TransferFactsComponent', () => {
  it('names the release, the source and how it was grabbed', () => {
    const text = render(row());
    expect(text).toContain('Show.S01.1080p.WEB');
    expect(text).toContain('Indexer');
    expect(text).toContain('acquisition_queue.method_manual');
    expect(text).not.toContain('acquisition_queue.detail_quality');
    expect(text).not.toContain('acquisition_queue.detail_reason');
  });

  it('says why a transfer is stuck', () => {
    expect(render(row({ state: 'stalled', statusMessage: 'No seeders' }))).toContain('No seeders');
  });
});
