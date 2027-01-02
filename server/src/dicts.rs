//! Loads jmdict.bin / kanjidic.bin / examples.bin / grammar.bin at startup.
//! The underlying crates store their parsed state in process-global
//! `OnceCell`s (grammar-core has none: [`grammar`] holds it), so once
//! `init_all` returns successfully the lookup fns can be called from any
//! handler without further plumbing.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use grammar_core::GrammarDict;

use anyhow::{Context, Result};

/// The downloaded dictionaries come from `data_dir`; the files built from the
/// repo's `data/` from `bundled_dir`, so they always match this binary.
pub fn init_all(data_dir: &str, bundled_dir: &str) -> Result<()> {
    let dir = PathBuf::from(data_dir);
    let bundled = PathBuf::from(bundled_dir);
    init_jmdict(&dir.join("jmdict.bin"))?;
    let kanjidic = dir.join("kanjidic.bin");
    init_kanji(
        &std::fs::read(&kanjidic).with_context(|| format!("read {}", kanjidic.display()))?,
        &read_overlay(&bundled.join("kanji-mnemonics.tsv"))?,
        &read_overlay(&bundled.join("part-names.tsv"))?,
    )?;
    init_examples(&dir.join("examples.bin"))?;
    init_grammar(&bundled.join("grammar.bin"))?;
    Ok(())
}

static GRAMMAR: OnceLock<GrammarDict> = OnceLock::new();

/// The grammar dictionary, once [`init_all`] (or a test) loaded it.
pub fn grammar() -> Option<&'static GrammarDict> {
    GRAMMAR.get()
}

static ANALYZER: OnceLock<sentence_core::Analyzer<'static>> = OnceLock::new();

/// The sentence analyzer over [`grammar`], built on first use.
pub fn analyzer() -> Option<&'static sentence_core::Analyzer<'static>> {
    let dict = grammar()?;
    Some(ANALYZER.get_or_init(|| sentence_core::Analyzer::new(dict)))
}

static GRAMMAR_ID: OnceLock<String> = OnceLock::new();

/// An id of the loaded `grammar.bin`, so clients can tell when the points
/// they keep are out of date.
pub fn grammar_id() -> Option<&'static str> {
    GRAMMAR_ID.get().map(String::as_str)
}

/// Loads `grammar.bin` bytes; a second call keeps the first dictionary.
pub fn init_grammar_from_bytes(bytes: &[u8]) -> Result<()> {
    let dict = GrammarDict::from_bytes(bytes).context("init grammar")?;
    let _ = GRAMMAR.set(dict);
    GRAMMAR_ID.get_or_init(|| files_id(&[bytes]));
    Ok(())
}

fn init_grammar(path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    init_grammar_from_bytes(&bytes)
}

static JMDICT_ID: OnceLock<String> = OnceLock::new();

/// The SHA-256 of the loaded `jmdict.bin`, so clients can tell when their
/// cached labels came from another dictionary.
pub fn jmdict_id() -> Option<&'static str> {
    JMDICT_ID.get().map(String::as_str)
}

/// Loads `jmdict.bin` bytes; a second call keeps the first dictionary.
pub fn init_jmdict_from_bytes(bytes: &[u8]) -> Result<()> {
    use sha2::{Digest, Sha256};
    jmdict_core::init(bytes).context("init jmdict")?;
    JMDICT_ID.get_or_init(|| crate::db::hex(&Sha256::digest(bytes)));
    Ok(())
}

fn init_jmdict(path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    init_jmdict_from_bytes(&bytes)
}

static KANJI_ID: OnceLock<String> = OnceLock::new();

/// An id of all that `/api/kanji` answers from, so clients can tell when the
/// entries they keep are out of date: it changes with an edited mnemonic too.
pub fn kanji_id() -> Option<&'static str> {
    KANJI_ID.get().map(String::as_str)
}

/// The SHA-256 of the `files`, and of this server's version: a new one can
/// answer differently from the same files.
fn files_id(files: &[&[u8]]) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for part in [env!("CARGO_PKG_VERSION").as_bytes()].iter().chain(files) {
        // Their lengths too, so text moved from one file to the next counts.
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    crate::db::hex(&hash.finalize())
}

/// Loads `kanjidic.bin` bytes and the files laid over it, each empty when
/// there is none; a second call keeps the first id.
pub fn init_kanji(kanjidic: &[u8], mnemonics: &str, part_names: &str) -> Result<()> {
    kanjidic_core::init_from_bytes(kanjidic).context("init kanjidic")?;
    if !mnemonics.is_empty() {
        kanjidic_core::init_mnemonics(mnemonics).context("init mnemonics")?;
    }
    if !part_names.is_empty() {
        kanjidic_core::init_part_names(part_names).context("init part names")?;
    }
    KANJI_ID.get_or_init(|| files_id(&[kanjidic, mnemonics.as_bytes(), part_names.as_bytes()]));
    Ok(())
}

/// One of the optional files laid over KANJIDIC (mnemonics, part names);
/// empty without it, and lookups just go without.
fn read_overlay(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        read => read.with_context(|| format!("read {}", path.display())),
    }
}

fn init_examples(path: &Path) -> Result<()> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    examples_core::init_from_bytes(&bytes).context("init examples")
}

#[cfg(test)]
mod tests {
    use super::files_id;

    #[test]
    fn the_kanji_id_changes_with_any_of_its_files() {
        let id = files_id(&[b"kanjidic", b"mnemonics", b"names"]);
        assert_eq!(id, files_id(&[b"kanjidic", b"mnemonics", b"names"]));
        for other in [
            files_id(&[b"kanjidic2", b"mnemonics", b"names"]),
            files_id(&[b"kanjidic", b"mnemonics2", b"names"]),
            files_id(&[b"kanjidic", b"mnemonics", b"names2"]),
            files_id(&[b"kanjidic", b"mnemonic", b"snames"]),
        ] {
            assert_ne!(id, other);
        }
    }
}
