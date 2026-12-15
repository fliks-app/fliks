import type { FieldSources } from './metadata-edit.models';
import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpParams } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { abortable } from '../../utils/abortable';
import { Media } from './media.service';
import type { MediaType } from '../../enums/media-type.enum';
import type { BookSearchResult } from './books.models';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

export interface Person {
  id: number;
  fieldSources?: FieldSources;
  tmdbId: number | null;
  name: string;
  avatarUrl: string | null;
  biography: string | null;
  sortName?: string | null;
  birthday: string | null;
  deathday: string | null;
  placeOfBirth: string | null;
  knownForDepartment: string | null;
  departments: string[];
  metadataRefreshedAt: string | null;
  /** Only the detail route answers them. */
  externalIds?: { provider: string; value: string }[];
}

export interface PersonDetail {
  person: Person;
  cast: PersonMediaCredit[];
  crew: PersonMediaCredit[];
}

export interface PersonMediaCredit {
  id: number;
  character?: string;
  order?: number;
  job?: string;
  department?: string;
  media: Media;
}

export interface PersonProviderCreditItem {
  externalId: string | number;
  title: string;
  mediaType: MediaType;
  character?: string;
  job?: string;
  department?: string;
  posterUrl: string | null;
  fanartUrl?: string | null;
  releaseDate: string | null;
  rating: number;
  /** Id of the library media holding this work, null when it is not owned. */
  mediaId: number | null;
}

// GET /api/metadata/{provider}/person/{externalId}
export interface PersonPage {
  person: {
    provider: string;
    externalId: string;
    name: string;
    avatarUrl: string | null;
    biography: string | null;
    birthday: string | null;
    deathday: string | null;
    placeOfBirth: string | null;
    knownForDepartment: string | null;
    personId: number | null;
  };
  cast: PersonProviderCreditItem[];
  crew: PersonProviderCreditItem[];
  works: BookSearchResult[];
}

export interface PersonsFilter {
  page?: number;
  limit?: number;
  letter?: string;
  department?: string;
}

@Injectable({ providedIn: 'root' })
export class PersonsApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  /** The server pages a search 50 at a time by default; `letter` and `department` filter before the page is cut. */
  search(q: string, signal?: AbortSignal, filter: PersonsFilter = {}) {
    let params = new HttpParams().set('q', q);
    for (const [k, v] of Object.entries(filter)) if (v !== undefined) params = params.set(k, String(v));
    return abortable(this.http.get<Person[]>('/api/persons/search', { params }), signal);
  }

  getOne(id: number) {
    return firstValueFrom(
      this.http.get<PersonDetail>(`/api/persons/${id}`),
    );
  }

  /** A provider's person page; `name` is required by openlibrary. Nothing is written to the library. */
  async personPage(provider: string, externalId: string, name?: string | null): Promise<PersonPage> {
    if (!(await this.serverVersion.supportsWhenKnown(SERVER_SINCE.catalogPages))) throw new Error('catalog pages unsupported');
    const params = name ? new HttpParams().set('name', name) : undefined;
    return firstValueFrom(this.http.get<PersonPage>(`/api/metadata/${encodeURIComponent(provider)}/person/${encodeURIComponent(externalId)}`, { params }));
  }
}
