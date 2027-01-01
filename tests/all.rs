//! Every test file, as one program: built once, and the samples read once.

mod common;

mod again;
mod ai;
mod albums;
mod dates;
mod devices;
mod engine;
mod films;
mod folders;
mod found;
mod gallery;
mod heic;
mod import;
mod making;
mod misnamed;
mod people;
mod real_models;
mod report;
mod server;
mod sites;
mod trips;
mod videos;

/// A file that is on neither list would never run, and nobody would notice.
#[test]
fn no_test_file_is_left_out() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let all = include_str!("all.rs");
    let programs = include_str!("../Cargo.toml");
    for file in std::fs::read_dir(here.join("tests")).unwrap().flatten() {
        let name = file.file_name().into_string().unwrap();
        let Some(module) = name.strip_suffix(".rs") else {
            continue;
        };
        assert!(
            all.contains(&format!("\nmod {module};\n"))
                || programs.contains(&format!("path = \"tests/{name}\"")),
            "add `mod {module};` to tests/all.rs"
        );
    }
}
