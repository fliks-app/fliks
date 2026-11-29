/** `#label` of a series entry, falling back on its numeric position (a listed volume has no label). */
export function volumeBadge(e: { positionLabel: string | null; position: number | null }): string | undefined {
  const n = e.positionLabel ?? (e.position != null ? String(e.position) : null);
  return n ? '#' + n : undefined;
}
