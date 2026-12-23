//! What the human picked for each question of an old run, from the record files of the questions.

use super::facts::Facts;
use std::path::Path;

/// Put into each answer what the human picked, from the question's record file in `records`. A record
/// that is missing or cannot be read leaves the answer as the log had it, and marks it.
pub fn answers_from_records(f: &mut Facts, records: &Path) {
    f.answers.iter_mut().for_each(|a| a.record_missing = true);
    answers_from(f, |file| std::fs::read_to_string(records.join(file)).ok());
}

/// The same for the answers whose record is missing so far. `read` gives the text of a record file by its name.
pub fn answers_from(f: &mut Facts, read: impl Fn(&str) -> Option<String>) {
    for a in f.answers.iter_mut().filter(|a| a.record_missing) {
        // The id names a file, so only an id of the engine's own shape is looked up.
        if !a
            .question
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            continue;
        }
        let Some(rec) =
            read(&format!("{}.toml", a.question)).and_then(|t| t.parse::<toml::Table>().ok())
        else {
            continue;
        };
        a.record_missing = false;
        let text = |v: Option<&toml::Value>| v.and_then(|v| v.as_str()).unwrap_or("").to_string();
        a.title = text(rec.get("title"));
        a.context = text(rec.get("context"));
        let given = rec.get("answer");
        let answer = given.and_then(|v| v.as_table());
        a.other = text(answer.and_then(|t| t.get("other")));
        a.note = text(answer.and_then(|t| t.get("note")));
        // A question with one answer has `choice`, one with several has the list `choices`.
        let of = |k: &str| match answer.and_then(|t| t.get(k)) {
            Some(toml::Value::String(s)) => vec![s.trim().to_string()],
            Some(toml::Value::Array(v)) => v
                .iter()
                .filter_map(|k| k.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        let mut keys = of("choice");
        keys.extend(of("choices"));
        let options = rec.get("options").and_then(|v| v.as_array());
        a.chosen = keys
            .iter()
            .filter_map(|k| {
                let option = options?
                    .iter()
                    .find(|o| o.get("key").and_then(|v| v.as_str()) == Some(k))?;
                Some(text(option.get("text")))
            })
            .collect();
        a.choice = keys.join(", ");
        // An answer of another shape is given as it stands: the words of the human are never left out.
        if a.choice.is_empty() && a.other.is_empty() && a.note.is_empty() {
            a.other = match given {
                Some(toml::Value::String(words)) => words.clone(),
                Some(shape) => shape.to_string(),
                None => String::new(),
            };
        }
    }
}
