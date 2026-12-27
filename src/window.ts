// Shared window helpers.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { takeFocus } from "./api";
import { caretToEnd } from "./editing";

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

const sleep = (ms: number): Promise<void> => new Promise((done) => window.setTimeout(done, ms));

let writing = 0;
/**
 * Puts the caret into a new note, then asks for the keyboard, and sees to it that both stay for
 * a moment: Explorer may still be closing its right-click menu, and take the keyboard back. Ends
 * as soon as the user types or clicks. `place` finds the note's text (it may not be in the page
 * yet).
 */
export async function startWriting(place: () => HTMLElement | null | undefined): Promise<void> {
  const turn = ++writing;
  const over = new AbortController();
  for (const type of ["keydown", "pointerdown"]) {
    document.addEventListener(type, () => over.abort(), { capture: true, signal: over.signal });
  }
  for (const pause of [0, 60, 100, 160, 250, 400]) {
    if (pause > 0) await sleep(pause);
    if (over.signal.aborted || turn !== writing) break;
    const el = place();
    if (el && document.activeElement !== el) caretToEnd(el);
    if (!document.hasFocus()) await takeFocus().catch(() => undefined);
  }
  over.abort();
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
