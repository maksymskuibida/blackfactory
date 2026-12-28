//! The harness adapter data (component: the harness adapter): what the engine knows of the
//! harness, compiled into the binary by `build.rs` from `harness/claude/adapter.toml`.

/// A tool of the harness and the input field that carries its text; an empty field means every text
/// of the tool's input.
pub struct ToolField {
    pub tool: &'static str,
    pub field: &'static str,
}

/// A tool call that starts a session on another machine: the tool and, when `field` is set, the input
/// field that says so, with one of `values`, or any text when `values` is empty.
pub struct RemoteTool {
    pub tool: &'static str,
    pub field: &'static str,
    pub values: &'static [&'static str],
}

/// One of the harness's hooks that the engine answers with its hook command.
pub struct HookEvent {
    /// The engine's name of the event: the argument of the hook command.
    pub event: &'static str,
    /// The harness's name of the hook.
    pub harness: &'static str,
    /// What the harness filters the hook's calls by; empty for none.
    pub matcher: &'static str,
    /// The seconds the harness gives the hook.
    pub timeout: u32,
    /// The form of the engine's answer as JSON, with `<text>` and `<human>` as places; empty for none.
    pub answer: &'static str,
}

/// The adapter data of one harness. A path that starts with `~/` is under the account's home
/// (`session::home::resolve_tilde`).
pub struct Data {
    /// The folder of the session files.
    pub session_dir: &'static str,
    /// The name form of a session file; `<pid>` stands for the process number.
    pub session_file: &'static str,
    pub key_pid: &'static str,
    pub key_proc_start: &'static str,
    pub key_session_id: &'static str,
    /// The variable that names the session when the walk finds no file.
    pub fallback_variable: &'static str,
    /// The harness's own configuration variable.
    pub config_variable: &'static str,
    /// The fields of a subagent's hook payload.
    pub subagent_fields: &'static [&'static str],
    /// The programs that are the harness itself.
    pub programs: &'static [&'static str],
    /// The package names under which the harness starts through a runner or a script path.
    pub packages: &'static [&'static str],
    /// The folder of the transcripts.
    pub transcript_dir: &'static str,
    /// The forms of the command that sets the human-absent flag; the first is the one named.
    pub absent_commands: &'static [&'static str],
    /// The forms a started session's first message begins with.
    pub nested_forms: &'static [&'static str],
    /// Every line of the frame around a comment on an artifact, which the app hands over as a message: before it and after it.
    pub comment_before: &'static [&'static str],
    pub comment_after: &'static [&'static str],
    /// The lines before and after what the comment says, without the token that ends them.
    pub comment_begin: &'static str,
    pub comment_end: &'static str,
    /// The start of the name of the tag around the text of a comment, as the tool that reads comments gives it.
    pub comment_tag: &'static str,
    /// The tool that reads the comments of a page, and the server of the platform that brings it: its name, and where it comes from.
    pub comments_tool: &'static str,
    pub comments_server: &'static str,
    pub comments_source: &'static str,
    /// What stands in the notice that something waits for the session.
    pub queue_notice: &'static str,
    /// The permission modes in which a tool asks before it runs.
    pub ask_modes: &'static [&'static str],
    /// The tools that plan mode is entered or left with.
    pub plan_tools: &'static [&'static str],
    /// The tools that ask the human for access.
    pub access_tools: &'static [&'static str],
    /// The tools that ask the human a question, each with the field that makes a call a question.
    pub question_tools: &'static [ToolField],
    /// The tools that run a command line or a script, each with the field that carries it.
    pub command_tools: &'static [ToolField],
    /// The tools that type into an app or send a message to a session.
    pub input_tools: &'static [ToolField],
    /// The tool calls that start a session on another machine.
    pub remote_session_tools: &'static [RemoteTool],
    /// The command lines that do, as word patterns (`around::hooktable::words_fit`).
    pub remote_session_commands: &'static [&'static str],
    /// The hooks of the harness other than the tool hook and the prompt hook.
    pub hook_events: &'static [HookEvent],
}

include!(concat!(env!("OUT_DIR"), "/adapter_data.rs"));

/// The name of the session file of a process.
pub fn session_file_name(pid: u32) -> String {
    DATA.session_file.replace("<pid>", &pid.to_string())
}

/// Whether the adapter names the event, or it is one the dispatcher answers with nothing: a stop of the
/// unit map, or a wider event of the harness.
pub fn knows(event: &str) -> bool {
    DATA.hook_events.iter().any(|e| e.event == event)
}
