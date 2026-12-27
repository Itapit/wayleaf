//! Smriti's engine through Wayleaf: scanning, places, trips.

mod common;

use std::sync::Arc;

use wayleaf::engine::{folders, Library};
use wayleaf::jobs::Handle;

#[tokio::test(flavor = "multi_thread")]
async fn finds_the_two_trips_and_names_their_places() {
    let before = common::fingerprint(&common::samples().photos);
    let library = common::scanned().await;
    assert_eq!(library.photo_count() as usize, common::samples().count);

    let trips = library.journeys();
    assert_eq!(trips.len(), 2, "a trek and a beach week: {trips:#?}");
    let (beach, trek) = (&trips[0], &trips[1]);
    assert_eq!(beach.start.date().to_string(), "2026-07-11");
    assert_eq!(beach.end.date().to_string(), "2026-07-17");
    assert_eq!(trek.start.date().to_string(), "2026-04-03");
    assert_eq!(trek.end.date().to_string(), "2026-04-06");

    // Smriti's finer place names in Israel: the towns along the walk, not
    // the big city nearest to it.
    let photos = library.photos(&trek.photo_ids).unwrap();
    let mut places: Vec<&str> = photos.iter().filter_map(|p| p.city.as_deref()).collect();
    assert!(photos
        .iter()
        .all(|p| p.country.as_deref() == Some("Israel")));
    places.dedup();
    assert!(places.len() >= 6, "{places:?}");
    let crete = library.photos(&beach.photo_ids).unwrap();
    // No big city is near western Crete, so the index leaves these unnamed.
    assert!(crete.iter().all(|p| p.country.as_deref() == Some("Greece")));
    assert!(crete.iter().any(|p| p.city.as_deref() == Some("Chania")));

    // Scanning again finds nothing new, and no original was touched.
    assert_eq!(library.clone().scan(Handle::quiet()).await.unwrap(), 0);
    assert_eq!(common::fingerprint(&common::samples().photos), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn wayleafs_own_folder_is_never_scanned() {
    let drive = tempfile::tempdir().unwrap();
    let photo = std::fs::read_dir(common::samples().photos.join("2026/04"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let trips = drive.path().join("Wayleaf/Trips");
    std::fs::create_dir_all(trips.join("crete/site")).unwrap();
    std::fs::create_dir_all(drive.path().join("Photos/2026")).unwrap();
    std::fs::copy(&photo, drive.path().join("Photos/2026/a.jpg")).unwrap();
    std::fs::copy(&photo, trips.join("crete/site/b.jpg")).unwrap();
    let library = Arc::new(Library::open(drive.path(), std::slice::from_ref(&trips)).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    assert_eq!(library.photo_count(), 1);
}

#[test]
fn a_missing_drive_is_said_plainly() {
    let error = Library::open(std::path::Path::new("/nowhere/at/all"), &[])
        .err()
        .unwrap();
    assert!(error.to_string().contains("plugged in"), "{error}");
}

#[test]
fn folders_can_be_walked() {
    let samples = common::samples();
    let year = folders(Some(&samples.photos)).unwrap();
    assert_eq!(year.folders[0].name, "2026");
    assert!(folders(None).unwrap().path.is_empty());
}
