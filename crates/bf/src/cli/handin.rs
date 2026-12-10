//! `bf hand-in [idea --file <f>]` (J17): where this session writes what it hands in by hand, and the
//! take-in of the idea. A session in a git worktree of the workspace writes its drafts and pages in the
//! worktree, at the same place below `.bf/` as the main checkout's, and its idea in its drafts folder; the
//! engine makes those folders here, and the commands that take a hand-in write the record in the main
//! checkout.

use super::{out, project, Args};
use crate::refusal::{from_key, R};
use crate::strings::t;
use serde_json::json;
use std::path::Path;

pub(crate) fn cmd_hand_in(args: &Args) -> R<()> {
    let p = project(args)?;
    if p.intent().is_empty() && !p.layout.is_flat() {
        return Err(from_key("hand_in.no_intent", &[]));
    }
    match args.pos.get(1).map(|x| x.as_str()).unwrap_or("") {
        "" => {
            let drafts = p.hand_in_folder(&p.drafts_dir())?;
            let pages = p.hand_in_folder(&p.pages_dir())?;
            let idea = p.idea_hand_in();
            let copy = crate::store::layout::session_copy(&p.root);
            let v = json!({
                "space": p.space(), "intent": p.intent(),
                "drafts": drafts.to_string_lossy(),
                "pages": pages.to_string_lossy(),
                "idea": idea.to_string_lossy(),
                "worktree": copy.as_ref().map(|c| c.to_string_lossy().to_string()),
            });
            out(args, &v, || {
                let mut lines = vec![
                    t("hand_in.drafts", &[("path", &drafts.to_string_lossy())]),
                    t("hand_in.pages", &[("path", &pages.to_string_lossy())]),
                    t("hand_in.idea", &[("path", &idea.to_string_lossy())]),
                ];
                if let Some(c) = &copy {
                    lines.push(t("hand_in.idea.take", &[("path", &idea.to_string_lossy())]));
                    lines.push(t("hand_in.worktree", &[("copy", &c.to_string_lossy())]));
                }
                lines.join("\n")
            });
        }
        "idea" => {
            let file = args
                .flag("file")
                .filter(|f| !f.is_empty())
                .ok_or_else(|| from_key("hand_in.idea.need_file", &[]))?;
            let src = p.safe_input(Path::new(file))?;
            let text = std::fs::read_to_string(&src)?;
            if text.trim().is_empty() {
                return Err(from_key("hand_in.idea.empty", &[("file", file)]));
            }
            let dest = p.idea_path();
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            crate::util::atomic_write(&dest, text.as_bytes())?;
            let rel = p.layout.root_relative(&dest);
            let v = json!({"space": p.space(), "intent": p.intent(), "idea": rel,
                "bytes": text.len()});
            out(args, &v, || t("hand_in.idea.taken", &[("idea", &rel)]));
        }
        _ => return Err(from_key("hand_in.usage", &[])),
    }
    Ok(())
}
