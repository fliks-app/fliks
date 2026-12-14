import { Component, input, model } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe } from '@ngx-translate/core';
import { formatBytes } from '../../../core/utils/format-bytes';
import { TvSelectDirective } from '../../directives/tv-select.directive';
import type { LibraryFolderOption } from './default-folder';

@Component({
  selector: 'app-library-folder-select',
  imports: [FormsModule, TranslatePipe, TvSelectDirective],
  templateUrl: './library-folder-select.html',
  host: { '[class.hidden]': 'folders().length < 2' },
})
export class LibraryFolderSelectComponent {
  readonly folders = input<LibraryFolderOption[]>([]);
  readonly folderId = model<number | null>(null);
  protected readonly formatBytes = formatBytes;
}
