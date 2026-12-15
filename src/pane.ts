// Explorer notes pane: a transparent column of horizontal note strips for one folder.
// Enter starts a new line inside a strip; Ctrl+Enter starts a new strip in the next colour.
import { Menu, MenuItem, PredefinedMenuItem } from "@tauri-apps/api/menu";
import { listen } from "@tauri-apps/api/event";
import * as api from "./api";
import { COLOURS, colourAt } from "./colours";
import { plainText, sanitize } from "./richtext";
import { suppressBrowserMenu } from "./window";

const host = document.getElementById("strips") as HTMLElement;
let path = "";
let shown = "";
const timers = new Map<string, number>();

const stripOf = (id: string): HTMLElement | null =>
  host.querySelector<HTMLElement>(`.strip[data-id="${CSS.escape(id)}"]`);

function colourStrip(el: HTMLElement, i: number): void {
  const c = colourAt(i);
  el.style.setProperty("--s-bar", c.sw);
}

function caretToEnd(el: HTMLElement): void {
  el.focus();
  const r = document.createRange();
  r.selectNodeContents(el);
  r.collapse(false);
  const sel = window.getSelection();
  sel?.removeAllRanges();
  sel?.addRange(r);
}

// ---- keeping the pane as tall as its notes -----------------------------------------------
// The pane window is transparent but still takes the mouse, so it must not reach below the
// last strip: the desktop icons there have to stay clickable.
let reported = 0;
let reportQueued = false;
function reportHeight(): void {
  reportQueued = false;
  const all = host.querySelectorAll<HTMLElement>(".strip");
  const last = all[all.length - 1];
  // Physical pixels: the page may be zoomed beyond the window's DPI scale, so the pane's size
  // must come from what the page really needs on screen.
  const h = last ? Math.ceil((last.offsetTop + last.offsetHeight + 8) * window.devicePixelRatio) : 0;
  if (h > 0 && h !== reported) {
    reported = h;
    void api.paneContentHeight(h).catch(() => undefined);
  }
}
function queueReport(): void {
  if (!reportQueued) {
    reportQueued = true;
    requestAnimationFrame(reportHeight);
  }
}
const sizeWatcher = new ResizeObserver(queueReport);

// ---- saving --------------------------------------------------------------------
async function saveNow(id: string, el: HTMLElement): Promise<void> {
  window.clearTimeout(timers.get(id));
  timers.delete(id);
  // A browser leaves a stray <br> after the last character is deleted; clear it so the hint shows.
  if (plainText(el) === "") el.innerHTML = "";
  try {
    await api.saveNoteContent(id, sanitize(el.innerHTML), plainText(el));
  } catch {
    /* the next change tries again */
  }
}

function scheduleSave(id: string, el: HTMLElement): void {
  window.clearTimeout(timers.get(id));
  timers.set(id, window.setTimeout(() => void saveNow(id, el), 300));
}

/** Removes a strip for good when it is empty (nothing worth keeping in Recently deleted). */
async function dropIfEmpty(id: string, el: HTMLElement): Promise<void> {
  if (plainText(el) !== "" || !el.isConnected) return;
  try {
    await api.deleteNote(id);
    await api.purgeNote(id);
  } catch {
    /* it stays, empty */
  }
}

// ---- formatting ----------------------------------------------------------------------
type Cmd = "bold" | "italic" | "underline" | "strikeThrough" | "insertUnorderedList" | "insertOrderedList";
function format(el: HTMLElement, id: string, cmd: Cmd): void {
  el.focus();
  document.execCommand(cmd);
  scheduleSave(id, el);
}

async function stripMenu(e: MouseEvent, id: string, el: HTMLElement): Promise<void> {
  e.preventDefault();
  const items = [
    await PredefinedMenuItem.new({ item: "Cut" }),
    await PredefinedMenuItem.new({ item: "Copy" }),
    await PredefinedMenuItem.new({ item: "Paste" }),
    await PredefinedMenuItem.new({ item: "SelectAll" }),
    await PredefinedMenuItem.new({ item: "Separator" }),
    await MenuItem.new({ text: "Bold\tCtrl+B", action: () => format(el, id, "bold") }),
    await MenuItem.new({ text: "Italic\tCtrl+I", action: () => format(el, id, "italic") }),
    await MenuItem.new({ text: "Underline\tCtrl+U", action: () => format(el, id, "underline") }),
    await MenuItem.new({ text: "Strikethrough\tCtrl+T", action: () => format(el, id, "strikeThrough") }),
    await PredefinedMenuItem.new({ item: "Separator" }),
    await MenuItem.new({ text: "New note below\tCtrl+Enter", action: () => void addAfter(id) }),
  ];
  for (const [i, c] of COLOURS.entries()) {
    items.push(
      await MenuItem.new({
        text: `Colour: ${c.name}`,
        action: () => {
          colourStrip(el, i);
          void api.setNoteColour(id, i);
        },
      }),
    );
  }
  items.push(await PredefinedMenuItem.new({ item: "Separator" }));
  items.push(await MenuItem.new({ text: "Delete note", action: () => void removeStrip(id) }));
  const m = await Menu.new({ items });
  await m.popup();
}

// ---- strips -------------------------------------------------------------------------
async function addAfter(id: string): Promise<void> {
  const el = stripOf(id);
  if (el) await saveNow(id, el);
  try {
    const n = await api.addStrip(path, id);
    await refresh(n.id);
  } catch {
    /* nothing changes */
  }
}

async function removeStrip(id: string): Promise<void> {
  try {
    await api.deleteNote(id);
  } catch {
    return;
  }
  await refresh();
}

function makeStrip(n: api.Note): HTMLElement {
  const el = document.createElement("div");
  const id = n.id;
  el.className = "strip";
  el.dataset.id = id;
  el.contentEditable = "true";
  el.setAttribute("role", "textbox");
  el.setAttribute("aria-multiline", "true");
  el.setAttribute("aria-label", "Note");
  el.dataset.placeholder = "Write a note\u2026";
  el.spellcheck = true;
  colourStrip(el, n.colour);
  el.innerHTML = sanitize(n.html);
  el.addEventListener("input", () => scheduleSave(id, el));
  el.addEventListener("blur", () => void saveNow(id, el).then(() => dropIfEmpty(id, el)));
  el.addEventListener("paste", (e) => {
    e.preventDefault();
    const t = e.clipboardData?.getData("text/plain") ?? "";
    if (t) document.execCommand("insertText", false, t);
  });
  el.addEventListener("drop", (e) => {
    e.preventDefault();
    const t = e.dataTransfer?.getData("text/plain") ?? "";
    if (t) document.execCommand("insertText", false, t);
  });
  el.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.ctrlKey && !e.altKey) {
      e.preventDefault();
      void addAfter(id);
      return;
    }
    if (!e.ctrlKey || e.altKey) return;
    const k = e.key.toLowerCase();
    if (k === "b" && !e.shiftKey) { e.preventDefault(); format(el, id, "bold"); }
    else if (k === "i" && !e.shiftKey) { e.preventDefault(); format(el, id, "italic"); }
    else if (k === "u" && !e.shiftKey) { e.preventDefault(); format(el, id, "underline"); }
    else if (k === "t" && !e.shiftKey) { e.preventDefault(); format(el, id, "strikeThrough"); }
    else if (k === "l" && e.shiftKey) { e.preventDefault(); format(el, id, "insertUnorderedList"); }
    else if (k === "7" && e.shiftKey) { e.preventDefault(); format(el, id, "insertOrderedList"); }
  });
  el.addEventListener("contextmenu", (e) => void stripMenu(e, id, el));
  return el;
}

/** Loads the folder's strips; rebuilds the column only when strips were added, removed, moved or recoloured. */
async function refresh(focusId?: string): Promise<void> {
  if (!path) return;
  let list: api.Note[];
  try {
    list = await api.folderStrips(path);
  } catch {
    return;
  }
  const sig = path + "|" + list.map((n) => `${n.id}:${n.colour}`).join(",");
  const active = (document.activeElement as HTMLElement | null)?.dataset?.id;
  if (sig !== shown) {
    shown = sig;
    sizeWatcher.disconnect();
    const strips = list.map(makeStrip);
    host.replaceChildren(...strips);
    strips.forEach((s) => sizeWatcher.observe(s));
    queueReport();
    const fill = document.createElement("div");
    fill.className = "strips-fill";
    host.append(fill);
  }
  // Focus moves only to a strip that was just created or explicitly asked for.
  const el = focusId ? stripOf(focusId) : null;
  if (el) caretToEnd(el);
  else if (active && document.activeElement?.closest?.(".strip") == null) stripOf(active)?.focus();
}

/** A click anywhere outside a strip writes in the last strip, or starts the first one. */
function onPaneClick(e: PointerEvent): void {
  if (e.button !== 0 || (e.target as HTMLElement | null)?.closest(".strip")) return;
  e.preventDefault();
  const all = host.querySelectorAll<HTMLElement>(".strip");
  const last = all[all.length - 1];
  if (last) caretToEnd(last);
  else if (path) void api.addStrip(path).then((n) => refresh(n.id)).catch(() => undefined);
}

async function start(): Promise<void> {
  suppressBrowserMenu();
  document.addEventListener("pointerdown", onPaneClick);
  await listen<string>("pane-folder", (e) => { path = e.payload; shown = ""; void refresh(); });
  await listen<string>("pane-focus", (e) => {
    void api.takeFocus().catch(() => undefined).then(() => refresh(e.payload));
  });
  await api.onNotesChanged(() => void refresh());
  const init = await api.paneReady();
  path = init.path;
  await refresh(init.focus ?? undefined);
  // A height reported before the app knew this pane would have been dropped: say it again.
  reported = 0;
  queueReport();
}
void start();
