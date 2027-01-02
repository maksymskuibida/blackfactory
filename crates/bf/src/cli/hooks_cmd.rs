//! `bf hooks add|remove|list|setter`: the hook table of the project.
//!
//! The command only maps its flags onto `around::hooktable`, which checks every entry, and prints. An entry is a
//! sealed line of the workspace log (`events::hooklog`), and a hook reads a quick copy in the state folder: a
//! file of the same name in the working tree is never opened.
//!
//! An entry that stops a call is a rule for others: who sets it and takes it off is asked first
//! (`around::setters`), and its lines say who it was.

use super::{out, project_unchecked, Args};
use crate::around::hooktable::{
    self as table, Action, AddError, End, Entry, New, Read, Scope, Table,
};
use crate::around::limits;
use crate::around::setters::{self, said_by, Act, Asker, Off};
use crate::events::{self, hooklog, Event, SETTER_ADDED, SETTER_DROPPED};
use crate::hook::MakeCx;
use crate::refusal::{from_key, Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Map, Value};

const STEM: &str = "around.hooks.cmd.refuse";

fn refusal(kind: &str, values: &[(&str, &str)]) -> Fail {
    from_key(&format!("{STEM}.{kind}"), values)
}

pub(crate) fn cmd_hooks(args: &Args, make_cx: &MakeCx) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    if !matches!(sub, "add" | "remove" | "list" | "setter") {
        return Err(refusal("sub", &[("given", sub)]));
    }
    let p = project_unchecked(args)?;
    let mut cx = make_cx(&p);
    if sub == "list" {
        return match crate::reader::is_reader(&p) {
            true => list_on_reader(args, &p),
            false => {
                let asker = Asker::of(&p, args);
                list(args, &mut cx, &p, &asker)
            }
        };
    }
    // Before anything can end the command.
    let asker = Asker::of(&p, args);
    match sub {
        "add" => add(args, &mut cx, &p, &asker),
        "remove" => remove(args, &mut cx, &p, &asker),
        _ => setter(args, &mut cx, &p, &asker),
    }
}

fn text_flag(args: &Args, name: &str) -> Option<String> {
    match args.flag(name) {
        Some(v) => Some(v.to_string()),
        None if args.has(name) => Some(String::new()),
        None => None,
    }
}

fn action_of(args: &Args) -> R<Action> {
    let given: Vec<(&str, String)> = ["reminder", "notice", "engine", "command", "refuse"]
        .into_iter()
        .filter_map(|n| text_flag(args, n).map(|v| (n, v)))
        .collect();
    match given.as_slice() {
        [] => Err(refusal("no_action", &[])),
        [(name, v)] => Ok(match *name {
            "reminder" => Action::Reminder { text: v.clone() },
            "notice" => Action::Notice { text: v.clone() },
            "engine" => Action::Engine { name: v.clone() },
            "refuse" => Action::Refuse { text: v.clone() },
            _ => Action::Command { argv: v.clone() },
        }),
        _ => Err(refusal("many_actions", &[])),
    }
}

fn scope_of(args: &Args) -> R<Scope> {
    let given = args.flag("scope").unwrap_or("everyone");
    let (kind, mut name) = given.split_once(':').unwrap_or((given, ""));
    // `session` alone is the calling session.
    let own = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    if given == "session" {
        name = own.unwrap_or("");
    }
    match (kind, name) {
        ("everyone", "") => Ok(Scope::Everyone),
        ("session", n) if table::safe_name(n).is_some() => Ok(Scope::Session { id: n.into() }),
        ("role", n) if table::is_role(n) => Ok(Scope::Role { role: n.into() }),
        _ => Err(refusal("scope", &[("given", given)])),
    }
}

fn end_of(args: &Args) -> R<End> {
    let given = args.flag("end").unwrap_or("always");
    let (kind, name) = given.split_once(':').unwrap_or((given, ""));
    match (kind, name) {
        ("always", "") => Ok(End::Always),
        ("once", "") => Ok(End::Once),
        ("gate", n) if table::safe_name(n).is_some() => Ok(End::Gate { name: n.into() }),
        _ => Err(refusal("end", &[("given", given)])),
    }
}

fn add_error(e: AddError) -> Fail {
    let events = table::offered_events().join(", ");
    match e {
        AddError::UnknownEvent(v) => refusal("event", &[("given", &v), ("events", &events)]),
        AddError::MuteEvent(v) => refusal("mute_event", &[("event", &v)]),
        AddError::NoticeNeedsPreTool => refusal("notice_event", &[]),
        AddError::EmptyText => refusal("empty_text", &[]),
        AddError::TextTooLong(n) => refusal(
            "text_long",
            &[
                ("count", &n.to_string()),
                ("max", &table::MAX_TEXT.to_string()),
            ],
        ),
        AddError::UnknownEngineAction(v) => refusal(
            "engine_name",
            &[
                ("given", &v),
                ("names", &table::offered_actions().join(", ")),
            ],
        ),
        AddError::EmptyCommand => refusal("empty_command", &[]),
        AddError::CommandTooLong(n) => refusal(
            "command_long",
            &[
                ("count", &n.to_string()),
                ("max", &table::MAX_COMMAND.to_string()),
            ],
        ),
        AddError::TableFull(n) => refusal("table_full", &[("max", &n.to_string())]),
        AddError::BadMatch(v) => refusal("bad_match", &[("given", &v)]),
        AddError::OpenMatch(v) => refusal("open_match", &[("given", &v)]),
        AddError::DeadMatch(v, forms) if forms.is_empty() => {
            refusal("dead_match_no_form", &[("given", &v)])
        }
        AddError::DeadMatch(v, forms) => {
            let forms: Vec<String> = forms.iter().map(|f| format!("`{f}`")).collect();
            refusal("dead_match", &[("given", &v), ("forms", &forms.join(", "))])
        }
        AddError::MatchNeedsToolEvent(v) => refusal("match_event", &[("event", &v)]),
        AddError::RefuseNeedsPreTool => refusal("refuse_event", &[]),
        AddError::RefuseNeedsMatch => refusal("refuse_match", &[]),
        AddError::WatchAction => refusal("watch_action", &[]),
        AddError::PulseNeedsStop(v) => refusal("pulse_event", &[("event", &v)]),
    }
}

fn add(args: &Args, cx: &mut Cx, p: &Project, asker: &Asker) -> R<()> {
    let event = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
    if event.is_empty() {
        return Err(refusal(
            "no_event",
            &[("events", &table::offered_events().join(", "))],
        ));
    }
    // An entry made for one intent speaks only there; one that ends at a gate is of the intent in hand.
    let end = end_of(args)?;
    let intent = if p.layout.has_intent()
        && (args.flag("intent").is_some() || matches!(end, End::Gate { .. }))
    {
        format!("{}/{}", p.space(), p.intent())
    } else {
        String::new()
    };
    let by = args
        .ctx
        .as_ref()
        .and_then(|c| c.session_id.clone())
        .unwrap_or_else(|| t("around.hooks.cmd.by_terminal", &[]));
    let mut new = New {
        event: event.to_string(),
        tool: args.flag("tool").unwrap_or("").to_string(),
        command: args.flag("match").unwrap_or("").to_string(),
        path: args.flag("path").unwrap_or("").to_string(),
        action: action_of(args)?,
        scope: scope_of(args)?,
        end,
        intent,
        by,
        at: util::now(),
    };
    if let Some(e) = table::not_offered(&new) {
        return Err(add_error(e));
    }
    if let Action::Command { argv } = &new.action {
        // What is wrong with the entry itself is said first. A hook runs the command in the folder of the project.
        table::add(&mut Table::default(), new.clone()).map_err(add_error)?;
        if let Some(why) = crate::guard::no_to_line(p, argv, &p.root) {
            return Err(refusal("guard", &[("why", &why)]));
        }
    }
    let for_role = matches!(new.scope, Scope::Role { .. });
    let by_path = !new.path.is_empty();
    let mut who = Map::new();
    if matches!(new.action, Action::Refuse { .. }) {
        // The gate is looked up in the intent of the entry, so with none it would never end.
        if matches!(new.end, End::Gate { .. }) && new.intent.is_empty() {
            return Err(from_key("around.limits.refuse.gate", &[]));
        }
        // What is wrong with the entry itself is said first, whoever asks.
        table::add(&mut Table::default(), new.clone()).map_err(add_error)?;
        let about = [new.command.as_str(), &new.path, &new.tool];
        let setting = asker.may_set(cx, args.flag("quote"), &Act::Set(&about))?;
        new.by = setting.by.clone();
        who = setting.fields();
    }
    let id = crate::context::hook_table::add(p, new, who)?.map_err(add_error)?;
    out(args, &json!({"id": id}), || {
        let mut said = t("around.hooks.cmd.added", &[("id", &id)]);
        if by_path {
            said.push('\n');
            said.push_str(&t("around.limits.added.path", &[]));
        }
        if for_role {
            said.push('\n');
            said.push_str(&t("around.hooks.cmd.added.role", &[]));
        }
        said
    });
    Ok(())
}

fn remove(args: &Args, cx: &mut Cx, p: &Project, asker: &Asker) -> R<()> {
    let id = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
    if id.is_empty() {
        return Err(refusal("no_id", &[]));
    }
    let why = args.flag("why").map(str::trim).filter(|w| !w.is_empty());
    let mut who = Map::new();
    asker.knows_entry(cx, id)?;
    if let Some(rule) = crate::context::hook_table::find(p, id)?.filter(Entry::is_refusal) {
        if why.is_none() {
            return Err(from_key("around.limits.refuse.why", &[("id", id)]));
        }
        let off = Act::TakeOff(Off {
            rule: id,
            since: &rule.at,
            is_duty: false,
        });
        who = asker.may_set(cx, args.flag("quote"), &off)?.fields();
    }
    let why = why.map_or_else(|| t("rebuild.hooks.why.removed", &[]), str::to_string);
    if !crate::context::hook_table::remove(p, id, &why, who)? {
        // The entry may stand in the old table that could not be read.
        if let Some((path, why)) = hooklog::unread(p) {
            let of = [("id", id), ("path", path.as_str()), ("why", why.as_str())];
            return Err(from_key("rebuild.hooks.unread_id", &of));
        }
        return Err(refusal("unknown_id", &[("id", id)]));
    }
    out(args, &json!({"removed": id}), || {
        t("around.hooks.cmd.removed", &[("id", id)])
    });
    Ok(())
}

/// `bf hooks setter add|drop SESSION`: the lead names one more session that sets rules, and takes the name off.
fn setter(args: &Args, cx: &mut Cx, p: &Project, asker: &Asker) -> R<()> {
    let word = |i: usize| args.pos.get(i).map_or("", |x| x.as_str());
    let (what, session) = (word(2), word(3));
    if !matches!(what, "add" | "drop") {
        return Err(from_key("around.setters.refuse.sub", &[("given", what)]));
    }
    // An agent stands after a slash, and it is never named.
    if table::safe_name(session).is_none() {
        return Err(from_key(
            "around.setters.refuse.session",
            &[("given", session)],
        ));
    }
    let setting = asker.may_name(cx)?;
    // The lead sets rules already, and as a named session it could name nobody any more.
    if what == "add" && asker.is_session(session) {
        return Err(from_key("around.setters.refuse.itself", &[]));
    }
    let is_named = setters::named(&cx.workspace_lines()?).contains(session);
    let add = what == "add";
    if !add && !is_named {
        return Err(from_key(
            "around.setters.refuse.unknown",
            &[("session", session)],
        ));
    }
    // A session that is named already is named once.
    if add != is_named {
        let mut line = Value::Object(setting.fields());
        line["session"] = json!(session);
        if let Some(why) = args.flag("why") {
            line["why"] = json!(why);
        }
        let kind = if add { SETTER_ADDED } else { SETTER_DROPPED };
        crate::context::record::append_to(p, &events::Scope::Workspace, Event::new(kind, line))?;
    }
    out(
        args,
        &json!({"session": session, "sets_rules": add}),
        || {
            let key = if add { "added" } else { "dropped" };
            t(&format!("around.setters.{key}"), &[("session", session)])
        },
    );
    Ok(())
}

/// The table as the log of a machine without the key reads: every line says that it was not checked here.
fn list_on_reader(args: &Args, p: &Project) -> R<()> {
    let tb = hooklog::on_reader(&p.root);
    let mut v = table::as_json(&tb).unwrap_or(Value::Null);
    v["checked"] = json!(false);
    // What this machine cannot know is said in those words, and never as an empty list.
    let whole = hooklog::is_whole_on_reader(&p.root);
    if !whole {
        v["old_table_carried"] = json!(false);
        if tb.entries.is_empty() {
            v["entries"] = Value::Null;
        }
    }
    out(args, &v, || {
        let mut lines: Vec<String> = tb.entries.iter().map(sentence).collect();
        if !whole {
            lines.push(t("rebuild.hooks.not_carried", &[]));
        } else if lines.is_empty() {
            lines.push(t("around.hooks.cmd.list.none", &[]));
        }
        let marked = lines.iter().map(|l| crate::reader::mark(p, l));
        marked.collect::<Vec<_>>().join("\n")
    });
    Ok(())
}

fn list(args: &Args, cx: &mut Cx, p: &Project, asker: &Asker) -> R<()> {
    let state = &p.state_dir();
    let (tb, ignored) = match crate::context::hook_table::current(p) {
        Read::Missing => (Table::default(), None),
        Read::Table(tb) => (tb, None),
        Read::Ignored(why) => (Table::default(), Some(why)),
    };
    let mut v = table::as_json(&tb).unwrap_or(Value::Null);
    if let Some(why) = &ignored {
        v["ignored"] = json!(why);
    }
    // Who sets rules, and on whose word each one stands, is in the log. One that does not read hides no entry.
    let log = cx.workspace_lines().unwrap_or_default();
    let (named, on_word) = (setters::named(&log), limits::on_word(&log));
    v["setters"] = json!(named);
    if !args.has("json") {
        // The list is shown all the same when that cannot be written, and a later word says what to do.
        let ids: Vec<&str> = tb.entries.iter().map(|e| e.id.as_str()).collect();
        let _ = asker.note_read(cx, &ids);
    }
    let lacks = hooklog::may_lack_the_old_table(p);
    if lacks {
        v["old_table_carried"] = json!(false);
        if tb.entries.is_empty() {
            v["entries"] = Value::Null;
        }
    }
    out(args, &v, || {
        if let Some(why) = &ignored {
            return t("around.hooks.cmd.list.ignored", &[("why", why)]);
        }
        let mut lines: Vec<String> = tb
            .entries
            .iter()
            .map(|e| {
                let mut line = match &e.action {
                    Action::Refuse { text } => rule_sentence(e, text, on_word.contains(&e.id)),
                    _ => sentence(e),
                };
                if table::was_stopped(state, &e.id) {
                    line.push(' ');
                    line.push_str(&t("around.hooks.stopped", &[("id", &e.id)]));
                }
                line
            })
            .collect();
        if lines.is_empty() && !lacks {
            lines.push(t("around.hooks.cmd.list.none", &[]));
        }
        let named = named.iter();
        lines.extend(named.map(|s| t("around.setters.added", &[("session", s)])));
        if lacks {
            lines.push(t("rebuild.hooks.not_carried", &[]));
        }
        lines.join("\n")
    });
    Ok(())
}

/// An entry that stops a call: what, for whom, why, who set it and when.
fn rule_sentence(e: &Entry, why: &str, on_word: bool) -> String {
    let (scope, end, intent) = reach(e);
    let key = if e.is_understood() {
        "line"
    } else {
        "line.unread"
    };
    t(
        &format!("around.limits.{key}"),
        &[
            ("id", &e.id),
            ("what", &limits::what(e)),
            ("scope", &scope),
            ("end", &end),
            ("intent", &intent),
            ("why", &limits::sentence(why)),
            ("at", &e.at),
            ("by", &said_by(&e.by, on_word)),
        ],
    )
}

fn sentence(e: &Entry) -> String {
    let action = match &e.action {
        Action::Reminder { text } => t("around.hooks.cmd.action.reminder", &[("text", text)]),
        Action::Notice { text } => t("around.hooks.cmd.action.notice", &[("text", text)]),
        Action::Engine { name } => t("around.hooks.cmd.action.engine", &[("name", name)]),
        Action::Command { argv } => t("around.hooks.cmd.action.command", &[("argv", argv)]),
        Action::Refuse { text } => t("around.hooks.cmd.action.refuse", &[("text", text)]),
    };
    let mut when = String::new();
    if !e.tool.is_empty() {
        when.push_str(&t("around.hooks.cmd.when.tool", &[("tool", &e.tool)]));
    }
    if !e.command.is_empty() {
        when.push_str(&t(
            "around.hooks.cmd.when.match",
            &[("pattern", &e.command)],
        ));
    }
    if !e.path.is_empty() {
        when.push_str(&t("around.hooks.cmd.when.path", &[("pattern", &e.path)]));
    }
    let (scope, end, intent) = reach(e);
    t(
        "around.hooks.cmd.line",
        &[
            ("id", &e.id),
            ("action", &action),
            ("event", &e.event),
            ("when", &when),
            ("scope", &scope),
            ("end", &end),
            ("intent", &intent),
            ("at", &e.at),
            ("by", &e.by),
        ],
    )
}

/// For whom an entry is, when it ends and the intent it is tied to, in words.
fn reach(e: &Entry) -> (String, String, String) {
    let scope = match &e.scope {
        Scope::Everyone => t("around.hooks.cmd.scope.everyone", &[]),
        Scope::Session { id } => t("around.hooks.cmd.scope.session", &[("id", id)]),
        Scope::Role { role } => t("around.hooks.cmd.scope.role", &[("role", role)]),
    };
    let end = match &e.end {
        End::Once => t("around.hooks.cmd.end.once", &[]),
        End::Gate { name } => t("around.hooks.cmd.end.gate", &[("name", name)]),
        End::Always => t("around.hooks.cmd.end.always", &[]),
    };
    let intent = if e.intent.is_empty() {
        String::new()
    } else {
        t("around.hooks.cmd.intent", &[("intent", &e.intent)])
    };
    (scope, end, intent)
}
