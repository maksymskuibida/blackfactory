//! The edit copy and the look at the files in force (unit U-28 fills it). Until then a look finds
//! nothing and the put-back is not built.

use crate::refusal::R;
use crate::store::Project;
use serde_json::Value;

/// The look at the files in force, made when a brief is written, when a design role reports, in
/// `bf space show` and in `bf doctor` (H-11, T-15). It gives the lines of what it put back; none until built.
pub fn look(_p: &Project) -> Vec<String> {
    Vec::new()
}

/// One write put back, printed from its event and its kept text (`bf space show --put-back <n>`).
pub fn put_back(_p: &Project, _n: &str) -> R<Value> {
    Err(crate::cli::not_built("space show --put-back"))
}
