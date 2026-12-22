//! `bf rules propose|proposals|accept|decline|retire|list` (C-15, S-19, J-8): the learning loop's
//! commands. The proposer hands in its proposals with its own token; the human's words accept, decline
//! and retire, and the ids come from the command (D-67).

use super::{out, start_dir, Args};
use crate::decisions::holds_name;
use crate::refusal::{from_key, R};
use crate::rules::{self, Decision};
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;

pub(crate) fn cmd_rules(args: &Args) -> R<()> {
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    if sub == "propose" {
        return cmd_propose(args);
    }
    if !matches!(sub, "proposals" | "accept" | "decline" | "retire" | "list") {
        return Err(from_key("cli.rules.usage", &[]));
    }
    let p = Project::discover_workspace(&start_dir(args))?;
    // Opened for the workspace, the command still runs under the fence of a working copy (R-4).
    super::enforce_zone(&p, args)?;
    let ctx = args.context()?;
    let _ = crate::session::settle(&p, &ctx);
    let space = args
        .flag("space")
        .map(str::to_string)
        .unwrap_or_else(|| ctx.space.clone());
    match sub {
        "proposals" => cmd_proposals(args, &p, &space),
        "list" => cmd_list(args, &p, &space),
        _ => cmd_decide(args, &p, &ctx, &space, sub),
    }
}

fn cmd_propose(args: &Args) -> R<()> {
    let p = super::project(args)?;
    let path = args.need("file", &t("cli.rules.need_file", &[]))?;
    let data: Value = if path == "-" {
        serde_json::from_str(&super::read_stdin())
            .map_err(|e| crate::refusal::err(e.to_string()))?
    } else {
        super::read_data_in(&p, path)?
    };
    if args.has("human") {
        return propose_correction(args, &p, &data);
    }
    let v = rules::propose(&p, &data, args.flag("token"))?;
    out(args, &v, || {
        let ids: Vec<&str> = v["proposed"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str())
            .collect();
        t(
            "cli.rules.proposed",
            &[
                ("count", &ids.len().to_string()),
                ("ids", &ids.join(", ")),
                ("space", s(&v, "space")),
            ],
        )
    });
    Ok(())
}

/// `bf rules propose --human --file <f> --quote "<their words>"`: the conductor's form for a correction
/// of the human, tied to the human's words (C-46, D-214).
fn propose_correction(args: &Args, p: &Project, data: &Value) -> R<()> {
    let quote = args.need("quote", &t("cli.rules.correction.need_quote", &[]))?;
    let v = rules::correction::file(p, data, quote)?;
    out(args, &v, || {
        let ids: Vec<&str> = v["proposed"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str())
            .collect();
        t(
            "cli.rules.correction.filed",
            &[
                ("count", &ids.len().to_string()),
                ("ids", &ids.join(", ")),
                ("space", s(&v, "space")),
                ("quote", s(&v, "quote")),
            ],
        )
    });
    Ok(())
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn cmd_proposals(args: &Args, p: &Project, space: &str) -> R<()> {
    let v = rules::proposals_json(p, space)?;
    out(args, &v, || {
        let rows = v["proposals"].as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            return t("cli.rules.proposals.none", &[]);
        }
        let mut lines = Vec::new();
        for r in &rows {
            lines.push(s(r, "id").to_string());
            lines.push(rules::set_in(s(r, "text")));
            if s(r, "source") == rules::correction::SOURCE {
                lines.push(t("cli.rules.correction.shown", &[("quote", s(r, "quote"))]));
            }
            let f: Vec<&str> = r["findings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .collect();
            lines.push(t(
                "cli.rules.proposal.findings",
                &[("findings", &f.join(", "))],
            ));
            lines.push(t(
                "cli.rules.proposal.touches",
                &[("touches", s(r, "touches"))],
            ));
            lines.push(String::new());
        }
        lines.push(t("cli.rules.proposals.footer", &[]));
        lines.join("\n")
    });
    Ok(())
}

fn cmd_list(args: &Args, p: &Project, space: &str) -> R<()> {
    let v = rules::list_json(p, space)?;
    out(args, &v, || {
        let mut lines = Vec::new();
        for l in v["layers"].as_array().into_iter().flatten() {
            let layer = s(l, "layer");
            lines.push(t(&format!("cli.layer.{layer}"), &[]));
            if let Some(c) = l.get("change_waits").filter(|c| c.is_object()) {
                lines.push(t(
                    "cli.rules.layer.change_waits",
                    &[("since", s(c, "since"))],
                ));
            }
            let rs = l["rules"].as_array().cloned().unwrap_or_default();
            let own = s(l, "own");
            if rs.is_empty() && own.is_empty() {
                lines.push(format!("  {}", t("cli.holds.empty", &[])));
            }
            for r in &rs {
                let f: Vec<&str> = r["findings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                lines.push(t(
                    "cli.rules.list.rule",
                    &[
                        ("id", s(r, "id")),
                        ("date", s(r, "date")),
                        ("findings", &f.join(", ")),
                    ],
                ));
                lines.push(rules::set_in(s(r, "text")));
            }
            if !own.is_empty() {
                lines.push(t("cli.rules.own_text", &[]));
                lines.push(rules::set_in(own));
            }
            lines.push(String::new());
        }
        lines.push(t("cli.holds.guidance", &[]));
        lines.join("\n")
    });
    Ok(())
}

/// The ids a flag names, parted by commas or spaces.
fn ids_of(v: &str) -> Vec<String> {
    v.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect()
}

fn cmd_decide(
    args: &Args,
    p: &Project,
    ctx: &crate::session::Ctx,
    space: &str,
    sub: &str,
) -> R<()> {
    let quote = args.flag("quote").unwrap_or("");
    let named: Vec<String> = args.pos.iter().skip(2).flat_map(|x| ids_of(x)).collect();
    let mut d = Decision::default();
    match sub {
        "accept" => {
            for n in named {
                match n.split_once(':') {
                    Some((id, layer)) => d.accept.push((id.to_string(), Some(layer.to_string()))),
                    None => d.accept.push((n, None)),
                }
            }
            if let Some(x) = args.flag("decline") {
                d.decline = ids_of(x);
            }
        }
        "decline" => d.decline = named,
        _ => d.retire = named,
    }
    let v = rules::decide(p, ctx, space, &d, quote)?;
    out(args, &v, || {
        let mut lines = Vec::new();
        let rows = v["decided"].as_array().cloned().unwrap_or_default();
        for r in &rows {
            let id = s(r, "id");
            match s(r, "result") {
                "accepted" => {
                    lines.push(t("cli.rules.accepted", &[("id", id)]));
                    let layer = s(r, "layer");
                    lines.push(t(
                        "cli.rules.accepted.layer",
                        &[
                            ("rule", s(r, "rule")),
                            ("layer", &t(&format!("cli.layer.{layer}"), &[])),
                        ],
                    ));
                    let roles: Vec<&str> = r["roles"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str())
                        .collect();
                    lines.push(t(
                        "cli.rules.accepted.roles",
                        &[("roles", &roles.join(", "))],
                    ));
                }
                "declined" => lines.push(t("cli.rules.declined", &[("id", id)])),
                _ => lines.push(t(
                    "cli.rules.retired",
                    &[
                        ("id", id),
                        ("layer", &t(&format!("cli.layer.{}", s(r, "layer")), &[])),
                    ],
                )),
            }
        }
        if sub != "retire" {
            lines.push(t("cli.rules.accepted.briefs_note", &[]));
        }
        let ids: Vec<String> = v["read_as"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect();
        if !ids.iter().any(|i| holds_name(s(&v, "message"), i)) {
            lines.push(t("cli.rules.read_as", &[("ids", &ids.join(", "))]));
        }
        lines.push(t("cli.decision.quote", &[("quote", s(&v, "quote"))]));
        lines.join("\n")
    });
    Ok(())
}
