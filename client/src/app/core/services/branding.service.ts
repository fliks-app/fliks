import { HttpClient, HttpContext } from '@angular/common/http';
import { DOCUMENT } from '@angular/common';
import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../interceptors/error.interceptor';
import { ServerConfigService } from './server-config.service';
import { NetworkService } from './network.service';
import { parseStored, writeStored } from '../utils/local-flag';

export interface Branding {
  name: string | null;
  logoUrl: string | null;
  accent: string | null;
  /** Enabled seasonal theme ids. */
  seasonal: string[];
  /** The logo as a data URL, kept on this device so it shows without the server. */
  logoData?: string;
}

/** The server's accent presets; `content` is the text colour that keeps the contrast on `color`. */
export const ACCENT_PRESETS = [
  { id: 'violet', color: '#6d4aff', content: '#ffffff' },
  { id: 'blue', color: '#3b82f6', content: '#1a1a1a' },
  { id: 'teal', color: '#14b8a6', content: '#1a1a1a' },
  { id: 'green', color: '#22c55e', content: '#1a1a1a' },
  { id: 'yellow', color: '#eab308', content: '#1a1a1a' },
  { id: 'orange', color: '#f97316', content: '#1a1a1a' },
  { id: 'red', color: '#ef4444', content: '#1a1a1a' },
  { id: 'pink', color: '#ec4899', content: '#1a1a1a' },
] as const;

const STORAGE_PREFIX = 'fliks.branding::';
const EMPTY: Branding = { name: null, logoUrl: null, accent: null, seasonal: [] };

/** The connected server's name, logo and accent, applied to the primary colour. */
@Injectable({ providedIn: 'root' })
export class BrandingService {
  private readonly http = inject(HttpClient);
  private readonly config = inject(ServerConfigService);
  private readonly doc = inject(DOCUMENT);
  private readonly network = inject(NetworkService);

  private readonly state = signal<Branding>(EMPTY);
  readonly name = computed(() => this.state().name);
  readonly accent = computed(() => this.state().accent);
  readonly seasonal = computed(() => this.state().seasonal ?? []);
  readonly logoSrc = computed(() => {
    const { logoUrl, logoData } = this.state();
    return logoData ?? (logoUrl ? this.config.resolveUrl(logoUrl) : null);
  });
  /** A custom name or logo is set: the screens then credit Fliks. */
  readonly customized = computed(() => !!this.state().name || !!this.state().logoUrl);

  constructor() {
    effect(() => {
      this.config.serverUrl();
      untracked(() => void this.load());
    });
  }

  /** The copy stored for this server applies at once; only a server never seen waits on the network. */
  async load(): Promise<void> {
    if (this.config.isNative && !this.config.isConfigured()) return this.set(EMPTY);
    const key = STORAGE_PREFIX + this.config.serverUrl();
    const stored = parseStored(key) as Branding | null;
    if (!stored) return this.fetch(key, EMPTY);
    this.set(stored);
    // Checked here: at boot this runs before the session the offline interceptor looks for.
    if (!this.network.offlineMode()) void this.fetch(key, stored);
  }

  private async fetch(key: string, fallback: Branding): Promise<void> {
    // An answer for a server since left must not dress the current one.
    const stale = () => key !== STORAGE_PREFIX + this.config.serverUrl();
    const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
    let branding: Branding;
    try {
      branding = await firstValueFrom(this.http.get<Branding>('/api/auth/branding', { context }));
    } catch {
      if (!stale()) this.set(fallback);
      return;
    }
    if (stale()) return;
    const logoData = branding.logoUrl ? await this.readLogo(branding.logoUrl, context) : undefined;
    const known = { ...branding, ...(logoData ? { logoData } : {}) };
    if (stale()) return;
    writeStored(key, JSON.stringify(known));
    this.set(known);
  }

  private async readLogo(url: string, context: HttpContext): Promise<string | undefined> {
    try {
      const blob = await firstValueFrom(this.http.get(url, { context, responseType: 'blob' }));
      return await new Promise((resolve) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result));
        reader.onerror = () => resolve(undefined);
        reader.readAsDataURL(blob);
      });
    } catch {
      return undefined;
    }
  }

  private set(branding: Branding): void {
    this.state.set(branding);
    const root = this.doc.documentElement.style;
    const preset = ACCENT_PRESETS.find((p) => p.id === branding.accent);
    if (preset) {
      root.setProperty('--color-primary', preset.color);
      root.setProperty('--color-primary-content', preset.content);
    } else {
      root.removeProperty('--color-primary');
      root.removeProperty('--color-primary-content');
    }
  }
}
