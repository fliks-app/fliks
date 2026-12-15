import { Injectable, inject } from '@angular/core';
import { AuthService } from '../auth.service';
import { PartyService } from '../party/party.service';
import { ServerConfigService } from '../server-config.service';

const RETRY_MS = 2000;

/** The party's karaoke relay socket (`/api/parties/:id/karaoke/ws`): the host's display holds it open so the server prepares the up-next songs. */
@Injectable({ providedIn: 'root' })
export class KaraokeRelayService {
  private readonly party = inject(PartyService);
  private readonly auth = inject(AuthService);
  private readonly config = inject(ServerConfigService);

  private ws: WebSocket | null = null;
  private wanted = false;
  private timer: ReturnType<typeof setTimeout> | null = null;

  /** Opens the display socket and keeps it open until `close`. */
  open(): void {
    if (this.wanted && this.ws) return;
    this.close();
    this.wanted = true;
    void this.dial();
  }

  close(): void {
    this.wanted = false;
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    const ws = this.ws;
    this.ws = null;
    ws?.close();
  }

  private async dial(): Promise<void> {
    const id = this.party.party()?.id;
    if (!this.wanted || id == null) return;
    const params = new URLSearchParams({ role: 'display' });
    if (this.config.isNative) {
      let ticket: string | null;
      try {
        ticket = await this.auth.mintEventTicket();
      } catch {
        if (this.wanted && !this.ws) this.timer = setTimeout(() => void this.dial(), RETRY_MS);
        return;
      }
      const token = this.auth.accessToken;
      if (ticket) params.set('ticket', ticket);
      else if (token) params.set('token', token);
      if (!this.wanted || this.ws) return;
    }
    const url = new URL(this.config.resolveUrl(`/api/parties/${id}/karaoke/ws`), location.href);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    url.search = params.toString();
    const ws = (this.ws = new WebSocket(url));
    ws.onclose = () => {
      if (this.ws !== ws) return;
      this.ws = null;
      if (this.wanted) this.timer = setTimeout(() => void this.dial(), RETRY_MS);
    };
  }
}
