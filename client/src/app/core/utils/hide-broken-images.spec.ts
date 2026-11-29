import { describe, expect, it } from 'vitest';
import { hideBrokenImages } from './hide-broken-images';

describe('hideBrokenImages', () => {
  it('marks an image that fails and clears the mark once a new src loads', () => {
    const doc = document.implementation.createHTMLDocument();
    hideBrokenImages(doc);
    const img = doc.createElement('img');
    doc.body.append(img);

    img.dispatchEvent(new Event('error'));
    expect(img.hasAttribute('data-broken')).toBe(true);

    img.dispatchEvent(new Event('load'));
    expect(img.hasAttribute('data-broken')).toBe(false);
  });
});
