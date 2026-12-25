//! What in a line names another line or an id that the engine counted, for the table of the kinds.

/// The log a number points into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum In {
    /// The log the line lies in.
    Own,
    /// The log that the field at this path names, or the line's own when it names none.
    Named(&'static str),
    /// The log of the intent that the fields `space` and `intent` name.
    OfIntent,
    Workspace,
}

/// The fields of one kind of line. A path goes through objects with `.`, and `[]` stands for each item of a list.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub kind: &'static str,
    /// The fields that hold the number of a line.
    pub lines: &'static [(&'static str, In)],
    /// The field that holds an id the engine counted for this line, with its letter.
    pub counted: Option<(&'static str, &'static str)>,
    /// The fields that name such ids of other lines.
    pub names: &'static [&'static str],
}

/// The letter of a verification, whose number stands alone in its field.
pub const VERIFICATION: &str = "V";

pub(super) const NONE: &[(&str, In)] = &[];
pub(super) const TURN: &[(&str, In)] = &[("turn", In::Named("log"))];
pub(super) const WORD: &[(&str, In)] = &[("word.turn", In::Named("word.log"))];
pub(super) const MESSAGE: &[(&str, In)] = &[("message", In::Named("log"))];

/// A row without its kind, which the table fills in.
pub(super) const fn row(lines: &'static [(&'static str, In)]) -> Row {
    Row {
        kind: "",
        lines,
        counted: None,
        names: &[],
    }
}

pub(super) const fn naming(names: &'static [&'static str]) -> Row {
    Row { names, ..row(NONE) }
}

pub(super) const fn counting(letter: &'static str, field: &'static str) -> Row {
    Row {
        counted: Some((letter, field)),
        ..row(NONE)
    }
}

impl Row {
    pub(super) const fn names(self, names: &'static [&'static str]) -> Row {
        Row { names, ..self }
    }

    pub(super) const fn counted(self, letter: &'static str, field: &'static str) -> Row {
        Row {
            counted: Some((letter, field)),
            ..self
        }
    }
}
