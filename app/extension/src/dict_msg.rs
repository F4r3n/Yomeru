use serde::Deserialize;
use serde::Serialize;

use async_trait::async_trait;
use examples_types::ExampleEntry;
use jmdict_types::label::WordLabel;
use jmdict_types::WordEntry;
use kanjidic_types::{KanjiEntry, PartInfo, PartSearch, Stroke};
use yomeru_shared::grammar::{GrammarEntry, GrammarSummary, Jlpt, Verdict};
use yomeru_shared::platform::{DictClient, SentenceWord};
pub struct ExtensionDict;

#[derive(Serialize)]
struct WordPayload<'a> {
    word: &'a str,
}

#[derive(Serialize)]
struct WordMaxPayload<'a> {
    word: &'a str,
    max: u8,
}

#[derive(Serialize)]
struct LookupManyPayload<'a> {
    words: &'a [String],
}

#[derive(Serialize)]
struct LookupPrefixPayload<'a> {
    text: &'a str,
    max: u8,
}

#[derive(Serialize)]
struct LookupBySequencePayload<'a> {
    sequences: &'a [u32],
}

#[derive(Deserialize)]
struct LookupBySequenceResp {
    results: Vec<Option<WordEntry>>,
}

#[derive(Deserialize)]
struct WordLabelsResp {
    results: Vec<Option<WordLabel>>,
}

#[derive(Deserialize)]
struct WordEntriesResp {
    entries: Vec<WordEntry>,
}

#[derive(Deserialize)]
struct LookupManyResp {
    results: Vec<Vec<WordEntry>>,
}

#[derive(Deserialize)]
struct LookupPrefixResp {
    results: Vec<WordEntry>,
}

#[derive(Deserialize)]
struct KanjiResp {
    entries: Vec<KanjiEntry>,
}

#[derive(Serialize)]
struct KanjiByPartsPayload<'a> {
    parts: &'a str,
    max: u8,
}

#[derive(Serialize)]
struct KanjiPayload {
    kanji: char,
}

#[derive(Deserialize)]
struct KanjiStrokesResp {
    strokes: Option<Vec<Stroke>>,
}

#[derive(Deserialize)]
struct KanjiPartsResp {
    parts: Vec<PartInfo>,
}

#[derive(Deserialize)]
struct ExamplesResp {
    entries: Vec<ExampleEntry>,
}

#[derive(Serialize)]
struct TextMaxPayload<'a> {
    text: &'a str,
    max: u8,
}

#[derive(Deserialize)]
struct GrammarResp {
    entries: Vec<GrammarEntry>,
}

#[derive(Deserialize)]
struct GrammarBySeqResp {
    results: Vec<Option<GrammarEntry>>,
}

#[derive(Serialize)]
struct GrammarLevelPayload {
    level: Jlpt,
}

#[derive(Deserialize)]
struct GrammarLevelResp {
    points: Vec<GrammarSummary>,
}

#[derive(Serialize)]
struct GrammarCheckPayload<'a> {
    id: &'a str,
    answer: &'a str,
}

#[derive(Deserialize)]
struct GrammarCheckResp {
    verdict: Verdict,
}

#[derive(Serialize)]
struct TextPayload<'a> {
    text: &'a str,
}

#[derive(Deserialize)]
struct SentenceWordsResp {
    words: Vec<SentenceWord>,
}

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl DictClient for ExtensionDict {
    async fn lookup(&self, word: &str) -> Result<Vec<WordEntry>, String> {
        let r: WordEntriesResp =
            crate::send_bg_message("LOOKUP_WORD", WordPayload { word }).await?;
        Ok(r.entries)
    }

    async fn lookup_many(&self, words: &[String]) -> Result<Vec<Vec<WordEntry>>, String> {
        let r: LookupManyResp =
            crate::send_bg_message("LOOKUP_MANY", LookupManyPayload { words }).await?;
        Ok(r.results)
    }

    async fn lookup_by_sequence(
        &self,
        sequences: &[u32],
    ) -> Result<Vec<Option<WordEntry>>, String> {
        let r: LookupBySequenceResp =
            crate::send_bg_message("LOOKUP_BY_SEQUENCE", LookupBySequencePayload { sequences })
                .await?;
        Ok(r.results)
    }

    async fn word_labels(&self, sequences: &[u32]) -> Result<Vec<Option<WordLabel>>, String> {
        let r: WordLabelsResp =
            crate::send_bg_message("WORD_LABELS", LookupBySequencePayload { sequences }).await?;
        Ok(r.results)
    }

    async fn lookup_prefix(&self, text: &str, max: u8) -> Result<Vec<WordEntry>, String> {
        let r: LookupPrefixResp =
            crate::send_bg_message("LOOKUP_PREFIX", LookupPrefixPayload { text, max }).await?;
        Ok(r.results)
    }

    async fn kanji_for(&self, word: &str) -> Result<Vec<KanjiEntry>, String> {
        let r: KanjiResp = crate::send_bg_message("GET_KANJI", WordPayload { word }).await?;
        Ok(r.entries)
    }

    async fn examples_for(&self, word: &str, max: u8) -> Result<Vec<ExampleEntry>, String> {
        let r: ExamplesResp =
            crate::send_bg_message("GET_EXAMPLES", WordMaxPayload { word, max }).await?;
        Ok(r.entries)
    }

    async fn kanji_strokes(&self, kanji: char) -> Result<Option<Vec<Stroke>>, String> {
        let r: KanjiStrokesResp =
            crate::send_bg_message("GET_KANJI_STROKES", KanjiPayload { kanji }).await?;
        Ok(r.strokes)
    }

    async fn kanji_parts(&self) -> Result<Vec<PartInfo>, String> {
        let r: KanjiPartsResp = crate::send_bg_message("GET_KANJI_PARTS", ()).await?;
        Ok(r.parts)
    }

    async fn kanji_with_parts(&self, parts: &str, max: u8) -> Result<PartSearch, String> {
        crate::send_bg_message("KANJI_BY_PARTS", KanjiByPartsPayload { parts, max }).await
    }

    async fn grammar_search(&self, text: &str, max: u8) -> Result<Vec<GrammarEntry>, String> {
        let r: GrammarResp =
            crate::send_bg_message("GRAMMAR_SEARCH", TextMaxPayload { text, max }).await?;
        Ok(r.entries)
    }

    async fn grammar_by_seq(&self, sequences: &[u32]) -> Result<Vec<Option<GrammarEntry>>, String> {
        let r: GrammarBySeqResp =
            crate::send_bg_message("GRAMMAR_BY_SEQUENCE", LookupBySequencePayload { sequences })
                .await?;
        Ok(r.results)
    }

    async fn grammar_level(&self, level: Jlpt) -> Result<Vec<GrammarSummary>, String> {
        let r: GrammarLevelResp =
            crate::send_bg_message("GRAMMAR_LEVEL", GrammarLevelPayload { level }).await?;
        Ok(r.points)
    }

    async fn grammar_check(&self, id: &str, answer: &str) -> Result<Verdict, String> {
        let r: GrammarCheckResp =
            crate::send_bg_message("GRAMMAR_CHECK", GrammarCheckPayload { id, answer }).await?;
        Ok(r.verdict)
    }

    async fn sentence_words(&self, sentence: &str) -> Result<Vec<SentenceWord>, String> {
        let r: SentenceWordsResp =
            crate::send_bg_message("SENTENCE_WORDS", TextPayload { text: sentence }).await?;
        Ok(r.words)
    }
}
