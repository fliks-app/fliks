import type { FieldSources } from './metadata-edit.models';
import { Injectable, inject } from '@angular/core';
import { HttpClient, HttpParams } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import { abortable } from '../../utils/abortable';
import { Media } from './media.service';
import type { MediaType } from '../../enums/media-type.enum';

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
  externalId: number;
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

export interface PersonProviderCredits {
  provider: string | null;
  cast: PersonProviderCreditItem[];
  crew: PersonProviderCreditItem[];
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

  getProviderCredits(id: number) {
    return firstValueFrom(
      this.http.get<PersonProviderCredits>(
        `/api/persons/${id}/provider-credits`,
      ),
    );
  }
}
