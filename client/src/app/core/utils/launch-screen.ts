import { afterNextRender, ApplicationInitStatus, inject, Injector } from '@angular/core';
import { NavigationEnd, Router } from '@angular/router';
import { Capacitor } from '@capacitor/core';
import { filter, firstValueFrom } from 'rxjs';
import { LaunchScreen } from '../plugins/launch-screen.plugin';

/** Lifts the launch screen once the first page has rendered. Runs as an app initializer:
 *  a push tap can navigate during the initializers, and that first NavigationEnd must not pass unseen. */
export function hideLaunchScreenOnFirstPage(): void {
  if (!Capacitor.isNativePlatform()) return;
  const injector = inject(Injector);
  const navigated = firstValueFrom(inject(Router).events.pipe(filter((e) => e instanceof NavigationEnd)));
  // A navigation done during the initializers renders with the root component, after them.
  const firstPage = Promise.all([navigated, inject(ApplicationInitStatus).donePromise])
    .then(() => new Promise<void>((resolve) => afterNextRender(() => resolve(), { injector })))
    .then(() => new Promise((resolve) => requestAnimationFrame(resolve)));
  void firstPage.then(() => LaunchScreen.hide());
}
