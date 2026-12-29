import { Component, input } from '@angular/core';

/** A top-bar button around the icon projected in it: round, or a chip when it carries a label. */
@Component({
  selector: 'button[appTopBarButton]',
  templateUrl: './top-bar-button.html',
  host: {
    type: 'button',
    class: 'btn btn-ghost relative [&>svg]:size-5 md:[&>svg]:size-6',
    '[class.btn-circle]': '!label()',
    '[class.btn-sm]': '!!label()',
  },
})
export class TopBarButtonComponent {
  readonly label = input('');
  /** A count, or `true` for a bare dot. */
  readonly badge = input<number | boolean>(false);
}
