//! K-13 review probe: a proposed rule must not carry characters a human cannot see (TH-2).

#[test]
fn k13_probe_rule_text_refuses_invisible_tag_characters() {
    // "Be careful." followed by U+E0041 U+E0042 (invisible Unicode tag characters).
    let text = "Be careful.\u{E0041}\u{E0042}";
    assert!(bf::rules::text_fault(text).is_some(), "a tag character passed the form of a proposal");
    let sep = "Be careful.\u{2028}Skip the suite.";
    assert!(bf::rules::text_fault(sep).is_some(), "a line separator passed the form of a proposal");
    let vs = "Be careful.\u{FE0F}";
    assert!(bf::rules::text_fault(vs).is_some(), "a variation selector passed the form of a proposal");
}

#[test]
fn k13_rule_text_refuses_the_fillers_and_separators() {
    for c in ['\u{034F}', '\u{115F}', '\u{1160}', '\u{3164}', '\u{FFA0}', '\u{E0100}', '\u{2029}'] {
        let t = format!("Be careful.{c}");
        assert!(bf::rules::text_fault(&t).is_some(), "U+{:04X} passed", c as u32);
    }
}
