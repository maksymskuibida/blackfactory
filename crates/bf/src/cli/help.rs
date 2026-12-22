//! The usage text printed by `bf help`, `bf --help` and `bf -h`. Every text is a key of `help.toml`.

use crate::strings::t;

/// The usage text: the command lines, then one sentence for each of `bf scan`, `bf preset` and
/// `bf uiux coverage` (R-54).
pub(crate) fn help_text() -> String {
    if !super::table::old_flow_enabled() {
        return t(super::table::help_key(), &[]);
    }
    format!(
        "{}\n\n{}\n{}\n{}",
        t("help.text", &[]),
        t("help.scan", &[]),
        t("help.preset", &[]),
        t("help.uiux_coverage", &[])
    )
}
