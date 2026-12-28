//! The people in the photos: finding faces, and what the person says about
//! them. Everything runs on this computer.
//!
//! Smriti's engine does the finding and grouping, and keeps the answers in
//! its own index, so names given here show there too. An answer is only ever
//! written through its own functions, which keep it when faces are grouped
//! or looked at again.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{anyhow, bail, ensure, Context, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use smriti::config::AppConfig;
use smriti::db::face_repo::{FaceRepo, FaceSnapshot, FaceState};
use smriti::db::Database;
use smriti::services::circle::{self, Standing};
use smriti::services::face_processor::{regroup, FaceProcessingStage, FaceProcessor};
use smriti::services::same_person;
use smriti::services::thumbnail::ThumbnailSize;

use crate::again::StepState;
use crate::ai::files;
use crate::engine::{Library, Photo};
use crate::jobs::Handle;

/// The face models and rules in use. Change it when they get better, and
/// Wayleaf offers to look at every photo again.
pub const FACES_VERSION: &str = "1";
/// Which version last went over every photo, in `library_meta`. Without it,
/// the first.
pub const FACES_DONE_KEY: &str = "wayleaf.done.faces";
/// The version that is going over every photo again, until it is through.
const FACES_AGAIN_KEY: &str = "wayleaf.again.faces";

/// Faces shown beside a question.
const SHOWN: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FacesState {
    /// The face models are on this computer.
    pub installed: bool,
    /// What's still to download.
    pub bytes: u64,
    /// Some photos were looked at already.
    pub looked: bool,
    /// Photos still to look at.
    pub left: i64,
    /// Photos with a face.
    pub with_faces: i64,
    /// A better way to find faces came with an update.
    pub better: bool,
}

/// A face to show: `v` changes when the number means another photo, so a
/// browser never shows an old picture for it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Face {
    pub id: i64,
    pub v: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Person {
    pub id: i64,
    pub name: Option<String>,
    pub photos: i64,
    pub face: Option<Face>,
    pub you: bool,
    /// "MM-DD", once the person said so.
    pub birthday: Option<String>,
    /// Often in the photos, or named: shown first.
    pub close: bool,
    /// Not someone they keep up with.
    pub aside: bool,
}

/// One thing worth asking.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Question {
    You {
        person: Person,
        faces: Vec<Face>,
    },
    Same {
        a: Person,
        b: Person,
        a_faces: Vec<Face>,
        b_faces: Vec<Face>,
    },
    Birthday {
        person: Person,
        faces: Vec<Face>,
        month_day: String,
        years: usize,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    You {
        id: i64,
        yes: bool,
    },
    Same {
        a: i64,
        b: i64,
        answer: Same,
    },
    Birthday {
        id: i64,
        month_day: String,
        yes: bool,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Same {
    Yes,
    No,
    Later,
}

/// What to change about someone. What's left out stays.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    pub name: Option<String>,
    /// "MM-DD", or empty for none.
    pub birthday: Option<String>,
    pub you: Option<bool>,
    pub aside: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Changed {
    pub person: Person,
    /// Someone else already has this name: maybe they are one person.
    pub same_name: Option<Person>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Merged {
    pub person: Person,
    /// Takes it back.
    pub undo: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TakenOut {
    pub faces: usize,
    pub undo: u64,
}

/// A photo of someone, and where their face is in it.
#[derive(Debug, Clone, Serialize)]
pub struct PhotoOf {
    #[serde(flatten)]
    pub photo: Photo,
    /// Left, top, width and height, as parts of the photo.
    pub at: [f32; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct PersonPage {
    pub person: Person,
    pub photos: Vec<PhotoOf>,
    pub total: usize,
}

/// Whether faces can be found here without downloading anything.
pub fn installed() -> bool {
    smriti::bootstrap::has_face_models() && smriti::bootstrap::onnx_runtime_exists()
}

fn missing_bytes() -> u64 {
    let models = if smriti::bootstrap::has_face_models() {
        0
    } else {
        files::FACES.bytes
    };
    let runtime = if smriti::bootstrap::onnx_runtime_exists() {
        0
    } else {
        files::RUNTIME.bytes
    };
    models + runtime
}

/// Download the face models: Smriti's own, from its own release.
pub async fn install(job: &Handle) -> Result<()> {
    let root = smriti::bootstrap::default_asset_install_dir();
    if !smriti::bootstrap::onnx_runtime_exists() {
        files::unpack(&files::RUNTIME, &root, job).await?;
    }
    if !smriti::bootstrap::has_face_models() {
        files::unpack(&files::FACES, &root, job).await?;
    }
    Ok(())
}

/// Smriti can send faces to a graphics card elsewhere, and its settings are
/// shared when it is installed here. Wayleaf never does.
fn only_here(config: &AppConfig) -> Result<()> {
    ensure!(
        !config.face_gpu_bridge_enabled,
        "The Smriti app is set to send faces to another computer. Turn that off in its settings \
         first, because Wayleaf only looks for faces on this one."
    );
    Ok(())
}

pub fn faces_state(library: &Library) -> Result<FacesState> {
    let done = library.get_meta(FACES_DONE_KEY);
    let conn = library.conn();
    // One that can't be read is tried again with the next look, but isn't
    // "still to look at".
    let (looked, left) = conn.query_row(
        "SELECT COALESCE(SUM(faces_processed), 0) > 0,
                COALESCE(SUM((faces_processed = FALSE OR face_rescan > 0) AND face_attempts = 0), 0)
           FROM photos WHERE is_trashed = FALSE AND media_type = 'photo'",
        [],
        |r| Ok((r.get::<_, bool>(0)?, r.get(1)?)),
    )?;
    let with_faces = conn.query_row(
        "SELECT COUNT(DISTINCT f.photo_id) FROM faces f JOIN photos p ON p.id = f.photo_id
          WHERE p.is_trashed = FALSE AND COALESCE(f.user_confirmed, 0) >= 0",
        [],
        |r| r.get(0),
    )?;
    Ok(FacesState {
        installed: installed(),
        bytes: missing_bytes(),
        looked,
        left,
        with_faces,
        better: looked && done.as_deref().unwrap_or("1") != FACES_VERSION,
    })
}

/// For the list of what can be read again.
pub fn step(library: &Library) -> Result<StepState> {
    Ok(StepState {
        id: "faces",
        outdated: faces_state(library)?.better,
        unfinished: library.get_meta(FACES_AGAIN_KEY).as_deref() == Some(FACES_VERSION),
    })
}

/// Have every photo looked at again. Names and answers stay: a face found in
/// the same place is the same face.
pub fn look_again(library: &Library) -> Result<()> {
    if let Err(e) = Database::backup(&library.root, 1) {
        tracing::warn!("no backup before looking for faces again: {e}");
    }
    library.set_meta(FACES_AGAIN_KEY, FACES_VERSION)?;
    let db = library.writer();
    // 2 is Smriti's "the file changed", which says more than "look again".
    db.conn.execute(
        "UPDATE photos SET face_attempts = 0,
                face_rescan = CASE WHEN faces_processed AND face_rescan = 0 THEN 1 ELSE face_rescan END
          WHERE is_trashed = FALSE AND media_type = 'photo'",
        [],
    )?;
    Ok(())
}

/// Look for faces in every photo not looked at yet, and group them into
/// people. Stopped, it carries on where it was the next time. Returns how
/// many photos were looked at.
pub fn find(library: &Library, job: &Handle, mut found_some: impl FnMut()) -> Result<usize> {
    let config = AppConfig::load();
    only_here(&config)?;
    ensure!(installed(), "The face models aren't on this computer yet");
    job.step("Looking for faces", 0, 0);
    if !faces_state(library)?.looked {
        library.set_meta(FACES_DONE_KEY, FACES_VERSION)?;
    }

    let (tx, rx) = async_channel::bounded(64);
    let (root, cancel) = (library.root.clone(), job.cancel.clone());
    let threshold = config.face_clustering_threshold;
    let work = std::thread::spawn(move || {
        FaceProcessor::process_photos(
            &root,
            &smriti::bootstrap::model_dir(),
            config.face_detection_confidence,
            threshold,
            smriti::ml::ResolverWeights {
                cooccurrence: config.weight_cooccurrence,
                temporal: config.weight_temporal,
                ..Default::default()
            },
            Some(tx),
            Some(cancel),
        )
    });
    let mut told = std::time::Instant::now();
    let mut faces = 0;
    while let Ok(p) = rx.recv_blocking() {
        if p.stage == FaceProcessingStage::Detecting {
            job.step("Looking for faces", p.processed as u64, p.total as u64);
        } else {
            job.step("Working out who is who", 0, 0);
        }
        if p.faces_found > faces && told.elapsed().as_secs() >= 10 {
            faces = p.faces_found;
            told = std::time::Instant::now();
            found_some();
        }
    }
    let result = work
        .join()
        .map_err(|_| anyhow!("Something went wrong while looking for faces"))?
        .map_err(|e| {
            tracing::warn!("looking for faces: {e}");
            anyhow!("Wayleaf couldn't look for faces. The log has details")
        })?;
    if job.stopped() {
        // What was found so far is worth seeing.
        if result.faces_detected > 0 {
            group(library)?;
        }
        job.check()?;
    }
    if library.get_meta(FACES_AGAIN_KEY).as_deref() == Some(FACES_VERSION) {
        library.set_meta(FACES_DONE_KEY, FACES_VERSION)?;
        library.set_meta(FACES_AGAIN_KEY, "")?;
    }
    Ok(result.photos_processed)
}

/// Group the faces into people again, after the person corrected something.
pub fn group(library: &Library) -> Result<()> {
    let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&library.root))?;
    let threshold = AppConfig::load().face_clustering_threshold;
    FaceProcessor::run_clustering(&FaceRepo::new(&conn), threshold).map_err(|e| anyhow!("{e}"))?;
    Ok(())
}

fn clean_name(name: Option<String>) -> Option<String> {
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
}

/// The clearest faces of someone, with what tells them from an older number.
fn faces_of(conn: &Connection, person: i64, most: usize) -> Result<Vec<Face>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.file_hash FROM faces f JOIN photos p ON p.id = f.photo_id WHERE f.id = ?1",
    )?;
    same_person::sample_faces(conn, person, most)?
        .into_iter()
        .map(|id| {
            let hash: String = stmt.query_row([id], |r| r.get(0))?;
            Ok(Face { id, v: mark(&hash) })
        })
        .collect()
}

fn mark(hash: &str) -> String {
    hash.chars().take(10).collect()
}

fn people_from(
    conn: &Connection,
    only: Option<i64>,
    standings: &HashMap<i64, Standing>,
) -> Result<Vec<Person>> {
    // Counted from faces, not from Smriti's guesses that someone was near.
    let mut stmt = conn.prepare(&format!(
        "SELECT c.id, c.name, COUNT(DISTINCT p.id),
                MAX(CASE WHEN f.id = c.representative_face_id THEN p.file_hash END),
                c.representative_face_id
           FROM face_clusters c
           JOIN faces f ON f.cluster_id = c.id
           JOIN photos p ON p.id = f.photo_id AND p.is_trashed = FALSE
          {} GROUP BY c.id",
        if only.is_some() {
            "WHERE c.id = ?1"
        } else {
            ""
        }
    ))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(only), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<i64>>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, photos, hash, face) = row?;
        let standing = standings.get(&id).cloned().unwrap_or_default();
        let face = match (face, hash) {
            (Some(id), Some(hash)) => Some(Face { id, v: mark(&hash) }),
            _ => faces_of(conn, id, 1)?.pop(),
        };
        out.push(Person {
            id,
            name: clean_name(name),
            photos,
            face,
            you: standing.is_you,
            close: standing.close(),
            aside: standing.set_aside,
            // Empty: there was one, and it was taken away.
            birthday: standing.birthday.filter(|b| !b.is_empty()),
        });
    }
    out.sort_by(|a, b| {
        (b.you, b.name.is_some(), b.close, b.photos, a.id).cmp(&(
            a.you,
            a.name.is_some(),
            a.close,
            a.photos,
            b.id,
        ))
    });
    Ok(out)
}

/// Everyone found in the photos: the person themselves, then the named, then
/// those who are in them most.
pub fn everyone(library: &Library) -> Result<Vec<Person>> {
    let conn = library.conn();
    people_from(&conn, None, &circle::standings(&conn)?)
}

/// Someone by number, also by one they had before they were put together.
fn person(conn: &Connection, id: i64) -> Result<Person> {
    let id = now(conn, id)?;
    people_from(conn, Some(id), &circle::standings_for(conn, Some(id))?)?
        .pop()
        .context("They aren't in your photos any more")
}

/// Those seen in a photo: the named first, then by how much they are in the
/// others. Not those set aside.
pub fn in_photo(library: &Library, photo: i64) -> Result<Vec<Person>> {
    let conn = library.conn();
    let ids: Vec<i64> = conn
        .prepare(
            "SELECT DISTINCT cluster_id FROM faces WHERE photo_id = ?1 AND cluster_id IS NOT NULL",
        )?
        .query_map([photo], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut people: Vec<Person> = ids
        .into_iter()
        .filter_map(|id| person(&conn, id).ok())
        .filter(|p| !p.aside)
        .collect();
    people.sort_by_key(|p| (!p.you, p.name.is_none(), -p.photos, p.id));
    Ok(people)
}

fn now(conn: &Connection, id: i64) -> Result<i64> {
    FaceRepo::new(conn)
        .resolve_cluster(id)?
        .context("They aren't in your photos any more")
}

/// Someone and their photos, newest first.
pub fn page(library: &Library, id: i64, offset: usize, limit: usize) -> Result<PersonPage> {
    let (person, ids) = {
        // A file's time is no date, as on every other page.
        let conn = library.dated();
        let person = person(&conn, id)?;
        let mut stmt = conn.prepare(
            "SELECT p.id FROM photos p WHERE p.is_trashed = FALSE AND p.media_type = 'photo'
                AND EXISTS (SELECT 1 FROM faces f WHERE f.photo_id = p.id AND f.cluster_id = ?1)
              ORDER BY p.date_taken IS NULL, p.date_taken DESC, p.id DESC",
        )?;
        let ids: Vec<i64> = stmt
            .query_map([person.id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        (person, ids)
    };
    let shown: Vec<i64> = ids.iter().skip(offset).take(limit).copied().collect();
    let photos = library.photos(&shown)?;
    let conn = library.conn();
    let mut place = conn.prepare(
        "SELECT bbox_x, bbox_y, bbox_width, bbox_height FROM faces
          WHERE photo_id = ?1 AND cluster_id = ?2 ORDER BY bbox_width DESC LIMIT 1",
    )?;
    let photos = photos
        .into_iter()
        .map(|photo| {
            let at = place.query_row([photo.id, person.id], |r| {
                Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?])
            })?;
            Ok(PhotoOf { photo, at })
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(PersonPage {
        person,
        photos,
        total: ids.len(),
    })
}

fn month_day(text: &str) -> Result<String> {
    // 2000 had a 29 February.
    let day = chrono::NaiveDate::parse_from_str(&format!("2000-{text}"), "%Y-%m-%d")
        .context("That isn't a day of the year")?;
    Ok(day.format("%m-%d").to_string())
}

pub fn change(library: &Library, id: i64, to: Change) -> Result<Changed> {
    let birthday = match to.birthday.as_deref().map(str::trim) {
        None => None,
        Some("") => Some(String::new()),
        Some(day) => Some(month_day(day)?),
    };
    let db = library.writer();
    let conn = &db.conn;
    let id = now(conn, id)?;
    let mut same_name = None;
    if let Some(name) = to.name {
        let name: String = name.trim().chars().take(60).collect();
        FaceRepo::new(conn).name_cluster(id, &name)?;
        if !name.is_empty() {
            same_name = namesake(conn, id, &name)?;
        }
    }
    if let Some(day) = birthday {
        circle::set_birthday(conn, id, &day)?;
        circle::mark_asked(conn, &format!("birthday.{id}"), "answered")?;
    }
    if let Some(aside) = to.aside {
        circle::set_aside(conn, id, aside)?;
        circle::mark_asked(conn, &format!("know.{id}"), "answered")?;
    }
    match to.you {
        Some(true) => {
            circle::set_you(conn, id)?;
            circle::mark_asked(conn, "you", "answered")?;
        }
        // Smriti has no function for this one; it's the first half of its own
        // `set_you`.
        Some(false) => {
            conn.execute(
                "UPDATE person_marks SET is_you = 0 WHERE cluster_id = ?1",
                [id],
            )?;
        }
        None => {}
    }
    Ok(Changed {
        person: person(conn, id)?,
        same_name,
    })
}

/// Someone else with this name, unless they were said to be different.
fn namesake(conn: &Connection, id: i64, name: &str) -> Result<Option<Person>> {
    let apart = FaceRepo::new(conn).get_cannot_merge_map()?;
    let wanted = name.to_lowercase();
    let standings = circle::standings(conn)?;
    Ok(people_from(conn, None, &standings)?.into_iter().find(|p| {
        p.id != id
            && !p.aside
            && p.name.as_ref().is_some_and(|n| n.to_lowercase() == wanted)
            && !apart.get(&id).is_some_and(|a| a.contains(&p.id))
    }))
}

/// Which of two to keep: the person themselves, then the named one, then the
/// one in more photos.
fn keep<'a>(a: &'a Person, b: &'a Person) -> (&'a Person, &'a Person) {
    let weight = |p: &Person| (p.you, p.name.is_some(), p.photos);
    if weight(b) > weight(a) {
        (b, a)
    } else {
        (a, b)
    }
}

/// These two are one person.
pub fn merge(library: &Library, a: i64, b: i64) -> Result<Merged> {
    let db = library.writer();
    let conn = &db.conn;
    let (a, b) = (person(conn, a)?, person(conn, b)?);
    ensure!(a.id != b.id, "They are one person already");
    let (kept, other) = keep(&a, &b);
    let repo = FaceRepo::new(conn);
    if repo.merge_clusters(other.id, kept.id)?.is_none() {
        bail!("You said these are two different people");
    }
    let undo = repo
        .merges_into(kept.id)?
        .first()
        .map(|m| m.id)
        .context("That couldn't be kept for undoing")?;
    Ok(Merged {
        person: person(conn, kept.id)?,
        undo,
    })
}

pub fn separate(library: &Library, merge: i64) -> Result<()> {
    let db = library.writer();
    FaceRepo::new(&db.conn)
        .separate_merge(merge)
        .context("That can't be taken back any more")?;
    Ok(())
}

/// These two are different people, for good.
pub fn different(library: &Library, a: i64, b: i64) -> Result<()> {
    let db = library.writer();
    let (a, b) = (now(&db.conn, a)?, now(&db.conn, b)?);
    ensure!(a != b, "They are one person already");
    same_person::never(&db.conn, a, b)?;
    Ok(())
}

struct Undo {
    token: u64,
    /// Faces have other numbers in another index.
    library: String,
    faces: Vec<(FaceSnapshot, Option<FaceState>)>,
}

/// Taking back a correction is offered for seconds, so memory is plenty.
static UNDO: Mutex<Vec<Undo>> = Mutex::new(Vec::new());

/// The face in this photo isn't them. Faces of theirs that look just like it
/// go too: they are most likely the same other person.
pub fn not_them(library: &Library, id: i64, photo: i64) -> Result<TakenOut> {
    let db = library.writer();
    let conn = &db.conn;
    let id = now(conn, id)?;
    let mut faces: Vec<i64> = conn
        .prepare("SELECT id FROM faces WHERE photo_id = ?1 AND cluster_id = ?2")?
        .query_map([photo, id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    ensure!(!faces.is_empty(), "They aren't in that photo any more");
    for face in faces.clone() {
        for alike in regroup::lookalikes_in(conn, face, id)? {
            if !faces.contains(&alike) {
                faces.push(alike);
            }
        }
    }
    let repo = FaceRepo::new(conn);
    let before: Vec<FaceSnapshot> = faces
        .iter()
        .map(|&f| repo.snapshot_face(f))
        .collect::<rusqlite::Result<_>>()?;
    repo.reject_faces_to_unknown(&faces, id)?;
    let faces = before
        .into_iter()
        .map(|s| {
            let after = repo.face_state(s.face_id)?;
            Ok((s, after))
        })
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let count = faces.len();
    let mut kept = UNDO.lock().unwrap_or_else(|e| e.into_inner());
    let token = kept.last().map_or(1, |u| u.token + 1);
    kept.push(Undo {
        token,
        library: library.id.clone(),
        faces,
    });
    let excess = kept.len().saturating_sub(50);
    kept.drain(..excess);
    Ok(TakenOut {
        faces: count,
        undo: token,
    })
}

/// Take back [`not_them`], if nothing else happened to those faces since.
pub fn them_after_all(library: &Library, token: u64) -> Result<()> {
    let db = library.writer();
    let repo = FaceRepo::new(&db.conn);
    let mut kept = UNDO.lock().unwrap_or_else(|e| e.into_inner());
    let at = kept
        .iter()
        .position(|u| u.token == token && u.library == library.id)
        .context("That can't be taken back any more")?;
    for (before, after) in &kept[at].faces {
        ensure!(
            repo.face_state(before.face_id)? == *after,
            "Those faces changed since, so that can't be taken back any more"
        );
    }
    let snapshots: Vec<&FaceSnapshot> = kept[at].faces.iter().map(|(s, _)| s).collect();
    repo.restore_faces(&snapshots)?;
    kept.remove(at);
    Ok(())
}

/// The next thing worth asking, or nothing. Who the person is comes first,
/// because everything else is about them.
pub fn question(library: &Library) -> Result<Option<Question>> {
    // A connection of its own: comparing hundreds of people takes a moment.
    let conn = smriti::db::open_secondary(&smriti::db::db_path_for(&library.root))?;
    if let Some(id) = circle::you_candidate(&conn)? {
        return Ok(Some(Question::You {
            person: person(&conn, id)?,
            faces: faces_of(&conn, id, SHOWN)?,
        }));
    }
    for guess in circle::birthday_candidates(&conn)? {
        if sure_years(&conn, guess.person_id, &guess.month_day)? < 2 {
            continue;
        }
        return Ok(Some(Question::Birthday {
            person: person(&conn, guess.person_id)?,
            faces: faces_of(&conn, guess.person_id, SHOWN)?,
            month_day: guess.month_day,
            years: guess.years,
        }));
    }
    for pair in same_person::suggestions(&conn, 5, chrono::Utc::now().timestamp())? {
        let (a_faces, b_faces) = (
            faces_of(&conn, pair.a, SHOWN)?,
            faces_of(&conn, pair.b, SHOWN)?,
        );
        // Someone with no face left to show can't be asked about.
        if a_faces.is_empty() || b_faces.is_empty() {
            continue;
        }
        let (a, b) = (person(&conn, pair.a)?, person(&conn, pair.b)?);
        return Ok(Some(if keep(&a, &b).0.id == a.id {
            Question::Same {
                a,
                b,
                a_faces,
                b_faces,
            }
        } else {
            Question::Same {
                a: b,
                b: a,
                a_faces: b_faces,
                b_faces: a_faces,
            }
        }));
    }
    Ok(None)
}

/// In how many years someone was photographed on this day at a birthday,
/// counting only dates from the camera or the file's name. A photo without
/// one is dated by its file, and a folder copied twice would be a birthday.
fn sure_years(conn: &Connection, person: i64, month_day: &str) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(DISTINCT strftime('%Y', p.date_taken))
           FROM photos p JOIN photo_scenes s ON s.photo_id = p.id
           JOIN faces f ON f.photo_id = p.id
          WHERE f.cluster_id = ?1 AND s.scene = 'birthday' AND p.is_trashed = FALSE
            AND strftime('%m-%d', p.date_taken) = ?2
            AND COALESCE(p.date_taken_source, '') NOT IN ('mtime', 'file_meta')",
        rusqlite::params![person, month_day],
        |r| r.get(0),
    )?)
}

/// Keep an answer. Each question is asked once, except "ask me later".
pub fn answer(library: &Library, reply: Reply) -> Result<Option<Merged>> {
    let said = |yes: bool| if yes { "yes" } else { "no" };
    match reply {
        Reply::You { id, yes } => {
            let db = library.writer();
            let id = now(&db.conn, id)?;
            if yes {
                circle::set_you(&db.conn, id)?;
            }
            circle::mark_asked(&db.conn, "you", said(yes))?;
        }
        Reply::Birthday {
            id,
            month_day: day,
            yes,
        } => {
            let day = month_day(&day)?;
            let db = library.writer();
            let id = now(&db.conn, id)?;
            if yes {
                circle::set_birthday(&db.conn, id, &day)?;
            }
            circle::mark_asked(&db.conn, &format!("birthday.{id}"), said(yes))?;
        }
        Reply::Same { a, b, answer } => match answer {
            Same::Yes => return Ok(Some(merge(library, a, b)?)),
            Same::No => different(library, a, b)?,
            Same::Later => {
                let db = library.writer();
                let (a, b) = (now(&db.conn, a)?, now(&db.conn, b)?);
                same_person::snooze(&db.conn, a, b, chrono::Utc::now().timestamp())?;
            }
        },
    }
    Ok(None)
}

/// A face cut out of its photo, with some room around it, as a JPEG.
pub fn picture(library: &Library, face: i64) -> Result<Vec<u8>> {
    /// As big as it is ever shown, on a sharp screen.
    const SIDE: u32 = 320;
    let (photo, x, y, w, h) = library
        .conn()
        .query_row(
            "SELECT photo_id, bbox_x, bbox_y, bbox_width, bbox_height FROM faces WHERE id = ?1",
            [face],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f32>(1)?,
                    r.get::<_, f32>(2)?,
                    r.get::<_, f32>(3)?,
                    r.get::<_, f32>(4)?,
                ))
            },
        )
        .optional()?
        .context("That face isn't there any more")?;
    let photo = library
        .photos(&[photo])?
        .pop()
        .context("That photo isn't in the folder any more")?;
    let open = |size| -> Result<image::DynamicImage> {
        let bytes = std::fs::read(library.thumb(&photo, size)?)?;
        Ok(image::load_from_memory(&bytes)?)
    };
    let mut whole = open(ThumbnailSize::Large)?;
    // Someone small in a group: the small copy would only show a smudge.
    if h * (whole.height() as f32) < 90.0 {
        whole = open(ThumbnailSize::Original).unwrap_or(whole);
    }
    let (iw, ih) = (whole.width() as f32, whole.height() as f32);
    let side = (w * iw).max(h * ih) * 1.7;
    let side = side.clamp(1.0, iw.min(ih));
    let left = ((x + w / 2.0) * iw - side / 2.0).clamp(0.0, iw - side);
    // A little higher than the middle: hair needs more room than a chin.
    let top = ((y + h * 0.45) * ih - side / 2.0).clamp(0.0, ih - side);
    let cut = whole.crop_imm(left as u32, top as u32, side as u32, side as u32);
    let cut = if cut.width() > SIDE {
        cut.resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle)
    } else {
        cut
    };
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&cut.to_rgb8())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_never_go_to_another_computer() {
        let mut config = AppConfig::default();
        assert!(only_here(&config).is_ok());
        config.face_gpu_bridge_enabled = true;
        assert!(only_here(&config).is_err());
    }

    #[test]
    fn a_birthday_is_a_real_day() {
        assert_eq!(month_day("02-29").unwrap(), "02-29");
        assert_eq!(month_day("3-4").unwrap(), "03-04");
        for wrong in ["02-30", "13-01", "yesterday"] {
            assert!(month_day(wrong).is_err(), "{wrong}");
        }
    }
}
