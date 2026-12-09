import { Component, computed, inject, input, viewChild } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../icons';
import { DropdownMenuComponent } from '../components/dropdown-menu';
import { CastService } from '../../core/services/cast.service';
import { DeviceService } from '../../core/services/device.service';
import { PlaybackDevice } from '../../core/services/playback-device.service';
import { RemotePickerListComponent } from './remote-picker-list';

/** "Play on another device" top-bar trigger: `app-dropdown-menu` around `app-remote-picker-list`; hides itself unless something can be picked. */
@Component({
  selector: 'app-remote-picker',
  imports: [TranslatePipe, DropdownMenuComponent, RemotePickerListComponent, LucideDynamicIcon],
  templateUrl: './remote-picker.html',
})
export class RemotePickerComponent {
  protected readonly icons = icons;

  protected readonly castService = inject(CastService);
  protected readonly playing = inject(PlaybackDevice);
  private readonly device = inject(DeviceService);
  /** The controlled device's name: the trigger then reads as a chip. */
  readonly label = input('');
  /** Keeps the bar's height while hidden, so the page does not shift when availability lands. */
  readonly reserve = input(false);
  private readonly list = viewChild(RemotePickerListComponent);
  private readonly menu = viewChild(DropdownMenuComponent);

  /** Stays mounted while open, so a visibility flip never destroys the picker in use. */
  protected readonly shown = computed(() => !!this.label() || this.playing.canPick(false) || !!this.menu()?.shown());
  protected readonly placeholder = computed(() => this.reserve() && !this.device.isTv());

  /** The dropdown exposes no "just opened" signal, so scan on every press; a redundant GET on close is harmless. */
  protected onTriggerPress(): void {
    this.list()?.browse();
  }
}
