//! Lone kanji in a row, joined into a name.

use super::*;

/// Two or more lone kanji in a row, each a word of one char no longer word
/// took in, read as one name: 加|野 → 加野, 酒|井 → 酒井. Not a numeral or
/// counter, a pronoun or time word (時|彼); a place, title or suffix kanji
/// at the end stays its own word (宮古|島, 小泉|現).
pub(super) fn join_lone_kanji(chars: &[char], words: Vec<Word>) -> Vec<Word> {
    const NEVER: &str = "彼私僕俺我皆今時朝夜昼間後頃達者等毎約第各計全同両当他";
    const TAIL: &str = "駅氏君家様市県町村区島湖港線署寺前元現相産派用卒製系側流式型性化的内外発着";
    let numeral =
        |c: char| c.is_numeric() || "〇一二三四五六七八九十百千万億兆数何幾半".contains(c);
    let at = |i: usize| chars.get(i).copied().unwrap_or(' ');
    let lone = |w: &Word| {
        let c = at(w.start);
        let after_number = w
            .start
            .checked_sub(1)
            .is_some_and(|i| numeral(at(i)) || "かヶケカ".contains(at(i)));
        w.len == 1
            && w.reasons.is_empty()
            && japanese_utils::is_kanji(c)
            && !numeral(c)
            && !NEVER.contains(c)
            && !after_number
    };
    let flush = |out: &mut Vec<Word>, run: &mut Vec<Word>| {
        let tail = run
            .last()
            .filter(|w| run.len() >= 2 && TAIL.contains(at(w.start)))
            .is_some()
            .then(|| run.pop())
            .flatten();
        match run.as_slice() {
            [first, .., last] => out.push(name(chars, first.start, last.start + 1)),
            _ => out.append(run),
        }
        run.clear();
        out.extend(tail);
    };
    let mut out = Vec::with_capacity(words.len());
    let mut run: Vec<Word> = Vec::new();
    for w in words {
        let next = run.last().is_none_or(|p| p.start + 1 == w.start);
        if !(lone(&w) && next) {
            flush(&mut out, &mut run);
        }
        if lone(&w) {
            run.push(w);
        } else {
            out.push(w);
        }
    }
    flush(&mut out, &mut run);
    out
}

/// The word of `chars[start..end]` read as one: its entry when it has one
/// the model split (匹|敵), else a name no entry covers.
fn name(chars: &[char], start: usize, end: usize) -> Word {
    let base: String = chars.get(start..end).unwrap_or_default().iter().collect();
    let entry = crate::lookup(&base).into_iter().next();
    let class = entry.map_or(Class::Unknown, |e| {
        let c = classes(e);
        if c.contains(Class::Noun) {
            Class::Noun
        } else {
            c.iter().next().unwrap_or(Class::Unknown)
        }
    });
    Word::whole(start, end - start, base, entry, class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lone_kanji_in_a_row_read_as_one_name() {
        // Each `|`-separated part a word of no entry.
        let joined = |split: &str| {
            let text: Vec<char> = split.chars().filter(|&c| c != '|').collect();
            let mut at = 0;
            let words = split
                .split('|')
                .map(|w| {
                    let len = w.chars().count();
                    let word = word_of(&text, at, &unknown(&text[at..], len, 0));
                    at += len;
                    word
                })
                .collect();
            join_lone_kanji(&text, words)
                .iter()
                .map(|w| text[w.start..w.end()].iter().collect::<String>())
                .collect::<Vec<_>>()
                .join("|")
        };
        assert_eq!(joined("加|野|容疑者|が"), "加野|容疑者|が");
        assert_eq!(joined("御|前|崎|で"), "御前崎|で");
        // A place or title kanji at the end stays apart; one alone stays.
        assert_eq!(joined("宮|古|島"), "宮古|島");
        assert_eq!(joined("谷|氏"), "谷|氏");
        // Not across punctuation, a numeral, a counter or a pronoun.
        assert_eq!(joined("昔|、|市"), "昔|、|市");
        assert_eq!(joined("三|人"), "三|人");
        assert_eq!(joined("5|年|前"), "5|年|前");
        assert_eq!(joined("時|彼|は"), "時|彼|は");
    }
}
