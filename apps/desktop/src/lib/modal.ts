/** Whether the user is typing somewhere a terminal must not take the focus from: a dialog, the palette, or the new name of a tab. */
export function modalHasFocus(): boolean {
  const el = document.activeElement;
  return !!el?.closest(
    '[aria-modal="true"], [role="dialog"], [role="alertdialog"], .overlay, .tab-rename',
  );
}
