import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { ServerVersionService } from '../../core/services/server-version.service';
import { SystemComponent } from './system';

function render(tasksSupported: boolean): string {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService({
        lang: 'en',
        loader: {
          provide: TranslateLoader,
          useValue: { getTranslation: () => of({ system: { title: 'System', tab_activity: 'Activity', tab_status: 'Status' } }) },
        },
      }),
      { provide: ServerVersionService, useValue: { supports: () => tasksSupported } },
    ],
  });
  const fixture = TestBed.createComponent(SystemComponent);
  fixture.detectChanges();
  return (fixture.nativeElement as HTMLElement).textContent ?? '';
}

describe('SystemComponent', () => {
  it('renders the shell with the Activity tab when the server has tasks', () => {
    const text = render(true);
    expect(text).toContain('System');
    expect(text).toContain('Activity');
    expect(text).toContain('Status');
  });

  it('hides the Activity tab on a server without tasks', () => {
    expect(render(false)).not.toContain('Activity');
  });
});
