//! The first page: every photo by day, and one of them.

use crate::common::{app, ask, samples, scanned, send};
use serde_json::json;
use wayleaf::gallery::Which;

#[tokio::test]
async fn every_photo_is_in_the_gallery_once_newest_first() {
    let library = scanned().await;
    let days = library.gallery(Which::All).unwrap();
    let mut ids: Vec<i64> = days.iter().flat_map(|d| d.ids.clone()).collect();
    let videos = days.iter().map(|d| d.videos.len()).sum::<usize>();
    assert_eq!((ids.len() - videos, videos), (samples().count, 3));
    assert!(days.iter().all(|d| d.ids.len() == d.shapes.len()));
    let dates: Vec<_> = days.iter().filter_map(|d| d.day.clone()).collect();
    assert!(dates.windows(2).all(|w| w[0] > w[1]), "each day once");
    let shapes = days.iter().flat_map(|d| &d.shapes);
    for (id, shape) in ids.iter().zip(shapes) {
        let photo = library.about(*id, &[]).unwrap().photo;
        assert_eq!(*shape, photo.w * 100 / photo.h);
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), samples().count + videos);
}

#[tokio::test]
async fn what_there_is_to_say_about_a_photo() {
    let (app, _home) = app().await;
    let days = scanned().await.gallery(Which::All).unwrap();
    let id = days[0].ids[0];
    let trip = ask(
        &app,
        "POST",
        "/api/trips",
        Some(json!({ "title": "Two of them", "photo_ids": [id, days[3].ids[0]] })),
    )
    .await;
    assert_eq!(trip["title"], "Two of them");
    assert_eq!(trip["start"], days[3].day.clone().unwrap());
    assert_eq!(trip["end"], days[0].day.clone().unwrap());

    let about = ask(&app, "GET", &format!("/api/photos/{id}/about"), None).await;
    assert_eq!(about["photo"]["id"], id);
    assert_eq!(about["trips"][0]["id"], trip["id"]);
    assert!(about["bytes"].as_i64().unwrap() > 0);
    let other = ask(
        &app,
        "GET",
        &format!("/api/photos/{}/about", days[1].ids[0]),
        None,
    )
    .await;
    assert_eq!(other["trips"], json!([]));
    let (status, _) = send(&app, "GET", "/api/photos/999999/about", Vec::new()).await;
    assert!(status.is_client_error());
}

#[tokio::test]
async fn the_sharpest_picture_is_the_file_itself() {
    let library = scanned().await;
    let id = library.gallery(Which::All).unwrap()[0].ids[0];
    let photo = library.photos(&[id]).unwrap().pop().unwrap();
    let picture = library.sharpest(id).unwrap();
    assert_eq!(picture.kind, "image/jpeg");
    assert!(picture.bytes == std::fs::read(library.original(&photo).unwrap()).unwrap());
    assert!(library.sharpest(999_999).is_err());
}
