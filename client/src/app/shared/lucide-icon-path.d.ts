/** The package publishes one file per icon, without types. */
declare module '@lucide/icons/icons/*' {
  import type { LucideIconData } from '@lucide/angular';
  const icon: LucideIconData;
  export default icon;
}
