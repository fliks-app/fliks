const LABELS: Record<string, string> = {
  qsv: 'QSV',
  vaapi: 'VAAPI',
  nvenc: 'NVENC',
  videotoolbox: 'Apple VT',
  none: 'CPU',
};

/** Display label for a hardware-acceleration code, falling back to the upper-cased code. */
export function hwLabel(hwAccel: string): string {
  return LABELS[hwAccel] ?? hwAccel.toUpperCase();
}
