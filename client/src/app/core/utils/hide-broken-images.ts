/** A failed image paints the browser's broken icon or its alt text; `load` clears the mark when a new src works. */
export function hideBrokenImages(root: Document = document): void {
  const mark = (broken: boolean) => (e: Event) => {
    if (e.target instanceof HTMLImageElement) e.target.toggleAttribute('data-broken', broken);
  };
  // Media events don't bubble, so only the capture phase sees them at the root.
  root.addEventListener('error', mark(true), true);
  root.addEventListener('load', mark(false), true);
}
