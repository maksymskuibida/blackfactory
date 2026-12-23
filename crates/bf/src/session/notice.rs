//! The notice the hook gives with a message of a session that works on no intent (D-51, C-5): the
//! harness puts it in front of the agent before the agent answers. It says that the session works on no
//! intent, lists the open intents by name and space, and gives the step to ask the human which to
//! choose or whether to start a new one. Every text is a key of `hook_notice.toml`; a key with no text
//! hides only its own line (D-37).

use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;

/// At most this many open intents are listed; the number of the others follows.
pub const MAX_LISTED: usize = 20;

/// The lookup of a key's text with its named places filled: `strings::t` in the engine.
pub type Text<'a> = &'a dyn Fn(&str, &[(&str, &str)]) -> String;

/// The open intents of the workspace, as (space, intent), by space and name. An intent that is archived
/// is not open.
pub fn open_intents(p: &Project) -> R<Vec<(String, String)>> {
    open_intents_cx(&mut Cx::uncached(p))
}

/// The same for a command that has its context.
pub fn open_intents_cx(cx: &mut Cx) -> R<Vec<(String, String)>> {
    let reg = cx.registry_now()?;
    Ok(reg
        .intents
        .iter()
        .filter(|(_, info)| !info.archived)
        .map(|((space, intent), _)| (space.clone(), intent.clone()))
        .collect())
}

/// The lines of the notice. `open` is the list of open intents, or none when it could not be read, and
/// `space` the space of a session tied to a space and no intent. A line whose key has no text is left
/// out, and no other line with it.
pub fn lines(text: Text, open: Option<&[(String, String)]>, space: Option<&str>) -> Vec<String> {
    let mut out = vec![text("cli.hook.no_intent_notice", &[])];
    if let Some(space) = space {
        out.push(text("cli.hook.no_intent_notice.space", &[("space", space)]));
    }
    if let Some(open) = open {
        if open.is_empty() {
            out.push(text("cli.hook.no_intent_notice.none_open", &[]));
        } else {
            for (space, intent) in open.iter().take(MAX_LISTED) {
                out.push(text(
                    "cli.hook.no_intent_notice.item",
                    &[("name", intent), ("space", space)],
                ));
            }
            if open.len() > MAX_LISTED {
                out.push(text(
                    "cli.hook.no_intent_notice.others",
                    &[("count", &(open.len() - MAX_LISTED).to_string())],
                ));
            }
        }
    }
    out.retain(|l| !l.trim().is_empty());
    out
}

/// The notice for a message recorded in the workspace log, as the harness's `additionalContext` text;
/// empty when every key of it has no text.
pub fn given(cx: &mut Cx, space: Option<&str>) -> String {
    let open = open_intents_cx(cx).ok();
    lines(&crate::strings::t, open.as_deref(), space).join("\n")
}
