import { expect, it } from 'vitest';
import { icons } from './icons';
import { shellIcons } from './shell-icons';

it('draws the same icons as the shared map', () => {
  const { Check, CircleAlert, Info, TriangleAlert, X } = icons;
  expect(shellIcons).toEqual({ Check, CircleAlert, Info, TriangleAlert, X });
});
