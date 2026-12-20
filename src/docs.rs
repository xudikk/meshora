//! Language reference text (printed by `meshora docs`, served over MCP).
use crate::lang::{FUNCTIONS, METHODS};
use crate::material::PRESETS;

pub fn reference() -> String {
    let mut s = String::from(include_str!("../docs/reference_head.md"));
    s.push_str("\n## Shapes and helpers\n\n");
    for (sig, d) in FUNCTIONS {
        s.push_str(&format!("- `{sig}`: {d}\n"));
    }
    s.push_str("\n## Methods (chain them; each returns a new shape)\n\n");
    for (sig, d) in METHODS {
        s.push_str(&format!("- `{sig}`: {d}\n"));
    }
    s.push_str("\n## Material presets\n\nCall a preset like a function: `oak = wood(color: #b98a58, rough: 0.5)`. The first unnamed argument is the color.\n\n");
    for (n, d) in PRESETS {
        s.push_str(&format!("- `{n}`: {d}\n"));
    }
    s.push_str(include_str!("../docs/reference_tail.md"));
    s
}

/// One-screen summary, small enough to live inside an MCP tool description.
pub fn cheatsheet() -> &'static str {
    include_str!("../docs/cheatsheet.md")
}
