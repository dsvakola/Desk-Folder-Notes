import { LogicalSize } from "@tauri-apps/api/dpi";
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import { StatusBar } from "./statusbar";
import { revealWhenReady, suppressBrowserMenu, escToClose } from "./window";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = new StatusBar($("status"));

const logo = $<HTMLImageElement>("logo");
logo.addEventListener("error", () => (logo.hidden = true));

suppressBrowserMenu();
escToClose();

$("btn-ok").addEventListener("click", () => void getCurrentWindow().close());
$("btn-help").addEventListener("click", () => void api.openHelp());
for (const [id, kind] of [["lnk-web", "website"], ["lnk-mail", "email"]] as const) {
  $(id).addEventListener("click", (e) => {
    e.preventDefault();
    api.openLink(kind).catch((err: unknown) => status.set(api.errorText(err), true));
  });
}

/** Sizes the window to its content (text can be larger with the Windows text-size setting). */
async function fitWindow(): Promise<void> {
  const body = document.querySelector<HTMLElement>(".about-body");
  if (!body) return;
  body.style.flex = "none";
  const need = Math.ceil(body.getBoundingClientRect().height + $("status").getBoundingClientRect().height);
  body.style.flex = "";
  const room = Math.floor(window.screen.availHeight * 0.95);
  const win = getCurrentWindow();
  await win.setSize(new LogicalSize(Math.max(window.innerWidth, 460), Math.min(Math.max(need + 2, 380), room)));
  await win.center();
}

void api.getAppInfo().then(async (i) => {
  $("version").textContent = `Version ${i.version}`;
  $("developers").textContent = i.developers;
  $("lnk-web").textContent = i.website;
  $("lnk-mail").textContent = i.email;
  $("license").textContent = i.license;
  await fitWindow().catch(() => undefined);
  void revealWhenReady();
  $("btn-ok").focus();
});
