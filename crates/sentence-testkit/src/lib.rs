//! What sentence-core's tests, reports and bench share: the dictionaries,
//! the sentences they read, and helpers to work them out and print them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

use std::fmt::{Display, Write as _};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use grammar_core::{GrammarDict, compile};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The longest text the server's breakdown takes, in chars.
const MAX_TEXT_CHARS: usize = 256;

/// The grammar dictionary, once the `full` JMdict at `JMDICT_BIN` is
/// loaded; `None` without one.
pub fn load_dicts() -> Option<GrammarDict> {
    let path = std::env::var("JMDICT_BIN").ok()?;
    let bytes = std::fs::read(&path)
        .map_err(|e| eprintln!("can't read {path}: {e}"))
        .ok()?;
    jmdict_core::init(&bytes).expect("init: is JMDICT_BIN a `full` build?");
    let toml = std::fs::read_to_string(format!("{ROOT}/data/grammar.toml")).unwrap();
    let compiled = compile(&toml).unwrap();
    Some(GrammarDict::from_bytes(&compiled.bytes).unwrap())
}

/// Every `step`th Tanaka sentence of `examples.utf`, `count` at most.
pub fn tanaka(step: usize, count: usize) -> Vec<String> {
    let text = std::fs::read_to_string(format!("{ROOT}/examples.utf")).unwrap_or_default();
    text.lines()
        .filter_map(|l| l.strip_prefix("A: "))
        .filter_map(|l| l.split('\t').next())
        .step_by(step)
        .take(count)
        .map(str::to_owned)
        .collect()
}

/// The sentences of the hand-marked sets whose file name starts with
/// `prefix` (`data/grammar-*.txt`), in file name order: the line after each
/// `# <id>`.
pub fn marked(prefix: &str) -> Vec<String> {
    let mut paths: Vec<_> = std::fs::read_dir(format!("{ROOT}/data"))
        .map(|d| d.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    paths.retain(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".txt"))
    });
    paths.sort();
    let mut out = Vec::new();
    for p in paths {
        let text = std::fs::read_to_string(&p).unwrap();
        let mut lines = text.lines().map(str::trim);
        while let Some(l) = lines.next() {
            let is_id = l
                .strip_prefix('#')
                .map(str::trim)
                .is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()));
            if is_id && let Some(s) = lines.next() {
                out.push(s.to_owned());
            }
        }
    }
    out
}

/// The news sentences (`data/grammar-news*.txt`) run together into
/// paragraphs of `min_chars` or more, each under the server's limit.
pub fn paragraphs(min_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for s in marked("grammar-news") {
        if cur.chars().count() + s.chars().count() > MAX_TEXT_CHARS {
            cur.clear();
        }
        cur.push_str(&s);
        if cur.chars().count() >= min_chars {
            out.push(std::mem::take(&mut cur));
        }
    }
    out
}

/// `f` of each item, worked out on every core, in the items' order.
pub fn on_all_cores<T: Sync, R: Send + Sync>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let mut done = Vec::new();
    done.resize_with(items.len(), OnceLock::new);
    let next = AtomicUsize::new(0);
    let work = || {
        while let Some((item, slot)) = {
            let i = next.fetch_add(1, Ordering::Relaxed);
            items.get(i).zip(done.get(i))
        } {
            // Each index is handed out once.
            let _ = slot.set(f(item));
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(work);
        }
    });
    done.into_iter().filter_map(OnceLock::into_inner).collect()
}

/// `len` chars of `text` from char `start`.
pub fn cut(text: &str, start: usize, len: usize) -> &str {
    let byte = |s: &str, chars: usize| s.char_indices().nth(chars).map_or(s.len(), |(i, _)| i);
    let rest = text.get(byte(text, start)..).unwrap_or_default();
    rest.get(..byte(rest, len)).unwrap_or_default()
}

/// `items` with `separator` between them.
pub fn joined(items: impl IntoIterator<Item = impl Display>, separator: &str) -> String {
    let mut out = String::new();
    for (i, item) in items.into_iter().enumerate() {
        let _ = write!(out, "{}{item}", if i == 0 { "" } else { separator });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_work_comes_back_in_order() {
        let items: Vec<usize> = (0..1000).collect();
        let doubled = on_all_cores(&items, |n| n * 2);
        assert!(doubled.iter().enumerate().all(|(i, &d)| d == i * 2));
        assert_eq!(doubled.len(), items.len());
    }

    #[test]
    fn text_is_cut_by_chars() {
        assert_eq!(cut("急な資料", 1, 2), "な資");
        assert_eq!(cut("急な資料", 3, 9), "料");
        assert_eq!(cut("急な", 5, 1), "");
        assert_eq!(joined(["急", "な"], "|"), "急|な");
    }
}
