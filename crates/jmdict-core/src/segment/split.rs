//! The words of a phrase or expression the lattice reads whole.

use crate::dictionary::FstWalk;

use super::*;

/// A cost no reading pays to stay whole: the lattice splits it if it can.
const NO_WHOLE: i32 = 100_000;

/// Where a phrase's particles may be, in chars: one opening it or right
/// after a kanji, with more after it (not the と of 長いこと).
pub(super) fn phrase_particles(surface: &str) -> Vec<usize> {
    let c: Vec<char> = surface.chars().collect();
    let before = std::iter::once(None).chain(c.iter().copied().map(Some));
    c.iter()
        .zip(before)
        .take(c.len().saturating_sub(1))
        .enumerate()
        .filter(|&(_, (&here, before))| {
            matches!(here, 'が' | 'を' | 'に' | 'と' | 'で' | 'は' | 'も')
                && before.is_none_or(japanese_utils::is_kanji)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The words of a phrase [`segment`] reads as one expression
/// ([`Word::phrase`]): 雨|が|降って for 雨が降って, positions within
/// `surface`. `None` unless it splits into known words that aren't
/// phrases themselves, one a particle where [`phrase_particles`] puts one
/// (or a kana expression opening on it):
/// 何で|も isn't 何でも, nor 上|がった 上がった.
///
/// `after` is the text following it, read along so the last word is what
/// it is in the sentence: して of 気がしてならない is する's, not the
/// particle して. A conjugated phrase's last word holds its `reasons`
/// (つけ of 気をつけ is つける's stem, not つく's command; 聞こえなく of
/// 耳が聞こえなく is 聞こえる's negative too).
pub fn split_phrase(surface: &str, after: &str, reasons: Reasons) -> Option<Vec<Word>> {
    let costs = Costs {
        phrase: NO_WHOLE,
        ..Costs::default()
    };
    let (words, _) = split_with(surface, after, &costs, reasons)?;
    let at = phrase_particles(surface);
    let chars: Vec<char> = surface.chars().collect();
    // A particle, or one of the kana expressions opening on one (とは,
    // にも, ではない).
    let particle = words.iter().any(|w| {
        at.contains(&w.start)
            && match w.class {
                Class::Particle => true,
                Class::Expression | Class::Auxiliary => chars
                    .get(w.start..w.end())
                    .is_some_and(|c| c.iter().all(|&c| japanese_utils::is_kana(c))),
                _ => false,
            }
    });
    particle.then_some(words)
}

/// The words of a noun JMdict lists whole that is a kanji word, の and a
/// kanji な adjective, "X is Y": 目|の|不自由, 信教|の|自由, where the の is
/// the particle a learner should see. Not one ending in a noun, a word of
/// its own to a learner (男の子, 木の葉) or an idiom (気の毒, 世の中).
pub fn split_no_compound(surface: &str) -> Option<Vec<Word>> {
    let chars: Vec<char> = surface.chars().collect();
    let at = chars.iter().position(|&c| c == 'の')?;
    let kanji = |s: Option<&[char]>| {
        s.is_some_and(|s| !s.is_empty() && s.iter().all(|&c| japanese_utils::is_kanji(c)))
    };
    if !kanji(chars.get(..at)) || !kanji(chars.get(at + 1..)) {
        return None;
    }
    let costs = Costs::default();
    let mut nodes = lattice_nodes(&chars, &costs);
    // Only the words on either side of the の, and the の alone.
    for (start, here) in nodes.iter_mut().enumerate() {
        here.retain(|n| start + n.len <= at || start > at || (start == at && n.len == 1));
    }
    let words = Lattice::from_nodes(chars, nodes).hand_words(&costs);
    let [left, no, last] = words.as_slice() else {
        return None;
    };
    (left.entry.is_some()
        && no.class == Class::Particle
        && last.reasons.is_empty()
        && last
            .entry
            .is_some_and(|e| classes(e).contains(Class::NaAdjective)))
    .then_some(words)
}

/// The words of a demonstrative and its particle JMdict lists whole, where
/// each is a point of its own: それ|ほど, as どれ|ほど reads, and これ|で "with
/// this". Not それで "so".
pub fn split_demonstrative(surface: &str) -> Option<Vec<Word>> {
    if !["これほど", "それほど", "あれほど", "どれほど", "これで"].contains(&surface)
    {
        return None;
    }
    let chars: Vec<char> = surface.chars().collect();
    let costs = Costs::default();
    let mut nodes = lattice_nodes(&chars, &costs);
    for (start, here) in nodes.iter_mut().enumerate() {
        let len = if start == 0 { 2 } else { chars.len() - 2 };
        here.retain(|n| n.len == len && (start == 0 || start == 2));
    }
    let words = Lattice::from_nodes(chars, nodes).hand_words(&costs);
    (words.len() == 2 && words.iter().all(|w| w.entry.is_some())).then_some(words)
}

/// The most a word of [`split_expression`] may cost where it stands.
pub(super) const LIKELY_WORD_COST: i32 = 2000;

/// The words of an expression both [`segment`] and [`segment_with`] read
/// whole, as the lattice reads it with no expression to take:
/// 早ければ|早い|ほど|いい for 早ければ早いほどいい. `None` unless they are
/// two known words or more, one of them conjugated (where grammar hides in
/// a set phrase), each a likely reading where it stands: not で as 出る's
/// stem in でないと. `after` as for [`split_phrase`].
pub fn split_expression(surface: &str, after: &str) -> Option<Vec<Word>> {
    let costs = Costs {
        phrase: NO_WHOLE,
        expression: NO_WHOLE,
        ..Costs::default()
    };
    let (words, nodes) = split_with(surface, after, &costs, Reasons::default())?;
    if words.iter().all(|w| w.reasons.is_empty()) {
        return None;
    }
    // The word itself, at its cost with expressions allowed: いった as
    // 言う's, not 要る's, which the same length and class would let by.
    let likely = |w: &Word| {
        nodes.get(w.start).is_some_and(|here| {
            here.iter().any(|n| {
                let cost = n.cost
                    - if n.class == Class::Expression {
                        costs.expression
                    } else {
                        0
                    };
                n.len == w.len
                    && n.class == w.class
                    && n.reasons == w.reasons
                    && n.entry
                        .zip(w.entry)
                        .is_some_and(|(a, b)| std::ptr::eq(a, b))
                    && cost <= LIKELY_WORD_COST
            })
        })
    };
    words.iter().all(likely).then_some(words)
}

/// The phrases JMdict lists ([`Word::phrase`]) that `words` already spell
/// out: 気が散る where [`segment`] read 気|が|散る. Each opens on a word
/// with kanji and its particle, and ends where a word does, conjugated as
/// that word is; the longest from each start.
pub fn phrases_over(chars: &[char], words: &[Word]) -> Vec<Word> {
    let costs = Costs::default();
    let mut walk = FstWalk::default();
    let mut deinflector = deinflect::Deinflector::default();
    let mut out: Vec<Word> = Vec::new();
    for (i, pair) in words.windows(2).enumerate() {
        let [first, particle] = pair else { continue };
        let kanji = chars
            .get(first.start..first.end())
            .is_some_and(|c| c.iter().copied().any(japanese_utils::is_kanji));
        if !kanji || particle.class != Class::Particle || particle.start != first.end() {
            continue;
        }
        let run = word_run(chars.get(first.start..).unwrap_or_default());
        let rest = words.get(i + 2..).unwrap_or_default();
        let fits = |n: &Node| {
            let end = first.start + n.len;
            rest.iter()
                .take_while(|w| w.end() <= end)
                .find(|w| w.end() == end)
                .is_some_and(|w| ends_as(n, w))
        };
        let longest = candidates(&costs, run, &mut walk, &mut deinflector)
            .into_iter()
            .filter(|n| n.phrase && fits(n))
            .min_by_key(|n| (std::cmp::Reverse(n.len), n.cost));
        if let Some(n) = longest {
            out.push(word_of(chars, first.start, &n));
        }
    }
    out
}

/// Whether the phrase `n` ends in the word `last` as `last` is read: the
/// same word, conjugated alike, or its ます-stem read as a noun (張り of
/// 気を張り|っぱなし).
fn ends_as(n: &Node, last: &Word) -> bool {
    let stem_noun =
        last.reasons.is_empty() && n.reasons == Reasons::of(&[deinflect::Reason::MasuStem]);
    stem_noun || n.base.ends_with(&last.base) && last.reasons.contains_all(n.reasons)
}

/// The words of `surface` (followed by `after`) at `costs`, when they tile
/// it, are two or more, and are all known words that aren't phrases; with
/// the lattice they were read on.
pub(super) fn split_with(
    surface: &str,
    after: &str,
    costs: &Costs,
    reasons: Reasons,
) -> Option<(Vec<Word>, Vec<Vec<Node>>)> {
    let n = surface.chars().count();
    let chars: Vec<char> = surface.chars().chain(after.chars()).collect();
    let mut nodes = lattice_nodes(&chars, costs);
    // Its last word ends with it (つけ of 気をつけ|なければ, not
    // つけなければ), conjugated as it is.
    for (start, here) in nodes.iter_mut().enumerate().take(n) {
        here.retain(|node| {
            start + node.len < n || (start + node.len == n && node.reasons.contains_all(reasons))
        });
    }
    let lattice = Lattice::from_nodes(chars, nodes);
    let mut words = lattice.hand_words(costs);
    words.retain(|w| w.start < n);
    let whole = words.iter().map(|w| w.len).sum::<usize>() == n
        && words.last().is_some_and(|w| w.end() == n);
    (whole && words.len() >= 2 && words.iter().all(|w| w.entry.is_some() && !w.phrase))
        .then_some((words, lattice.nodes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrases_particle_opens_it_or_follows_a_kanji() {
        assert_eq!(phrase_particles("雨が降る"), [1]);
        assert_eq!(phrase_particles("と言う"), [0]);
        // Not after kana, nor ending it.
        assert!(phrase_particles("長いこと").is_empty());
        assert!(phrase_particles("本が").is_empty());
    }
}
