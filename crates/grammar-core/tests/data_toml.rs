//! Compiles the checked-in `data/grammar.toml` and looks a few points up,
//! so a broken entry fails `cargo test` rather than the build.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use grammar_core::{GrammarDict, Jlpt, PointId, compile, types::form_runs};

#[test]
fn the_checked_in_dictionary_compiles_and_answers() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/grammar.toml");
    let compiled = compile(&std::fs::read_to_string(path).unwrap()).unwrap();
    for w in &compiled.warnings {
        eprintln!("warning: {w}");
    }
    let dict = GrammarDict::from_bytes(&compiled.bytes).unwrap();
    assert_eq!(dict.len(), compiled.entries);
    assert!(dict.len() > 900, "{} points", dict.len());

    let te_mo_ii = dict.by_id(PointId::TeMoIi).unwrap();
    assert_eq!(te_mo_ii.pattern, "てもいい");
    // The number cards key on leads back to the point. These are fixed
    // for good: a change re-keys every card of these points.
    assert_eq!(te_mo_ii.seq, 1);
    assert_eq!(dict.by_seq(1).unwrap().id, PointId::TeMoIi);
    assert!(dict.by_seq(0).is_none());
    assert!(
        dict.lookup("てもいい")
            .iter()
            .any(|e| e.id == PointId::TeMoIi)
    );
    let (entries, len) = dict.hover_match("てもいいですか。", 24).unwrap();
    assert!(
        entries.iter().any(|e| e.id == PointId::TeMoIi),
        "{entries:?}"
    );
    assert!(len >= 4);
    eprintln!(
        "{} points, {} keys, {} KB",
        dict.len(),
        dict.key_count(),
        compiled.bytes.len() / 1024
    );
}

#[test]
fn each_level_lists_its_points_in_study_order() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/grammar.toml");
    let compiled = compile(&std::fs::read_to_string(path).unwrap()).unwrap();
    let dict = GrammarDict::from_bytes(&compiled.bytes).unwrap();
    let mut total = 0;
    for level in [Jlpt::N5, Jlpt::N4, Jlpt::N3, Jlpt::N2, Jlpt::N1] {
        let points = dict.level(level);
        assert!(!points.is_empty(), "{level}");
        assert!(
            points
                .windows(2)
                .all(|w| (w[0].rank, w[0].seq) < (w[1].rank, w[1].seq)),
            "{level} out of order"
        );
        total += points.len();
    }
    assert_eq!(total, dict.len());
    // Bunpro's first points come first.
    let n5 = dict.level(Jlpt::N5);
    assert_eq!(n5[0].pattern, "です");
    assert!(n5.iter().position(|p| p.id == PointId::WaParticle) < Some(5));
}

/// Every verb form the formation lines name has its rule to show, but for
/// those with nothing to make.
#[test]
fn every_verb_form_has_its_rule() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/grammar.toml");
    let compiled = compile(&std::fs::read_to_string(path).unwrap()).unwrap();
    let dict = GrammarDict::from_bytes(&compiled.bytes).unwrap();
    let mut rules = 0;
    for e in dict.entries() {
        for (run, rule) in e.formation.iter().flat_map(|l| form_runs(l)) {
            if rule.is_some() {
                rules += 1;
                continue;
            }
            for form in run.split("Verb［").skip(1) {
                let form = form.split('］').next().unwrap();
                assert!(
                    ["る", "る\u{0336}", "plain", "る / た"].contains(&form),
                    "{}: no rule for Verb［{form}］",
                    e.id
                );
            }
        }
    }
    assert!(rules > 300, "{rules} rules");
}
