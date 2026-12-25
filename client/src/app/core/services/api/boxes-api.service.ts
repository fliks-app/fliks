import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import { SERVER_SINCE, ServerVersionService } from '../server-version.service';

export interface BoxHealth {
  update?: 'ok' | 'available' | 'returned';
  updateReason?: string;
  /** True when a weak power supply was seen. */
  power?: boolean;
  card?: 'ok' | 'worn' | 'readonly';
  diskFull?: boolean;
  remoteBattery?: number;
}

export interface Box {
  id: string;
  name: string | null;
  account: string;
  clientVersion: string;
  lastSeenAt: string;
  health: BoxHealth | null;
  reports: { createdAt: string; account: string; text: string }[];
}

@Injectable({ providedIn: 'root' })
export class BoxesApiService {
  private readonly http = inject(HttpClient);
  private readonly serverVersion = inject(ServerVersionService);

  /** Whether the server has the boxes and pairing for another account. */
  supported() {
    return this.serverVersion.supportsWhenKnown(SERVER_SINCE.boxes);
  }

  list() {
    return firstValueFrom(this.http.get<Box[]>('/api/devices/boxes'));
  }
}
