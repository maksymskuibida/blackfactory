//! `bf gate open|skip|approve|reject|status`.

use super::{out, project, Args};
use crate::refusal::{refuse, R};
use crate::{events, gates};
use serde_json::json;

pub(crate) fn cmd_gate(args: &Args) -> R<()> {
    let p = project(args)?;
    match args.pos_at(1, "`open`, `approve`, `reject` or `status`")? {
        "open" => {
            let kind = args.pos_at(2, "a gate kind")?;
            let g = gates::open(&p, kind, args.flag("ref"))?;
            out(args, &gates::gate_json(&g), || g.id.clone());
        }
        "skip" => {
            let kind = args.pos_at(2, "a gate kind (ui)")?;
            let v = gates::skip(&p, kind, args.flag("quote").unwrap_or(""))?;
            out(args, &v, || format!("the {kind} gate is skipped"));
        }
        "approve" => {
            let g = gates::approve(
                &p,
                args.pos_at(2, "a gate ID")?,
                args.has("simulated"),
                args.flag("quote").unwrap_or(""),
            )?;
            let ctx = args.context()?;
            out(args, &gates::gate_json(&g), || {
                decided_text(
                    &p,
                    &ctx,
                    &g,
                    "cli.decision.gate.approved",
                    args.flag("quote"),
                )
            });
        }
        "reject" => {
            let g = gates::reject(
                &p,
                args.pos_at(2, "a gate ID")?,
                args.flag("note").unwrap_or(""),
                args.flag("quote").unwrap_or(""),
            )?;
            let ctx = args.context()?;
            out(args, &gates::gate_json(&g), || {
                decided_text(
                    &p,
                    &ctx,
                    &g,
                    "cli.decision.gate.rejected",
                    args.flag("quote"),
                )
            });
        }
        "status" => {
            let st = events::replay(&p)?;
            let v = json!(st.gates.iter().map(gates::gate_json).collect::<Vec<_>>());
            out(args, &v, || {
                if st.gates.is_empty() {
                    "no gates yet".into()
                } else {
                    st.gates
                        .iter()
                        .map(|g| {
                            format!(
                                "{} {}{}{}",
                                g.id,
                                g.status,
                                if g.simulated { " (simulated)" } else { "" },
                                if g.quote.is_empty() {
                                    String::new()
                                } else {
                                    format!(
                                        " - decided on the words: \"{}\" (the human's whole message: \"{}\"){}",
                                        g.quote,
                                        g.message,
                                        if g.caution.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" - caution: {}", g.caution)
                                        } + &if g.transcript.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" - transcript: {}", g.transcript)
                                        }
                                    )
                                }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            });
        }
        _ => {
            return Err(refuse(
                "run `bf gate`",
                "unknown subcommand",
                &["Use `open`, `approve`, `reject` or `status`."],
                "The command prints its result.",
            ))
        }
    }
    Ok(())
}

/// The line with the next step of this intent (`cli.decision.next`), from what `bf next` offers first.
/// Left out when nothing is offered.
pub(crate) fn next_step_line(p: &crate::store::Project) -> Option<String> {
    use crate::strings::t;
    // Read only: `bf next` itself writes (holds, fixes), and a decision's output must not.
    let st = events::replay(p).ok()?;
    let design_only = st.active_run().is_none() && !st.gate_passed("plan", None);
    let step = if design_only {
        let ds = crate::run::design_directives(p, &st);
        let d = ds.first()?;
        ["note", "command", "action"]
            .iter()
            .filter_map(|f| d[*f].as_str())
            .find(|s| !s.is_empty())?
            .to_string()
    } else {
        t("cli.decision.next.run", &[])
    };
    Some(t("cli.decision.next", &[("step", &step)]))
}

/// What a decision on a gate prints (S-17): the context, what was decided, the quoted words, that the
/// gate decides a merge for a checkpoint step, and the next step of this intent. The groups of the
/// other intents that wait (`cli.decision.others_untouched`) and of the intents that lack a merged
/// work (`cli.decision.merge.others_lack`) come with the unit that brings the list of what waits.
fn decided_text(
    p: &crate::store::Project,
    ctx: &crate::session::Ctx,
    g: &events::Gate,
    key: &str,
    quote: Option<&str>,
) -> String {
    use crate::strings::t;
    let intent = ctx.intent.clone().unwrap_or_default();
    let mut lines = vec![
        t(
            "cli.decision.context",
            &[("space", &ctx.space), ("intent", &intent)],
        ),
        t(
            key,
            &[
                ("gate", &g.id),
                ("round", &g.round.to_string()),
                (
                    "simulated",
                    &if g.simulated {
                        t("cli.decision.simulated", &[])
                    } else {
                        String::new()
                    },
                ),
            ],
        ),
    ];
    if let Some(q) = quote.filter(|q| !q.trim().is_empty()) {
        lines.push(t("cli.decision.quote", &[("quote", q.trim())]));
    }
    if g.kind == "checkpoint-step" && key == "cli.decision.gate.approved" {
        lines.push(t(
            "cli.decision.gate.merge",
            &[("checkpoint", g.refr.as_deref().unwrap_or(""))],
        ));
    }
    lines.extend(next_step_line(p));
    lines.join("\n")
}
