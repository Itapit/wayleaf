//! Favourites and albums, as the pages ask for them.

mod common;

use axum::http::StatusCode;
use common::{app_on, ask, copy_dir, fingerprint, samples, send};
use serde_json::{json, Value};
use smriti::db::album_repo::AlbumRepo;
use std::sync::Arc;
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::gallery::Which;
use wayleaf::jobs::Handle;

/// The samples in a place of their own: these tests change the index.
async fn own() -> (App, String, Vec<i64>, [tempfile::TempDir; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Photos");
    copy_dir(&samples().photos, &root);
    let library = Arc::new(Library::open(&root, &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    let ids = in_gallery(&library, Which::All);
    let of = library.id().to_string();
    let (app, home) = app_on(library);
    (app, of, ids, [dir, home])
}

fn in_gallery(library: &Library, which: Which) -> Vec<i64> {
    let days = library.gallery(which).unwrap();
    days.into_iter().flat_map(|d| d.ids).collect()
}

async fn albums(app: &App) -> Value {
    ask(app, "GET", "/api/albums", None).await
}

#[tokio::test]
async fn a_heart_is_smritis_own() {
    let (app, of, ids, _dirs) = own().await;
    let uri = format!("/api/favourites?of={of}");
    let some = [ids[5], ids[2]];
    ask(
        &app,
        "POST",
        &uri,
        Some(json!({ "photos": some, "yes": true })),
    )
    .await;

    let library = app.library().unwrap();
    assert_eq!(in_gallery(&library, Which::Favourites), [ids[2], ids[5]]);
    assert_eq!(
        ask(&app, "GET", "/api/favourites", None).await,
        json!([ids[2], ids[5]])
    );
    assert_eq!(
        albums(&app).await["favourites"],
        json!({ "photos": 2, "cover": ids[2] })
    );
    let marked: i64 = library
        .conn()
        .query_row("SELECT COUNT(*) FROM photos WHERE is_favorite", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(marked, 2);

    let no = json!({ "photos": [ids[2]], "yes": false });
    ask(&app, "POST", &uri, Some(no)).await;
    assert_eq!(in_gallery(&library, Which::Favourites), [ids[5]]);
}

#[tokio::test]
async fn an_album_from_beginning_to_end() {
    let (app, of, ids, _dirs) = own().await;
    let library = app.library().unwrap();
    let files = fingerprint(&library.root);
    let q = format!("?of={of}");

    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/albums{q}"),
        json!({ "name": "  " }).to_string().into_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let new = json!({ "name": " סבתא ", "photos": [ids[0], ids[1], ids[1], ids[2]] });
    let album = ask(&app, "POST", &format!("/api/albums{q}"), Some(new)).await;
    assert_eq!(album["name"], "סבתא");
    assert_eq!(album["photos"], 3);
    assert!(ids[..3].contains(&album["cover"].as_i64().unwrap()));
    assert!(album["start"].as_str().unwrap() <= album["end"].as_str().unwrap());
    let id = album["id"].as_i64().unwrap();
    let at = format!("/api/albums/{id}{q}");
    let inside = format!("/api/albums/{id}/photos{q}");

    // What Smriti's own pages would show.
    let theirs = AlbumRepo::new(&library.conn()).get_all().unwrap();
    assert_eq!(
        (theirs[0].name.as_str(), theirs[0].photo_count),
        ("סבתא", 3)
    );

    // Twice the same is once, and it says how many were new.
    let more = json!({ "photos": [ids[2], ids[9]], "yes": true });
    assert_eq!(ask(&app, "POST", &inside, Some(more)).await, 1);
    let about = ask(&app, "GET", &format!("/api/photos/{}/about", ids[9]), None).await;
    assert_eq!(about["albums"], json!([{ "id": id, "name": "סבתא" }]));

    // The chosen cover stays when photos come and go, until it goes itself.
    for cover in [ids[1], ids[9]] {
        let changed = ask(&app, "PUT", &at, Some(json!({ "cover": cover }))).await;
        assert_eq!(changed["cover"], cover);
    }
    let other = json!({ "cover": ids[20] }).to_string().into_bytes();
    assert_eq!(
        send(&app, "PUT", &at, other).await.0,
        StatusCode::BAD_REQUEST
    );
    let out = |id: i64| Some(json!({ "photos": [id], "yes": false }));
    ask(&app, "POST", &inside, out(ids[0])).await;
    assert_eq!(albums(&app).await["albums"][0]["cover"], ids[9]);
    ask(&app, "POST", &inside, out(ids[9])).await;
    let left = &albums(&app).await["albums"][0];
    assert!([ids[1], ids[2]].contains(&left["cover"].as_i64().unwrap()));
    assert_eq!(in_gallery(&library, Which::Album(id)), [ids[1], ids[2]]);

    ask(&app, "PUT", &at, Some(json!({ "name": "Grandma" }))).await;
    let one = ask(&app, "GET", &format!("/api/albums/{id}"), None).await;
    assert_eq!(
        (&one["name"], &one["photos"]),
        (&json!("Grandma"), &json!(2))
    );

    // Deleting it leaves the photos.
    ask(&app, "DELETE", &at, None).await;
    assert_eq!(albums(&app).await["albums"], json!([]));
    assert_eq!(
        send(&app, "GET", &format!("/api/albums/{id}"), Vec::new())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(in_gallery(&library, Which::All), ids);
    assert_eq!(fingerprint(&library.root), files);
}

#[tokio::test]
async fn an_empty_album_and_one_from_smriti() {
    let (app, of, ids, _dirs) = own().await;
    let uri = format!("/api/albums?of={of}");
    let empty = ask(&app, "POST", &uri, Some(json!({ "name": "Later" }))).await;
    assert_eq!(
        (&empty["photos"], &empty["cover"]),
        (&json!(0), &Value::Null)
    );
    {
        // As the Smriti app would, with a program of its own.
        let library = app.library().unwrap();
        let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&library.root)).unwrap();
        let theirs = AlbumRepo::new(&conn);
        let id = theirs.create("From Smriti").unwrap();
        theirs.add_photos(id, &ids[..4]).unwrap();
    }
    let all = albums(&app).await;
    let from = all["albums"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "From Smriti")
        .unwrap();
    assert_eq!(from["photos"], 4);
    assert!(from["cover"].is_i64());
}
