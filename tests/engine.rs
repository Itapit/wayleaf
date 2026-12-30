//! Smriti's engine through Wayleaf: scanning, places, trips.

use crate::common;
use std::sync::Arc;

use wayleaf::engine::{folders, Library};
use wayleaf::jobs::Handle;

#[tokio::test(flavor = "multi_thread")]
async fn finds_the_two_trips_and_names_their_places() {
    let library = common::scanned().await;
    let before = common::fingerprint(&library.root);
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
    assert_eq!(common::fingerprint(&library.root), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn wayleafs_own_folder_is_never_scanned() {
    let drive = tempfile::tempdir().unwrap();
    let photo = std::fs::read_dir(common::samples().photos.join("2026/04"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "jpg"))
        .unwrap();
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

#[tokio::test(flavor = "multi_thread")]
async fn reread_and_rename_keep_favourites_and_named_people() {
    let drive = tempfile::tempdir().unwrap();
    let photos_dir = drive.path().join("Photos/2026");
    std::fs::create_dir_all(&photos_dir).unwrap();
    let mut picked = std::fs::read_dir(common::samples().photos.join("2026/07"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
        .take(2);
    let p1 = picked.next().unwrap();
    let p2 = picked.next().unwrap();
    std::fs::copy(&p1, photos_dir.join("a.jpg")).unwrap();
    std::fs::copy(&p2, photos_dir.join("b.jpg")).unwrap();

    let library = Arc::new(Library::open(drive.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    let stats = library.stats();
    assert_eq!(stats.photos, 2);
    assert!(stats.last_looked.is_some());

    // Mark the first photo as a favourite, add a named person, and corrupt date/place.
    let first_id: i64 = library
        .conn()
        .query_row("SELECT id FROM photos ORDER BY id LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    {
        let conn = library.conn();
        conn.execute(
            "UPDATE photos SET is_favorite = TRUE, date_taken = NULL, location_city = 'WrongTown' WHERE id = ?1",
            [first_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO face_clusters (name, face_count, photo_count, is_user_named) VALUES ('Dana', 1, 1, 1)",
            [],
        )
        .unwrap();
        let cluster_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO faces (photo_id, bbox_x, bbox_y, bbox_width, bbox_height, embedding, cluster_id, user_confirmed)
             VALUES (?1, 0.2, 0.2, 0.3, 0.3, zeroblob(16), ?2, 1)",
            rusqlite::params![first_id, cluster_id],
        )
        .unwrap();
    }
    assert_eq!(library.stats().no_date, 1);

    // Renaming places fixes WrongTown without touching dates, favourites or people.
    let lib_for_places = library.clone();
    tokio::task::spawn_blocking(move || lib_for_places.rename_places(&Handle::quiet()))
        .await
        .unwrap()
        .unwrap();
    let (city, date_missing): (Option<String>, bool) = library
        .conn()
        .query_row(
            "SELECT location_city, date_taken IS NULL FROM photos WHERE id = ?1",
            [first_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_ne!(city.as_deref(), Some("WrongTown"));
    assert!(date_missing);

    // Reading all photos again restores the date while keeping favourites and named people.
    let reread = library.clone().reread_all(Handle::quiet()).await.unwrap();
    assert_eq!(reread, 2);
    assert_eq!(library.stats().no_date, 0);
    let (fav, person): (bool, String) = library
        .conn()
        .query_row(
            "SELECT p.is_favorite, c.name
             FROM photos p
             JOIN faces f ON f.photo_id = p.id
             JOIN face_clusters c ON c.id = f.cluster_id
             WHERE p.id = ?1",
            [first_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(fav);
    assert_eq!(person, "Dana");
}
