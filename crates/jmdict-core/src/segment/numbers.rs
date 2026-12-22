//! Numbers written in digits, joined to the counter after them where JMdict
//! lists the two as a word: 2|人 → 2人 (ふたり), ３|日 → ３日 (みっか).

use super::*;

/// The most words joined to a number: １|日|中, ２|次|世界|大戦.
const MAX_JOINED: usize = 3;

fn digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

/// `c` as JMdict writes digits: full width.
fn full_width(c: char) -> char {
    match c {
        '0'..='9' => char::from_u32(u32::from(c) - u32::from('0') + u32::from('０')).unwrap_or(c),
        _ => c,
    }
}

/// `words` of `chars` with each number the lattice left out joined to the
/// word after it (or the few after it) when the dictionary lists the whole:
/// the longest it lists. A number it doesn't list stays out: 100|人.
pub(super) fn join_numbers(chars: &[char], words: Vec<Word>) -> Vec<Word> {
    if !chars.iter().any(|&c| digit(c)) {
        return words;
    }
    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    let mut rest = words.into_iter().peekable();
    let mut ahead: Vec<Word> = Vec::new();
    while let Some(w) = rest.next() {
        let Some(start) = number_before(chars, w.start) else {
            out.push(w);
            continue;
        };
        // The words that may join: right after each other, kanji past the
        // first one, so a particle stays a word (2人|で, １日|に).
        ahead.push(w);
        while ahead.len() < MAX_JOINED
            && let Some(last) = ahead.last()
            && let Some(next) = rest.next_if(|n| {
                n.start == last.start + last.len
                    && (kanji(chars, n) || never_again(chars, start, n))
            })
        {
            ahead.push(next);
        }
        let joined = (1..=ahead.len()).rev().find_map(|n| {
            let last = ahead.get(n - 1)?;
            // A conjugated word isn't a counter.
            ahead
                .iter()
                .take(n)
                .all(|w| w.reasons.is_empty())
                .then_some(())?;
            Some((n, number_word(chars, start, last.start + last.len)?))
        });
        if let Some((n, word)) = joined {
            out.push(word);
            ahead.drain(..n);
        } else if let Some([day, span]) = ahead.first().and_then(|w| days(chars, start, w)) {
            out.extend([day, span]);
            ahead.remove(0);
        } else if let Some(w) = ahead.first_mut() {
            read_as_counter(chars, w);
        }
        out.append(&mut ahead);
    }
    out
}

/// Where the number ending at `end` starts. None for the end of a longer
/// one: 1,000円 isn't 000円, and 2、3日 is two or three days, not みっか.
fn number_before(chars: &[char], end: usize) -> Option<usize> {
    let before = chars.get(..end)?;
    let len = before.iter().rev().take_while(|&&c| digit(c)).count();
    let start = end - len;
    let part = matches!(before.get(..start)?, [.., d, sep]
        if digit(*d) && ".,．，、・:：/／〜～-−".contains(*sep));
    (len > 0 && !part).then_some(start)
}

fn kanji(chars: &[char], w: &Word) -> bool {
    chars
        .get(w.start..w.start + w.len)
        .is_some_and(|s| s.iter().all(|&c| japanese_utils::is_kanji(c)))
}

/// Whether `next` is the と of ２度と "never again", a word of its own
/// meaning.
fn never_again(chars: &[char], start: usize, next: &Word) -> bool {
    matches!(
        chars.get(start..next.start + next.len),
        Some(['2' | '２', '度', 'と'])
    )
}

/// ３日|間 of 3 and 日間, which reads as にっかん "daytime".
fn days(chars: &[char], start: usize, w: &Word) -> Option<[Word; 2]> {
    let at = w.start + 1;
    if chars.get(w.start..w.start + w.len)? != ['日', '間'] {
        return None;
    }
    let span = crate::lookup("間")
        .into_iter()
        .find(|e| e.reading_forms.iter().any(|r| r.text.as_str() == "かん"))?;
    Some([
        number_word(chars, start, at)?,
        Word {
            start: at,
            len: 1,
            entry: Some(span),
            base: "間".to_owned(),
            class: Class::Suffix,
            stem: 1,
            attach: 1,
            ..w.clone()
        },
    ])
}

/// Counters another word shares its kanji with, and how they read: 人 of
/// 20人 is にん, not じん "-ian"; 分 ふん, not ぶん "part". JMdict doesn't tag
/// every counter as one (ふん), and tags rare ones (とせ of 年).
const COUNTERS: [(&str, &str); 4] = [("人", "にん"), ("名", "めい"), ("分", "ふん"), ("度", "ど")];

/// Gives `w`, right after a number that stays out, the entry of
/// [`COUNTERS`].
fn read_as_counter(chars: &[char], w: &mut Word) {
    let Some((kanji, reading)) = COUNTERS.iter().find(|(k, _)| {
        chars
            .get(w.start..w.start + w.len)
            .is_some_and(|s| s.iter().copied().eq(k.chars()))
    }) else {
        return;
    };
    let counter = crate::lookup(kanji).into_iter().find(|e| {
        // Not ど the prefix "extremely".
        e.reading_forms
            .first()
            .is_some_and(|r| r.text.as_str() == *reading)
            && !classes(e).contains(Class::Prefix)
    });
    if let Some(e) = counter {
        w.entry = Some(e);
    }
}

/// `chars[start..end]`, a number and its counter, as a dictionary word.
fn number_word(chars: &[char], start: usize, end: usize) -> Option<Word> {
    let base: String = chars
        .get(start..end)?
        .iter()
        .map(|&c| full_width(c))
        .collect();
    let after_month = start > 0 && chars.get(start - 1) == Some(&'月');
    let entry = crate::lookup(&base)
        .into_iter()
        .min_by_key(|e| !said_so(e, &base, after_month))?;
    let c = classes(entry);
    let class = if c.contains(Class::Noun) {
        Class::Noun
    } else {
        c.iter().next()?
    };
    let len = end - start;
    Some(Word {
        start,
        len,
        entry: Some(entry),
        base,
        reasons: Reasons::EMPTY,
        class,
        stem: len,
        attach: len,
        phrase: false,
    })
}

/// Whether `e` is what `base` reads as, of the entries spelled so: １日 is
/// ついたち after a month (5月1日), いちにち elsewhere, and １分 a minute
/// (いっぷん), not a tenth (いちぶ).
fn said_so(e: &Entry, base: &str, after_month: bool) -> bool {
    let reading = e.reading_forms.first().map_or("", |r| r.text.as_str());
    if base == "１日" {
        reading
            == if after_month {
                "ついたち"
            } else {
                "いちにち"
            }
    } else if base.ends_with('分') {
        reading.ends_with("ん")
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of `sentence`, each with its entry's reading.
    fn read(sentence: &str) -> Vec<(String, String)> {
        crate::tests::ensure_test_dict();
        let chars: Vec<char> = sentence.chars().collect();
        segment(sentence)
            .iter()
            .map(|w| {
                let reading = w.entry.map_or("", |e| e.reading_forms[0].text.as_str());
                (
                    chars[w.start..w.start + w.len].iter().collect(),
                    reading.to_owned(),
                )
            })
            .collect()
    }

    fn first(sentence: &str) -> (String, String) {
        read(sentence).into_iter().next().unwrap()
    }

    fn word(text: &str, reading: &str) -> (String, String) {
        (text.to_owned(), reading.to_owned())
    }

    #[test]
    fn a_number_takes_in_its_counter() {
        assert_eq!(first("２人の本"), word("２人", "ふたり"));
        // Half-width digits too.
        assert_eq!(first("2人の本"), word("2人", "ふたり"));
        // The particle stays a word.
        assert_eq!(read("２人の本").len(), 3);
    }

    #[test]
    fn a_number_no_entry_lists_stays_out() {
        // And its 人 is the counter, not "-ian".
        assert_eq!(first("２０人の本"), word("人", "にん"));
    }

    #[test]
    fn the_end_of_a_longer_number_is_no_number() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert_eq!(number_before(&chars("1,000円"), 5), None);
        assert_eq!(number_before(&chars("２、３日"), 3), None);
        assert_eq!(number_before(&chars("今、３日"), 3), Some(2));
        assert_eq!(number_before(&chars("本"), 0), None);
    }

    #[test]
    fn the_first_is_tsuitachi_after_a_month() {
        assert_eq!(first("１日の本"), word("１日", "いちにち"));
        assert_eq!(
            read("５月１日"),
            [word("５月", "ごがつ"), word("１日", "ついたち")]
        );
    }

    #[test]
    fn days_split_off_their_span() {
        assert_eq!(read("３日間"), [word("３日", "みっか"), word("間", "かん")]);
    }
}
