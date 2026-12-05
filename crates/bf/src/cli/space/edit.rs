//! `bf space edit` (D-65): the edit copy of a space's files. Built by unit U-28; until then it
//! answers with the not-built refusal of C-1.

use super::super::{not_built, Args};
use crate::refusal::R;

pub(crate) fn cmd_edit(_args: &Args) -> R<()> {
    Err(not_built("space edit"))
}
