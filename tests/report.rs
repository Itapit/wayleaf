//! Diagnostic library report: counts only, never leaking paths, dates, places or names.

mod common;

use std::sync::Arc;

use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::jobs::JobState;
use wayleaf::paths::Paths;

#[tokio::test(flavor = "multi_thread")]
async fn report_has_counts_and_timings_and_never_leaks_private_data() {
    let drive = tempfile::tempdir().unwrap();
    let secret_root = drive.path().join("SecretFamilyFolder");
    common::copy_dir(&common::samples().photos, &secret_root);

    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    let library: Arc<Library> = app.open_library(&secret_root).unwrap();
    let job = app.scan().unwrap();
    for _ in 0..300 {
        let current = app.jobs.get(job.id).unwrap();
        if current.state != JobState::Running {
            assert_eq!(current.state, JobState::Done, "scan failed: {current:?}");
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    // Seed private data and synthetic edge cases (unreadable files, named person,
    // camera models, missing date/location) to prove nothing private leaks.
    {
        let conn = library.conn();
        conn.execute(
            "INSERT INTO face_clusters (name, face_count, photo_count, is_user_named)
             VALUES ('DanaSecret', 1, 1, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE photos SET camera_make = 'PrivatePhone', camera_model = 'ItamarModel'
             WHERE id IN (SELECT id FROM photos ORDER BY id LIMIT 10)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE photos SET camera_make = 'OtherCam', camera_model = 'ModelZ'
             WHERE id IN (SELECT id FROM photos ORDER BY id LIMIT 10 OFFSET 10)",
            [],
        )
        .unwrap();
        // Two unreadable HEIC files and one file with a private-looking extension.
        conn.execute(
            "INSERT INTO photos (file_path, file_name, file_hash, file_size, media_type, metadata_extracted, thumbnailed)
             VALUES
               ('SecretFolder/bad1.HEIC', 'bad1.HEIC', 'h_bad1', 100, 'photo', TRUE, FALSE),
               ('SecretFolder/bad2.heic', 'bad2.heic', 'h_bad2', 100, 'photo', TRUE, FALSE),
               ('SecretFolder/note.ItamarPrivate', 'note.ItamarPrivate', 'h_bad3', 100, 'photo', TRUE, FALSE)",
            [],
        )
        .unwrap();
    }

    let value = common::ask(&app, "GET", "/api/library/report", None).await;
    let text = value["text"].as_str().unwrap();

    // Contains counts, unreadable types, step timings, and numbered trips.
    assert!(
        text.contains("Wayleaf library report (counts only)"),
        "{text}"
    );
    assert!(text.contains("Photos: "), "{text}");
    assert!(text.contains("No date: "), "{text}");
    assert!(text.contains("No place name: "), "{text}");
    assert!(
        text.contains("Could not open: 3 (heic: 2, other: 1)"),
        "{text}"
    );
    assert!(text.contains("Looking for photos:"), "{text}");
    assert!(text.contains("Reading dates and places:"), "{text}");
    assert!(text.contains("Found trips: 2"), "{text}");
    assert!(text.contains("Trip 1: "), "{text}");
    assert!(text.contains("Trip 2: "), "{text}");
    assert!(text.contains("empty days"), "{text}");
    assert!(text.contains("located"), "{text}");
    assert!(text.contains("unlocated"), "{text}");
    assert!(text.contains("camera"), "{text}");

    // Never leaks paths, dates, places, names, camera strings, or coordinates.
    for forbidden in [
        "SecretFamilyFolder",
        "SecretFolder",
        "bad1",
        "ItamarPrivate",
        "DanaSecret",
        "PrivatePhone",
        "ItamarModel",
        "OtherCam",
        "ModelZ",
        "2026",
        "April",
        "July",
        "Israel",
        "Greece",
        "Chania",
        "Shlomi",
        "Migdal",
        "Haifa",
        "32.",
        "33.",
        "35.",
    ] {
        assert!(
            !text.contains(forbidden),
            "report leaked {forbidden:?}:\n{text}"
        );
    }

    // No YYYY-MM-DD dates anywhere.
    let bytes = text.as_bytes();
    for w in bytes.windows(10) {
        let looks_like_iso_date = w[0].is_ascii_digit()
            && w[1].is_ascii_digit()
            && w[2].is_ascii_digit()
            && w[3].is_ascii_digit()
            && w[4] == b'-'
            && w[5].is_ascii_digit()
            && w[6].is_ascii_digit()
            && w[7] == b'-'
            && w[8].is_ascii_digit()
            && w[9].is_ascii_digit();
        assert!(!looks_like_iso_date, "report leaked a date:\n{text}");
    }
}
