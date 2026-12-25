//! The verifier's results file: one item for each promise, `pass` or `fail`, one sentence of what was seen
//! and the proof.
//!
//! It is written in the record format, one item to a line:
//!
//! ```text
//! - P-1 | pass | The page opens and shows the list.
//!   receipts: rc-00003, rc-00004
//! - P-2 | fail | The export button does nothing.
//!   steps: Opened the page, pressed the button, nothing downloaded.
//! ```
//!
//! This module only reads. A file that cannot be read is an input error that names the file and the line.
//! A file with a missing, a repeated or an extra item reads without a complaint: the deciding function
//! counts it as a verification that did not pass, and it is recorded all the same.

use crate::flow::page::{self, Fault, ParseError};
use crate::refusal::{err, Fail};
use crate::strings;

/// One item of the file as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub id: String,
    pub pass: bool,
    /// The one sentence of what the verifier saw.
    pub sentence: String,
    /// The receipts the item names as proof, in the order written.
    pub receipts: Vec<String>,
    /// The steps taken where no command can show the result.
    pub steps: String,
    pub line: usize,
}

/// Why a file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    Parse(ParseError),
    /// An item whose kind is neither `pass` nor `fail`.
    BadKind {
        file: String,
        line: usize,
        id: String,
        kind: String,
    },
}

/// Read the results file `text`; `file` is only a name for the errors.
pub fn read(file: &str, text: &str) -> Result<Vec<Said>, ReadError> {
    let parsed = page::parse(file, text).map_err(ReadError::Parse)?;
    let mut out = Vec::new();
    for item in parsed.items {
        let pass = match item.kind.as_str() {
            "pass" => true,
            "fail" => false,
            other => {
                return Err(ReadError::BadKind {
                    file: file.to_string(),
                    line: item.line,
                    id: item.id,
                    kind: other.to_string(),
                })
            }
        };
        let mut receipts = Vec::new();
        let mut steps = Vec::new();
        for (name, value) in &item.parts {
            match name.as_str() {
                "receipts" => receipts.extend(
                    value
                        .split([',', ' ', '\n'])
                        .map(str::trim)
                        .filter(|r| !r.is_empty())
                        .map(str::to_string),
                ),
                "steps" if !value.trim().is_empty() => steps.push(value.trim().to_string()),
                _ => {}
            }
        }
        out.push(Said {
            id: item.id,
            pass,
            sentence: item.sentence,
            receipts,
            steps: steps.join("\n"),
            line: item.line,
        });
    }
    Ok(out)
}

/// The words of a read error, for the command to print as a plain input error.
pub fn words(e: &ReadError) -> String {
    match e {
        ReadError::Parse(p) => {
            let (key, extra): (&str, Option<String>) = match &p.fault {
                Fault::TabIndent => ("verify.results.fault.tab", None),
                Fault::BadItemLine { text } => ("verify.results.fault.item", Some(text.clone())),
                Fault::IndentedItem { text } => {
                    ("verify.results.fault.indented_item", Some(text.clone()))
                }
                Fault::CutOff { text } => ("verify.results.fault.cut_off", Some(text.clone())),
                Fault::BadId { id } => ("verify.results.fault.id", Some(id.clone())),
                Fault::DuplicateId { id, .. } => {
                    ("verify.results.fault.duplicate", Some(id.clone()))
                }
            };
            strings::t(
                key,
                &[
                    ("file", &p.file),
                    ("line", &p.line.to_string()),
                    ("text", extra.as_deref().unwrap_or("")),
                    ("id", extra.as_deref().unwrap_or("")),
                ],
            )
        }
        ReadError::BadKind {
            file,
            line,
            id,
            kind,
        } => strings::t(
            "verify.results.bad_kind",
            &[
                ("file", file),
                ("line", &line.to_string()),
                ("id", id),
                ("kind", kind),
            ],
        ),
    }
}

/// A read error as the plain error of a command.
pub fn fail(e: &ReadError) -> Fail {
    err(words(e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "# Results\n\n- P-1 | pass | The page opens.\n  receipts: rc-00003, rc-00004\n- P-2 | fail | The export does nothing.\n  steps: Pressed the button.\n    Nothing came down.\n";

    #[test]
    fn items_are_read_with_their_proof() {
        let r = read("results.md", GOOD).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[0].pass);
        assert_eq!(r[0].receipts, vec!["rc-00003", "rc-00004"]);
        assert!(r[0].steps.is_empty());
        assert!(!r[1].pass);
        assert!(r[1].receipts.is_empty());
        assert_eq!(r[1].steps, "Pressed the button.\nNothing came down.");
        assert_eq!(r[1].sentence, "The export does nothing.");
    }

    #[test]
    fn a_kind_that_is_not_pass_or_fail_names_the_file_and_the_line() {
        let e = read("results.md", "- P-1 | maybe | Not sure.\n").unwrap_err();
        assert!(matches!(&e, ReadError::BadKind { line: 1, kind, .. } if kind == "maybe"));
        let said = words(&e);
        assert!(
            said.contains("results.md") && said.contains('1') && said.contains("maybe"),
            "{said}"
        );
    }

    #[test]
    fn a_line_that_looks_like_an_item_but_is_not_one_is_an_input_error() {
        let e = read("results.md", "## Results\n- P-1 | pass |\n").unwrap_err();
        assert!(matches!(e, ReadError::Parse(_)));
        assert!(words(&e).contains("results.md"));
    }

    #[test]
    fn a_missing_a_repeated_or_an_extra_item_still_reads() {
        let text = "- P-1 | pass | One.\n  steps: seen\n- P-1 | pass | Again.\n  steps: seen\n- X-9 | pass | Extra.\n  steps: seen\n";
        let r = read("r.md", text).unwrap();
        assert_eq!(r.len(), 3, "the function counts them, the reader does not");
    }

    #[test]
    fn a_receipt_list_may_be_split_over_commas_and_spaces() {
        let r = read(
            "r.md",
            "- P-1 | pass | One.\n  receipts: rc-00001 rc-00002,rc-00003\n",
        )
        .unwrap();
        assert_eq!(r[0].receipts, vec!["rc-00001", "rc-00002", "rc-00003"]);
    }
}
