//! The registry of spaces and intents (component: the registry, C-2): which spaces and intents exist,
//! the state of each, and the creating, archiving and unarchiving of an intent. The registry is the
//! replay of the workspace log, with the space `default` and the flat first intent of an old project
//! present with no event (R-9). The inside of an intent stays with the parts that own it.

pub use crate::context::used::{mark_used, mark_used_cx, Said};
pub use crate::decisions::message::{
    decide, decide_listed, decide_on, judge_move, judge_move_cx, said_fields, session_place,
    switch_thing,
};
use crate::decisions::Kind;
use crate::events::{self};
use crate::lock::guards;
use crate::refusal::{from_key, R};
use crate::session::files::{self, Words};
pub use crate::standing::stage::{derive, derive_at, Derived, State};
pub use crate::state::registry::{IntentInfo, Registry, SpaceInfo};
use crate::statecache::Cx;
use crate::store::layout;
use crate::store::Project;
use serde_json::{json, Value};

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(x), Some(y)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in y {
            x.insert(k.clone(), v.clone());
        }
    }
    a
}

/// The commit each repository's main branch stands at, as today's git layer reads it.
fn main_commits(p: &Project) -> Value {
    let mut m = serde_json::Map::new();
    for r in &p.repos {
        if let Ok(o) = crate::gitx::run(&r.path, &["rev-parse", &r.branch], &[]) {
            if o.ok && !o.stdout.is_empty() {
                m.insert(r.name.clone(), json!(o.stdout));
            }
        }
    }
    Value::Object(m)
}

/// The accepted idea template of a space, when it has one. The file in the folder can hold a text that nobody accepted.
pub fn idea_template(p: &Project, space: &str) -> Option<String> {
    let bytes = crate::spacefiles::accepted_text(p, space, "templates/idea.md")?;
    String::from_utf8(bytes).ok()
}

/// What a creation did.
#[derive(Clone, Debug)]
pub struct Created {
    pub space: String,
    pub name: String,
    pub said: Said,
    pub wrote_idea: bool,
    /// The intents whose work is not in the new one: (space, name, state word).
    pub not_included: Vec<(String, String, String)>,
}

/// Create an intent on the human's quoted words. The head is written with a count of zero under the
/// locks of the event that creates it, and the idea file once from the space's template (R-2, TH-9).
pub fn create(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: &str,
    name: &str,
    quote: &str,
    make_current: bool,
) -> R<Created> {
    let p = &cx.project().clone();
    layout::check_space(space)?;
    layout::check_intent(space, name)?;
    let reg = cx.registry_now()?.clone();
    match reg.spaces.get(space) {
        None => return Err(from_key("cli.intents.no_such_space", &[("space", space)])),
        Some(s) if s.archived => {
            return Err(from_key("cli.intents.space_archived", &[("space", space)]))
        }
        _ => {}
    }
    let taken = |reg: &Registry| reg.intent(space, name).is_some();
    if taken(&reg) {
        return Err(from_key(
            "cli.intents.name_taken",
            &[("space", space), ("name", name)],
        ));
    }
    let said = decide(
        cx,
        ctx,
        Kind::Create,
        quote,
        space,
        Some(name),
        false,
        false,
    )?;
    let q = p.clone().with_intent(space, name)?;
    let mut held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let cx = held.cx();
    // Another command may have taken the name while the words were judged.
    if taken(cx.registry()?) {
        return Err(from_key(
            "cli.intents.name_taken",
            &[("space", space), ("name", name)],
        ));
    }
    // The others, read before the new one exists.
    let mut not_included = Vec::new();
    for ((s, i), info) in &reg.intents {
        if info.archived {
            continue;
        }
        if let Ok(d) = derive(cx, s, i) {
            if d.state == State::Building {
                not_included.push((s.clone(), i.clone(), d.state.word().to_string()));
            }
        }
    }
    for d in ["records", "receipts", "evidence", "log"] {
        std::fs::create_dir_all(q.layout.intent_git().join(d))?;
    }
    events::create_head(&q)?;
    let mut wrote_idea = false;
    if let Some(t) = idea_template(p, space) {
        let f = q.layout.idea_file();
        if !f.exists() {
            crate::util::atomic_write(&f, t.as_bytes())?;
            wrote_idea = true;
        }
    }
    let created = crate::context::record::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new(
            "intent.created",
            merge(
                said_fields(&said),
                json!({"space": space, "intent": name, "main": main_commits(p)}),
            ),
        ),
    )?;
    // Every creation makes its intent the workspace's current one, with one event that rests on the
    // creation's own; the flag leaves the current intent as it was and writes none (D-51, D-69).
    if make_current {
        crate::context::ties::set_cx(
            cx,
            Some((space, name)),
            crate::context::ties::Source::Event(
                "intent.created",
                created["seq"].as_u64().unwrap_or(0),
            ),
        )?;
    }
    // The new intent has its section, and its own folders are known to the guard (D-53).
    let _ = crate::guardtable::write(cx);
    drop(held);
    Ok(Created {
        space: space.to_string(),
        name: name.to_string(),
        said,
        wrote_idea,
        not_included,
    })
}

/// Archive an intent on the human's quoted words: it closes, its role tokens and the session files
/// tied to it go, nothing else is touched (R-7, TH-7).
pub fn archive(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: &str,
    name: &str,
    quote: &str,
    cleared: &mut bool,
) -> R<Said> {
    let p = &cx.project().clone();
    let reg = cx.registry_now()?.clone();
    let Some(info) = reg.intent(space, name) else {
        return Err(from_key(
            "cli.intents.unknown",
            &[("space", space), ("name", name)],
        ));
    };
    if info.archived {
        return Err(from_key(
            "cli.intents.already_archived",
            &[("space", space), ("name", name)],
        ));
    }
    let said = decide(
        cx,
        ctx,
        Kind::Archive,
        quote,
        space,
        Some(name),
        false,
        false,
    )?;
    {
        let mut held =
            guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
        let cx = held.cx();
        let q = p.clone().with_intent(space, name)?;
        let lines = events::read_head(&q).map_or(0, |h| h.count);
        let archived = crate::context::record::append_to(
            p,
            &events::Scope::Workspace,
            events::Event::new(
                "intent.archived",
                merge(
                    said_fields(&said),
                    json!({"space": space, "intent": name, (events::INTENT_LINES): lines}),
                ),
            ),
        )?;
        // Archiving the current intent leaves none current and picks no other (D-51).
        if crate::session::current::read_in(&p.state_dir())
            .is_some_and(|(s, i)| s == space && i == name)
        {
            crate::context::ties::set_cx(
                cx,
                None,
                crate::context::ties::Source::Event(
                    "intent.archived",
                    archived["seq"].as_u64().unwrap_or(0),
                ),
            )?;
            *cleared = true;
        }
        said.release();
        // An engine of before kept the text of tokens in this file.
        if q.tokens_path().exists() {
            let _ = crate::util::atomic_write(&q.tokens_path(), b"{}");
        }
        drop_sessions_of(p, space, name);
        crate::around::duties::drop_quick(p, space, name);
        // The section of an archived intent is dropped, so its working copies are closed (D-53).
        let _ = crate::guardtable::write(cx);
    }
    Ok(said)
}

/// Remove the session files tied to an intent (TH-7).
fn drop_sessions_of(p: &Project, space: &str, name: &str) {
    let dir = p.state_dir().join("sessions");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(t) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        if let Ok(f) = serde_json::from_str::<files::SessionFile>(&t) {
            if f.space.as_deref() == Some(space) && f.intent.as_deref() == Some(name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// Where an intent of that name lies archived: the spaces.
pub fn archived_spaces_of(reg: &Registry, name: &str) -> Vec<String> {
    reg.intents
        .iter()
        .filter(|((_, i), v)| i == name && v.archived)
        .map(|((s, _), _)| s.clone())
        .collect()
}

/// Unarchive an intent on the human's quoted words. The space is named by the flag, or is the only
/// space where an archived intent of that name lies. Returns the space the intent is in.
pub fn unarchive(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: Option<&str>,
    name: &str,
    quote: &str,
) -> R<(String, Said)> {
    let p = &cx.project().clone();
    let reg = cx.registry_now()?.clone();
    let lies = archived_spaces_of(&reg, name);
    let space = match space {
        Some(s) => s.to_string(),
        None => match lies.len() {
            0 => {
                return Err(from_key("cli.intents.not_archived", &[("name", name)]));
            }
            1 => lies[0].clone(),
            _ => {
                return Err(from_key(
                    "cli.refusal.unarchive_names_space",
                    &[("name", name), ("spaces", &lies.join(", "))],
                ))
            }
        },
    };
    match reg.intent(&space, name) {
        None => {
            return Err(from_key(
                "cli.intents.unknown",
                &[("space", &space), ("name", name)],
            ))
        }
        Some(i) if !i.archived => {
            return Err(from_key("cli.intents.not_archived", &[("name", name)]))
        }
        _ => {}
    }
    if reg.spaces.get(&space).is_some_and(|s| s.archived) {
        return Err(from_key("cli.intents.space_archived", &[("space", &space)]));
    }
    let said = decide(
        cx,
        ctx,
        Kind::Unarchive,
        quote,
        &space,
        Some(name),
        false,
        lies.len() > 1,
    )?;
    let mut held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let cx = held.cx();
    crate::context::record::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new(
            "intent.unarchived",
            merge(said_fields(&said), json!({"space": space, "intent": name})),
        ),
    )?;
    let _ = crate::guardtable::write(cx);
    Ok((space, said))
}

/// Move the session to an intent or a space of the registry on the human's words, through the
/// session's own call: every tie takes words (D-51).
pub fn move_session(
    p: &Project,
    ctx: &crate::session::Ctx,
    space: &str,
    intent: Option<&str>,
    said: &Said,
) -> R<()> {
    move_session_cx(&mut Cx::uncached(p), ctx, space, intent, said)
}

/// The same for a command that has its context.
pub fn move_session_cx(
    cx: &mut Cx,
    ctx: &crate::session::Ctx,
    space: &str,
    intent: Option<&str>,
    said: &Said,
) -> R<()> {
    let Some(id) = ctx.session_id.as_deref() else {
        said.release();
        return Ok(());
    };
    let to = files::Place {
        space: space.to_string(),
        intent: intent.map(str::to_string),
    };
    crate::context::ties::switch_with_cx(
        cx,
        id,
        &to,
        Some(Words {
            log: said.log.clone(),
            number: said.seq,
        }),
        Some((
            said.decision.as_str(),
            said.thing.as_str(),
            said.hash.as_str(),
        )),
    )?;
    // The move is the decision's last event.
    said.release();
    Ok(())
}
