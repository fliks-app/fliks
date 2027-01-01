import { TestBed } from '@angular/core/testing';
import { NavbarService } from '../../core/services/navbar.service';
import { NO_RAIL, PlayerBarComponent } from './player-bar';

describe('PlayerBarComponent', () => {
  it.each([false, true])('floats where the shell has no rail: %s', (noRail) => {
    TestBed.configureTestingModule({
      providers: [
        { provide: NavbarService, useValue: { railDocked: () => true, dockedBars: { update: () => {} } } },
        ...(noRail ? [{ provide: NO_RAIL, useValue: true }] : []),
      ],
    });
    const bar = TestBed.createComponent(PlayerBarComponent);
    bar.detectChanges();
    expect(bar.nativeElement.querySelector('.player-bar') !== null).toBe(noRail);
  });
});
