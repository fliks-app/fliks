import { POPCORN_SPRITES } from './popcorn-sprites';
import type { SeasonId } from './seasons';

/** One-colour shapes, filled, drawn in a -1..1 box. */
const FILLED = {
  dot: 'M-1 0a1 1 0 1 0 2 0a1 1 0 1 0-2 0',
  petal: 'M-1 0C-1-.4-.5-.55 0-.55S1-.4 1 0 .5.55 0 .55-1 .4-1 0Z',
  leaf: 'M0-1C.7-.6.7.4 0 1C-.7.4-.7-.6 0-1Z',
  sparkle: 'M0-1L.25-.25 1 0 .25.25 0 1-.25.25-1 0-.25-.25Z',
  star: 'M0-1L.22-.31.95-.31.36.12.59.81 0 .38-.59.81-.36.12-.95-.31-.22-.31Z',
  crescent: 'M.3-.95A1 1 0 1 0 .3.95A.75.75 0 1 1 .3-.95Z',
  heart: 'M0 .9C-.9.2-1-.3-.75-.65S-.1-.85 0-.35C.1-.85.5-.9.75-.65S.9.2 0 .9Z',
  confetti: 'M-.3-1H.3V1H-.3Z',
  crown: 'M-1 .6L-.85-.5-.4 0 0-.8.4 0 .85-.5 1 .6Z',
  fish: 'M-1 0C-.6-.5.2-.55.5 0C.2.55-.6.5-1 0ZM.45 0L1-.45V.45Z',
  chubbyFish: 'M-.9 0C-.9-.6.2-.75.45 0C.2.75-.9.6-.9 0ZM.4 0L.95-.5V.5Z',
  bat: 'M-.1-.2L-.1-.42 0-.3.1-.42.1-.2C.15-.3.2-.3.22-.15C.38-.45.72-.5 1-.3C.85-.18.8 0 .86.16C.7.05.56.1.5.26C.4.1.26.12.2.3C.12.15.05.14 0 .36C-.05.14-.12.15-.2.3C-.26.12-.4.1-.5.26C-.56.1-.7.05-.86.16C-.8 0-.85-.18-1-.3C-.72-.5-.38-.45-.22-.15C-.2-.3-.15-.3-.1-.2Z',
  clover:
    'M-.42-.45a.42.42 0 1 0 .84 0a.42.42 0 1 0-.84 0M-.87.1a.42.42 0 1 0 .84 0a.42.42 0 1 0-.84 0M.03.1a.42.42 0 1 0 .84 0a.42.42 0 1 0-.84 0M-.06.2h.12V1h-.12Z',
  fourLeafClover:
    'M-.4-.45a.4.4 0 1 0 .8 0a.4.4 0 1 0-.8 0M.05 0a.4.4 0 1 0 .8 0a.4.4 0 1 0-.8 0M-.4.45a.4.4 0 1 0 .8 0a.4.4 0 1 0-.8 0M-.85 0a.4.4 0 1 0 .8 0a.4.4 0 1 0-.8 0',
  splash:
    'M0-1C.3-.6.5-.9.7-.6C.6-.3 1-.2.9.1C.6.2.8.6.5.8C.3.6 0 1-.2.8C-.3.5-.7.8-.8.5C-.6.3-1 .1-.9-.2C-.6-.3-.8-.7-.5-.8C-.3-.6-.2-.9 0-1Z',
  note: 'M.1-1h.16v1.45a.42.35 0 1 1-.16-.27ZM.26-1C.5-.8.8-.7.7-.3C.6-.6.4-.65.26-.65Z',
  beamedNotes:
    'M-.9.7a.3.22 0 1 0 .6 0a.3.22 0 1 0-.6 0M.15.55a.3.22 0 1 0 .6 0a.3.22 0 1 0-.6 0M-.33-.7h.12V.7h-.12ZM.72-.9h.12V.55h-.12ZM-.33-.7L.84-.9V-.66L-.33-.46Z',
  drop: 'M0-1C.4-.4.7 0 .7.35C.7.75.4 1 0 1S-.7.75-.7.35C-.7 0-.4-.4 0-1Z',
  flame: 'M0-1C.25-.5.6-.2.6.4C.6.8.3 1 0 1S-.6.8-.6.4C-.6-.2-.25-.5 0-1Z',
  maple:
    'M0-1L.15-.55.45-.7.4-.35.85-.45.65-.1.95.05.55.2.6.45.15.35.1.65H.05V1H-.05V.65L-.1.65-.15.35-.6.45-.55.2-.95.05-.65-.1-.85-.45-.4-.35-.45-.7-.15-.55Z',
};

/** One-colour line drawings: path and stroke width. */
const STROKED = {
  hexFlake: ['M0-1V1M-.87-.5L.87.5M-.87.5L.87-.5M0-.45L.39-.22V.22L0 .45-.39.22V-.22Z', 0.13],
  heartOutline: ['M0 .8C-.8.2-.9-.3-.68-.6S-.1-.78 0-.32C.1-.78.46-.82.68-.6S.8.2 0 .8Z', 0.18],
  bubble: ['M-.75 0a.75.75 0 1 0 1.5 0a.75.75 0 1 0-1.5 0', 0.14],
  hexagram: ['M0-1L.87.5H-.87ZM0 1L-.87-.5H.87Z', 0.12],
  clef: [
    'M.05 1.15C.25 1.15.3.85.05.85M.05.85V-1.1C.35-.85.35-.5-.1-.2C-.5.1-.45.65.05.7C.45.72.5.25.15.15C-.15.1-.25.45 0 .5',
    0.14,
  ],
} as const;

/** Several colours each; `{c}` is the particle's colour, `{a}` an accent. */
const DRAWN = {
  galette:
    '<circle r=".95" fill="#c98a2e"/><circle r=".8" fill="#e8b45a"/>' +
    '<g stroke="#b5761f" stroke-width=".06" fill="none" stroke-linecap="round">' +
    [0, 60, 120, 180, 240, 300]
      .map((a) => `<path transform="rotate(${a})" d="M0 0Q.35-.3.2-.78"/>`)
      .join('') +
    '</g><ellipse cx="-.3" cy="-.35" rx=".25" ry=".12" fill="#fff" opacity=".25" transform="rotate(-30 -.3 -.35)"/>',
  gift:
    '<rect x="-.8" y="-.45" width="1.6" height="1.3" rx=".08" fill="{c}"/><rect x="-.9" y="-.68" width="1.8" height=".36" rx=".06" fill="{c}"/>' +
    '<rect x="-.9" y="-.68" width="1.8" height=".36" rx=".06" fill="#000" opacity=".15"/><path d="M-.12-.68h.24V.85h-.24Z" fill="#fff"/>' +
    '<path d="M0-.68C-.55-1.1-.8-.72-.4-.66ZM0-.68C.55-1.1.8-.72.4-.66Z" fill="#fff"/>',
  tree:
    '<path d="M0-.95L.45-.4H.25L.65.12H.4L.8.65H-.8L-.4.12H-.65L-.25-.4H-.45Z" fill="#2e7d32"/><rect x="-.12" y=".65" width=".24" height=".3" fill="#6d4c41"/>' +
    '<path d="M0-1.12L.07-.98.22-.97.1-.88.14-.73 0-.82-.14-.73-.1-.88-.22-.97-.07-.98Z" fill="#f6c445"/>' +
    '<circle cx="-.15" cy="-.3" r=".07" fill="#e53935"/><circle cx=".22" cy=".25" r=".08" fill="#f6c445"/><circle cx="-.32" cy=".48" r=".08" fill="#64b5f6"/><circle cx=".4" cy=".55" r=".07" fill="#e53935"/>',
  ornament:
    '<circle cy=".15" r=".8" fill="{c}"/><rect x="-.18" y="-.86" width=".36" height=".24" rx=".05" fill="#cfd8dc"/>' +
    '<path d="M-.78.12Q0 .4.78.12" stroke="#fff" stroke-opacity=".6" stroke-width=".09" fill="none"/>' +
    '<ellipse cx="-.32" cy="-.18" rx=".14" ry=".24" fill="#fff" opacity=".5"/>',
  flake:
    '<g fill="none" stroke="{c}" stroke-width=".16" stroke-linecap="round">' +
    [0, 60, 120]
      .map(
        (a) => `<path transform="rotate(${a})" d="M0-1V1M-.3-.85L0-.55.3-.85M-.3.85L0 .55.3.85"/>`,
      )
      .join('') +
    '</g>',
  egg:
    '<path d="M0-1C.6-1 .8-.1.8.25C.8.75.45 1 0 1S-.8.75-.8.25C-.8-.1-.6-1 0-1Z" fill="{c}"/>' +
    '<path d="M-.78 0L-.52-.18-.26 0 0-.18.26 0 .52-.18.78 0" stroke="{a}" stroke-width=".12" fill="none" stroke-linejoin="round"/>' +
    '<path d="M-.68.4H.68" stroke="{a}" stroke-width=".09"/>' +
    '<circle cx="-.28" cy="-.5" r=".1" fill="{a}"/><circle cx=".28" cy="-.5" r=".1" fill="{a}"/><circle cy=".68" r=".1" fill="{a}"/>',
  pumpkin:
    '<path d="M0-.55C.5-.75 1-.45 1 .1C1 .65.55.9 0 .8C-.55.9-1 .65-1 .1C-1-.45-.5-.75 0-.55Z" fill="#ff9800"/>' +
    '<path d="M0-.55C-.3-.2-.3.5 0 .8M0-.55C.3-.2.3.5 0 .8" stroke="#e65100" stroke-width=".08" fill="none"/>' +
    '<path d="M-.07-.55L-.02-.9H.12L.07-.55Z" fill="#6d4c41"/><path d="M.07-.8C.3-.95.5-.85.5-.7C.35-.65.2-.7.07-.8Z" fill="#7cb342"/>',
  ghost:
    '<path d="M-.7 1V-.1C-.7-.7-.4-1 0-1S.7-.7.7-.1V1L.47.75.23 1 0 .75-.23 1-.47.75Z" fill="#f5f5f5"/>' +
    '<ellipse cx="-.22" cy="-.3" rx=".12" ry=".16" fill="#263238"/><ellipse cx=".22" cy="-.3" rx=".12" ry=".16" fill="#263238"/>',
  crepe:
    '<circle r=".95" fill="#e9c27a" stroke="#b07a32" stroke-width=".06"/>' +
    '<circle cx="-.35" cy="-.2" r=".15" fill="#c8913f"/><circle cx=".3" cy="-.35" r=".11" fill="#c8913f"/><circle cx=".2" cy=".35" r=".17" fill="#c8913f"/>',
  lantern:
    '<path d="M0-1V-.8" stroke="#f6c445" stroke-width=".06"/>' +
    '<ellipse cy="-.12" rx=".72" ry=".56" fill="#d32f2f"/><ellipse cy="-.12" rx=".38" ry=".46" fill="#ff7043" opacity=".55"/>' +
    '<path d="M0-.66V.42M-.4-.6Q-.66-.12-.4.36M.4-.6Q.66-.12.4.36" stroke="#8e0000" stroke-width=".05" fill="none"/>' +
    '<rect x="-.3" y="-.82" width=".6" height=".15" rx=".04" fill="#f6c445"/><rect x="-.26" y=".38" width=".52" height=".13" rx=".04" fill="#f6c445"/>' +
    '<circle cy=".57" r=".06" fill="#f6c445"/><path d="M-.07.6L-.15 1H.15L.07.6Z" fill="#f9a825"/>',
  apple:
    '<path d="M0-.45C-.4-.75-.95-.6-.9 0C-.85.6-.4 1 0 .85C.4 1 .85.6.9 0C.95-.6.4-.75 0-.45Z" fill="#e53935"/>' +
    '<path d="M0-.45Q0-.75.2-.95" stroke="#5d4037" stroke-width=".1" fill="none"/><path d="M.1-.65C.3-.9.6-.85.65-.75C.5-.6.3-.6.1-.65Z" fill="#43a047"/>',
  acorn:
    '<path d="M-.55-.1C-.55.5-.25.95 0 1C.25.95.55.5.55-.1Z" fill="#a1887f"/><path d="M-.7-.1C-.7-.55-.35-.75 0-.75S.7-.55.7-.1Z" fill="#6d4c41"/>' +
    '<path d="M0-.75V-1" stroke="#6d4c41" stroke-width=".12"/>',
  flower:
    '<g fill="{c}"><circle cy="-.5" r=".42"/><circle cx=".48" cy="-.15" r=".42"/><circle cx=".29" cy=".4" r=".42"/><circle cx="-.29" cy=".4" r=".42"/><circle cx="-.48" cy="-.15" r=".42"/></g>' +
    '<circle r=".28" fill="#ffeb3b"/>',
  popcorn0: '<use href="#popcorn0"/>',
  popcorn1: '<use href="#popcorn1"/>',
  popcorn2: '<use href="#popcorn2"/>',
  popcorn3: '<use href="#popcorn3"/>',
  popcorn4: '<use href="#popcorn4"/>',
};

type Shape = keyof typeof FILLED | keyof typeof STROKED | keyof typeof DRAWN;

/** Shapes with an up: they only tilt a little. */
const UPRIGHT = new Set<Shape>([
  'gift',
  'tree',
  'ornament',
  'heart',
  'heartOutline',
  'crown',
  'fish',
  'chubbyFish',
  'bat',
  'note',
  'beamedNotes',
  'clef',
  'drop',
  'flame',
  'egg',
  'pumpkin',
  'ghost',
  'lantern',
  'apple',
  'acorn',
  'crescent',
  'popcorn0',
  'popcorn1',
  'popcorn2',
  'popcorn3',
  'popcorn4',
]);

/** How a layer moves; `twinkle` stays put and pulses. */
export type Motion = 'fall' | 'rise' | 'swim' | 'fly' | 'wind' | 'float' | 'twinkle';

export interface Look {
  colors: string[];
  /** Repeat a shape to make it more common. */
  shapes: Shape[];
  /** Particle radius range, in px. */
  size: [number, number];
  motion: Motion;
  /** Particle count, relative to the default. */
  density?: number;
  /** Particle opacity range; 0.45 to 0.8 by default. */
  opacity?: [number, number];
  /** SVG definitions its shapes refer to. */
  defs?: string;
  /** Particles drawn in layers of their own, to move another way. */
  with?: Look;
}

/** A holiday, or the popcorn hidden in the search. */
export type LookId = SeasonId | 'popcorn';

export const LOOKS: Record<LookId, Look> = {
  popcorn: {
    colors: [],
    shapes: ['popcorn0', 'popcorn1', 'popcorn2', 'popcorn3', 'popcorn4'],
    size: [11, 18],
    motion: 'fall',
    density: 0.8,
    opacity: [0.85, 1],
    defs: POPCORN_SPRITES.map(
      (webp, i) =>
        `<image id="popcorn${i}" x="-1" y="-1" width="2" height="2" href="data:image/webp;base64,${webp}"/>`,
    ).join(''),
  },
  winter: {
    colors: ['#ffffff'],
    shapes: ['flake', 'flake', 'hexFlake'],
    size: [5, 9],
    motion: 'fall',
  },
  christmas: {
    colors: ['#d62828', '#2a9d8f', '#1e88e5', '#f6c445'],
    shapes: ['gift', 'tree', 'ornament', 'ornament'],
    size: [7, 11],
    motion: 'fall',
    density: 0.6,
    with: { colors: ['#ffffff'], shapes: ['flake'], size: [4, 7], motion: 'fall', density: 0.9 },
  },
  new_year: {
    colors: ['#f6c445', '#ff6b9d', '#64b5f6', '#81c784', '#ba68c8'],
    shapes: ['confetti', 'confetti', 'sparkle', 'star'],
    size: [7, 11],
    motion: 'fall',
  },
  epiphany: {
    colors: ['#f6d365', '#ffe9a8'],
    shapes: ['galette', 'crown', 'sparkle', 'star'],
    size: [6, 11],
    motion: 'twinkle',
  },
  candlemas: { colors: [], shapes: ['crepe'], size: [7, 11], motion: 'fall' },
  lunar_new_year: {
    colors: ['#e53935', '#f9a825'],
    shapes: ['lantern', 'petal', 'petal'],
    size: [4, 6],
    motion: 'rise',
  },
  valentine: {
    colors: ['#ff4d6d', '#ff8fa3', '#ffffff'],
    shapes: ['heart', 'heart', 'heartOutline', 'sparkle'],
    size: [7, 11],
    motion: 'rise',
  },
  st_patrick: {
    colors: ['#43a047', '#81c784'],
    shapes: ['clover', 'clover', 'fourLeafClover'],
    size: [7, 11],
    motion: 'wind',
  },
  holi: {
    colors: ['#ff4081', '#ffeb3b', '#69f0ae', '#40c4ff', '#e040fb'],
    shapes: ['dot', 'splash', 'splash'],
    size: [6, 10],
    motion: 'wind',
  },
  nowruz: {
    colors: ['#f8bbd0', '#a5d6a7', '#ffffff'],
    shapes: ['flower', 'petal', 'leaf'],
    size: [7, 11],
    motion: 'wind',
  },
  april_fools: {
    colors: ['#4fc3f7', '#ffb74d', '#81c784'],
    shapes: ['fish', 'chubbyFish'],
    size: [9, 14],
    motion: 'swim',
    density: 0.35,
    with: {
      colors: ['#4fc3f7', '#b3e5fc'],
      shapes: ['bubble'],
      size: [6, 10],
      motion: 'rise',
      density: 1,
    },
  },
  easter: {
    colors: ['#f8bbd0', '#b3e5fc', '#fff59d', '#c5e1a5'],
    shapes: ['egg', 'egg', 'flower'],
    size: [7, 11],
    motion: 'twinkle',
  },
  eid: {
    colors: ['#f6d365', '#fff3c4'],
    shapes: ['star', 'crescent', 'sparkle'],
    size: [7, 11],
    motion: 'twinkle',
  },
  pride: {
    colors: ['#e53935', '#fb8c00', '#fdd835', '#43a047', '#1e88e5', '#8e24aa'],
    shapes: ['dot', 'heart', 'star'],
    size: [8, 12],
    motion: 'rise',
  },
  music_day: {
    colors: ['#ffffff', '#b39ddb'],
    shapes: ['note', 'beamedNotes', 'clef'],
    size: [8, 12],
    motion: 'float',
  },
  rosh_hashanah: {
    colors: ['#f6c445'],
    shapes: ['apple', 'apple', 'drop'],
    size: [7, 11],
    motion: 'fall',
  },
  halloween: {
    colors: ['#b388ff', '#ff9800'],
    shapes: ['bat', 'bat', 'pumpkin', 'ghost'],
    size: [8, 12],
    motion: 'fly',
  },
  muertos: {
    colors: ['#ff9800', '#ffb300', '#e91e63'],
    shapes: ['flower', 'petal', 'petal'],
    size: [7, 11],
    motion: 'fall',
  },
  diwali: {
    colors: ['#ffb74d', '#ffd54f', '#ff8a65'],
    shapes: ['flame', 'dot', 'sparkle'],
    size: [7, 10],
    motion: 'rise',
  },
  thanksgiving: {
    colors: ['#e65100', '#bf360c', '#f9a825', '#8d6e63'],
    shapes: ['leaf', 'maple', 'acorn'],
    size: [8, 12],
    motion: 'wind',
  },
  hanukkah: {
    colors: ['#64b5f6', '#ffffff'],
    shapes: ['sparkle', 'hexagram', 'dot'],
    size: [6, 10],
    motion: 'twinkle',
  },
};

/** Shapes drawn larger or smaller than the rest of their holiday. */
const RESIZE: Partial<Record<Shape, number>> = {
  lantern: 3.6,
  tree: 1.7,
  galette: 1.8,
  gift: 1.4,
  ornament: 1.3,
  confetti: 0.6,
  bat: 1.8,
  fish: 1.6,
  chubbyFish: 1.6,
  ghost: 1.5,
  crown: 1.5,
  acorn: 1.3,
  leaf: 1.3,
  maple: 1.3,
  splash: 1.2,
  note: 1.4,
  beamedNotes: 1.4,
  clef: 1.5,
  crescent: 1.3,
  hexagram: 1.4,
  hexFlake: 1.2,
  drop: 1.3,
  flame: 1.4,
  sparkle: 1.3,
  star: 1.2,
  clover: 1.4,
  fourLeafClover: 1.4,
  egg: 1.4,
  flower: 1.4,
  pumpkin: 1.5,
  apple: 1.3,
  heart: 1.2,
  heartOutline: 1.2,
};

/** Paint for the band and dots of an egg. */
const ACCENTS = ['#e91e63', '#1e88e5', '#43a047', '#fb8c00', '#8e24aa'];

function particle(
  shape: Shape,
  at: string,
  color: string,
  accent: string,
  opacity: string,
): string {
  if (shape in FILLED)
    return `<path transform="${at}" d="${FILLED[shape as keyof typeof FILLED]}" fill="${color}" fill-opacity="${opacity}"/>`;
  if (shape in STROKED) {
    const [d, width] = STROKED[shape as keyof typeof STROKED];
    return `<path transform="${at}" d="${d}" fill="none" stroke="${color}" stroke-opacity="${opacity}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"/>`;
  }
  const inner = DRAWN[shape as keyof typeof DRAWN]
    .replaceAll('{c}', color)
    .replaceAll('{a}', accent);
  return `<g transform="${at}" opacity="${opacity}">${inner}</g>`;
}

/** One seamless tile of particles: a translate by its own width or height loops without a seam. */
export function tile(
  look: Look,
  width: number,
  height: number,
  count: number,
  scale: number,
): string {
  const rnd = Math.random;
  const [faint, solid] = look.opacity ?? [0.45, 0.8];
  const pick = <T>(list: readonly T[]) => list[Math.floor(rnd() * list.length)];
  let body = '';
  for (let i = 0; i < count; i++) {
    const shape = pick(look.shapes);
    const r = (look.size[0] + rnd() * (look.size[1] - look.size[0])) * scale * (RESIZE[shape] ?? 1);
    const x = (r + rnd() * (width - 2 * r)).toFixed(1);
    const y = (r + rnd() * (height - 2 * r)).toFixed(1);
    const tilt = UPRIGHT.has(shape) ? 20 : 180;
    const at = `translate(${x} ${y}) rotate(${Math.round((rnd() * 2 - 1) * tilt)}) scale(${r.toFixed(1)})`;
    body += particle(
      shape,
      at,
      pick(look.colors) ?? '',
      pick(ACCENTS),
      (faint + rnd() * (solid - faint)).toFixed(2),
    );
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"><defs>${look.defs ?? ''}</defs>${body}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}
