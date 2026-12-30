import {
  Component,
  input,
  model,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../icons';

export type InputFieldType =
  | 'text'
  | 'email'
  | 'password'
  | 'url'
  | 'number'
  | 'search'
  | 'time';

/** DaisyUI input with label and optional hint; two-way `[(value)]`. */
@Component({
  selector: 'app-input-field',
  imports: [FormsModule, TranslatePipe, LucideDynamicIcon],
  templateUrl: './input-field.html',
})
export class InputFieldComponent {
  readonly value = model.required<string>();
  readonly label = input.required<string>();
  readonly hint = input<string>();
  readonly placeholder = input<string>('');
  readonly type = input<InputFieldType>('text');
  /** The keyboard a phone opens. */
  readonly inputmode = input<'numeric'>();
  readonly disabled = input<boolean>(false);
  readonly size = input<'md' | 'sm'>('md');
  /** A password gets a button that shows it, in this field only. */
  readonly revealable = input(false);

  protected readonly icons = icons;
  protected readonly revealed = signal(false);
}
