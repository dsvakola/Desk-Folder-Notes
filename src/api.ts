// Typed wrappers around every Rust command. Types mirror the Rust structs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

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
export const folderStrips = (path: string): Promise<Note[]> => invoke("folder_strips", { path });
export const addStrip = (path: string, after?: string, colour?: number): Promise<Note> =>
  invoke("add_strip", { path, after: after ?? null, colour: colour ?? null });
export interface PaneInit {
  path: string;
  focus: string | null;
}
export const paneReady = (): Promise<PaneInit> => invoke("pane_ready");
/** Brings this window to the front with the keyboard focus. */
export const paneContentHeight = (height: number): Promise<void> =>
  invoke("pane_content_height", { height });
export const takeFocus = (): Promise<void> => invoke("take_focus");
/** Sends this desktop note behind other windows. */
export const noteToBack = (): Promise<void> => invoke("note_to_back");
export const closeNote = (id: string): Promise<void> => invoke("close_note", { id });
export const deleteNote = (id: string): Promise<void> => invoke("delete_note", { id });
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

export const onNotesChanged = (cb: () => void): Promise<UnlistenFn> =>
  listen("notes-changed", () => cb());

/** Turns a rejected command into a readable sentence. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong.";
}
