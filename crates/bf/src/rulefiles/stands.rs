//! The texts of the rule files that are in force, and whether the text of a rule stands in one of them.

use super::quick::Quick;
use super::watch::{advice_path, stands_for_other};
pub use crate::state::rulefiles::stands::{
    above, bare, collapsed, comments_apart, find_in, has_a_rule, has_piece, mark_of, only_less,
    stands_under, swapped, units, Stuck, Unit,
};
use crate::store::Project;

/// The texts in force, each with its path: the accepted text of every rule file, and for the advisor's text also the
/// section on the way of building, which holds as it stands. Before the first sight the files count as they are. Of the
/// rules of a space only those of `space` count, because the rules of another one say nothing of it.
pub fn in_force(p: &Project, q: &Quick, space: Option<&str>) -> Vec<(String, String)> {
    let advice = advice_path(&q.prefix);
    let mut texts: Vec<(String, String)> = match q.begun() {
        true => {
            let held = q.files.iter();
            held.filter_map(|(path, h)| Some((path.clone(), h.text.clone()?)))
                .collect()
        }
        false => super::turn::watch_of(p, q)
            .map(|w| super::propose::states(&w, q))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(path, text)| Some((path, text?)))
            .collect(),
    };
    let factory = format!("{}factory", q.prefix);
    let counts = |path: &str| {
        let of = crate::remote::own::space_of_rules(&factory, path);
        of.is_none() || of == space
    };
    texts.retain(|(path, text)| *path != advice && !stands_for_other(Some(text)) && counts(path));
    texts.extend(super::advice_text(p).map(|text| (advice, text)));
    texts
}
