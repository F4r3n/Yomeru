//! Readings the matchers find that the words around them rule out or
//! change.

use crate::*;

mod asks;
mod casual;
mod copula;
mod misreads;
mod quote;
mod slots;
mod strays;
mod time;
mod volitional;

pub(crate) use casual::oh_no;
pub(crate) use quote::quotes_at;

/// One pass over the points found in a sentence.
type Rule<'a> = fn(&Analyzer<'a>, &Text<'_>, &mut Vec<GrammarMatch>);

impl<'a> Analyzer<'a> {
    /// Applies every rule to `grammar`, the points the matchers found. A
    /// rule drops a match by leaving it no entries.
    pub(crate) fn apply_rules(&self, text: &Text<'_>, grammar: &mut Vec<GrammarMatch>) {
        // The order matters: a rule reads the points the ones before it
        // left.
        let rules: [Rule<'a>; 9] = [
            Self::drop_misreads,
            Self::unask_invitations,
            Self::ask_not,
            Self::try_to,
            Self::copula,
            Self::time_words,
            // Past the rereadings above, which may leave a point out of
            // place; what it splits off isn't reread.
            Self::drop_strays,
            // Only where no point is left.
            Self::dropped_particles,
            // Last: a slot point may share its place with any other.
            Self::add_slots,
        ];
        for rule in rules {
            rule(self, text, grammar);
            grammar.retain(|m| !m.entries.is_empty());
        }
    }
}
