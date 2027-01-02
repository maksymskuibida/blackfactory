//! The ledger as data with what the engine knows beside it, in the one file that the panel shows to the human.

use crate::context::caller::who::Who;
use crate::facts::gather::data_dir;
use crate::refusal::R;
use crate::standing::ledger::read_ledger;
use crate::statecache::Cx;
use crate::store::Project;
use serde_json::{json, Value};

pub(crate) fn engine_of(cx: &mut Cx, v: &super::view::View) -> Value {
    let mut engine = v.data.clone();
    engine["rules"] = json!(super::limits::history(cx));
    engine["waiting"] = json!(v.waiting);
    engine["checklist"] = json!(v.checklist);
    engine["glossary"] = v.names.json();
    engine
}

/// When the ledger was written, every job with what its session says of it, and the last run of each check.
pub(crate) fn with_texts(cx: &mut Cx, data: &mut Value) -> R<()> {
    let p = &cx.project().clone();
    let (jobs, alone) = super::states::jobs_json(p);
    data["ledger"] = super::states::of_ledger(p);
    data["jobs"] = jobs;
    data["states_without_job"] = alone;
    data["checks"] = super::pulse::last_runs(cx)?;
    Ok(())
}

pub(crate) fn write_data(p: &Project, data: &Value) -> R<()> {
    let dir = data_dir(p);
    std::fs::create_dir_all(&dir)?;
    crate::util::atomic_write(
        &dir.join("ledger.json"),
        serde_json::to_string_pretty(data)?.as_bytes(),
    )?;
    Ok(())
}

/// The hook's action: the data file as `bf ledger --json` gives it to a lead. The panel shows this one file to
/// the human, so it never holds the view of a worker, whoever writes it.
pub(crate) fn refresh(cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let ledger = read_ledger(&p);
    if let (Some(mut data), None) = (ledger.view, ledger.fault) {
        let v = super::view::view(cx, &Who::default())?;
        data["engine"] = engine_of(cx, &v);
        with_texts(cx, &mut data)?;
        write_data(&p, &data)?;
    }
    Ok(())
}
