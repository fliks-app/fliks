export type ProbeResult = 'ok' | 'outdated' | 'unreachable';

const TIMEOUT_MS = 10_000;

/** The marker is in the `index.html` of every server whose web client knows this shell. */
export function readIndex(html: string): ProbeResult {
  if (html.includes('name="fliks-vega-shell"')) return 'ok';
  return html.includes('<app-root') ? 'outdated' : 'unreachable';
}

/** Runs here because CORS keeps the address page, whose origin is `null`, from reading the answer. */
export async function probe(base: string): Promise<ProbeResult> {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), TIMEOUT_MS);
  try {
    const res = await fetch(`${base}/`, { signal: abort.signal });
    return readIndex(await res.text());
  } catch {
    return 'unreachable';
  } finally {
    clearTimeout(timer);
  }
}
