//! A workspace event changed before the memo's cached length is no longer seen by a warm read, so a step that
//! checks the log whole must find it. `bf doctor` is one of those steps.

use bf::events::{self};

#[test]
fn every_whole_check_step_but_the_two_that_read_the_log_themselves_is_gated() {
    for step in &events::whole_check_steps() {
        let words: Vec<String> = step.split(' ').skip(1).map(String::from).collect();
        let args = bf::cli::Args::parse(&words);
        let own = *step == "bf log --verify" || *step == "bf log rotate";
        assert_eq!(
            bf::cli::whole_check_gate_applies(&args),
            !own,
            "{step}: gated unless the step reads the log whole itself"
        );
        assert!(
            events::is_whole_check_step(&words.iter().map(String::as_str).collect::<Vec<_>>()),
            "{step}"
        );
    }
}
