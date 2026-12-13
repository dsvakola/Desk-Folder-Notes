// Shared window helpers.
import { getCurrentWindow } from "@tauri-apps/api/window";

/** Shows the window once the page has painted, avoiding a white flash. */
export function revealWhenReady(focus = true): Promise<void> {
  return new Promise((done) =>
    requestAnimationFrame(() => {
      const w = getCurrentWindow();
      void w
        .show()
        .then(() => (focus ? w.setFocus() : undefined))
        .catch(() => undefined)
        .then(() => done());
    }),
  );
}

/** Blocks the browser's own right-click menu everywhere except text fields. */
export function suppressBrowserMenu(): void {
  document.addEventListener("contextmenu", (e) => {
    const t = e.target as HTMLElement | null;
    if (!t?.closest("input, textarea, [contenteditable='true']")) e.preventDefault();
  });
}

/** Esc closes (hides) the window. */
export function escToClose(): void {
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") void getCurrentWindow().close();
  });
}
