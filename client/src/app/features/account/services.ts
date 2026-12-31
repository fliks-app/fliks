import { Component, ElementRef, Injector, afterNextRender, inject } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { DropdownMenuComponent } from '../../shared/components/dropdown-menu';
import { icons } from '../../shared/icons';
import { AccountConnectionsComponent } from './connections';
import { AccountDevicesComponent } from './devices';
import { AccountEmailDevicesComponent } from './email-devices';

/** Everything connected to the account: reading and music apps, e-mail readers, tracking services. */
@Component({
  selector: 'app-services',
  imports: [TranslatePipe, LucideDynamicIcon, DropdownMenuComponent, AccountConnectionsComponent, AccountDevicesComponent, AccountEmailDevicesComponent],
  templateUrl: './services.html',
})
export class ServicesComponent {
  protected readonly icons = icons;
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);

  /** The form opens within its own list, which can be below the fold. */
  protected showForm(): void {
    afterNextRender(() => this.host.nativeElement.querySelector('[data-add-form]')?.scrollIntoView({ block: 'center' }), { injector: this.injector });
  }
}
