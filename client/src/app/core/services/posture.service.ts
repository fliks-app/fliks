import { Injectable, inject, signal } from '@angular/core';
import { Posture, type PostureState } from '../plugins/posture.plugin';
import { DeviceService } from './device.service';

export interface Hinge {
  top: number;
  bottom: number;
}

/** A foldable half-opened like a laptop (tabletop): the hinge band in CSS px, null when the screen is flat. */
@Injectable({ providedIn: 'root' })
export class PostureService {
  readonly hinge = signal<Hinge | null>(null, {
    equal: (a, b) => a?.top === b?.top && a?.bottom === b?.bottom,
  });

  constructor() {
    if (!inject(DeviceService).isAndroidNative()) return;
    const apply = (s: PostureState) =>
      this.hinge.set(s.tabletop && s.hingeTop != null && s.hingeBottom != null ? { top: s.hingeTop, bottom: s.hingeBottom } : null);
    Posture.addListener('change', apply).catch(() => {});
    Posture.get().then(apply).catch(() => {});
  }
}
