// Typed wrappers around every Rust command. Types mirror the Rust structs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

export interface AppInfo {
  name: string;
  version: string;
  publisher: string;
  developers: string;
  website: string;
  email: string;
  license: string;
}

export interface Settings {
  contextMenuEnabled: boolean;
  autostartEnabled: boolean;
  firstRunDone: boolean;
  backupEnabled: boolean;
  backupPath: string;
}

export interface BackupInfo {
  enabled: boolean;
  /** The folder in use. */
  path: string;
  /** False while the default folder is in use. */
  custom: boolean;
  /** Unix ms of the last backup check; 0 when none yet. */
  lastBackup: number;
  error: string;
}

export type NoteKind = "desktop" | "folder";

export interface Note {
  id: string;
  kind: NoteKind;
  path: string;
  html: string;
  text: string;
  colour: number;
  open: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
  placed: boolean;
  created: number;
  updated: number;
  deleted: number;
}

export interface NoteSummary {
  id: string;
  kind: NoteKind;
  path: string;
  title: string;
  snippet: string;
  colour: number;
  open: boolean;
  updated: number;
  deleted: number;
}

/** What a folder pane shows: the notes of one folder. */
export interface PaneFolder {
  /** Counts up; a smaller number is older news. */
  turn: number;
  /** The folder ("" when the pane has nothing to show). */
  path: string;
  strips: Note[];
  /** The new note that is to get the caret. */
  caret: string | null;
}

export type LinkKind = "website" | "email";

export const getAppInfo = (): Promise<AppInfo> => invoke("get_app_info");
export const getSettings = (): Promise<Settings> => invoke("get_settings");
export const setContextMenu = (enabled: boolean): Promise<Settings> =>
  invoke("set_context_menu", { enabled });
export const setAutostart = (enabled: boolean): Promise<Settings> =>
  invoke("set_autostart", { enabled });
export const newNote = (folder?: string, near?: string): Promise<void> =>
  invoke("new_note", { folder: folder ?? null, near: near ?? null });
export const openNote = (id: string): Promise<void> => invoke("open_note", { id });
export const addStrip = (path: string, after?: string, colour?: number): Promise<Note> =>
  invoke("add_strip", { path, after: after ?? null, colour: colour ?? null });
/** Tells the program that this pane's page is loaded; resolves to what it has to show. */
export const paneReady = (): Promise<PaneFolder> => invoke("pane_ready");
/** The notes of `path` are drawn and need `height` physical pixels: the pane can be shown.
    `caret` is the new note that holds the caret: the pane can be given the keyboard. */
export const paneDrawn = (path: string, height: number, caret: string | null): Promise<void> =>
  invoke("pane_drawn", { path, height, caret });
/** Shows this note's window: in front and ready to type in, or quietly on the desktop. */
export const revealNote = (focus: boolean): Promise<void> => invoke("reveal_note", { focus });
/** Brings this window to the front with the keyboard, unless another program is in use. When
    Windows says that this page has the keyboard, nothing is done, unless it is asked `anew`. */
export const takeFocus = (anew: boolean): Promise<void> => invoke("take_focus", { anew });
/** Sends this desktop note behind other windows. */
export const noteToBack = (): Promise<void> => invoke("note_to_back");
export const closeNote = (id: string): Promise<void> => invoke("close_note", { id });
export const deleteNote = (id: string): Promise<void> => invoke("delete_note", { id });
/** Removes a note for good, provided it has no text. */
export const dropEmptyNote = (id: string): Promise<void> => invoke("drop_empty_note", { id });
export const getNote = (id: string): Promise<Note> => invoke("get_note", { id });
export const saveNoteContent = (id: string, html: string, text: string): Promise<void> =>
  invoke("save_note_content", { id, html, text });
export const setNoteColour = (id: string, colour: number): Promise<void> =>
  invoke("set_note_colour", { id, colour });
export const listNotes = (query = "", deleted = false): Promise<NoteSummary[]> =>
  invoke("list_notes", { query, deleted });
export const restoreNote = (id: string): Promise<void> => invoke("restore_note", { id });
export const purgeNote = (id: string): Promise<void> => invoke("purge_note", { id });
export const emptyTrash = (): Promise<void> => invoke("empty_trash");
export const openAbout = (): Promise<void> => invoke("open_about");
export const openHelp = (): Promise<void> => invoke("open_help");
export const getBackupInfo = (): Promise<BackupInfo> => invoke("get_backup_info");
export const setBackupEnabled = (enabled: boolean): Promise<BackupInfo> =>
  invoke("set_backup_enabled", { enabled });
export const chooseBackupFolder = (): Promise<BackupInfo> => invoke("choose_backup_folder");
export const resetBackupFolder = (): Promise<BackupInfo> => invoke("reset_backup_folder");
export const backupNow = (): Promise<BackupInfo> => invoke("backup_now");
/** Brings back notes from a backup file; resolves to how many were added or updated. */
export const restoreBackup = (): Promise<number> => invoke("restore_backup");
export const showNotesList = (): Promise<void> => invoke("show_notes_list");
export const openLink = (kind: LinkKind): Promise<void> => invoke("open_link", { kind });
export const quitApp = (): Promise<void> => invoke("quit_app");

export const onSettingsChanged = (cb: (s: Settings) => void): Promise<UnlistenFn> =>
  listen<Settings>("settings-changed", (e) => cb(e.payload));

export const onBackupChanged = (cb: () => void): Promise<UnlistenFn> =>
  listen("backup-changed", () => cb());

/** Listens to what is meant for this window alone. (A plain `listen` also hears what is sent to
    the other windows.) */
const listenHere = <T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> =>
  getCurrentWebviewWindow().listen<T>(event, (e) => cb(e.payload));

/** Notes were added, removed or changed (told to the notes list only). */
export const onNotesChanged = (cb: () => void): Promise<UnlistenFn> =>
  listenHere("notes-changed", cb);

/** This desktop note was asked for: it is in front now. */
export const onNoteFocus = (cb: () => void): Promise<UnlistenFn> => listenHere("note-focus", cb);
/** This desktop note was changed elsewhere (a backup was restored). */
export const onNoteChanged = (cb: (n: Note) => void): Promise<UnlistenFn> =>
  listenHere("note-changed", cb);

/** This pane has another folder to show, or the notes of its folder changed. */
export const onPaneFolder = (cb: (f: PaneFolder) => void): Promise<UnlistenFn> =>
  listenHere("pane-folder", cb);
/** The strip with this id was just made; it gets the caret. */
export const onPaneFocus = (cb: (id: string) => void): Promise<UnlistenFn> =>
  listenHere("pane-focus", cb);
/** The Explorer window has gone on to a folder without notes. */
export const onPaneLeft = (cb: () => void): Promise<UnlistenFn> => listenHere("pane-left", cb);

/** Turns a rejected command into a readable sentence. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.";
}
