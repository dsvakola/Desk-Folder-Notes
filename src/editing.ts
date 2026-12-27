// Editing shared by the desktop notes and the strips of a folder pane: text is pasted without
// its formatting, and the formatting there is has shortcuts and menu entries.
import { Menu, type MenuOptions } from "@tauri-apps/api/menu";

export type MenuEntry = NonNullable<MenuOptions["items"]>[number];
type Cmd = "bold" | "italic" | "underline" | "strikeThrough" | "insertUnorderedList" | "insertOrderedList";

const FORMATS: { cmd: Cmd; text: string; key: string; shift: boolean }[] = [
  { cmd: "bold", text: "Bold\tCtrl+B", key: "b", shift: false },
  { cmd: "italic", text: "Italic\tCtrl+I", key: "i", shift: false },
  { cmd: "underline", text: "Underline\tCtrl+U", key: "u", shift: false },
  { cmd: "strikeThrough", text: "Strikethrough\tCtrl+T", key: "t", shift: false },
  { cmd: "insertUnorderedList", text: "Bulleted list\tCtrl+Shift+L", key: "l", shift: true },
  { cmd: "insertOrderedList", text: "Numbered list\tCtrl+Shift+7", key: "7", shift: true },
];

export function caretToEnd(el: HTMLElement): void {
  el.focus();
  const r = document.createRange();
  r.selectNodeContents(el);
  r.collapse(false);
  const sel = window.getSelection();
  sel?.removeAllRanges();
  sel?.addRange(r);
}

function format(el: HTMLElement, cmd: Cmd): void {
  el.focus();
  document.execCommand(cmd); // reports the change as an "input" event, like typing does
}

const insertPlain = (e: Event, from: DataTransfer | null): void => {
  e.preventDefault();
  const t = from?.getData("text/plain") ?? "";
  if (t) document.execCommand("insertText", false, t);
};

/** Gives an editable element plain-text pasting and the formatting shortcuts. */
export function makeEditor(el: HTMLElement): void {
  el.addEventListener("paste", (e) => insertPlain(e, e.clipboardData));
  el.addEventListener("drop", (e) => insertPlain(e, e.dataTransfer));
  el.addEventListener("keydown", (e) => {
    if (!e.ctrlKey || e.altKey) return;
    // With Shift held a digit key names another character, so digits go by the key itself.
    const f = FORMATS.find(
      (x) => x.shift === e.shiftKey && (x.key === e.key.toLowerCase() || `Digit${x.key}` === e.code),
    );
    if (!f) return;
    e.preventDefault();
    format(el, f.cmd);
  });
}

/** The right-click menu of a page's editors. It is made once, on the first right-click, and
    always acts on the editor that was clicked last. */
export class EditorMenu {
  private menu: Promise<Menu> | null = null;
  private target: HTMLElement | null = null;
  /** True while the menu is on screen; it takes the keyboard away from the page meanwhile. */
  open = false;

  /** `more` adds entries after the shared ones; `closed` runs when the menu has gone. */
  constructor(
    private readonly more: (target: () => HTMLElement | null) => MenuEntry[] = () => [],
    private readonly closed: () => void = () => undefined,
  ) {}

  attach(el: HTMLElement): void {
    // The button goes down a moment before the menu is asked for: time to get it ready.
    el.addEventListener("pointerdown", (e) => {
      if (e.button === 2) void this.ready().catch(() => undefined);
    });
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      this.target = el;
      void this.show();
    });
  }

  private ready(): Promise<Menu> {
    this.menu ??= Menu.new({
      items: [
        { item: "Cut" },
        { item: "Copy" },
        { item: "Paste" },
        { item: "SelectAll" },
        { item: "Separator" },
        ...FORMATS.map((f) => ({
          text: f.text,
          action: () => {
            if (this.target) format(this.target, f.cmd);
          },
        })),
        ...this.more(() => this.target),
      ],
    }).catch((e: unknown) => {
      this.menu = null; // the next right-click tries again
      throw e;
    });
    return this.menu;
  }

  private async show(): Promise<void> {
    if (this.open) return;
    this.open = true;
    try {
      await (await this.ready()).popup();
    } catch {
      /* no menu this time */
    } finally {
      this.open = false;
      this.closed();
    }
  }
}
