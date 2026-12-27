use serde::Deserialize;

use async_trait::async_trait;
use examples_types::ExampleEntry;
use jmdict_types::label::WordLabel;
use jmdict_types::WordEntry;
use kanjidic_types::{KanjiEntry, PartInfo, PartSearch, Stroke};
use yomeru_api::{
    ExamplesBody, ExamplesResponse, GrammarBody, GrammarBySeqResponse, GrammarCheckBody,
    GrammarCheckResponse, GrammarLevelBody, GrammarLevelResponse, GrammarResponse,
    KanjiByPartsBody, KanjiPartsResponse, KanjiResponse, KanjiStrokesBody, KanjiStrokesResponse,
    LookupBody, LookupBySequenceBody, LookupBySequenceResponse, LookupPrefixBody,
    LookupPrefixResponse, LookupResponse, SentenceBody, SentenceWordsResponse, WordBody,
    WordLabelsResponse,
};
use yomeru_shared::grammar::{GrammarEntry, GrammarSummary, Jlpt, Verdict};
use yomeru_shared::platform::{DictClient, SentenceWord};
pub struct ExtensionDict;

#[derive(Deserialize)]
struct WordEntriesResp {
    entries: Vec<WordEntry>,
}

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl DictClient for ExtensionDict {
    async fn lookup(&self, word: &str) -> Result<Vec<WordEntry>, String> {
        let r: WordEntriesResp = crate::send_bg_message(
            "LOOKUP_WORD",
            WordBody {
                word: word.to_owned(),
            },
        )
        .await?;
        Ok(r.entries)
    }

    async fn lookup_many(&self, words: &[String]) -> Result<Vec<Vec<WordEntry>>, String> {
        let r: LookupResponse = crate::send_bg_message(
            "LOOKUP_MANY",
            LookupBody {
                words: words.to_vec(),
            },
        )
        .await?;
        Ok(r.results)
    }

    async fn lookup_by_sequence(
        &self,
        sequences: &[u32],
    ) -> Result<Vec<Option<WordEntry>>, String> {
        let r: LookupBySequenceResponse = crate::send_bg_message(
            "LOOKUP_BY_SEQUENCE",
            LookupBySequenceBody {
                sequences: sequences.to_vec(),
            },
        )
        .await?;
        Ok(r.results)
    }

    async fn word_labels(&self, sequences: &[u32]) -> Result<Vec<Option<WordLabel>>, String> {
        let r: WordLabelsResponse = crate::send_bg_message(
            "WORD_LABELS",
            LookupBySequenceBody {
                sequences: sequences.to_vec(),
            },
        )
        .await?;
        Ok(r.results)
    }

    async fn lookup_prefix(&self, text: &str, max: u8) -> Result<Vec<WordEntry>, String> {
        let r: LookupPrefixResponse = crate::send_bg_message(
            "LOOKUP_PREFIX",
            LookupPrefixBody {
                text: text.to_owned(),
                max,
            },
        )
        .await?;
        Ok(r.results)
    }

    async fn kanji_for(&self, word: &str) -> Result<Vec<KanjiEntry>, String> {
        let r: KanjiResponse = crate::send_bg_message(
            "GET_KANJI",
            WordBody {
                word: word.to_owned(),
            },
        )
        .await?;
        Ok(r.entries)
    }

    async fn examples_for(&self, word: &str, max: u8) -> Result<Vec<ExampleEntry>, String> {
        let r: ExamplesResponse = crate::send_bg_message(
            "GET_EXAMPLES",
            ExamplesBody {
                word: word.to_owned(),
                max,
            },
        )
        .await?;
        Ok(r.entries)
    }

    async fn kanji_strokes(&self, kanji: char) -> Result<Option<Vec<Stroke>>, String> {
        let r: KanjiStrokesResponse =
            crate::send_bg_message("GET_KANJI_STROKES", KanjiStrokesBody { kanji }).await?;
        Ok(r.strokes)
    }

    async fn kanji_parts(&self) -> Result<Vec<PartInfo>, String> {
        let r: KanjiPartsResponse = crate::send_bg_message("GET_KANJI_PARTS", ()).await?;
        Ok(r.parts)
    }

    async fn kanji_with_parts(&self, parts: &str, max: u8) -> Result<PartSearch, String> {
        crate::send_bg_message(
            "KANJI_BY_PARTS",
            KanjiByPartsBody {
                parts: parts.to_owned(),
                max,
            },
        )
        .await
    }

    async fn grammar_search(&self, text: &str, max: u8) -> Result<Vec<GrammarEntry>, String> {
        let r: GrammarResponse = crate::send_bg_message(
            "GRAMMAR_SEARCH",
            GrammarBody {
                text: text.to_owned(),
                max,
            },
        )
        .await?;
        Ok(r.entries)
    }

    async fn grammar_by_seq(&self, sequences: &[u32]) -> Result<Vec<Option<GrammarEntry>>, String> {
        let r: GrammarBySeqResponse = crate::send_bg_message(
            "GRAMMAR_BY_SEQUENCE",
            LookupBySequenceBody {
                sequences: sequences.to_vec(),
            },
        )
        .await?;
        Ok(r.results)
    }

    async fn grammar_level(&self, level: Jlpt) -> Result<Vec<GrammarSummary>, String> {
        let r: GrammarLevelResponse =
            crate::send_bg_message("GRAMMAR_LEVEL", GrammarLevelBody { level }).await?;
        Ok(r.points)
    }

    async fn grammar_check(&self, id: &str, answer: &str) -> Result<Verdict, String> {
        let r: GrammarCheckResponse = crate::send_bg_message(
            "GRAMMAR_CHECK",
            GrammarCheckBody {
                id: id.to_owned(),
                answer: answer.to_owned(),
            },
        )
        .await?;
        Ok(r.verdict)
    }

    async fn sentence_words(&self, sentence: &str) -> Result<Vec<SentenceWord>, String> {
        let r: SentenceWordsResponse = crate::send_bg_message(
            "SENTENCE_WORDS",
            SentenceBody {
                text: sentence.to_owned(),
            },
        )
        .await?;
        Ok(r.words)
    }
}
