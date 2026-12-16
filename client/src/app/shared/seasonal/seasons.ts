/** The server's seasonal theme ids, shortest first: when two overlap, the rarer one shows. */
export const SEASON_IDS = [
  'candlemas',
  'valentine',
  'st_patrick',
  'april_fools',
  'music_day',
  'halloween',
  'epiphany',
  'lunar_new_year',
  'eid',
  'thanksgiving',
  'new_year',
  'muertos',
  'rosh_hashanah',
  'holi',
  'nowruz',
  'christmas',
  'winter',
  'easter',
  'diwali',
  'hanukkah',
  'pride',
] as const;
export type SeasonId = (typeof SEASON_IDS)[number];

const DAY = 86_400_000;
const LUNATION = 29.530588853 * DAY;
const NEW_MOON_2000 = Date.UTC(2000, 0, 6, 18, 14);

const formats = new Map<string, Intl.DateTimeFormat | null>();

/** Month and day of `d` in another calendar; null where the engine lacks it. */
function inCalendar(calendar: string, d: Date): { month: string; day: number } | null {
  let f = formats.get(calendar);
  if (f === undefined) {
    f = new Intl.DateTimeFormat(`en-u-ca-${calendar}`, {
      month: calendar === 'hebrew' ? 'long' : 'numeric',
      day: 'numeric',
    });
    if (f.resolvedOptions().calendar !== calendar) f = null;
    formats.set(calendar, f);
  }
  if (!f) return null;
  const parts = f.formatToParts(d);
  return {
    month: parts.find((p) => p.type === 'month')!.value,
    day: +parts.find((p) => p.type === 'day')!.value,
  };
}

/** Whether `d` lies `from`..`to` days around the mean new (`phase` 0) or full (0.5) moon that falls in `window` (month, day pairs). */
function nearMoon(
  d: Date,
  phase: number,
  window: [[number, number], [number, number]],
  from: number,
  to: number,
): boolean {
  const origin = NEW_MOON_2000 + phase * LUNATION;
  const moon = origin + Math.round((d.getTime() - origin) / LUNATION) * LUNATION;
  const m = new Date(moon);
  const md = m.getMonth() * 100 + m.getDate();
  if (md < window[0][0] * 100 + window[0][1] || md > window[1][0] * 100 + window[1][1])
    return false;
  const off = (d.getTime() - moon) / DAY;
  return off >= from - 0.5 && off <= to + 0.5;
}

function westernEaster(y: number): Date {
  const a = y % 19,
    b = Math.floor(y / 100),
    c = y % 100,
    d = Math.floor(b / 4),
    e = b % 4;
  const f = Math.floor((b + 8) / 25),
    g = Math.floor((b - f + 1) / 3),
    h = (19 * a + b - d - g + 15) % 30;
  const i = Math.floor(c / 4),
    k = c % 4,
    l = (32 + 2 * e + 2 * i - h - k) % 7,
    m = Math.floor((a + 11 * h + 22 * l) / 451);
  const n = h + l - 7 * m + 114;
  return new Date(y, Math.floor(n / 31) - 1, (n % 31) + 1, 12);
}

/** Julian Easter moved to the Gregorian calendar: 13 days apart from 1900 to 2099. */
function orthodoxEaster(y: number): Date {
  const d = (19 * (y % 19) + 15) % 30,
    e = (2 * (y % 4) + 4 * (y % 7) - d + 34) % 7,
    n = d + e + 114;
  return new Date(y, Math.floor(n / 31) - 1, (n % 31) + 1 + 13, 12);
}

/** Easter Sunday and Monday. */
const aroundEaster = (d: Date, easter: Date) => {
  const off = Math.round((d.getTime() - easter.getTime()) / DAY);
  return off === 0 || off === 1;
};

const on =
  (month: number, from: number, to = from) =>
  (d: Date) =>
    d.getMonth() === month && d.getDate() >= from && d.getDate() <= to;

const ACTIVE: Record<SeasonId, (d: Date) => boolean> = {
  new_year: (d) => on(11, 31)(d) || on(0, 1)(d),
  candlemas: on(1, 2),
  valentine: on(1, 14),
  st_patrick: on(2, 17),
  // The spring equinox falls on the 20th or 21st.
  nowruz: on(2, 20, 21),
  april_fools: on(3, 1),
  music_day: on(5, 21),
  pride: on(5, 1, 30),
  halloween: on(9, 31),
  muertos: on(10, 1, 2),
  easter: (d) =>
    aroundEaster(d, westernEaster(d.getFullYear())) ||
    aroundEaster(d, orthodoxEaster(d.getFullYear())),
  // The fourth Thursday of November.
  thanksgiving: (d) =>
    d.getMonth() === 10 &&
    d.getDate() === 1 + ((11 - new Date(d.getFullYear(), 10, 1).getDay()) % 7) + 21,
  // The day after the Phalguna full moon, with the bonfire night before.
  holi: (d) =>
    nearMoon(
      d,
      0.5,
      [
        [1, 25],
        [2, 28],
      ],
      0,
      1,
    ),
  rosh_hashanah: (d) => {
    const c = inCalendar('hebrew', d);
    return c?.month === 'Tishri' && c.day <= 2;
  },
  christmas: on(11, 24, 25),
  winter: on(11, 21, 23),
  epiphany: on(0, 6),
  lunar_new_year: (d) => {
    const c = inCalendar('chinese', d);
    return c?.month === '1' && c.day === 1;
  },
  // Eid al-Fitr, then Eid al-Adha.
  eid: (d) => {
    const c = inCalendar('islamic-umalqura', d);
    return (c?.month === '10' && c.day === 1) || (c?.month === '12' && c.day === 10);
  },
  hanukkah: (d) =>
    [0, 1, 2, 3, 4, 5, 6, 7].some((k) => {
      const c = inCalendar('hebrew', new Date(d.getTime() - k * DAY));
      return c?.month === 'Kislev' && c.day === 25;
    }),
  // The new moon between mid-October and mid-November; ponytail: mean lunation, can miss the true one by a day, so a day each side.
  diwali: (d) =>
    nearMoon(
      d,
      0,
      [
        [9, 15],
        [10, 16],
      ],
      -1,
      1,
    ),
};

export function activeSeason(enabled: readonly string[], now = new Date()): SeasonId | null {
  const noon = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12);
  return SEASON_IDS.find((id) => enabled.includes(id) && ACTIVE[id](noon)) ?? null;
}

/** The running or next stretch of `id` within a year; null where the engine lacks its calendar. */
export function nextDates(id: SeasonId, now = new Date()): { start: Date; end: Date } | null {
  const day = (k: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + k, 12);
  const on = (k: number) => ACTIVE[id](day(k));
  let k = 0;
  if (on(0)) {
    while (on(k - 1)) k--;
  } else {
    while (k < 400 && !on(k)) k++;
    if (k === 400) return null;
  }
  const start = day(k);
  while (on(k + 1)) k++;
  return { start, end: day(k) };
}
