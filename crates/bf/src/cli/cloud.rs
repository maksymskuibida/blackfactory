//! `bf cloud setup [--from-source]`: print the setup script of a cloud environment, and do nothing else. It
//! needs no project.

use super::{pretty, Args};
use crate::refusal::{from_key, R};
use serde_json::json;

pub(crate) fn cmd_cloud(args: &Args) -> R<()> {
    if args.pos.len() != 2 || args.pos[1] != "setup" {
        return Err(from_key("cloud.usage", &[]));
    }
    let build = crate::cloud::this_build();
    let from_source = args.has("from-source");
    let script = crate::cloud::script(&build, from_source)?;
    // The script is printed bare, with no line of context, so that it can be saved as it comes.
    if args.has("json") {
        let v = json!({
            "version": build.version,
            "commit": build.commit,
            "from_source": from_source,
            "script": script,
        });
        println!("{}", pretty(&v));
    } else {
        print!("{script}");
    }
    Ok(())
}
