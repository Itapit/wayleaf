//! People: grouping, names, answers and birthdays, on made-up faces. The
//! real face models are in `tests/real_models.rs`.

mod common;

use std::sync::Arc;

use rusqlite::params;
use serde_json::{json, Value};
use smriti::ml::FaceEmbedding;
use wayleaf::app::App;
use wayleaf::engine::Library;
use wayleaf::jobs::Handle;
use wayleaf::paths::Paths;
use wayleaf::people::{self, Change, Question, Reply, Same, FACES_DONE_KEY};

/// A face of someone: each person is a direction of their own, and each of
/// their faces leans a little to its own side. `other` mixes in someone else.
fn looks(who: usize, n: usize, other: Option<(usize, f32)>) -> Vec<u8> {
    let mut v = vec![0.0f32; 512];
    v[who] = 1.0;
    v[100 + (who * 37 + n) % 400] = 0.35;
    if let Some((other, much)) = other {
        v[other] = much;
    }
    FaceEmbedding::new(v.into()).to_bytes()
}

struct Made {
    _dir: tempfile::TempDir,
    library: Arc<Library>,
}

/// A library of small real files, dated as asked, with no faces yet.
async fn library(dates: &[&str]) -> Made {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..dates.len() {
        let c = (i * 23 % 255) as u8;
        image::RgbImage::from_fn(640, 480, |x, y| {
            image::Rgb([c, (x / 3) as u8, (y / 2) as u8])
        })
        .save(dir.path().join(format!("p{i:03}.jpg")))
        .unwrap();
    }
    let library = Arc::new(Library::open(dir.path(), &[]).unwrap());
    library.clone().scan(Handle::quiet()).await.unwrap();
    {
        let conn = library.conn();
        for (i, date) in dates.iter().enumerate() {
            conn.execute(
                "UPDATE photos SET date_taken = ?1, date_taken_source = 'exif', faces_processed = TRUE
                  WHERE file_path = ?2",
                params![format!("{date} 12:00:00"), format!("p{i:03}.jpg")],
            )
            .unwrap();
        }
    }
    Made { _dir: dir, library }
}

fn photo(library: &Library, i: usize) -> i64 {
    library.find_by_path(&format!("p{i:03}.jpg")).unwrap().id
}

fn add_face(library: &Library, i: usize, x: f32, face: Vec<u8>) {
    let photo = photo(library, i);
    library
        .conn()
        .execute(
            "INSERT INTO faces (photo_id, bbox_x, bbox_y, bbox_width, bbox_height, confidence,
                                embedding, sharpness, quality)
             VALUES (?1, ?2, 0.2, 0.25, 0.33, 0.95, ?3, 400, 25)",
            params![photo, x, face],
        )
        .unwrap();
}

fn days(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("2024-{:02}-{:02}", 1 + i / 28, 1 + i % 28))
        .collect()
}

/// Two people, in six photos each, in photos of their own.
async fn two_people() -> Made {
    let days = days(12);
    let made = library(&days.iter().map(String::as_str).collect::<Vec<_>>()).await;
    for i in 0..12 {
        add_face(&made.library, i, 0.3, looks(i / 6, i, None));
    }
    people::group(&made.library).unwrap();
    made
}

fn name(library: &Library, id: i64, name: &str) -> people::Changed {
    let to = Change {
        name: Some(name.into()),
        ..Default::default()
    };
    people::change(library, id, to).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn names_birthdays_and_answers_survive_a_restart_and_looking_again() {
    let made = two_people().await;
    tokio::task::spawn_blocking(move || {
        let library = &made.library;
        let all = people::everyone(library).unwrap();
        assert_eq!(all.iter().map(|p| p.photos).collect::<Vec<_>>(), [6, 6]);
        assert!(all.iter().all(|p| p.close && p.name.is_none()));
        let (dana, avi) = (all[0].id, all[1].id);
        name(library, dana, "  Dana ");
        name(library, avi, "אבי");
        people::change(
            library,
            dana,
            Change {
                birthday: Some("02-29".into()),
                you: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        people::change(
            library,
            avi,
            Change {
                aside: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        people::different(library, dana, avi).unwrap();

        let check = |library: &Library| {
            let all = people::everyone(library).unwrap();
            assert_eq!(all.len(), 2);
            assert_eq!(all[0].name.as_deref(), Some("Dana"));
            assert!(all[0].you && all[0].close);
            assert_eq!(all[0].birthday.as_deref(), Some("02-29"));
            assert_eq!(all[1].name.as_deref(), Some("אבי"));
            assert!(all[1].aside && !all[1].close);
            let e = people::merge(library, all[0].id, all[1].id).unwrap_err();
            assert!(e.to_string().contains("two different people"));
        };
        check(library);
        people::look_again(library).unwrap();
        assert_eq!(people::faces_state(library).unwrap().left, 12);
        people::group(library).unwrap();
        check(library);

        library.close();
        let again = Library::open(&library.root, &[]).unwrap();
        check(&again);
        // Taken away again, and not asked about later.
        let id = people::everyone(&again).unwrap()[0].id;
        let to = Change {
            birthday: Some(String::new()),
            you: Some(false),
            ..Default::default()
        };
        let dana = people::change(&again, id, to).unwrap().person;
        assert_eq!((dana.birthday, dana.you), (None, false));
        let bad = Change {
            birthday: Some("02-30".into()),
            ..Default::default()
        };
        assert!(people::change(&again, id, bad).is_err());
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_name_twice_can_be_put_together_and_taken_apart() {
    let made = two_people().await;
    tokio::task::spawn_blocking(move || {
        let library = &made.library;
        let all = people::everyone(library).unwrap();
        assert!(name(library, all[0].id, "Dana").same_name.is_none());
        let twin = name(library, all[1].id, "dana").same_name.unwrap();
        assert_eq!(twin.id, all[0].id);

        let merged = people::merge(library, all[1].id, twin.id).unwrap();
        assert_eq!(merged.person.photos, 12);
        // The number that went away still finds them.
        for p in &all {
            let page = people::page(library, p.id, 0, 5).unwrap();
            assert_eq!((page.person.id, page.total), (merged.person.id, 12));
            assert_eq!(page.photos.len(), 5);
        }
        // Newest first.
        let page = people::page(library, merged.person.id, 0, 50).unwrap();
        assert!(page
            .photos
            .is_sorted_by_key(|p| std::cmp::Reverse(p.photo.taken)));

        people::separate(library, merged.undo).unwrap();
        let back = people::everyone(library).unwrap();
        assert_eq!(back.iter().map(|p| p.photos).collect::<Vec<_>>(), [6, 6]);
        // Two people from now on, so the name isn't asked about again.
        assert!(name(library, back[1].id, "Dana").same_name.is_none());
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_photo_is_taken_out_and_stays_out() {
    let made = two_people().await;
    tokio::task::spawn_blocking(move || {
        let library = &made.library;
        let id = people::everyone(library).unwrap()[0].id;
        name(library, id, "Dana");
        let page = people::page(library, id, 0, 50).unwrap();
        let wrong = page.photos[0].photo.id;
        let has = |library: &Library| {
            people::page(library, id, 0, 50)
                .unwrap()
                .photos
                .iter()
                .any(|p| p.photo.id == wrong)
        };

        let out = people::not_them(library, id, wrong).unwrap();
        assert!(!has(library));
        people::them_after_all(library, out.undo).unwrap();
        assert!(has(library));
        assert!(
            people::them_after_all(library, out.undo).is_err(),
            "only once"
        );

        people::not_them(library, id, wrong).unwrap();
        people::group(library).unwrap();
        assert!(!has(library), "grouping again must not put it back");
        assert!(people::not_them(library, id, wrong).is_err());
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn asks_who_you_are_then_about_look_alikes() {
    // One person on 12 days, and two groups that are nearly one person.
    let days = days(24);
    let made = library(&days.iter().map(String::as_str).collect::<Vec<_>>()).await;
    for i in 0..12 {
        add_face(&made.library, i, 0.3, looks(0, i, None));
    }
    for i in 12..18 {
        add_face(&made.library, i, 0.3, looks(1, i, None));
    }
    for i in 18..24 {
        add_face(&made.library, i, 0.3, looks(2, i, Some((1, 0.55))));
    }
    tokio::task::spawn_blocking(move || {
        let library = &made.library;
        people::group(library).unwrap();
        assert_eq!(people::everyone(library).unwrap().len(), 3);

        let Some(Question::You { person, faces }) = people::question(library).unwrap() else {
            panic!("asks who you are first");
        };
        assert_eq!((person.photos, faces.len()), (12, 4));
        let reply = Reply::You {
            id: person.id,
            yes: true,
        };
        people::answer(library, reply).unwrap();
        assert!(people::everyone(library).unwrap()[0].you);

        let same = |library: &Library| match people::question(library).unwrap() {
            Some(Question::Same { a, b, .. }) => Some((a.id, b.id)),
            None => None,
            other => panic!("{other:?}"),
        };
        let (a, b) = same(library).expect("asks about the two alike");
        let reply = |answer| Reply::Same { a, b, answer };
        people::answer(library, reply(Same::Later)).unwrap();
        assert_eq!(same(library), None);
        let merged = people::answer(library, reply(Same::Yes)).unwrap().unwrap();
        assert_eq!(merged.person.photos, 12);
        people::separate(library, merged.undo).unwrap();
        assert_eq!(people::everyone(library).unwrap().len(), 3);
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_birthday_needs_dates_from_the_camera() {
    let made = library(&["2021-03-14", "2022-03-14", "2023-03-14", "2023-08-01"]).await;
    for i in 0..4 {
        add_face(&made.library, i, 0.3, looks(0, i, None));
    }
    tokio::task::spawn_blocking(move || {
        let library = &made.library;
        people::group(library).unwrap();
        let id = people::everyone(library).unwrap()[0].id;
        name(library, id, "Dana");
        let dated = |by: &str| {
            library
                .conn()
                .execute("UPDATE photos SET date_taken_source = ?1", [by])
                .unwrap();
        };
        library
            .conn()
            .execute("INSERT OR REPLACE INTO photo_scenes (photo_id, scene) SELECT id, 'birthday' FROM photos", [])
            .unwrap();
        dated("mtime");
        assert_eq!(people::question(library).unwrap(), None);
        dated("exif");
        let Some(Question::Birthday { month_day, years, .. }) = people::question(library).unwrap()
        else {
            panic!("asks about the birthday");
        };
        assert_eq!((month_day.as_str(), years), ("03-14", 3));
        let reply = |yes| Reply::Birthday { id, month_day: "03-14".into(), yes };
        people::answer(library, reply(true)).unwrap();
        assert_eq!(people::question(library).unwrap(), None);
        assert_eq!(people::everyone(library).unwrap()[0].birthday.as_deref(), Some("03-14"));
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn says_when_an_update_does_it_better() {
    let made = two_people().await;
    tokio::task::spawn_blocking(move || {
        let library = &made.library;
        // Looked at before Wayleaf kept count: that was the first version.
        assert!(!people::faces_state(library).unwrap().better);
        library.set_meta(FACES_DONE_KEY, "0").unwrap();
        assert!(people::faces_state(library).unwrap().better);
        library
            .conn()
            .execute("UPDATE photos SET faces_processed = FALSE", [])
            .unwrap();
        let state = people::faces_state(library).unwrap();
        assert!(!state.better && !state.looked, "nothing to do better yet");
        assert_eq!((state.left, state.with_faces), (12, 12));
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_page_can_ask_for_people_and_faces() {
    let made = two_people().await;
    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        Paths::under(home.path()),
        "test-key".into(),
        wayleaf::secrets::Secrets::in_memory(),
    )
    .unwrap();
    *app.library.write().unwrap() = Some(made.library.clone());
    let ask = |method: &'static str, at: String, body: Value| {
        let app = app.clone();
        async move { common::send(&app, method, &at, body.to_string().into_bytes()).await }
    };

    let (status, all) = ask("GET", "/api/people".into(), Value::Null).await;
    assert!(status.is_success(), "{all}");
    assert_eq!(all["faces"]["looked"], true);
    let id = all["people"][0]["id"].as_i64().unwrap();
    let (status, changed) = ask("PUT", format!("/api/people/{id}"), json!({"name": "Dana"})).await;
    assert!(status.is_success(), "{changed}");
    assert_eq!(changed["person"]["name"], "Dana");
    let (_, page) = ask("GET", format!("/api/people/{id}?limit=2"), Value::Null).await;
    assert_eq!(page["total"], 6);
    assert_eq!(page["photos"][0]["at"].as_array().unwrap().len(), 4);
    let (status, _) = ask("GET", "/api/people/99999".into(), Value::Null).await;
    assert!(status.is_client_error());

    let face = all["people"][0]["face"]["id"].as_i64().unwrap();
    let library = made.library.clone();
    let cut = tokio::task::spawn_blocking(move || people::picture(&library, face).unwrap())
        .await
        .unwrap();
    let cut = image::load_from_memory(&cut).unwrap();
    assert_eq!(cut.width(), cut.height());
    assert!(cut.width() > 150);
}
