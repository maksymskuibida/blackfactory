//! The map page of the view split (U-1): no unit has built it yet, so it refuses with the words of the
//! strings.

mod common;
use common::*;

#[test]
fn the_map_page_refuses_to_build_with_its_own_words() {
    let fx = Fx::tiny_project();
    let o = fx.refused(&["view", "map"]);
    assert!(
        o.stderr
            .contains(&bf::strings::t("view.map.not_built.because", &[])),
        "{}",
        o.stderr
    );
}
