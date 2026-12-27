// Note window: frameless note with a dark top bar (+, ellipsis, X), colour menu,
// formatted text, and automatic saving of text, colour, size and position.
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import { COLOURS, colourAt } from "./colours";
import { caretToEnd, EditorMenu, makeEditor } from "./editing";
import { contentOf, plainText, sanitize } from "./richtext";
import { startWriting, suppressBrowserMenu } from "./window";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const params = new URLSearchParams(location.search);
const id = params.get("id") ?? "";
/** Opened because the program started, not because the user asked for this note. */
const quiet = params.has("quiet");
const menu = $("menu");
const btnMore = $("btn-more");
const editor = $("text");
/** The text as last saved, to tell whether it was edited since. */
let saved = "";
let timer = 0;

function applyColour(i: number): void {
  const c = colourAt(i);
  const s = document.documentElement.style;
  s.setProperty("--note-body", c.body);
  s.setProperty("--note-bar-c", c.bar);
  s.setProperty("--note-ink", c.dark ? "#f2f2f2" : "#1b1b1b");
  s.setProperty("--bar-ink", c.dark ? "#f2f2f2" : "#2b2b2b");
  document.querySelectorAll<HTMLElement>(".swatch").forEach((el, n) => {
    el.setAttribute("aria-checked", n === i ? "true" : "false");
  });
}

function buildSwatches(): void {
  const host = $("swatches");
  COLOURS.forEach((c, i) => {
    const b = document.createElement("button");
    b.className = "swatch";
    b.title = c.name;
    b.setAttribute("role", "radio");
    b.setAttribute("aria-label", c.name);
    b.style.setProperty("--sw", c.sw);
    b.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" /></svg>';
    b.addEventListener("click", () => {
      applyColour(i);
      void api.setNoteColour(id, i);
    });
    host.append(b);
  });
}

function toggleMenu(open: boolean): void {
  menu.hidden = !open;
  btnMore.setAttribute("aria-expanded", open ? "true" : "false");
  if (!open) showConfirm(false);
}

function showConfirm(on: boolean): void {
  $("confirm").hidden = !on;
  $("menu-row").hidden = on;
}

// ---- text --------------------------------------------------------------------
function fill(html: string): void {
  editor.innerHTML = sanitize(html);
  saved = sanitize(editor.innerHTML);
}

async function save(): Promise<void> {
  window.clearTimeout(timer);
  timer = 0;
  const { html, text } = contentOf(editor);
  if (html === saved) return;
  const before = saved;
  saved = html;
  try {
    await api.saveNoteContent(id, html, text);
  } catch {
    saved = before; // the next change tries again
  }
}

editor.addEventListener("input", () => {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => void save(), 300);
});
editor.addEventListener("blur", () => void save());
makeEditor(editor);

// ---- in use or not --------------------------------------------------------------
// Like MS Sticky Notes: the bar stays when the note loses the keyboard, but its buttons hide.
// Windows can also hand the keyboard to a note by itself, when some other window closes or right
// after signing in. A note only counts as in use once the user does something with it.
let inUse = false;
function use(): void {
  inUse = true;
  document.body.classList.remove("unfocused");
}
/** Puts the caret back where it was, or at the end of the text. */
function resume(): void {
  const at = window.getSelection()?.anchorNode;
  if (at && editor.contains(at)) editor.focus();
  else caretToEnd(editor);
}
function leave(): void {
  inUse = false;
  document.body.classList.add("unfocused");
  toggleMenu(false);
  void save();
  editor.blur(); // no caret is left behind to come back by itself
  // Desktop notes belong to the desktop: once left, they go behind other windows.
  void api.noteToBack().catch(() => undefined);
}

const popup = new EditorMenu(undefined, () => {
  // The right-click menu had the keyboard; by now it is back, or the user has gone elsewhere.
  window.setTimeout(() => { if (!document.hasFocus()) leave(); }, 250);
});
popup.attach(editor);

window.addEventListener("blur", () => { if (!popup.open) leave(); });
document.addEventListener("pointerdown", (e) => {
  if (inUse) return;
  use();
  // A click on the bar makes the note ready to type in as well.
  if ((e.target as HTMLElement | null)?.closest(".note-bar") && e.button === 0) resume();
}, true);
document.addEventListener("keydown", (e) => {
  if (inUse || ["Shift", "Control", "Alt", "Meta"].includes(e.key)) return;
  use();
  if (document.activeElement === document.body) resume();
}, true);

// ---- resizing (the window has no frame, so the edges are handled here) ----------
type Edge = Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0];
document.querySelectorAll<HTMLElement>(".grip").forEach((g) => {
  g.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    void getCurrentWindow().startResizeDragging(g.dataset.dir as Edge);
  });
});

// ---- bar and menu ------------------------------------------------------------
$("btn-add").addEventListener("click", () => void api.newNote(undefined, id));
btnMore.addEventListener("click", (e) => { e.stopPropagation(); toggleMenu(menu.hasAttribute("hidden")); });
$("btn-close").addEventListener("click", () => void save().then(() => api.closeNote(id)));
$("mi-list").addEventListener("click", () => { toggleMenu(false); void api.showNotesList(); });
$("mi-delete").addEventListener("click", () => {
  if (plainText(editor) === "") void api.deleteNote(id); // an empty note needs no question
  else showConfirm(true);
});
$("confirm-yes").addEventListener("click", () => void api.deleteNote(id));
$("confirm-no").addEventListener("click", () => showConfirm(false));
document.addEventListener("click", (e) => {
  if (!menu.hidden && !(e.target as HTMLElement).closest("#menu")) toggleMenu(false);
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !menu.hidden) { toggleMenu(false); btnMore.focus(); }
});

/** Ready to type in: the user has asked for this note. */
function startUse(): void {
  use();
  void startWriting(() => editor);
}

async function start(): Promise<void> {
  buildSwatches();
  suppressBrowserMenu();
  document.title = "Desk & Folder Notes";
  try {
    const n = await api.getNote(id);
    applyColour(n.colour);
    fill(n.html);
  } catch {
    applyColour(0);
  }
  await api.onNoteFocus(startUse);
  await api.onNoteChanged((n) => {
    applyColour(n.colour);
    if (timer === 0 && !inUse) fill(n.html);
  });
  // The caret is in place before the note gets the keyboard: not even the first letter is lost.
  if (!quiet) {
    use();
    caretToEnd(editor);
  }
  // The window is still hidden, so the page must not wait for an animation frame here.
  await api.revealNote(!quiet).catch(() => undefined);
  if (!quiet) startUse();
}
void start();
