/** `S01E02`, or nothing when the guide has no numbers. */
export function episodeLabel(p: { seasonNumber: number | null; episodeNumber: number | null }): string {
  if (p.seasonNumber == null || p.episodeNumber == null) return '';
  return `S${String(p.seasonNumber).padStart(2, '0')}E${String(p.episodeNumber).padStart(2, '0')}`;
}
