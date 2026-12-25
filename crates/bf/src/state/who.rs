//! Who makes a call: a session, or an agent of one.

use serde_json::Value;

/// A caller. An empty text is something the engine does not know.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    pub session: String,
    /// The agent's id; empty for a session.
    pub agent: String,
    /// The agent's type; empty for a session.
    pub role: String,
}

impl Who {
    /// The session with this id, or nobody known for none.
    pub fn session(id: Option<&str>) -> Who {
        Who {
            session: id.unwrap_or("").to_string(),
            ..Who::default()
        }
    }

    /// The caller a hook's payload names.
    pub fn of_payload(payload: &Value) -> Who {
        let text = |k: &str| payload[k].as_str().unwrap_or("").to_string();
        Who {
            session: text("session_id"),
            agent: text("agent_id"),
            role: text("agent_type"),
        }
    }
}
