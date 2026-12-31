export function modalHasFocus(): boolean {
  const el = document.activeElement;
  return !!el?.closest('[aria-modal="true"], [role="dialog"], [role="alertdialog"], .overlay');
}
