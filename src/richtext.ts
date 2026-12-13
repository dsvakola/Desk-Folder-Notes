// Safe rich text for notes: only bold, italic, underline, strikethrough, lists and line breaks are kept.
const ALLOWED = new Set(["B", "I", "U", "S", "STRIKE", "DEL", "STRONG", "EM", "UL", "OL", "LI", "BR", "DIV", "P"]);
const NORMALISE: Record<string, string> = { STRONG: "b", EM: "i", STRIKE: "s", DEL: "s" };

/** Returns clean HTML containing only the allowed tags, with no attributes. */
export function sanitize(html: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const out = document.createElement("div");
  const walk = (from: Node, to: Node): void => {
    from.childNodes.forEach((n) => {
      if (n.nodeType === Node.TEXT_NODE) {
        to.appendChild(document.createTextNode(n.textContent ?? ""));
      } else if (n instanceof HTMLElement) {
        if (ALLOWED.has(n.tagName)) {
          const el = document.createElement(NORMALISE[n.tagName] ?? n.tagName.toLowerCase());
          walk(n, el);
          to.appendChild(el);
        } else if (!["SCRIPT", "STYLE", "TEMPLATE"].includes(n.tagName)) {
          walk(n, to); // unknown tag: keep its text, drop the tag
        }
      }
    });
  };
  walk(doc.body, out);
  return out.innerHTML;
}

/** Plain text of an editor, one line per block, for the list and search. */
export function plainText(root: HTMLElement): string {
  return root.innerText.replace(/\r/g, "").replace(/\n{3,}/g, "\n\n").trim();
}
