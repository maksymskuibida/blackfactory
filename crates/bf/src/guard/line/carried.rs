//! The lines that a command hands on: what git, a pager or an editor is told to run, and what a call of the engine runs. Each is
//! judged as a line of its own.

use super::super::engine_calls::carried_lines;
use super::super::engine_folders::{folders_of_a_run, lines_for_the_engine};
use super::super::refusals::No;
use super::folder::Here;
use super::{judged, Line};
use crate::shell::Parsed;

pub(super) fn judge(line: &Line, p: &Parsed, here: &Here) -> Result<(), No> {
    let carried = carried_lines(&p.words).into_iter();
    let mut handed: Vec<(String, String)> = carried.map(|l| (l, here.dir.clone())).collect();
    let program = crate::shell::program_index(&p.words);
    if let Some(i) = program.filter(|i| crate::shell::is_engine(&p.words[*i])) {
        let call = &p.words[i..];
        let lines = lines_for_the_engine(call, &line.readings);
        if !lines.is_empty() {
            let Some(folders) = folders_of_a_run(line.table, call, &here.dir) else {
                return Err(No::Budget);
            };
            for l in lines {
                handed.extend(folders.iter().map(|d| (l.clone(), d.clone())));
            }
        }
    }
    for (l, folder) in handed {
        judged(line.table, &folder, &l)?;
    }
    Ok(())
}
