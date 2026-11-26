//! U-7, C-14, R-32, R-33: `bf view` and `bf render` make the amendment and map pages, written as
//! `amendment-<A-n>.html` and `map.html`.

mod common;
use common::*;
use std::fs;
use std::path::Path;

fn template() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../views/templates/page.html")
        .to_string_lossy()
        .into_owned()
}

const X4: &str = "id=\"X-4\"\nkind=\"check\"\ntitle=\"Folder\"\nhow=\"command\"\ncommand=\"test -d src\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n";

fn amended() -> Fx {
    let fx = Fx::tiny_project();
    let f = fx.root.join("x.toml");
    fs::write(&f, X4).unwrap();
    fx.must(&["record", "put", "check", "--file", f.to_str().unwrap(), "--replace"]);
    fs::remove_file(&f).unwrap();
    fx.commit_all("x4");
    fx.start_test_run();
    fx.must(&["unit", "start", "U-1", "--json"]);
    fx.must(&["amend", "open", "--repair", "U-1", "--json"]);
    fx
}

#[test]
fn view_and_render_make_the_amendment_page() {
    let fx = amended();
    let v = fx.must(&["view", "amendment", "A-1", "--json"]).json();
    assert_eq!(v["kind"], "amendment");
    let out = fx.root.join("out").join("amendment-A-1.html");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    fx.must(&["render", "amendment", "A-1", "--template", &template(), "--out", out.to_str().unwrap()]);
    let html = fs::read_to_string(&out).unwrap();
    assert!(html.contains("A-1"), "the page does not name the amendment");
}

#[test]
fn view_and_render_make_the_map_page() {
    let fx = Fx::tiny_project();
    let v = fx.must(&["view", "map", "--json"]).json();
    assert_eq!(v["kind"], "map");
    let out = fx.root.join("out").join("map.html");
    fs::create_dir_all(out.parent().unwrap()).unwrap();
    fx.must(&["render", "map", "--template", &template(), "--out", out.to_str().unwrap()]);
    assert!(fs::read_to_string(&out).unwrap().contains("bf-data"));
}

#[test]
fn an_id_that_is_not_an_amendment_is_refused() {
    let fx = amended();
    let o = fx.refused(&["view", "amendment", "U-1"]);
    assert!(o.stderr.contains("U-1"), "{}", o.stderr);
}
