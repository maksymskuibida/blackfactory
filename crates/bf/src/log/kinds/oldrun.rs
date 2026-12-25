//! The names of the lines about an old run that moved here.

/// The numbers of an old run that moved here: `run`, and `above`, for each letter the highest number that an old id has. What the
/// engine counts from then on goes above it.
pub const NUMBERS_START: &str = "numbers.start";

/// Somebody asked for a reading. `run`, `asker`, `items` (how many there were to read), `ids` (which ones), and the token's hash.
/// No numbers.
pub const READING_ASKED: &str = "oldrun.reading.asked";
/// A reader's verdicts. `run`, `reading` (a name for this line, which a clearing uses), `by`, `agent_type`, and `items`: for each its `id`, `pass`, `said`, `fp`, the
/// fingerprint of the texts that were read, and `answers`, the hash of each answer as it was shown. No numbers: the ids are those of the new files.
pub const READING_RECORDED: &str = "oldrun.reading.recorded";
