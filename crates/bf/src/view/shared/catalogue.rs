//! The page catalogue: every page the index lists, by page name.

/// One page the index lists: its name, and the file the page is written to.
pub struct Page {
    /// The page name; `<stage>`, `<unit>` and `<A-n>` stand for the part that varies.
    pub name: &'static str,
    /// The page file name, with the same parts.
    pub file: &'static str,
}

/// Every page the index lists.
pub const CATALOGUE: &[Page] = &[
    Page {
        name: "index",
        file: "index.html",
    },
    Page {
        name: "gate-<gate-id>",
        file: "gate-<gate-id>.html",
    },
    Page {
        name: "questions",
        file: "questions.html",
    },
    Page {
        name: "questions-<stage>",
        file: "questions-<stage>.html",
    },
    Page {
        name: "questions-<unit>",
        file: "questions-<unit>.html",
    },
    Page {
        name: "ledger",
        file: "ledger.html",
    },
    Page {
        name: "plan",
        file: "plan.html",
    },
    Page {
        name: "run",
        file: "run.html",
    },
    Page {
        name: "checkpoint-<K>",
        file: "checkpoint-<K>.html",
    },
    Page {
        name: "coverage",
        file: "coverage.html",
    },
    Page {
        name: "amendment-<A-n>",
        file: "amendment-<A-n>.html",
    },
    Page {
        name: "map",
        file: "map.html",
    },
];
