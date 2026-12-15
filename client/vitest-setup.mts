import { afterEach, vi } from 'vitest';

// isolate:false keeps evaluated modules between files, so a spec's vi.mock would leak into the next ones.
vi.resetModules();

// jsdom 31.2 drives rAF and focus fixup from one setTimeout: armed under fake timers it never fires again.
const frameKeepAlive = globalThis as { __frameKeepAlive?: boolean };
if (!frameKeepAlive.__frameKeepAlive) {
  frameKeepAlive.__frameKeepAlive = true;
  const raf = window.requestAnimationFrame.bind(window);
  const realSetTimeout = globalThis.setTimeout;
  const loop = (): void => {
    const current = globalThis.setTimeout;
    globalThis.setTimeout = realSetTimeout;
    try {
      raf(loop);
    } finally {
      globalThis.setTimeout = current;
    }
  };
  loop();
}

// jsdom ships no ResizeObserver: one inert stub, which a spec's vi.stubGlobal is restored to.
(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

// jsdom implements neither: inert stubs, which a spec's vi.stubGlobal or spy replaces.
const w = window as unknown as Record<string, unknown>;
w['scrollTo'] ??= () => {};
Element.prototype.scrollIntoView ??= () => {};

// isolate:false shares the global clock: a spec that leaves fake timers installed breaks the next files.
afterEach(() => {
  if (vi.isFakeTimers()) throw new Error('fake timers still installed after the test: restore them in afterEach or finally');
});
