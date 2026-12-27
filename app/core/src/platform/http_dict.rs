//! [`HttpDict`]: the dictionary asked of the yomeru-server over HTTP.

use examples_types::ExampleEntry;
use grammar_core::{GrammarEntry, GrammarSummary, Jlpt, Verdict};
use jmdict_types::WordEntry;
use jmdict_types::label::WordLabel;
use kanjidic_types::{KanjiEntry, PartInfo, PartSearch, Stroke};
use serde::{Deserialize, Serialize};

use super::{DictClient, SentenceBreakdown, SentenceWord, WordSearch};
use crate::rt;
use crate::settings::default_server_url;
use async_trait::async_trait;
use yomeru_api::{
    DictVersionResponse, ExamplesBody, ExamplesResponse, GrammarBody, GrammarBySeqResponse,
    GrammarCheckBody, GrammarCheckResponse, GrammarLevelBody, GrammarLevelResponse,
    GrammarResponse, KanjiByPartsBody, KanjiPartsResponse, KanjiResponse, KanjiStrokesBody,
    KanjiStrokesResponse, LookupBody, LookupBySequenceBody, LookupBySequenceResponse,
    LookupPrefixBody, LookupPrefixResponse, LookupResponse, SearchBody, SentenceBody,
    SentenceWordsResponse, WordBody, WordLabelsResponse,
};

pub(super) struct HttpDict;

fn api_url(path: &str) -> String {
    let base = default_server_url();
    if base.is_empty() {
        return path.to_string();
    }
    format!("{}{}", base.trim_end_matches('/'), path)
}

async fn post_json<B: Serialize, R: for<'de> Deserialize<'de>>(
    path: &str,
    body: &B,
) -> Result<R, String> {
    let res = rt::post_json(&api_url(path), body, None).await?;
    if !res.ok() {
        return Err(format!("server {}", res.status));
    }
    res.json()
}

#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
impl DictClient for HttpDict {
    async fn lookup(&self, word: &str) -> Result<Vec<WordEntry>, String> {
        let mut results = self.lookup_many(&[word.to_owned()]).await?;
        Ok(results.pop().unwrap_or_default())
    }

    async fn lookup_many(&self, words: &[String]) -> Result<Vec<Vec<WordEntry>>, String> {
        let parsed: LookupResponse = post_json(
            "/api/lookup",
            &LookupBody {
                words: words.to_vec(),
            },
        )
        .await?;
        Ok(parsed.results)
    }

    async fn lookup_by_sequence(
        &self,
        sequences: &[u32],
    ) -> Result<Vec<Option<WordEntry>>, String> {
        let parsed: LookupBySequenceResponse = post_json(
            "/api/lookup-by-sequence",
            &LookupBySequenceBody {
                sequences: sequences.to_vec(),
            },
        )
        .await?;
        Ok(parsed.results)
    }

    async fn dict_id(&self) -> Result<Option<String>, String> {
        let parsed: DictVersionResponse = post_json("/api/dict-version", &()).await?;
        Ok(parsed.jmdict)
    }

    async fn word_labels(&self, sequences: &[u32]) -> Result<Vec<Option<WordLabel>>, String> {
        let parsed: WordLabelsResponse = post_json(
            "/api/word-labels",
            &LookupBySequenceBody {
                sequences: sequences.to_vec(),
            },
        )
        .await?;
        Ok(parsed.results)
    }

    async fn lookup_prefix(&self, text: &str, max: u8) -> Result<Vec<WordEntry>, String> {
        let parsed: LookupPrefixResponse = post_json(
            "/api/lookup-prefix",
            &LookupPrefixBody {
                text: text.to_owned(),
                max,
            },
        )
        .await?;
        Ok(parsed.results)
    }

    /// As JSON rather than in the URL, which servers log: what someone looks
    /// up is theirs.
    async fn search(
        &self,
        texts: &[String],
        max: u8,
        grammar_max: u8,
    ) -> Result<WordSearch, String> {
        let body = SearchBody {
            texts: texts.to_vec(),
            max,
            grammar_max,
        };
        post_json("/api/search", &body).await
    }

    async fn kanji_for(&self, word: &str) -> Result<Vec<KanjiEntry>, String> {
        let parsed: KanjiResponse = post_json(
            "/api/kanji",
            &WordBody {
                word: word.to_owned(),
            },
        )
        .await?;
        Ok(parsed.entries)
    }

    async fn examples_for(&self, word: &str, max: u8) -> Result<Vec<ExampleEntry>, String> {
        let parsed: ExamplesResponse = post_json(
            "/api/examples",
            &ExamplesBody {
                word: word.to_owned(),
                max,
            },
        )
        .await?;
        Ok(parsed.entries)
    }

    async fn kanji_strokes(&self, kanji: char) -> Result<Option<Vec<Stroke>>, String> {
        let parsed: KanjiStrokesResponse =
            post_json("/api/kanji-strokes", &KanjiStrokesBody { kanji }).await?;
        Ok(parsed.strokes)
    }

    async fn kanji_parts(&self) -> Result<Vec<PartInfo>, String> {
        let parsed: KanjiPartsResponse = post_json("/api/kanji-parts", &()).await?;
        Ok(parsed.parts)
    }

    async fn kanji_with_parts(&self, parts: &str, max: u8) -> Result<PartSearch, String> {
        post_json(
            "/api/kanji-by-parts",
            &KanjiByPartsBody {
                parts: parts.to_owned(),
                max,
            },
        )
        .await
    }

    async fn grammar_search(&self, text: &str, max: u8) -> Result<Vec<GrammarEntry>, String> {
        let parsed: GrammarResponse = post_json(
            "/api/grammar",
            &GrammarBody {
                text: text.to_owned(),
                max,
            },
        )
        .await?;
        Ok(parsed.entries)
    }

    async fn grammar_by_seq(&self, sequences: &[u32]) -> Result<Vec<Option<GrammarEntry>>, String> {
        let parsed: GrammarBySeqResponse = post_json(
            "/api/grammar-by-sequence",
            &LookupBySequenceBody {
                sequences: sequences.to_vec(),
            },
        )
        .await?;
        Ok(parsed.results)
    }

    async fn grammar_level(&self, level: Jlpt) -> Result<Vec<GrammarSummary>, String> {
        let parsed: GrammarLevelResponse =
            post_json("/api/grammar-level", &GrammarLevelBody { level }).await?;
        Ok(parsed.points)
    }

    async fn grammar_check(&self, id: &str, answer: &str) -> Result<Verdict, String> {
        let parsed: GrammarCheckResponse = post_json(
            "/api/grammar-check",
            &GrammarCheckBody {
                id: id.to_owned(),
                answer: answer.to_owned(),
            },
        )
        .await?;
        Ok(parsed.verdict)
    }

    async fn sentence_words(&self, sentence: &str) -> Result<Vec<SentenceWord>, String> {
        let parsed: SentenceWordsResponse = post_json(
            "/api/sentence-words",
            &SentenceBody {
                text: sentence.to_owned(),
            },
        )
        .await?;
        Ok(parsed.words)
    }

    fn has_sentence_breakdown(&self) -> bool {
        true
    }

    async fn sentence_breakdown(&self, sentence: &str) -> Result<SentenceBreakdown, String> {
        post_json(
            "/api/sentence-breakdown",
            &SentenceBody {
                text: sentence.to_owned(),
            },
        )
        .await
    }
}
