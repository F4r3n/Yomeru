//! What the golden test and the bench share: the dictionaries and the
//! sentences they read.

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

#[allow(dead_code)] // the golden test and the bench need only sentences
/// `f` of each item, worked out on every core, in the items' order.
pub fn on_all_cores<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|s| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(item) = items.get(i) else {
                    return mine;
                };
                mine.push((i, f(item)));
            }
        };
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a worker thread panicked"))
            .collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}
