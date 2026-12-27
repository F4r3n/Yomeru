//! Unauthenticated dictionary endpoints, rate-limited by the shared
//! `lookup_limiter`.
//!
//! Every handler bounds its input before touching the index: these take an
//! unauthenticated request body, so an unbounded list is a free denial of
//! service. The work itself is CPU-bound and in-memory, so it runs through
//! [`super::run_blocking`] rather than holding the async worker.

use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::Instant;

use axum::{
    body::Bytes,
    extract::{ConnectInfo, Json, Query, State},
    http::{HeaderMap, HeaderValue, header::CONTENT_TYPE},
    response::IntoResponse,
};
use examples_types::ExampleEntry;
use jmdict_types::ArchivedWordEntry;
use jmdict_types::label::WordLabel;
use kanjidic_types::{KanjiEntry, PartInfo, PartSearch, Stroke};
use serde::{Deserialize, Serialize};
use tracing::debug;

use super::{ApiError, rate_limit, run_blocking};
use crate::AppState;

// These endpoints are unauthenticated, so the request body is the one input an
// anonymous caller fully controls. Axum's 2 MB default body cap still allows
// tens of thousands of entries per request, and the response is far larger than
// the request that triggers it — so bound the batch explicitly.
//
// The limits are set above real client usage rather than at it: word_list
// resolves an entire deck in one call, so the sequence cap has to clear a large
// collection. Over-limit is a 400 rather than a truncation, because
// `lookup`/`lookup_by_sequence` results are positionally aligned with the
// request and a short response would silently misalign the client's mapping.
const MAX_LOOKUP_WORDS: usize = 1_000;

const MAX_LOOKUP_SEQUENCES: usize = 20_000;

const MAX_QUERY_CHARS: usize = 256;
/// Spellings per search; clients send two at most (hiragana and katakana).
const MAX_SEARCH_TEXTS: usize = 4;
/// The longest production answer checked: a sentence, not a text. The
/// check looks up words at every char, so it grows faster than the answer.
const MAX_ANSWER_CHARS: usize = 100;

/// More parts than any kanji holds: past this the answer is empty anyway.
const MAX_PARTS: usize = 16;

fn too_large(what: &str, got: usize, max: usize) -> ApiError {
    ApiError::BadRequest(format!("{what} too large: {got} (max {max})"))
}

fn bounded_sequences(body: LookupBySequenceBody) -> Result<Vec<u32>, ApiError> {
    let n = body.sequences.len();
    if n > MAX_LOOKUP_SEQUENCES {
        return Err(too_large("sequences", n, MAX_LOOKUP_SEQUENCES));
    }
    Ok(body.sequences)
}

#[derive(Deserialize)]
pub struct LookupBody {
    pub words: Vec<String>,
}

#[derive(Serialize)]
pub struct LookupResponse {
    pub results: Vec<Vec<&'static ArchivedWordEntry>>,
}

/// A search's options, as JSON.
#[derive(Deserialize)]
pub struct SearchBody {
    /// The spellings of what was typed (たべる and タベル for "taberu").
    pub texts: Vec<String>,
    /// Words per prefix.
    #[serde(default = "default_prefix_max")]
    pub max: u8,
    #[serde(default = "default_grammar_max")]
    pub grammar_max: u8,
}

/// [`SearchBody`] in a URL: `?texts=たべる,タベル&max=30&grammar_max=10`.
#[derive(Deserialize)]
pub struct SearchQuery {
    /// Separated by commas.
    pub texts: String,
    #[serde(default = "default_prefix_max")]
    pub max: u8,
    #[serde(default = "default_grammar_max")]
    pub grammar_max: u8,
}

impl From<SearchQuery> for SearchBody {
    fn from(q: SearchQuery) -> Self {
        Self {
            texts: q
                .texts
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect(),
            max: q.max,
            grammar_max: q.grammar_max,
        }
    }
}

#[derive(Serialize)]
pub struct SearchResponse {
    /// The words spelled as typed, aligned with `texts`.
    pub exact: Vec<Vec<&'static ArchivedWordEntry>>,
    /// The words `texts` may be conjugated from.
    pub conjugated: Vec<&'static ArchivedWordEntry>,
    /// The words starting with each text, aligned with `texts`.
    pub prefix: Vec<Vec<&'static ArchivedWordEntry>>,
    /// The grammar points for the first text.
    pub grammar: Vec<std::sync::Arc<grammar_core::GrammarEntry>>,
}

#[derive(Deserialize)]
pub struct LookupBySequenceBody {
    pub sequences: Vec<u32>,
}

#[derive(Serialize)]
pub struct LookupBySequenceResponse {
    pub results: Vec<Option<&'static ArchivedWordEntry>>,
}

#[derive(Serialize)]
pub struct WordLabelsResponse {
    pub results: Vec<Option<WordLabel>>,
}

#[derive(Deserialize)]
pub struct LookupPrefixBody {
    pub text: String,
    #[serde(default = "default_prefix_max")]
    pub max: u8,
}

fn default_prefix_max() -> u8 {
    30
}

#[derive(Serialize)]
pub struct LookupPrefixResponse {
    pub results: Vec<&'static ArchivedWordEntry>,
}

#[derive(Deserialize)]
pub struct KanjiBody {
    pub word: String,
}

#[derive(Serialize)]
pub struct KanjiResponse {
    pub entries: Vec<KanjiEntry>,
}

#[derive(Deserialize)]
pub struct KanjiStrokesBody {
    pub kanji: char,
}

#[derive(Serialize)]
pub struct KanjiStrokesResponse {
    /// `null` for a kanji KanjiVG doesn't draw.
    pub strokes: Option<Vec<Stroke>>,
}

#[derive(Serialize)]
pub struct KanjiPartsResponse {
    pub parts: Vec<PartInfo>,
}

#[derive(Deserialize)]
pub struct KanjiByPartsBody {
    /// The selected parts, one char each.
    pub parts: String,
    #[serde(default = "default_by_parts_max")]
    pub max: u8,
}

fn default_by_parts_max() -> u8 {
    100
}

#[derive(Deserialize)]
pub struct ExamplesBody {
    pub word: String,
    #[serde(default = "default_examples_max")]
    pub max: u8,
}

fn default_examples_max() -> u8 {
    5
}

#[derive(Serialize)]
pub struct ExamplesResponse {
    pub entries: Vec<ExampleEntry>,
}

#[derive(Deserialize)]
pub struct GrammarBody {
    pub text: String,
    #[serde(default = "default_grammar_max")]
    pub max: u8,
}

fn default_grammar_max() -> u8 {
    8
}

#[derive(Serialize)]
pub struct GrammarResponse {
    pub entries: Vec<std::sync::Arc<grammar_core::GrammarEntry>>,
}

#[derive(Deserialize)]
pub struct GrammarLevelBody {
    pub level: grammar_core::Jlpt,
}

#[derive(Serialize)]
pub struct GrammarLevelResponse {
    pub points: Vec<grammar_core::GrammarSummary>,
}

#[derive(Serialize)]
pub struct GrammarBySeqResponse {
    pub results: Vec<Option<std::sync::Arc<grammar_core::GrammarEntry>>>,
}

#[derive(Deserialize)]
pub struct SentenceBody {
    pub text: String,
}

#[derive(Serialize)]
pub struct SentenceWord {
    pub start: usize,
    pub len: usize,
    /// How the text is conjugated (`deinflect::Reason` names).
    pub reasons: Vec<&'static str>,
    pub entry: &'static ArchivedWordEntry,
}

#[derive(Serialize)]
pub struct SentenceWordsResponse {
    pub words: Vec<SentenceWord>,
}

/// One word of a sentence breakdown: where it is, in chars, its dictionary
/// form, how it is conjugated from it (`deinflect::Reason` names) and its
/// entry, if it has one.
#[derive(Serialize)]
pub struct BreakdownWord {
    pub start: usize,
    pub len: usize,
    pub base: String,
    pub reasons: Vec<&'static str>,
    pub entry: Option<&'static ArchivedWordEntry>,
}

/// One grammar point found in a sentence: where it is, its pattern's own
/// text as `[start, len]` pieces, and the points spelled that way.
#[derive(Serialize)]
pub struct BreakdownGrammar {
    pub start: usize,
    pub len: usize,
    pub pieces: Vec<(usize, usize)>,
    pub entries: Vec<std::sync::Arc<grammar_core::GrammarEntry>>,
}

#[derive(Serialize)]
pub struct SentenceBreakdownResponse {
    pub words: Vec<BreakdownWord>,
    pub grammar: Vec<BreakdownGrammar>,
    /// The expressions JMdict lists whole that `words` shows split
    /// (と言った as と|言った).
    pub phrases: Vec<BreakdownWord>,
}

#[derive(Deserialize)]
pub struct GrammarCheckBody {
    /// The point's id.
    pub id: String,
    pub answer: String,
}

#[derive(Serialize)]
pub struct GrammarCheckResponse {
    pub verdict: grammar_core::Verdict,
}

pub async fn lookup_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LookupBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let words = body.words;
    if words.len() > MAX_LOOKUP_WORDS {
        return Err(too_large("words", words.len(), MAX_LOOKUP_WORDS));
    }
    let results = run_blocking("lookup", move || {
        Ok(words.iter().map(|w| jmdict_core::lookup(w)).collect())
    })
    .await?;
    Ok(Json(LookupResponse { results }))
}

pub async fn search_url_handler(
    state: State<AppState>,
    addr: ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<SearchQuery>,
) -> Result<impl IntoResponse, ApiError> {
    search_json_handler(state, addr, headers, Json(query.into())).await
}

/// All the search box shows, in one request: what [`lookup_handler`],
/// [`lookup_prefix_handler`] and [`grammar_handler`] answer apart.
pub async fn search_json_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SearchBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let SearchBody {
        texts,
        max,
        grammar_max,
    } = body;
    if texts.len() > MAX_SEARCH_TEXTS {
        return Err(too_large("texts", texts.len(), MAX_SEARCH_TEXTS));
    }
    for t in &texts {
        let n = t.chars().count();
        if n > MAX_QUERY_CHARS {
            return Err(too_large("text", n, MAX_QUERY_CHARS));
        }
    }
    let found = run_blocking("search", move || {
        Ok(SearchResponse {
            exact: texts.iter().map(|t| jmdict_core::lookup(t)).collect(),
            conjugated: deinflect::base_forms(&texts)
                .iter()
                .flat_map(|t| jmdict_core::lookup(t))
                .collect(),
            prefix: texts
                .iter()
                .map(|t| jmdict_core::lookup_prefix(t, max))
                .collect(),
            grammar: texts
                .first()
                .zip(crate::dicts::grammar())
                .map(|(t, d)| d.search(t, usize::from(grammar_max)))
                .unwrap_or_default(),
        })
    })
    .await?;
    Ok(Json(found))
}

pub async fn lookup_by_sequence_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LookupBySequenceBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let sequences = bounded_sequences(body)?;
    let results = run_blocking("lookup_by_sequence", move || {
        Ok(sequences
            .iter()
            .map(|s| jmdict_core::lookup_by_sequence(*s))
            .collect())
    })
    .await?;
    Ok(Json(LookupBySequenceResponse { results }))
}

/// [`lookup_by_sequence_handler`] with only what a list row shows: a deck
/// of thousands of words in a fraction of the bytes.
pub async fn word_labels_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LookupBySequenceBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let sequences = bounded_sequences(body)?;
    let results = run_blocking("word_labels", move || {
        Ok(sequences
            .iter()
            .map(|&s| {
                jmdict_core::word_label(s).unwrap_or_else(|e| {
                    tracing::warn!("word_labels: decoding entry {s}: {e}");
                    None
                })
            })
            .collect())
    })
    .await?;
    Ok(Json(WordLabelsResponse { results }))
}

pub async fn lookup_prefix_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LookupPrefixBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let text = body.text;
    if text.chars().count() > MAX_QUERY_CHARS {
        return Err(too_large("text", text.chars().count(), MAX_QUERY_CHARS));
    }
    let max = body.max;
    let results = run_blocking("lookup_prefix", move || {
        Ok(jmdict_core::lookup_prefix(&text, max))
    })
    .await?;
    Ok(Json(LookupPrefixResponse { results }))
}

pub async fn kanji_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<KanjiBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let word = body.word;
    if word.chars().count() > MAX_QUERY_CHARS {
        return Err(too_large("word", word.chars().count(), MAX_QUERY_CHARS));
    }
    let entries = run_blocking("kanji_lookup", move || {
        Ok(kanjidic_core::lookup_many(&word))
    })
    .await?;
    Ok(Json(KanjiResponse { entries }))
}

pub async fn kanji_strokes_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<KanjiStrokesBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let strokes = kanjidic_core::strokes_for(body.kanji);
    Ok(Json(KanjiStrokesResponse { strokes }))
}

#[derive(Serialize)]
pub struct DictVersionResponse {
    /// See [`crate::dicts::jmdict_id`].
    pub jmdict: Option<&'static str>,
}

/// Which dictionary this server answers from, so a client can drop labels
/// it cached from another one.
pub async fn dict_version_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    Ok(Json(DictVersionResponse {
        jmdict: crate::dicts::jmdict_id(),
    }))
}

pub async fn kanji_parts_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    static CACHE: OnceLock<Bytes> = OnceLock::new();
    let json = match CACHE.get() {
        Some(json) => json.clone(),
        None => {
            run_blocking("kanji_parts", || {
                let parts = kanjidic_core::parts();
                let loaded = !parts.is_empty();
                let json = Bytes::from(serde_json::to_vec(&KanjiPartsResponse { parts })?);
                Ok(keep_if(loaded, &CACHE, json))
            })
            .await?
        }
    };
    Ok(json_bytes(json))
}

/// `json`, kept in `cache` for the next requests once the dictionary it came
/// from is loaded: before that (some tests) it's empty and mustn't stick.
fn keep_if(loaded: bool, cache: &'static OnceLock<Bytes>, json: Bytes) -> Bytes {
    if loaded {
        cache.get_or_init(|| json).clone()
    } else {
        json
    }
}

/// A JSON body already serialized, as [`Json`] would send it.
fn json_bytes(json: Bytes) -> impl IntoResponse {
    (
        [(CONTENT_TYPE, HeaderValue::from_static("application/json"))],
        json,
    )
}

pub async fn kanji_by_parts_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<KanjiByPartsBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let parts: Vec<char> = body.parts.chars().collect();
    if parts.len() > MAX_PARTS {
        return Err(too_large("parts", parts.len(), MAX_PARTS));
    }
    let max = usize::from(body.max);
    let result: PartSearch = run_blocking("kanji_by_parts", move || {
        Ok(kanjidic_core::kanji_with_parts(&parts, max))
    })
    .await?;
    Ok(Json(result))
}

pub async fn examples_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ExamplesBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let word = body.word;
    if word.chars().count() > MAX_QUERY_CHARS {
        return Err(too_large("word", word.chars().count(), MAX_QUERY_CHARS));
    }
    let max = body.max as usize;
    let entries = run_blocking("examples_lookup", move || {
        Ok(examples_core::lookup(&word, max))
    })
    .await?;
    Ok(Json(ExamplesResponse { entries }))
}

/// The grammar points the Lookup page's search shows for `text`.
pub async fn grammar_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<GrammarBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let text = body.text;
    if text.chars().count() > MAX_QUERY_CHARS {
        return Err(too_large("text", text.chars().count(), MAX_QUERY_CHARS));
    }
    let max = usize::from(body.max);
    let entries = run_blocking("grammar_search", move || {
        Ok(crate::dicts::grammar()
            .map(|d| d.search(&text, max))
            .unwrap_or_default())
    })
    .await?;
    Ok(Json(GrammarResponse { entries }))
}

/// The points grammar cards with these `sequence`s review, aligned with the
/// request; `null` for a point that left the dictionary.
pub async fn grammar_by_sequence_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LookupBySequenceBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let sequences = bounded_sequences(body)?;
    let results = run_blocking("grammar_by_sequence", move || {
        let dict = crate::dicts::grammar();
        Ok(sequences
            .iter()
            .map(|&s| dict.and_then(|d| d.by_seq(s)))
            .collect())
    })
    .await?;
    Ok(Json(GrammarBySeqResponse { results }))
}

/// The points of a level in study order, for the Grammar page.
pub async fn grammar_level_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<GrammarLevelBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    // One answer per level, fixed for the life of the process.
    static CACHE: [OnceLock<Bytes>; grammar_core::Jlpt::ALL.len()] =
        [const { OnceLock::new() }; grammar_core::Jlpt::ALL.len()];
    // One slot per level, so never None.
    let cache = CACHE.get(body.level as usize).ok_or(ApiError::Internal)?;
    let json = match cache.get() {
        Some(json) => json.clone(),
        None => {
            run_blocking("grammar_level", move || {
                let dict = crate::dicts::grammar();
                let points = dict.map(|d| d.level(body.level)).unwrap_or_default();
                let json = Bytes::from(serde_json::to_vec(&GrammarLevelResponse { points })?);
                Ok(keep_if(dict.is_some(), cache, json))
            })
            .await?
        }
    };
    Ok(json_bytes(json))
}

/// Whether a typed production answer uses the point `id`. Only the web app
/// asks: it has no dictionaries of its own. The verdict is a help for the
/// user's rating, so it is never kept or checked again.
pub async fn grammar_check_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<GrammarCheckBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let GrammarCheckBody { id, answer } = body;
    let chars = answer.chars().count();
    if chars > MAX_ANSWER_CHARS {
        return Err(too_large("answer", chars, MAX_ANSWER_CHARS));
    }
    // On the breakdown when JMdict is loaded; the plain search otherwise.
    let verdict = run_blocking("grammar_check", move || {
        let vocab = grammar_core::JmdictVocabulary;
        // An id this build doesn't know grades like a point with no entry.
        let Some(id) = grammar_core::PointId::parse(&id) else {
            return Ok(grammar_core::Verdict::SelfGraded);
        };
        Ok(match crate::dicts::analyzer() {
            Some(a) if jmdict_core::dictionary::is_loaded() => a.check_answer(id, &answer, &vocab),
            _ => crate::dicts::grammar().map_or(grammar_core::Verdict::SelfGraded, |d| {
                d.check_answer(id, &answer, &vocab)
            }),
        })
    })
    .await?;
    Ok(Json(GrammarCheckResponse { verdict }))
}

/// The words of a sentence, for a production card's vocabulary hint.
pub async fn sentence_words_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SentenceBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let text = body.text;
    if text.chars().count() > MAX_QUERY_CHARS {
        return Err(too_large("text", text.chars().count(), MAX_QUERY_CHARS));
    }
    let words = run_blocking("sentence_words", move || {
        Ok(jmdict_core::vocab::sentence_words(&text)
            .into_iter()
            .map(|w| SentenceWord {
                start: w.start,
                len: w.len,
                reasons: w.reason_names(),
                entry: w.entry,
            })
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(Json(SentenceWordsResponse { words }))
}

/// A sentence read into its words and the grammar they make up, for the
/// Lookup page's Sentence tab.
pub async fn sentence_breakdown_handler(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SentenceBody>,
) -> Result<impl IntoResponse, ApiError> {
    rate_limit(&state, &state.lookup_limiter, addr, &headers)?;
    let text = body.text;
    if text.chars().count() > MAX_QUERY_CHARS {
        return Err(too_large("text", text.chars().count(), MAX_QUERY_CHARS));
    }
    // Timed in parts for the debug log: on a two-core host, the wait for
    // the blocking thread, the analysis and the JSON compete for the cores.
    // RUST_LOG=info,yomeru_server::api::lookup=debug shows it.
    let received = Instant::now();
    let json = run_blocking("sentence_breakdown", move || {
        let queued = received.elapsed();
        let started = Instant::now();
        let response = sentence_breakdown(&text);
        let analyzed = started.elapsed();
        let started = Instant::now();
        let json = serde_json::to_vec(&response)?;
        debug!(
            chars = text.chars().count(),
            words = response.words.len(),
            grammar = response.grammar.len(),
            bytes = json.len(),
            queued_us = queued.as_micros(),
            analyze_us = analyzed.as_micros(),
            serialize_us = started.elapsed().as_micros(),
            "sentence breakdown"
        );
        Ok(Bytes::from(json))
    })
    .await?;
    Ok(json_bytes(json))
}

/// The breakdown of `text`. Without the grammar dictionary, the words
/// alone; without JMdict, nothing (the analyzer would read every char as an
/// unknown word).
fn sentence_breakdown(text: &str) -> SentenceBreakdownResponse {
    let word = |w: jmdict_core::segment::Word| BreakdownWord {
        start: w.start,
        len: w.len,
        reasons: sentence_core::reason_names(w.reasons),
        base: w.base,
        entry: w.entry,
    };
    let analyzer = crate::dicts::analyzer().filter(|_| jmdict_core::dictionary::is_loaded());
    let Some(analyzer) = analyzer else {
        let words = if jmdict_core::dictionary::is_loaded() {
            jmdict_core::segment::segment(text)
        } else {
            Vec::new()
        };
        return SentenceBreakdownResponse {
            words: words.into_iter().map(word).collect(),
            grammar: Vec::new(),
            phrases: Vec::new(),
        };
    };
    let b = analyzer.analyze(text);
    SentenceBreakdownResponse {
        words: b.words.into_iter().map(word).collect(),
        phrases: b.phrases.into_iter().map(word).collect(),
        grammar: b
            .grammar
            .into_iter()
            .map(|m| BreakdownGrammar {
                start: m.start,
                len: m.len,
                pieces: m.pieces,
                entries: m.entries,
            })
            .collect(),
    }
}
