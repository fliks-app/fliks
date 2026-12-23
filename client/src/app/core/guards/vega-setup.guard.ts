import { CanActivateFn } from '@angular/router';
import { vegaShell } from '../utils/vega-shell';

/** The Vega app keeps the server address itself: it opens its own page in place of `/setup`. */
export const vegaSetupGuard: CanActivateFn = () => {
  const shell = vegaShell();
  shell?.postMessage('change-server');
  return !shell;
};
