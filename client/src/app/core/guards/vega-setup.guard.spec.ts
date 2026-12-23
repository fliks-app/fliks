import { afterEach, describe, expect, it, vi } from 'vitest';
import { vegaSetupGuard } from './vega-setup.guard';

const run = () => vegaSetupGuard({} as never, {} as never);

describe('vegaSetupGuard', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('hands the server choice to the Vega app', () => {
    const postMessage = vi.fn();
    vi.stubGlobal('ReactNativeWebView', { postMessage });
    expect(run()).toBe(false);
    expect(postMessage).toHaveBeenCalledWith('change-server');
  });

  it('opens the setup page anywhere else', () => {
    expect(run()).toBe(true);
  });
});
