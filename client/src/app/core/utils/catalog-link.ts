export interface CatalogLink {
  commands: string[];
  queryParams?: { name: string };
}

interface ExternalId {
  provider: string;
  value: string;
}

/** The MusicBrainz id among an artist's external ids. */
export function musicbrainzId(externalIds: readonly ExternalId[] | null | undefined): string | null {
  return externalIds?.find((e) => e.provider === 'musicbrainz')?.value ?? null;
}

/** Catalog page of a library artist, person or author, from its external ids. */
export function catalogLink(
  kind: 'artist' | 'person' | 'author',
  externalIds: readonly ExternalId[] | null | undefined,
  name?: string,
): CatalogLink | null {
  const find = (...providers: string[]) =>
    providers.map((p) => externalIds?.find((e) => e.provider === p)).find((e) => !!e);
  if (kind === 'artist') {
    const mbid = musicbrainzId(externalIds);
    return mbid ? { commands: ['/discover/artist', 'musicbrainz', mbid] } : null;
  }
  if (kind === 'person') {
    const id = find('tmdb', 'tvdb');
    return id ? { commands: ['/discover/person', id.provider, id.value] } : null;
  }
  const id = find('openlibrary');
  return id && name ? { commands: ['/discover/person', id.provider, id.value], queryParams: { name } } : null;
}
