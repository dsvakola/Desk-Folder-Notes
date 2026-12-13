import * as api from "./api";
import { StatusBar } from "./statusbar";
import { escToClose, revealWhenReady, suppressBrowserMenu } from "./window";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = new StatusBar($("status"));

suppressBrowserMenu();
escToClose();

// Contents list: jump to a section inside this page only.
for (const a of document.querySelectorAll<HTMLAnchorElement>(".help-toc a")) {
  a.dataset.status = `Go to “${a.textContent ?? ""}”`;
  a.addEventListener("click", (e) => {
    e.preventDefault();
    document.querySelector(a.getAttribute("href") ?? "")?.scrollIntoView({ behavior: "smooth", block: "start" });
  });
}
for (const a of document.querySelectorAll<HTMLAnchorElement>(".help-body a[href^='#']:not([id])")) {
  a.addEventListener("click", (e) => {
    e.preventDefault();
    document.querySelector(a.getAttribute("href") ?? "")?.scrollIntoView({ behavior: "smooth", block: "start" });
  });
}
for (const [id, kind] of [["lnk-web", "website"], ["lnk-mail", "email"]] as const) {
  $(id).addEventListener("click", (e) => {
    e.preventDefault();
    api.openLink(kind).catch((err: unknown) => status.set(api.errorText(err), true));
  });
}
document.addEventListener("keydown", (e) => {
  if (e.key === "F1") e.preventDefault();
});
void revealWhenReady().then(() => $("help-body").focus());
