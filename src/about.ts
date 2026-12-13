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

void api.getAppInfo().then((i) => {
  $("version").textContent = `Version ${i.version}`;
  $("developers").textContent = i.developers;
  $("lnk-web").textContent = i.website;
  $("lnk-mail").textContent = i.email;
  $("license").textContent = i.license;
  revealWhenReady();
  $("btn-ok").focus();
});
