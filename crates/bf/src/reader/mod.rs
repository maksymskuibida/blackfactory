//! A machine without the project's key is a reader: it reads everything, writes only a file of its own with
//! lines that carry no seal, and answers every sealed act with one "no".
//!
//! Whether a machine is one, and what it answers, stands in `store::machine`.

pub(crate) use crate::store::machine::project_id;
pub use crate::store::machine::{
    banner, doctor_line, half_made_line, holds_key, init_text, is_reader, is_reader_at, mark,
    mark_all, no_write, sealed_act, sealed_examples, sealed_no,
};
