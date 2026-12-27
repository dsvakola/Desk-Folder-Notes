// Explorer notes pane: a transparent column of horizontal note strips for one folder.
// Enter starts a new line inside a strip; Ctrl+Enter starts a new strip in the next colour.
//
// The program tells the page what to show (`show`); the page draws it at once and reports how
// tall it is (`report`). The pane is on screen only from then on. While it is hidden the page
// gets no animation frames, so nothing on this path may wait for one.
//
// A new note gets the caret while it is drawn, and the pane gets the keyboard once that is
// reported: so not even the first letter is lost.
import * as api from "./api";
import { COLOURS, colourAt } from "./colours";
import { caretToEnd, EditorMenu, makeEditor, type MenuEntry } from "./editing";
import { contentOf, plainText, sanitize } from "./richtext";
import { startWriting, suppressBrowserMenu } from "./window";

/** A strip that was left without text goes after this time (ms), if nobody came back to it. */
const LEFT_EMPTY = 60_000;

interface Strip {
  id: string;
  el: HTMLElement;
  /** The text as the program has it: as it came, or as it was last sent. */
  stored: string;
  /** The same as the page writes it, to tell whether it was edited since. */
  clean: string;
  /** Running timers: one to save, one to remove the strip if it stays empty. */
  saving: number;
  leaving: number;
}

const host = document.getElementById("strips") as HTMLElement;
const strips = new Map<string, Strip>();
let path = "";
let turn = 0;
/** The new note that holds the caret and waits for the keyboard. */
let waiting: string | null = null;

const stripAt = (el: Element | null | undefined): Strip | undefined =>
  strips.get(el?.closest<HTMLElement>(".strip")?.dataset.id ?? "");

// ---- keeping the pane as tall as its notes -----------------------------------------------
// The pane window is transparent but still takes the mouse, so it must not reach below the
// last strip: the desktop icons there have to stay clickable.
let reported = "";
function report(): void {
  const last = host.lastElementChild as HTMLElement | null;
  if (!last || !path) return;
  // Physical pixels: the page may be zoomed beyond the window's DPI scale, so the pane's size
  // must come from what the page really needs on screen.
  const height = Math.ceil((last.offsetTop + last.offsetHeight + 8) * window.devicePixelRatio);
  const now = `${height}|${waiting}|${path}`;
  if (height <= 0 || now === reported) return;
  reported = now;
  void api.paneDrawn(path, height, waiting).catch(() => (reported = ""));
}
const sizeWatcher = new ResizeObserver(report);

// ---- saving --------------------------------------------------------------------
function save(s: Strip): Promise<void> {
  window.clearTimeout(s.saving);
  s.saving = 0;
  const { html, text } = contentOf(s.el);
  if (html === s.clean) return Promise.resolve();
  const before = s.clean;
  s.clean = html;
  s.stored = html;
  return api.saveNoteContent(s.id, html, text).catch(() => {
    s.clean = before; // the next change tries again
  });
}

function saveSoon(s: Strip): void {
  window.clearTimeout(s.saving);
  s.saving = window.setTimeout(() => void save(s), 300);
}

/** Removes a strip without text for good: there is nothing worth keeping. */
async function dropIfEmpty(s: Strip): Promise<void> {
  window.clearTimeout(s.leaving);
  s.leaving = 0;
  await save(s);
  if (plainText(s.el) === "") await api.dropEmptyNote(s.id).catch(() => undefined);
}

/** The caret has left a strip. */
function left(s: Strip, to: Element | null): void {
  void save(s);
  if (plainText(s.el) !== "") return;
  const next = stripAt(to);
  if (next && next !== s) {
    void dropIfEmpty(s);
    return;
  }
  // The user may only be fetching something to paste, so the strip waits for a while.
  window.clearTimeout(s.leaving);
  s.leaving = window.setTimeout(() => {
    const here = document.hasFocus() && document.activeElement === s.el;
    if (strips.has(s.id) && !here && !menu.open) void dropIfEmpty(s);
  }, LEFT_EMPTY);
}

// ---- strips -------------------------------------------------------------------------
const colourStrip = (el: HTMLElement, i: number): void =>
  el.style.setProperty("--s-bar", colourAt(i).sw);

async function addAfter(s: Strip): Promise<void> {
  await save(s);
  try {
    const n = await api.addStrip(path, s.id);
    await startWriting(() => strips.get(n.id)?.el);
  } catch {
    /* nothing changes */
  }
}

async function remove(s: Strip): Promise<void> {
  if (plainText(s.el) === "") return dropIfEmpty(s);
  await save(s);
  await api.deleteNote(s.id).catch(() => undefined);
}

const menu = new EditorMenu((target): MenuEntry[] => {
  const act = (f: (s: Strip) => void) => () => {
    const s = stripAt(target());
    if (s) f(s);
  };
  return [
    { item: "Separator" },
    { text: "New note below\tCtrl+Enter", action: act((s) => void addAfter(s)) },
    ...COLOURS.map((c, i) => ({
      text: `Colour: ${c.name}`,
      action: act((s) => {
        colourStrip(s.el, i);
        void api.setNoteColour(s.id, i);
      }),
    })),
    { item: "Separator" },
    { text: "Delete note", action: act((s) => void remove(s)) },
  ];
});

function fill(s: Strip, html: string): void {
  s.stored = html;
  s.el.innerHTML = sanitize(html);
  s.clean = sanitize(s.el.innerHTML);
}

function makeStrip(n: api.Note): Strip {
  const el = document.createElement("div");
  el.className = "strip";
  el.dataset.id = n.id;
  el.contentEditable = "true";
  el.setAttribute("role", "textbox");
  el.setAttribute("aria-multiline", "true");
  el.setAttribute("aria-label", "Note");
  el.dataset.placeholder = "Write a note\u2026";
  el.spellcheck = true;
  const s: Strip = { id: n.id, el, stored: "", clean: "", saving: 0, leaving: 0 };
  fill(s, n.html);
  el.addEventListener("input", () => saveSoon(s));
  el.addEventListener("focus", () => window.clearTimeout(s.leaving));
  el.addEventListener("blur", (e) => left(s, e.relatedTarget as Element | null));
  el.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.ctrlKey && !e.altKey) {
      e.preventDefault();
      void addAfter(s);
    }
  });
  makeEditor(el);
  menu.attach(el);
  sizeWatcher.observe(el);
  return s;
}

/** Takes a strip off the page. */
function takeOff(s: Strip): void {
  strips.delete(s.id);
  window.clearTimeout(s.saving);
  window.clearTimeout(s.leaving);
  sizeWatcher.unobserve(s.el);
  s.el.remove();
}

/** Text that is not saved yet is saved now; strips without any are dropped. */
function leaveFolder(): void {
  for (const s of strips.values()) void dropIfEmpty(s);
}

/** Shows a folder's notes. What did not change stays as it is, above all the strip that is
    being typed in. */
function show(f: api.PaneFolder): void {
  if (f.turn < turn) return;
  turn = f.turn;
  if (f.path !== path) leaveFolder();
  path = f.path;
  const wanted = new Set(f.strips.map((n) => n.id));
  for (const s of [...strips.values()]) if (!wanted.has(s.id)) takeOff(s);
  let at = host.firstElementChild;
  for (const n of f.strips) {
    let s = strips.get(n.id);
    if (!s) {
      s = makeStrip(n);
      strips.set(n.id, s);
    } else if (n.html !== s.stored && s.saving === 0 && document.activeElement !== s.el) {
      fill(s, n.html);
    }
    colourStrip(s.el, n.colour);
    if (s.el === at) at = at.nextElementSibling;
    else host.insertBefore(s.el, at);
  }
  const fresh = strips.get(f.caret ?? "");
  waiting = fresh?.id ?? null;
  if (fresh && document.activeElement !== fresh.el) caretToEnd(fresh.el);
  // The program waits for an answer, also when the page looks the same as before.
  reported = "";
  report();
}

/** A click anywhere outside a strip writes in the last strip, or starts the first one. */
function onPaneClick(e: PointerEvent): void {
  if (e.button !== 0 || (e.target as HTMLElement | null)?.closest(".strip")) return;
  e.preventDefault();
  const last = stripAt(host.lastElementChild);
  if (last) caretToEnd(last.el);
  else if (path) {
    void api.addStrip(path).then((n) => startWriting(() => strips.get(n.id)?.el)).catch(() => undefined);
  }
}

async function start(): Promise<void> {
  suppressBrowserMenu();
  document.addEventListener("pointerdown", onPaneClick);
  await Promise.all([
    api.onPaneFolder(show),
    api.onPaneFocus((id) => void startWriting(() => strips.get(id)?.el)),
    api.onPaneLeft(leaveFolder),
  ]);
  show(await api.paneReady());
}
void start();
