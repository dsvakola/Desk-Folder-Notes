// Memory Note window. Phase 1 note: frameless, dark top bar (+, ellipsis, X) and colour menu.
// Saving text, colour and position come in the next phase.
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import { revealWhenReady, suppressBrowserMenu } from "./window";

interface Colour { name: string; body: string; bar: string; sw: string; dark: boolean }

const COLOURS: Colour[] = [
  { name: "Yellow", body: "#fff4c4", bar: "#f9e98a", sw: "#f7e87a", dark: false },
  { name: "Green", body: "#ddf6d3", bar: "#b3ea9f", sw: "#a5e89c", dark: false },
  { name: "Pink", body: "#fddcef", bar: "#f8abd9", sw: "#f7a8d8", dark: false },
  { name: "Purple", body: "#eddcfb", bar: "#d9b6f8", sw: "#d6b4f7", dark: false },
  { name: "Blue", body: "#d8eefc", bar: "#a7ddff", sw: "#a4dcff", dark: false },
  { name: "Grey", body: "#f1f1f1", bar: "#e2e2e2", sw: "#e0e0e0", dark: false },
  { name: "Charcoal", body: "#3e3e3e", bar: "#2c2c2c", sw: "#707070", dark: true },
];

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const q = new URLSearchParams(location.search);
const kind = q.get("kind") === "folder" ? "folder" : "desktop";
const path = q.get("path") ?? "";
const win = getCurrentWindow();
const menu = $("menu");
const btnMore = $("btn-more");

function applyColour(i: number): void {
  const c = COLOURS[i];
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
    b.addEventListener("click", () => applyColour(i));
    host.append(b);
  });
}

function toggleMenu(open: boolean): void {
  menu.hidden = !open;
  btnMore.setAttribute("aria-expanded", open ? "true" : "false");
}

buildSwatches();
applyColour(0);
$("where").textContent = kind === "folder" ? `Folder: ${path}` : "Desktop note";
$("where").title = $("where").textContent ?? "";
document.title = kind === "folder" ? `Memory Note – ${path.split("\\").pop() || path}` : "Memory Note";

$("btn-add").addEventListener("click", () => void api.newNote(kind === "folder" ? path : undefined));
btnMore.addEventListener("click", (e) => { e.stopPropagation(); toggleMenu(menu.hasAttribute("hidden")); });
$("btn-close").addEventListener("click", () => void win.close());
$("mi-list").addEventListener("click", () => { toggleMenu(false); void api.showNotesList(); });
$("mi-delete").addEventListener("click", () => void win.close());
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
window.addEventListener("blur", () => setFocused(false));

suppressBrowserMenu();
revealWhenReady();
$<HTMLTextAreaElement>("text").focus();
