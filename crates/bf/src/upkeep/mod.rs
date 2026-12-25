//! What keeps a machine's own files and logs in order: the state folder made again, a log taken as it stands, what the human
//! was told of it, and the steps after a message.

pub mod catch_up;
pub mod rebuild;
pub mod take;
pub mod told;
