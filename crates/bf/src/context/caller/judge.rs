//! The judge of an edited promise as the project has it installed: its agent type and its role file. The verdict
//! itself is `flowcmd::verdict`.

use crate::store::Project;
use crate::strings;

/// The word of the judge's token, and the agent type the guard and the engine take a verdict from.
pub const ROLE: &str = "judge";

/// How long a pass of the guard is good, in seconds.
pub const PASS_SECS: u64 = 600;

/// The judge's role file, compiled in.
const ROLE_FILE: &[u8] = include_bytes!("../../../../../harness/claude/agents/judge.md");

/// A role file without the lines of its head that the human sets: the model and the effort of every role are
/// theirs. Everything else is the role's instruction and is compared.
pub(crate) fn without_settings(text: &str) -> String {
    let mut out = String::new();
    // Between the first line `---` and the next one stands the head.
    let mut fences = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        if line.trim_end() == "---" && (i == 0 || fences == 1) {
            fences += 1;
        }
        let set = ["model:", "effort:"].iter().any(|k| line.starts_with(k));
        if fences == 1 && set {
            continue;
        }
        out.push_str(line);
    }
    out
}

/// Why the installed role file of the judge differs from the harness copy, when it does.
pub(crate) fn role_file_problem(p: &Project) -> Option<String> {
    let Ok(text) = std::fs::read_to_string(p.root.join(".claude/agents/judge.md")) else {
        return Some(strings::t("judge_guard.role_file.judge_missing", &[]));
    };
    let harness = String::from_utf8_lossy(ROLE_FILE);
    if without_settings(&text) != without_settings(&harness) {
        return Some(strings::t("judge_guard.role_file.judge_differs", &[]));
    }
    None
}
