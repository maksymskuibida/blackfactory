//! Files that no person made: installed packages, caches and what a build left, where git ignores them, and the pages that the
//! engine writes for its gates. A record can give a name that such a file has too, and there are thousands of them. So a package
//! is never listed as an approved file, and a file of a build only when a record gives its whole path. All are counted by
//! folder with their first names. A file that git does not ignore is somebody's, whatever its folder is called.

/// Folders that only a program fills. Nobody is asked about a file in one, so a name that a person may use is not here.
const FETCHED: &[&str] = &[
    "node_modules",
    "bower_components",
    "jspm_packages",
    "site-packages",
    ".venv",
    "__pycache__",
    "__pypackages__",
    ".tox",
    ".nox",
    ".eggs",
    ".gradle",
    ".m2",
    ".ivy2",
    ".pnpm-store",
    ".npm",
    ".rustup",
    ".terraform",
    ".dart_tool",
    "deriveddata",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".angular",
    ".turbo",
    ".nyc_output",
];

/// Folders that a program fills where git ignores them, and that a person may fill too. The human is still asked about them.
const BUILT: &[&str] = &[
    "target", "dist", "build", "out", "coverage", "vendor", "cache", "caches", "bin", "obj",
    "pods", "carthage", "venv", ".build", ".bundle", ".yarn", ".cargo", ".vite", ".expo",
];

/// The folders of a path in lower case, without the name of a file at its end.
fn folders(path: &str) -> impl Iterator<Item = String> + '_ {
    let end = path.rfind('/').unwrap_or(0);
    path[..end].split('/').map(str::to_lowercase)
}

/// Whether the file, or the folder whose path ends with a slash, belongs to installed packages or to a cache.
pub(super) fn is_fetched(path: &str) -> bool {
    let is_cache = |x: &str| x.starts_with('.') && x.contains("cache");
    folders(path).any(|x| FETCHED.contains(&&*x) || is_cache(&x))
}

/// The same, or whether it may be what a build left.
pub(super) fn is_made(path: &str) -> bool {
    is_fetched(path) || folders(path).any(|x| BUILT.contains(&&*x))
}

/// How much of a path is the outermost folder of packages, of a cache or of a build, with its slash. Nothing for a file in
/// none.
pub(super) fn made_folder(path: &str) -> &str {
    let mut ends = path.match_indices('/').map(|(at, _)| at + 1);
    &path[..ends.find(|n| is_made(&path[..*n])).unwrap_or(0)]
}

/// The space and the intent whose gate pages this file is one of.
pub(super) fn page_of(path: &str) -> Option<(&str, &str)> {
    let parts: Vec<&str> = path.split('/').collect();
    parts.windows(7).find_map(|w| match w {
        ["factory", "spaces", space, "intents", intent, "data", _] => Some((*space, *intent)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_and_caches_are_known_by_a_folder_and_a_build_only_where_git_ignores_it() {
        for path in [
            "web/node_modules/p/looks/a.html",
            ".parcel-cache/a.js",
            ".next/",
        ] {
            assert!(is_fetched(path) && is_made(path), "{path}");
        }
        for path in [
            "web/dist/a.html",
            "Build/x/a.png",
            "target/",
            "ios/Pods/a.png",
            ".yarn/patches/a.html",
        ] {
            assert!(!is_fetched(path) && is_made(path), "{path}");
        }
        // The name of a file says nothing, and neither does a part of a name.
        for path in [
            "looks/a.html",
            "node_modules",
            "docs/build",
            "my-build/a.html",
            "cached/a.html",
        ] {
            assert!(!is_made(path), "{path}");
        }
    }

    #[test]
    fn the_outermost_such_folder_is_told() {
        let deep = "web/dist/node_modules/p/.cache/a.js";
        assert_eq!(made_folder(deep), "web/dist/");
        assert_eq!(made_folder("node_modules/a.js"), "node_modules/");
        assert_eq!(made_folder("web/looks/dist"), "");
    }

    #[test]
    fn only_the_data_of_an_intent_is_a_page_of_the_engine() {
        let at = "web/factory/spaces/a/intents/b/";
        let of = |file: &str| page_of(&[at, file].concat()) == Some(("a", "b"));
        assert!(of("data/gate-design.json") && of("data/pictures/a.png"));
        assert!(!of("records/design.md") && !of("log/events.jsonl"));
        assert!(page_of("data/gate-design.json").is_none());
    }
}
