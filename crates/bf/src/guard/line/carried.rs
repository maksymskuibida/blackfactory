//! The lines that a command hands on: what git, a pager or an editor is told to run. Each is judged as a line of its own.
//! A command that a call gives the engine to run is judged by the engine itself (`guard::no_to`), for the project it works
//! on. Here it is judged only when that is another project than the one of the table.

use super::super::engine_calls::carried_lines;
use super::super::engine_folders::{folders_in_another_project, lines_for_the_engine};
use super::super::refusals::No;
use super::folder::Here;
use super::{judged, spent, Line};
use crate::shell::Parsed;

pub(super) fn judge(line: &Line, p: &Parsed, here: &Here) -> Result<(), No> {
    for l in carried_lines(&p.words) {
        judged(line.table, &here.dir, &l)?;
    }
    let program = crate::shell::program_index(&p.words);
    let Some(i) = program.filter(|i| crate::shell::is_engine(&p.words[*i])) else {
        return Ok(());
    };
    let call = &p.words[i..];
    let lines = lines_for_the_engine(call, &line.readings);
    if lines.is_empty() {
        return Ok(());
    }
    for folder in
        folders_in_another_project(line.table, call, &line.readings, &here.start, &here.dir)
    {
        spent(1)?;
        for l in &lines {
            judged(line.table, &folder, l)?;
        }
    }
    Ok(())
}
