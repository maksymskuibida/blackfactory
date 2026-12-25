//! The question records of an old run as they lie in its files, for whoever reads the human's answers. The log holds the
//! word the human typed. What they were asked, what they could pick and what they passed over stand only here.

use super::facts::{Answer, Facts};
use serde_json::{json, Map, Value};
use std::path::Path;

/// Take in the record of each answered question from the folder `records`. One that is gone or cannot be read is marked
/// at its answer already.
pub fn fill(f: &mut Facts, records: &Path) {
    for a in f.answers.iter().filter(|a| !a.record_missing) {
        let text = std::fs::read_to_string(records.join(format!("{}.toml", a.question)));
        let table = text.ok().and_then(|t| t.parse::<toml::Table>().ok());
        if let Some(record) = table.and_then(|t| serde_json::to_value(t).ok()) {
            f.questions.insert(a.question.clone(), record);
        }
    }
}

/// An answer with everything that is known of its question. A field that holds nothing is left out.
pub fn shown(f: &Facts, a: &Answer) -> Map<String, Value> {
    let mut out = Map::new();
    let mut put = |name: &str, value: Value| {
        if ![json!(""), json!([]), json!({}), Value::Null].contains(&value) {
            out.insert(name.to_string(), value);
        }
    };
    let record = f.questions.get(&a.question);
    let keys: Vec<&str> = a.choice.split(',').map(str::trim).collect();
    let options = record.and_then(|r| r["options"].as_array());
    let options: Vec<Value> = options
        .into_iter()
        .flatten()
        .map(|o| {
            let picked = o["key"].as_str().is_some_and(|k| keys.contains(&k));
            json!({"picked": picked, "option": o})
        })
        .collect();
    let chosen: Vec<&String> = a.chosen.iter().filter(|c| !c.is_empty()).collect();
    put("question", json!(a.title));
    // The key of an option says nothing beside its text, and stands in where one of the texts is not known.
    let of_keys = keys.iter().filter(|k| !k.is_empty()).count();
    if chosen.len() < of_keys {
        put("choice", json!(a.choice));
    }
    put("chosen", json!(chosen));
    put("other", json!(a.other));
    put("note", json!(a.note));
    put("words", json!(a.words));
    put("options", json!(options));
    // What else the record says of the question and of the answer.
    let known = ["id", "kind", "title", "options", "answer"];
    let of_answer = ["choice", "choices", "other", "note"];
    let rest = record.and_then(Value::as_object).into_iter().flatten();
    for (name, value) in rest.filter(|(name, _)| !known.contains(&name.as_str())) {
        put(&format!("asked.{name}"), value.clone());
    }
    let answer = record.and_then(|r| r["answer"].as_object());
    for (name, value) in answer.into_iter().flatten() {
        if !of_answer.contains(&name.as_str()) {
            put(&format!("answer.{name}"), value.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_shows_every_option_and_a_choice_whose_text_is_not_known() {
        let mut f = Facts::default();
        let a = Answer {
            question: "Q-1".into(),
            title: "How many?".into(),
            choice: "b, z".into(),
            chosen: vec!["Three".into()],
            ..Answer::default()
        };
        let record = json!({"title": "How many?", "text": "On the scale.",
            "options": [{"key": "a", "text": "Two"}, {"key": "b", "text": "Three", "tip": "slower"}],
            "answer": {"choices": ["b", "z"], "until": "spring"}});
        f.questions.insert("Q-1".into(), record);
        let shown = shown(&f, &a);
        assert_eq!(shown["choice"], "b, z", "the text of z is not known");
        assert_eq!(shown["asked.text"], "On the scale.");
        assert_eq!(shown["answer.until"], "spring");
        let picked: Vec<bool> = shown["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["picked"] == true)
            .collect();
        assert_eq!(picked, [false, true]);
        assert_eq!(shown["options"][1]["option"]["tip"], "slower");
        assert!(!shown.contains_key("note"));
    }
}
