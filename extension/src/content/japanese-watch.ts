import { JAPANESE_RE, SKIP_TAGS } from "../shared/japanese.ts";

/** Whether `node`, a text node or anything holding some, has Japanese text. */
function hasJapanese(node: Node): boolean {
  if (node.nodeType === Node.TEXT_NODE) {
    return (
      !SKIP_TAGS.has(node.parentElement?.tagName ?? "") &&
      JAPANESE_RE.test(node.nodeValue ?? "")
    );
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return false;
  // Most pages have none at all, and this reads their text in one go.
  if (!JAPANESE_RE.test(node.textContent ?? "")) return false;
  const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    if (hasJapanese(walker.currentNode)) return true;
  }
  return false;
}

/**
 * Calls `found` once, as soon as the page shows Japanese text: at once, or
 * when some is added later. Returns a function that stops waiting.
 */
export function whenJapanese(found: () => void): () => void {
  const root = document.body ?? document.documentElement;
  if (hasJapanese(root)) {
    found();
    return () => {};
  }
  const observer = new MutationObserver((changes) => {
    const japanese = changes.some((c) =>
      c.type === "characterData"
        ? hasJapanese(c.target)
        : [...c.addedNodes].some(hasJapanese),
    );
    if (!japanese) return;
    observer.disconnect();
    found();
  });
  observer.observe(root, { childList: true, characterData: true, subtree: true });
  return () => observer.disconnect();
}
