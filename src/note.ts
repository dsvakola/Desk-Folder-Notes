// Note window: frameless note with a dark top bar (+, ellipsis, X), colour menu,
// formatted text, and automatic saving of text, colour, size and position.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Menu, MenuItem, PredefinedMenuItem } from "@tauri-apps/api/menu";
import * as api from "./api";
import { COLOURS, colourAt } from "./colours";
import { plainText, sanitize } from "./richtext";
import { revealWhenReady, suppressBrowserMenu } from "./window";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const id = new URLSearchParams(location.search).get("id") ?? "";
const menu = $("menu");
const btnMore = $("btn-more");
const editor = $("text");
let kind: api.NoteKind = "desktop";
let path = "";
let colour = 0;
let timer = 0;

function applyColour(i: number): void {
  const c = colourAt(i);
  colour = i;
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

// ---- saving ------------------------------------------------------------
function clearIfEmpty(): void {
  // A browser leaves a stray <br> after the last character is deleted; clear it so the hint shows.
  if (plainText(editor) === "") editor.innerHTML = "";
}

async function saveNow(): Promise<void> {
  window.clearTimeout(timer);
  timer = 0;
  clearIfEmpty();
  try {
    await api.saveNoteContent(id, sanitize(editor.innerHTML), plainText(editor));
  } catch {
    /* the next change tries again */
  }
}

function scheduleSave(): void {
  window.clearTimeout(timer);
  timer = window.setTimeout(() => void saveNow(), 300);
}

// ---- formatting ----------------------------------------------------------
type Cmd = "bold" | "italic" | "underline" | "strikeThrough" | "insertUnorderedList" | "insertOrderedList";
function format(cmd: Cmd): void {
  editor.focus();
  document.execCommand(cmd);
  scheduleSave();
}

editor.addEventListener("input", scheduleSave);
editor.addEventListener("blur", () => void saveNow());
// Pasted and dropped content is always taken as plain text.
editor.addEventListener("paste", (e) => {
  e.preventDefault();
  const t = e.clipboardData?.getData("text/plain") ?? "";
  if (t) document.execCommand("insertText", false, t);
});
editor.addEventListener("drop", (e) => {
  e.preventDefault();
  const t = e.dataTransfer?.getData("text/plain") ?? "";
  if (t) document.execCommand("insertText", false, t);
});
editor.addEventListener("keydown", (e) => {
  if (!e.ctrlKey || e.altKey) return;
  const k = e.key.toLowerCase();
  if (k === "b" && !e.shiftKey) { e.preventDefault(); format("bold"); }
  else if (k === "i" && !e.shiftKey) { e.preventDefault(); format("italic"); }
  else if (k === "u" && !e.shiftKey) { e.preventDefault(); format("underline"); }
  else if (k === "t" && !e.shiftKey) { e.preventDefault(); format("strikeThrough"); }
  else if (k === "l" && e.shiftKey) { e.preventDefault(); format("insertUnorderedList"); }
  else if (k === "7" && e.shiftKey) { e.preventDefault(); format("insertOrderedList"); }
});

async function editorMenu(e: MouseEvent): Promise<void> {
  e.preventDefault();
  const m = await Menu.new({
    items: [
      await PredefinedMenuItem.new({ item: "Cut" }),
      await PredefinedMenuItem.new({ item: "Copy" }),
      await PredefinedMenuItem.new({ item: "Paste" }),
      await PredefinedMenuItem.new({ item: "SelectAll" }),
      await PredefinedMenuItem.new({ item: "Separator" }),
      await MenuItem.new({ text: "Bold\tCtrl+B", action: () => format("bold") }),
      await MenuItem.new({ text: "Italic\tCtrl+I", action: () => format("italic") }),
      await MenuItem.new({ text: "Underline\tCtrl+U", action: () => format("underline") }),
      await MenuItem.new({ text: "Strikethrough\tCtrl+T", action: () => format("strikeThrough") }),
      await MenuItem.new({ text: "Bulleted list\tCtrl+Shift+L", action: () => format("insertUnorderedList") }),
      await MenuItem.new({ text: "Numbered list\tCtrl+Shift+7", action: () => format("insertOrderedList") }),
    ],
  });
  await m.popup();
}
editor.addEventListener("contextmenu", (e) => void editorMenu(e));

// ---- resizing (the window has no frame, so the edges are handled here) ----------
document.querySelectorAll<HTMLElement>(".grip").forEach((g) => {
  g.addEventListener("pointerdown", (e) => {
    e.preventDefault();
    void getCurrentWindow().startResizeDragging(g.dataset.dir as Parameters<ReturnType<typeof getCurrentWindow>["startResizeDragging"]>[0]);
  });
});

// ---- bar and menu ------------------------------------------------------------
$("btn-add").addEventListener("click", () => void api.newNote(kind === "folder" ? path : undefined, id));
btnMore.addEventListener("click", (e) => { e.stopPropagation(); toggleMenu(menu.hasAttribute("hidden")); });
$("btn-close").addEventListener("click", () => void saveNow().then(() => api.closeNote(id)));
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

// Like MS Sticky Notes: the bar stays when the note loses focus, but its buttons hide.
const setFocused = (f: boolean) => {
  document.body.classList.toggle("unfocused", !f);
  if (!f) toggleMenu(false);
};
window.addEventListener("focus", () => setFocused(true));
window.addEventListener("blur", () => {
  setFocused(false);
  // Desktop notes belong to the desktop: once left, they go behind other windows.
  if (kind === "desktop") void api.noteToBack().catch(() => undefined);
});

// Another window changed this note's colour or removed it.
void api.onNotesChanged(() => {
  void api.getNote(id).then((n) => { if (n.colour !== colour) applyColour(n.colour); }).catch(() => {});
});

async function start(): Promise<void> {
  buildSwatches();
  suppressBrowserMenu();
  try {
    const n = await api.getNote(id);
    kind = n.kind;
    path = n.path;
    applyColour(n.colour);
    editor.innerHTML = sanitize(n.html);
    document.title = "Desk & Folder Notes";
  } catch {
    applyColour(0);
  }
  // A new (empty) note takes the keyboard; a restored one waits on the desktop, behind windows.
  const fresh = plainText(editor) === "";
  await revealWhenReady(fresh);
  if (fresh) await api.takeFocus().catch(() => undefined);
  else if (kind === "desktop") await api.noteToBack().catch(() => undefined);
  editor.focus();
  // Put the caret at the end of the text.
  const r = document.createRange();
  r.selectNodeContents(editor);
  r.collapse(false);
  const sel = window.getSelection();
  sel?.removeAllRanges();
  sel?.addRange(r);
}
void start();
