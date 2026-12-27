use crate::reason::{Reason, Reasons};

pub struct Rule {
    pub suffix_in: &'static str,
    pub suffix_out: &'static str,
    /// What the suffix means: 食べなかった → 食べる is negative and past.
    pub reasons: Reasons,
    /// What the char before the suffix must be, when not anything.
    pub after: Option<fn(char) -> bool>,
}

macro_rules! rule {
    ($in:expr, $out:expr, $($reason:ident),+) => {
        Rule {
            suffix_in: $in,
            suffix_out: $out,
            reasons: Reasons::of(&[$(Reason::$reason),+]),
            after: None,
        }
    };
}

/// [`rule!`] for a suffix only after a char `$after` accepts.
macro_rules! rule_after {
    ($after:expr, $in:expr, $out:expr, $($reason:ident),+) => {
        Rule {
            suffix_in: $in,
            suffix_out: $out,
            reasons: Reasons::of(&[$(Reason::$reason),+]),
            after: Some($after),
        }
    };
}

/// What a て-form's て follows: っ (走って), an ichidan stem's e- or i-row
/// kana or kanji (食べて, 起きて, 見て), the い and し of godan く and す
/// (書いて, 話して, both i-row). Not す or あ: すてる and あてる are verbs.
fn before_te(c: char) -> bool {
    c == 'っ' || "いきぎしじちぢにひびぴみりえけげせぜてでねへべぺめれ".contains(c) || is_kanji(c)
}

/// What the とる of 知っとる (知っている) follows: as [`before_te`], but not
/// け or じ, since 受けとる and 感じとる are 受け取る and 感じ取る.
fn before_toru(c: char) -> bool {
    before_te(c) && !matches!(c, 'け' | 'じ')
}

/// What an ichidan stem ends on: an e- or i-row kana, or a kanji (見よ,
/// 食べよ; not す of ですよ).
fn ichidan_stem_end(c: char) -> bool {
    "いきぎしじちぢにひびぴみりえけげせぜてでねへべぺめれ".contains(c) || is_kanji(c)
}

/// What an aru verb's stem ends on: なさ, くださ, おっしゃ, ござ, 仰.
fn aru_stem_end(c: char) -> bool {
    matches!(c, 'さ' | 'ゃ' | 'ざ') || is_kanji(c)
}

/// What a で-form's で follows: ん (読んで), い (泳いで).
fn before_de(c: char) -> bool {
    matches!(c, 'ん' | 'い')
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '々')
}

pub static RULES: &[Rule] = &[
    // ── Irregular 行く ────────────────────────────────────────────────────
    // Its te/ta forms take っ instead of the い every other く-verb gets, so
    // the generic rules can't reach it — and the first candidate to hit the
    // dictionary wins, so without these 行った resolves through った→る to
    // 行る (an alternate spelling of やる). Kanji-only: kana いって is just as
    // often 言って.
    rule!("行って", "行く", TeForm),
    rule!("行った", "行く", Past),
    rule!("行っている", "行く", Progressive),
    rule!("行っていた", "行く", Progressive, Past),
    rule!("行ったら", "行く", Tara),
    rule!("行ったり", "行く", Tari),
    // ── Ichidan (v1): stem + る ────────────────────────────────────────────
    rule!("ない", "る", Negative),
    rule!("なかった", "る", Negative, Past),
    rule!("ません", "る", Polite, Negative),
    rule!("ませんでした", "る", Polite, Negative, Past),
    rule!("ます", "る", Polite),
    rule!("ました", "る", Polite, Past),
    rule!("て", "る", TeForm),
    rule!("た", "る", Past),
    rule!("たら", "る", Tara),
    rule!("たり", "る", Tari),
    rule!("れば", "る", Conditional),
    rule!("られる", "る", Passive, Potential),
    rule!("られない", "る", Passive, Potential, Negative),
    rule!("られた", "る", Passive, Potential, Past),
    rule!("させる", "る", Causative),
    rule!("させない", "る", Causative, Negative),
    rule!("させた", "る", Causative, Past),
    rule!("させられる", "る", Causative, Passive),
    rule!("ろ", "る", Imperative),
    rule_after!(ichidan_stem_end, "よ", "る", Imperative),
    rule!("よう", "る", Volitional),
    // ましょう → ます, then the polite rules of every verb class.
    rule!("ましょう", "ます", Volitional),
    // ございません → ございます, the one ます word JMdict lists.
    rule!("ません", "ます", Negative),
    rule!("ませんでした", "ます", Negative, Past),
    rule!("たい", "る", Desiderative),
    rule!("たかった", "る", Desiderative, Past),
    rule!("たくない", "る", Desiderative, Negative),
    rule!("ている", "る", Progressive),
    rule!("ていた", "る", Progressive, Past),
    rule!("ています", "る", Progressive, Polite),
    rule!("ていました", "る", Progressive, Polite, Past),
    rule!("ていて", "る", Progressive, TeForm),
    rule!("ていない", "る", Progressive, Negative),
    rule!("ていなかった", "る", Progressive, Negative, Past),
    rule!("ておく", "る", TeOku),
    rule!("てしまう", "る", Completion),
    rule!("てしまった", "る", Completion, Past),
    rule!("てしまって", "る", Completion, TeForm),
    rule!("てみる", "る", TryDoing),
    rule!("てみた", "る", TryDoing, Past),
    rule!("てくる", "る", TeKuru),
    rule!("ていく", "る", TeIku),
    rule!("てある", "る", TeAru),
    rule!("てほしい", "る", TeHoshii),
    // Literary negative 〜ず (headlines, set phrases: 足りず, 食べず). ずに
    // ("without doing") chains through ず so every verb class gets it.
    rule!("ず", "る", Negative, Literary),
    rule!("ずに", "ず", WithoutDoing),
    rule!("なさい", "る", Nasai),
    // ── Godan: negative (a-stem) ──────────────────────────────────────────
    rule!("かない", "く", Negative),
    rule!("がない", "ぐ", Negative),
    rule!("さない", "す", Negative),
    rule!("たない", "つ", Negative),
    rule!("なない", "ぬ", Negative),
    rule!("ばない", "ぶ", Negative),
    rule!("まない", "む", Negative),
    rule!("らない", "る", Negative),
    rule!("わない", "う", Negative),
    // ── Godan: negative past ──────────────────────────────────────────────
    rule!("かなかった", "く", Negative, Past),
    rule!("がなかった", "ぐ", Negative, Past),
    rule!("さなかった", "す", Negative, Past),
    rule!("たなかった", "つ", Negative, Past),
    rule!("ななかった", "ぬ", Negative, Past),
    rule!("ばなかった", "ぶ", Negative, Past),
    rule!("まなかった", "む", Negative, Past),
    rule!("らなかった", "る", Negative, Past),
    rule!("わなかった", "う", Negative, Past),
    // ── Godan: literary negative 〜ず (a-stem) ─────────────────────────────
    rule!("かず", "く", Negative, Literary),
    rule!("がず", "ぐ", Negative, Literary),
    rule!("さず", "す", Negative, Literary),
    rule!("たず", "つ", Negative, Literary),
    rule!("なず", "ぬ", Negative, Literary),
    rule!("ばず", "ぶ", Negative, Literary),
    rule!("まず", "む", Negative, Literary),
    rule!("らず", "る", Negative, Literary),
    rule!("わず", "う", Negative, Literary),
    // ── Godan: te-form ────────────────────────────────────────────────────
    rule!("いて", "く", TeForm),
    rule!("いで", "ぐ", TeForm),
    rule!("して", "す", TeForm),
    rule!("って", "つ", TeForm),
    rule!("んで", "ぬ", TeForm),
    rule!("んで", "ぶ", TeForm),
    rule!("んで", "む", TeForm),
    rule!("って", "る", TeForm),
    rule!("って", "う", TeForm),
    // ── Godan: past (ta-form) ─────────────────────────────────────────────
    rule!("いた", "く", Past),
    rule!("いだ", "ぐ", Past),
    rule!("した", "す", Past),
    rule!("った", "つ", Past),
    rule!("んだ", "ぬ", Past),
    rule!("んだ", "ぶ", Past),
    rule!("んだ", "む", Past),
    rule!("った", "る", Past),
    rule!("った", "う", Past),
    // ── Godan: たら, たり ───────────────────────────────────────────────────
    rule!("いたら", "く", Tara),
    rule!("いだら", "ぐ", Tara),
    rule!("したら", "す", Tara),
    rule!("ったら", "つ", Tara),
    rule!("んだら", "ぬ", Tara),
    rule!("んだら", "ぶ", Tara),
    rule!("んだら", "む", Tara),
    rule!("ったら", "る", Tara),
    rule!("ったら", "う", Tara),
    rule!("いたり", "く", Tari),
    rule!("いだり", "ぐ", Tari),
    rule!("したり", "す", Tari),
    rule!("ったり", "つ", Tari),
    rule!("んだり", "ぬ", Tari),
    rule!("んだり", "ぶ", Tari),
    rule!("んだり", "む", Tari),
    rule!("ったり", "る", Tari),
    rule!("ったり", "う", Tari),
    // Kansai's ウ音便: 買うた, 言うて; もろた (もらった), わろた.
    rule!("うた", "う", Past),
    rule!("うて", "う", TeForm),
    rule!("ろた", "らう", Past),
    rule!("ろて", "らう", TeForm),
    // ── Godan: polite (i-stem + ます) ─────────────────────────────────────
    rule!("きます", "く", Polite),
    rule!("ぎます", "ぐ", Polite),
    rule!("します", "す", Polite),
    rule!("ちます", "つ", Polite),
    rule!("にます", "ぬ", Polite),
    rule!("びます", "ぶ", Polite),
    rule!("みます", "む", Polite),
    rule!("ります", "る", Polite),
    rule!("います", "う", Polite),
    // ── Godan: polite negative ────────────────────────────────────────────
    rule!("きません", "く", Polite, Negative),
    rule!("ぎません", "ぐ", Polite, Negative),
    rule!("しません", "す", Polite, Negative),
    rule!("ちません", "つ", Polite, Negative),
    rule!("にません", "ぬ", Polite, Negative),
    rule!("びません", "ぶ", Polite, Negative),
    rule!("みません", "む", Polite, Negative),
    rule!("りません", "る", Polite, Negative),
    rule!("いません", "う", Polite, Negative),
    // ── Godan: polite past ────────────────────────────────────────────────
    rule!("きました", "く", Polite, Past),
    rule!("ぎました", "ぐ", Polite, Past),
    rule!("しました", "す", Polite, Past),
    rule!("ちました", "つ", Polite, Past),
    rule!("にました", "ぬ", Polite, Past),
    rule!("びました", "ぶ", Polite, Past),
    rule!("みました", "む", Polite, Past),
    rule!("りました", "る", Polite, Past),
    rule!("いました", "う", Polite, Past),
    // ── Godan: polite past negative ───────────────────────────────────────
    rule!("きませんでした", "く", Polite, Negative, Past),
    rule!("ぎませんでした", "ぐ", Polite, Negative, Past),
    rule!("しませんでした", "す", Polite, Negative, Past),
    rule!("ちませんでした", "つ", Polite, Negative, Past),
    rule!("にませんでした", "ぬ", Polite, Negative, Past),
    rule!("びませんでした", "ぶ", Polite, Negative, Past),
    rule!("みませんでした", "む", Polite, Negative, Past),
    rule!("りませんでした", "る", Polite, Negative, Past),
    rule!("いませんでした", "う", Polite, Negative, Past),
    // ── Godan aru (なさる, くださる): its i-row kana is い ──────────────────
    rule_after!(aru_stem_end, "います", "る", Polite),
    rule_after!(aru_stem_end, "いません", "る", Polite, Negative),
    rule_after!(aru_stem_end, "いました", "る", Polite, Past),
    rule_after!(aru_stem_end, "いませんでした", "る", Polite, Negative, Past),
    // ── Godan: imperative (e-stem) ────────────────────────────────────────
    rule!("け", "く", Imperative),
    rule!("げ", "ぐ", Imperative),
    rule!("せ", "す", Imperative),
    rule!("ね", "ぬ", Imperative),
    rule!("べ", "ぶ", Imperative),
    rule!("め", "む", Imperative),
    rule!("れ", "る", Imperative),
    rule!("え", "う", Imperative),
    // ── Godan: volitional (o-stem + う) ───────────────────────────────────
    rule!("こう", "く", Volitional),
    rule!("ごう", "ぐ", Volitional),
    rule!("そう", "す", Volitional),
    rule!("とう", "つ", Volitional),
    rule!("のう", "ぬ", Volitional),
    rule!("ぼう", "ぶ", Volitional),
    rule!("もう", "む", Volitional),
    rule!("ろう", "る", Volitional),
    rule!("おう", "う", Volitional),
    // ── Godan: potential (e-stem + る) ────────────────────────────────────
    rule!("ける", "く", Potential),
    rule!("げる", "ぐ", Potential),
    rule!("せる", "す", Potential),
    rule!("てる", "つ", Potential),
    rule!("ねる", "ぬ", Potential),
    rule!("べる", "ぶ", Potential),
    rule!("める", "む", Potential),
    rule!("れる", "る", Potential),
    rule!("える", "う", Potential),
    // ── Godan: passive (a-stem + れる) ────────────────────────────────────
    rule!("かれる", "く", Passive),
    rule!("がれる", "ぐ", Passive),
    rule!("される", "す", Passive),
    rule!("たれる", "つ", Passive),
    rule!("なれる", "ぬ", Passive),
    rule!("ばれる", "ぶ", Passive),
    rule!("まれる", "む", Passive),
    rule!("われる", "う", Passive),
    // ── Godan: causative (a-stem + せる) ──────────────────────────────────
    rule!("かせる", "く", Causative),
    rule!("がせる", "ぐ", Causative),
    rule!("たせる", "つ", Causative),
    rule!("なせる", "ぬ", Causative),
    rule!("ばせる", "ぶ", Causative),
    rule!("ませる", "む", Causative),
    rule!("らせる", "る", Causative),
    rule!("わせる", "う", Causative),
    // ── Godan: short causative-passive (a-stem + される) ──────────────────
    // 待たされる, 飲まされる. す-verbs take the long させられる only.
    rule!("かされる", "く", Causative, Passive),
    rule!("がされる", "ぐ", Causative, Passive),
    rule!("たされる", "つ", Causative, Passive),
    rule!("なされる", "ぬ", Causative, Passive),
    rule!("ばされる", "ぶ", Causative, Passive),
    rule!("まされる", "む", Causative, Passive),
    rule!("らされる", "る", Causative, Passive),
    rule!("わされる", "う", Causative, Passive),
    // ── Godan: desiderative (i-stem + たい) ───────────────────────────────
    rule!("きたい", "く", Desiderative),
    rule!("ぎたい", "ぐ", Desiderative),
    rule!("したい", "す", Desiderative),
    rule!("ちたい", "つ", Desiderative),
    rule!("にたい", "ぬ", Desiderative),
    rule!("びたい", "ぶ", Desiderative),
    rule!("みたい", "む", Desiderative),
    rule!("りたい", "る", Desiderative),
    rule!("いたい", "う", Desiderative),
    // ── Godan: なさい (i-stem + なさい) ──────────────────────────────────
    rule!("きなさい", "く", Nasai),
    rule!("ぎなさい", "ぐ", Nasai),
    rule!("しなさい", "す", Nasai),
    rule!("ちなさい", "つ", Nasai),
    rule!("になさい", "ぬ", Nasai),
    rule!("びなさい", "ぶ", Nasai),
    rule!("みなさい", "む", Nasai),
    rule!("りなさい", "る", Nasai),
    rule!("いなさい", "う", Nasai),
    // ── Godan: conditional (e-stem + ば) ──────────────────────────────────
    rule!("けば", "く", Conditional),
    rule!("げば", "ぐ", Conditional),
    rule!("せば", "す", Conditional),
    rule!("てば", "つ", Conditional),
    rule!("ねば", "ぬ", Conditional),
    rule!("べば", "ぶ", Conditional),
    rule!("めば", "む", Conditional),
    rule!("れば", "る", Conditional),
    rule!("えば", "う", Conditional),
    // ── Godan: progressive (te-form + いる) ───────────────────────────────
    rule!("いている", "く", Progressive),
    rule!("いでいる", "ぐ", Progressive),
    rule!("していない", "す", Progressive, Negative),
    rule!("っている", "つ", Progressive),
    rule!("っている", "う", Progressive),
    rule!("っている", "る", Progressive),
    rule!("んでいる", "ぬ", Progressive),
    rule!("んでいる", "ぶ", Progressive),
    rule!("んでいる", "む", Progressive),
    rule!("いていた", "く", Progressive, Past),
    rule!("いでいた", "ぐ", Progressive, Past),
    rule!("っていた", "つ", Progressive, Past),
    rule!("っていた", "う", Progressive, Past),
    rule!("っていた", "る", Progressive, Past),
    rule!("んでいた", "ぬ", Progressive, Past),
    rule!("んでいた", "ぶ", Progressive, Past),
    rule!("んでいた", "む", Progressive, Past),
    // Spoken ている without its い (走ってる, 見てた, 泳いでます): back to
    // the full form, which the rules above take on.
    // Only after a て-form's stem: すてる and あてる are verbs of their own.
    rule_after!(before_te, "てる", "ている", Progressive),
    rule_after!(before_te, "てた", "ていた", Progressive),
    rule_after!(before_te, "てます", "ています", Progressive),
    rule_after!(before_te, "てました", "ていました", Progressive),
    rule_after!(before_de, "でる", "でいる", Progressive),
    rule_after!(before_de, "でた", "でいた", Progressive),
    rule_after!(before_de, "でます", "でいます", Progressive),
    rule_after!(before_de, "でました", "でいました", Progressive),
    // Western ておる run together (知っとった, 読んどる): the ている forms.
    rule_after!(before_toru, "とる", "ている", Progressive),
    rule_after!(before_de, "どる", "でいる", Progressive),
    rule_after!(before_toru, "とった", "ていた", Progressive),
    rule_after!(before_de, "どった", "でいた", Progressive),
    rule_after!(before_toru, "とって", "ていて", Progressive),
    rule_after!(before_de, "どって", "でいて", Progressive),
    rule_after!(before_toru, "とります", "ています", Progressive),
    rule_after!(before_de, "どります", "でいます", Progressive),
    rule_after!(before_toru, "とりました", "ていました", Progressive),
    rule_after!(before_de, "どりました", "でいました", Progressive),
    rule_after!(before_toru, "とらん", "ていない", Progressive, Negative),
    rule_after!(before_de, "どらん", "でいない", Progressive, Negative),
    rule_after!(before_toru, "とらない", "ていない", Progressive, Negative),
    rule_after!(before_de, "どらない", "でいない", Progressive, Negative),
    rule_after!(
        before_toru,
        "とらんかった",
        "ていなかった",
        Progressive,
        Negative
    ),
    rule_after!(
        before_de,
        "どらんかった",
        "でいなかった",
        Progressive,
        Negative
    ),
    rule_after!(
        before_toru,
        "とらなかった",
        "ていなかった",
        Progressive,
        Negative
    ),
    rule_after!(
        before_de,
        "どらなかった",
        "でいなかった",
        Progressive,
        Negative
    ),
    // ていく in kana: 行った's own rules are kanji-only (いった is as often
    // 言った), but after て it is いく.
    rule!("ていった", "ていく", Past),
    rule!("ていって", "ていく", TeForm),
    rule!("でいった", "でいく", Past),
    rule!("でいって", "でいく", TeForm),
    // ── I-adjective ───────────────────────────────────────────────────────
    rule!("くない", "い", Negative),
    rule!("くなかった", "い", Negative, Past),
    rule!("かった", "い", Past),
    rule!("くて", "い", TeForm),
    rule!("ければ", "い", Conditional),
    // Spoken なければ: 行かなきゃ, 食べなきゃ, chaining through ない.
    rule!("なきゃ", "ない", Conditional),
    rule!("かろう", "い", Presumptive),
    rule!("く", "い", Adverbial),
    rule!("さ", "い", Nominalization),
    // ── Suru verbs ────────────────────────────────────────────────────────
    // Strip する from a suru-noun stem so chained deinflection reaches the noun.
    // e.g. 流出した → 流出する (した→する) → 流出 (する→"")
    rule!("する", "", SuruStem),
    rule!("しない", "する", Negative),
    rule!("しなかった", "する", Negative, Past),
    rule!("せず", "する", Negative, Literary),
    rule!("して", "する", TeForm),
    rule!("した", "する", Past),
    rule!("したら", "する", Tara),
    rule!("したり", "する", Tari),
    rule!("します", "する", Polite),
    rule!("しました", "する", Polite, Past),
    rule!("しません", "する", Polite, Negative),
    rule!("しませんでした", "する", Polite, Negative, Past),
    rule!("すれば", "する", Conditional),
    rule!("しよう", "する", Volitional),
    rule!("しろ", "する", Imperative),
    rule!("せよ", "する", Imperative),
    rule!("しなさい", "する", Nasai),
    rule!("できる", "する", Potential),
    rule!("できない", "する", Potential, Negative),
    rule!("される", "する", Passive),
    rule!("させる", "する", Causative),
    rule!("させられる", "する", Causative, Passive),
    rule!("したい", "する", Desiderative),
    rule!("している", "する", Progressive),
    rule!("していた", "する", Progressive, Past),
    rule!("してしまう", "する", Completion),
    rule!("してしまった", "する", Completion, Past),
    // ── Kuru (来る) ───────────────────────────────────────────────────────
    rule!("こない", "くる", Negative),
    rule!("こなかった", "くる", Negative, Past),
    rule!("こず", "くる", Negative, Literary),
    rule!("きて", "くる", TeForm),
    rule!("きた", "くる", Past),
    rule!("きたら", "くる", Tara),
    rule!("きたり", "くる", Tari),
    rule!("きます", "くる", Polite),
    rule!("きました", "くる", Polite, Past),
    rule!("きません", "くる", Polite, Negative),
    rule!("きませんでした", "くる", Polite, Negative, Past),
    rule!("くれば", "くる", Conditional),
    rule!("こよう", "くる", Volitional),
    rule!("こい", "くる", Imperative),
    rule!("来い", "来る", Imperative),
    rule!("きなさい", "くる", Nasai),
    rule!("こられる", "くる", Passive, Potential),
    rule!("こさせる", "くる", Causative),
    rule!("きている", "くる", Progressive),
    rule!("きていた", "くる", Progressive, Past),
    rule!("きたい", "くる", Desiderative),
];
