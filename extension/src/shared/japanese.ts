/**
 * Matches any character `japanese_utils::is_japanese` accepts. Text without
 * one can never contain a dictionary word.
 */
export const JAPANESE_RE =
  /[　-ヿㇰ-ㇿ㐀-䶿一-鿿豈-﫿！-ﾟ￠-￯\u{20000}-\u{2B81F}]/u;

/** Elements whose text isn't shown on the page, or is being typed. */
export const SKIP_TAGS = new Set([
  "SCRIPT",
  "STYLE",
  "NOSCRIPT",
  "TEXTAREA",
  "INPUT",
  "SELECT",
]);
