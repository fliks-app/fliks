import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { afterEach, describe, expect, it } from 'vitest';
import { AuthService } from '../../../core/services/auth.service';
import { SetupChecklistApiService, type ChecklistItem } from '../../../core/services/api/setup-checklist-api.service';
import { TvService } from '../../../core/services/tv.service';
import { bookSpecProviders } from '../../../features/media-detail/book/book-test-setup';
import { SetupChecklistComponent } from './setup-checklist';

const item = (key: string): ChecklistItem => ({ key, severity: 'recommended', done: false, dismissed: false, route: ['/x'] });

describe('SetupChecklistComponent', () => {
  afterEach(() => TestBed.resetTestingModule());

  function render(isAdmin: boolean, items = [item('download-provider'), item('subtitle-provider')], showDismissed = false) {
    TestBed.configureTestingModule({
      providers: bookSpecProviders(
        { provide: AuthService, useValue: { user: signal({ isAdmin }) } },
        { provide: TvService, useValue: { isTv: signal(false) } },
        {
          provide: SetupChecklistApiService,
          useValue: {
            items: signal(items),
            loading: signal(false),
            refresh: async () => {},
          },
        },
      ),
    });
    const known = ['download-provider', 'subtitle-provider', 'library', 'notification', 'users'];
    TestBed.inject(TranslateService).setTranslation('en', {
      setup_checklist: { items: Object.fromEntries(known.map((k) => [k, { label: k }])) },
    });
    const fixture = TestBed.createComponent(SetupChecklistComponent);
    fixture.componentRef.setInput('showDismissed', showDismissed);
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  }

  it('hides the admin-only catalogue step from a user who is not an admin', () => {
    expect(render(false).querySelectorAll('li')).toHaveLength(1);
  });

  it('shows every step to an admin', () => {
    expect(render(true).querySelectorAll('li')).toHaveLength(2);
  });

  it('never lists done steps, and lists dismissed ones only when asked', () => {
    const items = [{ ...item('library'), done: true }, { ...item('notification'), dismissed: true }, item('users')];
    expect(render(true, items).querySelectorAll('li')).toHaveLength(1);
    TestBed.resetTestingModule();
    expect(render(true, items, true).querySelectorAll('li')).toHaveLength(2);
  });

  it('hides a step this client has no strings for', () => {
    expect(render(true, [item('subtitle-provider'), item('from-a-newer-server')]).querySelectorAll('li')).toHaveLength(1);
  });
});
