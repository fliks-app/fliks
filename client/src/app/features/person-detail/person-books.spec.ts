import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { provideRouter } from '@angular/router';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { PersonBooksComponent } from './person-books';
import { ClockService } from '../../core/services/party/clock.service';
import { personWorksFixture } from '../../testing/books.fixtures';

describe('PersonBooksComponent', () => {
  it('lists the owned works only', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ClockService, useValue: { serverNow: () => Date.now(), sync: () => undefined } },
        provideRouter([]),
        provideTranslateService({ loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      ],
    });
    const http = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(PersonBooksComponent);
    fixture.componentRef.setInput('personId', 1);
    fixture.componentRef.setInput('role', 'author');
    fixture.detectChanges();
    http.expectOne((r) => r.url === '/api/persons/1/works' && r.params.get('role') === 'author').flush(personWorksFixture);
    await new Promise((r) => setTimeout(r));
    await fixture.whenStable();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelectorAll('app-media-card').length).toBe(2);
    http.verify();
  });

  it('drops a reply for a previous person', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ClockService, useValue: { serverNow: () => Date.now(), sync: () => undefined } },
        provideRouter([]),
        provideTranslateService({ loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } } }),
      ],
    });
    const http = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(PersonBooksComponent);
    fixture.componentRef.setInput('personId', 1);
    fixture.componentRef.setInput('role', 'author');
    fixture.detectChanges();
    const slowWorks = http.expectOne((r) => r.url === '/api/persons/1/works');
    fixture.componentRef.setInput('personId', 2);
    fixture.detectChanges();
    slowWorks.flush({ ...personWorksFixture, standalone: [] });
    await new Promise((r) => setTimeout(r));
    expect(fixture.componentInstance.works()).toBeNull();
    http.expectOne((r) => r.url === '/api/persons/2/works').flush(personWorksFixture);
    await new Promise((r) => setTimeout(r));
    expect(fixture.componentInstance.works()).not.toBeNull();
    http.verify();
  });
});
