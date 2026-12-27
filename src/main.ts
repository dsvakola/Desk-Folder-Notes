// Notes list window: search, a virtual list of notes, settings and the status bar.
import { Menu, MenuItem, CheckMenuItem, PredefinedMenuItem } from "@tauri-apps/api/menu";
import * as api from "./api";
import { colourAt } from "./colours";
import { StatusBar } from "./statusbar";
import { suppressBrowserMenu, escToClose, revealWhenReady } from "./window";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const status = new StatusBar($("status"));
const chkAuto = $<HTMLInputElement>("chk-autostart");
const chkCtx = $<HTMLInputElement>("chk-ctxmenu");
let current: api.Settings | null = null;

// ---- notes list (virtual: only the rows in view exist in the page) ----------
const ROW = 76;
const list = $("list");
const inner = $("list-inner");
const search = $<HTMLInputElement>("search");
let items: api.NoteSummary[] = [];
let total = 0;
let selected = -1;
let pendingDelete: string | null = null;
let trashView = false;
let confirmEmpty = false;

const dateText = (ms: number): string => {
  const d = new Date(ms);
  const now = new Date();
  const same = d.toDateString() === now.toDateString();
  return same
    ? d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleDateString([], { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
};
const folderName = (p: string): string => p.replace(/\\+$/, "").split("\\").pop() || p;

function renderRows(): void {
  const top = list.scrollTop;
  const first = Math.max(0, Math.floor(top / ROW) - 3);
  const last = Math.min(items.length, Math.ceil((top + list.clientHeight) / ROW) + 3);
  inner.style.height = `${items.length * ROW}px`;
  const rows: HTMLElement[] = [];
  for (let i = first; i < last; i++) {
    const n = items[i];
    const c = colourAt(n.colour);
    const row = document.createElement("div");
    row.className = "row" + (i === selected ? " selected" : "");
    row.style.top = `${i * ROW}px`;
    row.style.setProperty("--c", c.bar);
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", i === selected ? "true" : "false");
    row.dataset.index = String(i);
    row.dataset.status = trashView ? "Right-click to restore this note" : "Double-click to show this note";
    const title = document.createElement("div");
    title.className = "row-title";
    title.textContent = n.title || "Empty note";
    if (!n.title) title.classList.add("muted");
    const snip = document.createElement("div");
    snip.className = "row-snippet";
    snip.textContent = n.snippet;
    const meta = document.createElement("div");
    meta.className = "row-meta";
    meta.textContent = trashView
      ? `Deleted ${dateText(n.deleted)} · ${n.kind === "folder" ? folderName(n.path) : "Desktop"}`
      : `${n.kind === "folder" ? folderName(n.path) : "Desktop"} · ${dateText(n.updated)}`;
    row.append(title, snip, meta);
    rows.push(row);
  }
  inner.replaceChildren(...rows);
}

function showList(): void {
  const has = items.length > 0;
  list.hidden = !has;
  $("empty").hidden = has;
  if (!has) {
    const searching = search.value.trim() !== "";
    $("empty-title").textContent = searching ? "No matching notes" : trashView ? "Nothing deleted" : "No notes yet";
    $("empty-hint").hidden = searching || trashView;
  }
  renderRows();
}

async function refresh(): Promise<void> {
  try {
    const q = search.value;
    const [found, all] = await Promise.all([api.listNotes(q, trashView), q.trim() ? api.listNotes("", trashView) : null]);
    items = found;
    total = all ? all.length : found.length;
    if (selected >= items.length) selected = items.length - 1;
    showList();
    $("btn-empty").hidden = !trashView || (items.length === 0 && !q.trim());
    if (q.trim()) status.set(`${items.length} of ${total} notes match`, true);
  } catch (e) {
    status.set(api.errorText(e), true);
  }
}

function select(i: number): void {
  if (!items.length) return;
  selected = Math.max(0, Math.min(items.length - 1, i));
  const top = selected * ROW;
  if (top < list.scrollTop) list.scrollTop = top;
  else if (top + ROW > list.scrollTop + list.clientHeight) list.scrollTop = top + ROW - list.clientHeight;
  paintSelection();
}

/** Marks the selected row in place; rebuilding rows on click would break double-click. */
function paintSelection(): void {
  inner.querySelectorAll<HTMLElement>(".row").forEach((r) => {
    const on = Number(r.dataset.index) === selected;
    r.classList.toggle("selected", on);
    r.setAttribute("aria-selected", on ? "true" : "false");
  });
}

async function openSelected(i = selected): Promise<void> {
  const n = items[i];
  if (!n) return;
  if (trashView) return restoreAt(i);
  try {
    await api.openNote(n.id);
    status.set("Note shown on the screen.", true);
  } catch (e) {
    status.set(api.errorText(e), true);
  }
}

async function restoreAt(i: number): Promise<void> {
  const n = items[i];
  if (!n) return;
  try {
    await api.restoreNote(n.id);
    status.set("Note restored. Find it in Notes.", true);
  } catch (e) {
    status.set(api.errorText(e), true);
  }
}

/** Normal view: moves the note to Recently deleted (no question; it can be restored). */
function deleteAt(i: number): void {
  const n = items[i];
  if (!n) return;
  void api.deleteNote(n.id).then(() => status.set("Note moved to Recently deleted.", true)).catch((e) => status.set(api.errorText(e), true));
}

function askDelete(i: number): void {
  if (!trashView) return deleteAt(i);
  const n = items[i];
  if (!n) return;
  confirmEmpty = false;
  pendingDelete = n.id;
  $("confirm-text").textContent = `Delete “${n.title || "Empty note"}” for good? This cannot be undone.`;
  $("confirm").hidden = false;
  $("confirm-no").focus();
}

function endDelete(): void {
  pendingDelete = null;
  confirmEmpty = false;
  $("confirm").hidden = true;
}

async function noteMenu(i: number, e: MouseEvent): Promise<void> {
  e.preventDefault();
  select(i);
  const m = await Menu.new({
    items: trashView
      ? [
          await MenuItem.new({ text: "Restore", action: () => void restoreAt(i) }),
          await PredefinedMenuItem.new({ item: "Separator" }),
          await MenuItem.new({ text: "Delete permanently", action: () => askDelete(i) }),
        ]
      : [
          await MenuItem.new({ text: "Open", action: () => void openSelected(i) }),
          await PredefinedMenuItem.new({ item: "Separator" }),
          await MenuItem.new({ text: "Delete", action: () => askDelete(i) }),
        ],
  });
  status.set("Choose an action from the menu");
  await m.popup();
  status.idle();
}

function render(s: api.Settings): void {
  current = s;
  chkAuto.checked = s.autostartEnabled;
  chkCtx.checked = s.contextMenuEnabled;
}

async function createNote(): Promise<void> {
  status.set("Creating a new note…");
  try {
    await api.newNote();
    status.set("New note created on the desktop.", true);
  } catch (e) {
    status.set(api.errorText(e), true);
  }
}

async function toggle(kind: "auto" | "ctx", on: boolean): Promise<void> {
  try {
    if (kind === "auto") {
      render(await api.setAutostart(on));
      status.set(on ? "Desk & Folder Notes will start when you sign in." : "Desk & Folder Notes will not start at sign-in.", true);
    } else {
      render(await api.setContextMenu(on));
      status.set(on ? "“New Desk & Folder Note” added to the right-click menu." : "“New Desk & Folder Note” removed from the right-click menu.", true);
    }
  } catch (e) {
    if (current) render(current);
    status.set(api.errorText(e), true);
  }
}

async function showContextMenu(e: MouseEvent): Promise<void> {
  const t = e.target as HTMLElement | null;
  if (t?.closest("input, textarea")) return;
  const row = t?.closest<HTMLElement>(".row");
  if (row) return void noteMenu(Number(row.dataset.index), e);
  e.preventDefault();
  const s = current ?? (await api.getSettings());
  const menu = await Menu.new({
    items: [
      await MenuItem.new({ text: "New Note", accelerator: "Ctrl+N", action: () => void createNote() }),
      await PredefinedMenuItem.new({ item: "Separator" }),
      await CheckMenuItem.new({ text: "Start with Windows", checked: s.autostartEnabled, action: () => void toggle("auto", !s.autostartEnabled) }),
      await CheckMenuItem.new({ text: "Show in right-click menu", checked: s.contextMenuEnabled, action: () => void toggle("ctx", !s.contextMenuEnabled) }),
      await PredefinedMenuItem.new({ item: "Separator" }),
      await MenuItem.new({ text: "Help", accelerator: "F1", action: () => void api.openHelp() }),
      await MenuItem.new({ text: "About Desk && Folder Notes", action: () => void api.openAbout() }),
      await MenuItem.new({ text: "Exit", action: () => void api.quitApp() }),
    ],
  });
  status.set("Choose an action from the menu");
  await menu.popup();
  status.idle();
}

// ---- backup ------------------------------------------------------------------
const chkBackup = $<HTMLInputElement>("chk-backup");

function renderBackup(b: api.BackupInfo): void {
  chkBackup.checked = b.enabled;
  $("backup-path").textContent = b.path;
  $("backup-path").title = b.path;
  $("btn-bk-default").hidden = !b.custom;
  const last = $("backup-last");
  last.classList.toggle("error", b.error !== "");
  last.textContent = b.error
    ? `Backup failed: ${b.error}`
    : b.lastBackup
      ? `Last backup ${dateText(b.lastBackup)}`
      : b.enabled
        ? "Backs up when a note is added and when you sign out or shut down"
        : "Automatic backup is off";
  last.title = last.textContent;
}

async function backupJob(job: Promise<api.BackupInfo>, done: string): Promise<void> {
  try {
    renderBackup(await job);
    status.set(done, true);
  } catch (e) {
    status.set(api.errorText(e), true);
    void api.getBackupInfo().then(renderBackup);
  }
}

async function restoreFromBackup(): Promise<void> {
  try {
    const n = await api.restoreBackup();
    status.set(n > 0 ? `${n} note${n === 1 ? "" : "s"} brought back from the backup.` : "Nothing to bring back: your notes are already as new as the backup.", true);
  } catch (e) {
    status.set(api.errorText(e), true);
  }
}

chkBackup.addEventListener("change", () =>
  void backupJob(api.setBackupEnabled(chkBackup.checked), chkBackup.checked ? "Automatic backup is on." : "Automatic backup is off."));
$("btn-bk-change").addEventListener("click", () => void backupJob(api.chooseBackupFolder(), "Backup folder saved."));
$("btn-bk-default").addEventListener("click", () => void backupJob(api.resetBackupFolder(), "Using the default backup folder."));
$("btn-bk-now").addEventListener("click", () => void backupJob(api.backupNow(), "Backup done."));
$("btn-bk-restore").addEventListener("click", () => void restoreFromBackup());
$("btn-help").addEventListener("click", () => void api.openHelp());
$("btn-about").addEventListener("click", () => void api.openAbout());
void api.getBackupInfo().then(renderBackup);
void api.onBackupChanged(() => void api.getBackupInfo().then(renderBackup));

suppressBrowserMenu();
escToClose();
document.addEventListener("contextmenu", (e) => void showContextMenu(e));
$("btn-new").addEventListener("click", () => void createNote());
chkAuto.addEventListener("change", () => void toggle("auto", chkAuto.checked));
chkCtx.addEventListener("change", () => void toggle("ctx", chkCtx.checked));
list.addEventListener("scroll", renderRows);
window.addEventListener("resize", renderRows);
list.addEventListener("click", (e) => {
  const row = (e.target as HTMLElement).closest<HTMLElement>(".row");
  if (row) select(Number(row.dataset.index));
});
list.addEventListener("dblclick", (e) => {
  const row = (e.target as HTMLElement).closest<HTMLElement>(".row");
  if (row) void openSelected(Number(row.dataset.index));
});
list.addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") { e.preventDefault(); select(selected + 1); }
  else if (e.key === "ArrowUp") { e.preventDefault(); select(selected - 1); }
  else if (e.key === "Home") { e.preventDefault(); select(0); }
  else if (e.key === "End") { e.preventDefault(); select(items.length - 1); }
  else if (e.key === "Enter") { e.preventDefault(); void openSelected(); }
  else if (e.key === "Delete") { e.preventDefault(); askDelete(selected); }
});
let searchTimer = 0;
search.addEventListener("input", () => {
  window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => { list.scrollTop = 0; selected = -1; void refresh(); }, 120);
});
search.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && search.value) { e.stopPropagation(); search.value = ""; void refresh(); }
  else if (e.key === "ArrowDown" && items.length) { e.preventDefault(); list.focus(); select(Math.max(selected, 0)); }
  else if (e.key === "Enter" && items.length) { e.preventDefault(); void openSelected(Math.max(selected, 0)); }
});
$("confirm-yes").addEventListener("click", () => {
  const id = pendingDelete;
  const all = confirmEmpty;
  endDelete();
  const job = all ? api.emptyTrash() : id ? api.purgeNote(id) : null;
  void job?.then(() => status.set("Deleted for good.", true)).catch((e) => status.set(api.errorText(e), true));
});
function setView(trash: boolean): void {
  trashView = trash;
  endDelete();
  $("tab-notes").classList.toggle("active", !trash);
  $("tab-trash").classList.toggle("active", trash);
  $("tab-notes").setAttribute("aria-selected", String(!trash));
  $("tab-trash").setAttribute("aria-selected", String(trash));
  selected = -1;
  list.scrollTop = 0;
  void refresh();
}
$("tab-notes").addEventListener("click", () => setView(false));
$("tab-trash").addEventListener("click", () => setView(true));
$("btn-empty").addEventListener("click", () => {
  pendingDelete = null;
  confirmEmpty = true;
  $("confirm-text").textContent = "Delete every note in Recently deleted for good? This cannot be undone.";
  $("confirm").hidden = false;
  $("confirm-no").focus();
});
$("confirm-no").addEventListener("click", endDelete);
document.addEventListener("keydown", (e) => {
  if (e.key === "F1") {
    e.preventDefault();
    void api.openHelp();
  } else if (e.ctrlKey && e.key.toLowerCase() === "n") {
    e.preventDefault();
    void createNote();
  } else if (e.ctrlKey && e.key.toLowerCase() === "f") {
    e.preventDefault();
    search.focus();
    search.select();
  }
});
void refresh().then(() => revealWhenReady());
// While a note is being typed in, the news comes every few moments: one look is enough.
let newsTimer = 0;
void api.onNotesChanged(() => {
  window.clearTimeout(newsTimer);
  newsTimer = window.setTimeout(() => void refresh(), 200);
});
void api.getSettings().then(render);
void api.onSettingsChanged(render);
