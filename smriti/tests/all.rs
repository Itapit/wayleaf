//! Every Smriti engine integration test, as one program: built once instead
//! of linking 17 separate binaries.

mod common;

mod audit_regressions;
mod common_smoke;
mod db_integration;
mod face_regroup_eval;
mod journeys_eval;
mod runtime_initialization;
mod thumbnail_pipeline;
mod workflow_albums;
mod workflow_face_singletons;
mod workflow_geocoding;
mod workflow_multi_format;
mod workflow_network_drive;
mod workflow_people_corrections;
mod workflow_resilience;
mod workflow_scan_pipeline;
mod workflow_search;
mod workflow_trash_lifecycle;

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
        if module == "all" {
            continue;
        }
        assert!(
            all.contains(&format!("\nmod {module};\n"))
                || programs.contains(&format!("path = \"tests/{name}\"")),
            "add `mod {module};` to smriti/tests/all.rs"
        );
    }
}
