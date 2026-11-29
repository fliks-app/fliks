import { HttpClient, HttpContext } from '@angular/common/http';
import { DOCUMENT } from '@angular/common';
import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { firstValueFrom } from 'rxjs';
import { SKIP_ERROR_TOAST } from '../interceptors/error.interceptor';
import { ServerConfigService } from './server-config.service';

export interface Branding {
  name: string | null;
  logoUrl: string | null;
  accent: string | null;
}

/** The server's accent presets; `content` is the text colour that keeps the contrast on `color`. */
export const ACCENT_PRESETS = [
  { id: 'violet', color: '#7c5cff', content: '#ffffff' },
  { id: 'blue', color: '#3b82f6', content: '#1a1a1a' },
  { id: 'teal', color: '#14b8a6', content: '#1a1a1a' },
  { id: 'green', color: '#22c55e', content: '#1a1a1a' },
  { id: 'yellow', color: '#eab308', content: '#1a1a1a' },
  { id: 'orange', color: '#f97316', content: '#1a1a1a' },
  { id: 'red', color: '#ef4444', content: '#1a1a1a' },
  { id: 'pink', color: '#ec4899', content: '#1a1a1a' },
] as const;

const EMPTY: Branding = { name: null, logoUrl: null, accent: null };
const DEFAULT_TITLE = 'Fliks';

/** The connected server's name, logo and accent, applied to the document title and the primary colour. */
@Injectable({ providedIn: 'root' })
export class BrandingService {
  private readonly http = inject(HttpClient);
  private readonly config = inject(ServerConfigService);
  private readonly doc = inject(DOCUMENT);

  private readonly state = signal<Branding>(EMPTY);
  readonly name = computed(() => this.state().name);
  readonly accent = computed(() => this.state().accent);
  readonly logoSrc = computed(() => {
    const url = this.state().logoUrl;
    return url ? this.config.resolveUrl(url) : null;
  });
  /** A custom name or logo is set: the screens then credit Fliks. */
  readonly customized = computed(() => !!this.state().name || !!this.state().logoUrl);

  constructor() {
    effect(() => {
      this.config.serverUrl();
      untracked(() => void this.load());
    });
  }

  async load(): Promise<void> {
    if (this.config.isNative && !this.config.isConfigured()) return this.set(EMPTY);
    try {
      const context = new HttpContext().set(SKIP_ERROR_TOAST, true);
      this.set(await firstValueFrom(this.http.get<Branding>('/api/auth/branding', { context })));
    } catch {
      this.set(EMPTY);
    }
  }

  private set(branding: Branding): void {
    this.state.set(branding);
    this.doc.title = branding.name ?? DEFAULT_TITLE;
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
