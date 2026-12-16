//! The help and the refusal of a bare `bf checkpoint` show how a page is rendered: the id is a
//! positional argument after the kind.

mod common;
use common::*;

#[test]
fn help_shows_the_page_forms_with_their_ids() {
    let fx = Fx::tiny_project();
    let h = fx.must(&["help"]).stdout;
    for form in ["checkpoint <K-n>", "amendment <A-n>", "questions <stage or U-n>", "--template <file> --out <file>"] {
        assert!(h.contains(form), "help lacks `{form}`:\n{h}");
    }
}

#[test]
fn bare_checkpoint_points_to_render_checkpoint() {
    let fx = Fx::tiny_project();
    let o = fx.refused(&["checkpoint"]);
    assert!(o.stderr.contains("bf render checkpoint <K>"), "{}", o.stderr);
}
