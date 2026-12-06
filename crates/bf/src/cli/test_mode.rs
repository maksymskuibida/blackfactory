//! `bf test-mode grant`.

use super::{out, project, Args};
use crate::gates;
use crate::refusal::R;

pub(crate) fn cmd_test_mode(args: &Args) -> R<()> {
    let p = project(args)?;
    if args.pos.get(1).map(|x| x.as_str()) != Some("grant") {
        return Err(crate::refusal::from_key("cli.test_mode.usage", &[]));
    }
    let v = gates::grant(&p, args.flag("quote").unwrap_or(""))?;
    out(args, &v, || {
        crate::strings::t(
            "cli.test_mode.granted",
            &[("applies_to", v["applies_to"].as_str().unwrap_or(""))],
        )
    });
    Ok(())
}
