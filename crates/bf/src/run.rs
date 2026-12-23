//! The links of the published pages.

use crate::events::{self, State};
use crate::refusal::{refuse, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use serde_json::{json, Value};

// ---- the tokens ----

/// Take the file away in which an engine of before kept the text of the tokens of the intent in hand. The lines
/// of the log hold their hashes.
pub(crate) fn forget_old_tokens(p: &Project) {
    let _ = std::fs::remove_file(p.tokens_path());
}

// ---- the pages ----

/// The latest link per page name, as `[{name, url, at}]`.
pub fn pages_json(st: &State) -> Vec<Value> {
    st.pages
        .iter()
        .map(|(n, (u, at))| json!({"name": n, "url": u, "at": at}))
        .collect()
}

/// `bf page set <name> <url>`: record where a page was published, so that a new session finds it. The
/// link stays in the workspace's log; nothing writes it anywhere else.
pub fn page_set(p: &Project, name: &str, url: &str) -> R<Value> {
    page_set_cx(&mut Cx::uncached(p), name, url)
}

/// The same for a command that has its context.
pub fn page_set_cx(cx: &mut Cx, name: &str, url: &str) -> R<Value> {
    events::require_sound(cx.state_now()?)?;
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(refuse(
            strings::t("sweep_core.run_status.page_set.1", &[]),
            strings::t("sweep_core.run_status.page_set.2", &[]),
            &[&strings::t("sweep_core.run_status.page_set.3", &[])],
            strings::t("sweep_core.run_status.page_set.4", &[]),
        ));
    }
    let scheme = format!("{}{}", "https", ":/\u{2f}");
    if !url.starts_with(&scheme) || url.len() < 12 || url.contains(char::is_whitespace) {
        return Err(refuse(
            strings::t("sweep_core.run_status.page_set.1", &[]),
            strings::t("sweep_core.run_status.page_set.5", &[]),
            &[&strings::t("sweep_core.run_status.page_set.6", &[])],
            strings::t("sweep_core.run_status.page_set.4", &[]),
        ));
    }
    events::append(
        cx.project(),
        "page.published",
        json!({"name": name, "url": url}),
    )?;
    Ok(json!({"name": name, "url": url}))
}
