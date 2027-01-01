//! Trips make themselves: the site first, then the captions, then the site
//! again with them in it, one trip after the other.
//!
//! What is still to do waits in a line that is kept in `WayleafData/line.json`,
//! so closing the app or pulling the drive loses nothing. Each step is a job
//! like any other; this only decides which one is next.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::ai;
use crate::app::App;
use crate::jobs::{Event, Job, JobState};
use crate::paths::{write_atomic, Paths};
use crate::site;
use crate::trips::Trip;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// The site without new captions, so that there is something to see.
    Site,
    Captions,
    /// The site with them.
    Finish,
}

/// A trip in the line, or one photo of it that someone asked a caption for.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    trip: String,
    /// By what it is, not its number: that is another one after a fresh start.
    #[serde(default)]
    photo: Option<String>,
    /// Also replace the captions Wayleaf wrote before.
    #[serde(default)]
    again: bool,
    stage: Stage,
    /// The person stopped it, or it failed. It stays, to go on from here.
    #[serde(default)]
    stopped: bool,
    /// Can't be done now: no caption model, or its photos are away.
    #[serde(skip)]
    parked: bool,
    /// Another one when it was asked for again meanwhile.
    #[serde(skip)]
    turn: u64,
}

impl Entry {
    fn is(&self, other: &Entry) -> bool {
        self.trip == other.trip && self.photo == other.photo
    }
}

/// What is being made right now.
#[derive(Debug, Clone, Serialize)]
pub struct Now {
    pub trip: String,
    pub title: String,
    pub stage: Stage,
    pub photo: Option<String>,
    pub job: u64,
    pub stopping: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Waiting {
    pub trip: String,
    pub photo: Option<String>,
}

/// The line as the pages show it.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub now: Option<Now>,
    pub waiting: Vec<Waiting>,
    /// Trips that were stopped and can go on.
    pub stopped: Vec<String>,
}

#[derive(Default)]
struct Line {
    entries: Vec<Entry>,
    now: Option<Now>,
    /// Someone is going through the line.
    working: bool,
    /// Something changed since the line was last looked over.
    changed: bool,
    /// Nothing may be started: the photo folder is being swapped.
    held: usize,
    turns: u64,
}

pub struct Making {
    file: PathBuf,
    line: Mutex<Line>,
}

/// What can be done with an entry now.
enum Can {
    /// With the trip as it is, and the number of the photo asked about.
    Go(Box<Trip>, Option<i64>),
    Wait,
    /// Its trip or photo is gone.
    Never,
}

impl Making {
    pub fn new(paths: &Paths) -> Self {
        let file = paths.data.join("line.json");
        let entries = std::fs::read(&file)
            .ok()
            .and_then(|bytes| {
                serde_json::from_slice(&bytes)
                    .map_err(|e| tracing::warn!("the line of trips can't be read: {e}"))
                    .ok()
            })
            .unwrap_or_default();
        Self {
            file,
            line: Mutex::new(Line {
                entries,
                ..Line::default()
            }),
        }
    }

    fn line(&self) -> std::sync::MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, line: &Line) {
        let saved = serde_json::to_vec_pretty(&line.entries)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| Ok(write_atomic(&self.file, &bytes)?));
        if let Err(e) = saved {
            tracing::warn!("the line of trips can't be kept: {e:#}");
        }
    }

    pub fn status(&self) -> Status {
        status(&self.line())
    }

    /// Whether something is being made, or about to be.
    pub fn working(&self) -> bool {
        self.line().working
    }
}

fn status(line: &Line) -> Status {
    let going = |e: &&Entry| {
        let now = line.now.as_ref();
        now.is_some_and(|n| n.trip == e.trip && n.photo == e.photo)
    };
    Status {
        now: line.now.clone(),
        waiting: line
            .entries
            .iter()
            .filter(|e| !e.stopped && !e.parked && !going(e))
            .map(|e| Waiting {
                trip: e.trip.clone(),
                photo: e.photo.clone(),
            })
            .collect(),
        stopped: line
            .entries
            .iter()
            .filter(|e| e.stopped && !going(e))
            .map(|e| e.trip.clone())
            .collect(),
    }
}

/// Keeps the line still until dropped. What was running goes on afterwards.
pub struct Held(App);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.making.line().held -= 1;
        self.0.wake_line();
    }
}

impl App {
    /// A trip was made, or got new photos: its site and captions follow.
    pub fn make_by_itself(&self, trip: &Trip) {
        if trip.photos().next().is_none() {
            return;
        }
        self.change_line(|line| {
            line.turns += 1;
            let turn = line.turns;
            match line.whole(&trip.id) {
                // Someone stopped it, and new photos don't change that.
                Some(e) if e.stopped => {}
                Some(e) => {
                    e.stage = Stage::Site;
                    e.turn = turn;
                }
                None => line.entries.push(Entry {
                    trip: trip.id.clone(),
                    photo: None,
                    again: false,
                    stage: Stage::Site,
                    stopped: false,
                    parked: false,
                    turn,
                }),
            }
        });
    }

    /// Write a trip's captions, or go on with them. With `again`, also those
    /// that Wayleaf wrote before.
    pub fn write_captions(&self, trip: &str, again: bool) {
        self.change_line(|line| {
            line.turns += 1;
            let turn = line.turns;
            match line.whole(trip) {
                Some(e) => {
                    e.stopped = false;
                    if again && !e.again {
                        e.again = true;
                        e.turn = turn;
                        if e.stage == Stage::Finish {
                            e.stage = Stage::Captions;
                        }
                    }
                }
                None => line.entries.push(Entry {
                    trip: trip.into(),
                    photo: None,
                    again,
                    stage: Stage::Captions,
                    stopped: false,
                    parked: false,
                    turn,
                }),
            }
        });
    }

    /// What makes videos small has come: the sites that were made without
    /// theirs are made again.
    pub fn films_can_be_made(&self) {
        for trip in self.own_trips() {
            if trip.clips().next().is_none() {
                continue;
            }
            let lacks = trip.built.as_ref().is_some_and(|b| b.lacks_tool());
            let stopped = self
                .making
                .line()
                .whole(&trip.id)
                .is_some_and(|e| e.stopped);
            if stopped && lacks {
                // As if the trip had changed: its own page makes the site.
                let noted = self.trips.note(&trip.id, |t| {
                    if let Some(built) = t.built.as_mut() {
                        built.rev = 0;
                    }
                });
                if let Err(e) = noted {
                    tracing::warn!("trip {} keeps its site: {e:#}", trip.id);
                }
                continue;
            }
            self.change_line(|line| {
                line.turns += 1;
                let turn = line.turns;
                match line.whole(&trip.id) {
                    Some(e) if e.stopped => {}
                    // Its site may be in the middle of being made without them,
                    // or it waits for a caption model, maybe for good.
                    Some(e) if e.stage == Stage::Site || e.parked => {
                        (e.stage, e.parked, e.turn) = (Stage::Site, false, turn)
                    }
                    // Its site is made once more after its captions.
                    Some(_) => {}
                    None if lacks => line.entries.push(Entry {
                        trip: trip.id.clone(),
                        photo: None,
                        again: false,
                        stage: Stage::Finish,
                        stopped: false,
                        parked: false,
                        turn,
                    }),
                    None => {}
                }
            });
        }
    }

    /// Whether the trip's site is as good as it can be now.
    fn site_is_made(&self, trip: &Trip) -> bool {
        trip.built.as_ref().is_some_and(|b| {
            b.rev == trip.rev && !(b.lacks_tool() && crate::film::program(&self.paths).is_some())
        })
    }

    /// Write one photo's caption, before what else is waiting.
    pub fn write_caption(&self, trip: &str, photo: &str) {
        let entry = Entry {
            trip: trip.into(),
            photo: Some(photo.into()),
            again: false,
            stage: Stage::Captions,
            stopped: false,
            parked: false,
            turn: 0,
        };
        self.change_line(|line| {
            if !line.entries.iter().any(|e| e.is(&entry)) {
                line.entries.push(entry);
            }
        });
    }

    /// Stop what is being made now, or everything in the line. A trip keeps
    /// its place, to go on from there when asked.
    pub fn stop_making(&self, all: bool) {
        self.change_line(|line| {
            let now = line.now.clone();
            if let Some(now) = line.now.as_mut() {
                now.stopping = true;
                self.jobs.stop(now.job);
            }
            line.entries.retain_mut(|e| {
                let going = now
                    .as_ref()
                    .is_some_and(|n| n.trip == e.trip && n.photo == e.photo);
                if !going && (!all || e.parked) {
                    return true;
                }
                e.stopped = true;
                e.photo.is_none()
            });
        });
    }

    /// A job was stopped by its own button: when it is the line's, the same.
    pub fn stop_job(&self, id: u64) -> bool {
        let ours = self.making.line().now.as_ref().is_some_and(|n| n.job == id);
        if ours {
            self.stop_making(false);
            return true;
        }
        self.jobs.stop(id)
    }

    /// Take a trip out of the line for good.
    pub fn forget_making(&self, trip: &str) {
        self.change_line(|line| line.entries.retain(|e| e.trip != trip));
    }

    /// Start nothing until the answer is dropped, and stop what is running.
    pub fn hold_making(&self) -> Held {
        let job = {
            let mut line = self.making.line();
            line.held += 1;
            line.now.as_ref().map(|n| n.job)
        };
        if let Some(job) = job {
            self.jobs.stop(job);
        }
        Held(self.clone())
    }

    /// Wait until the line has let go of the photos. Not for async threads.
    pub fn until_still(&self) {
        for _ in 0..200 {
            if self.making.line().now.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn change_line(&self, change: impl FnOnce(&mut Line)) {
        {
            let mut line = self.making.line();
            change(&mut line);
            self.making.save(&line);
            self.tell_line(&line);
        }
        self.wake_line();
    }

    fn tell_line(&self, line: &Line) {
        self.jobs.send(Event::Making {
            making: status(line),
        });
    }

    /// Go through the line, unless someone is already.
    pub fn wake_line(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut line = self.making.line();
        line.changed = true;
        let idle = line.entries.iter().all(|e| e.stopped);
        if line.working || line.held > 0 || idle {
            return;
        }
        line.working = true;
        runtime.spawn(work(self.clone()));
    }

    /// Wake the line when what it waits for may be there: a model, the photo
    /// folder, or the end of reading it.
    pub fn follow_line(&self) {
        use tokio::sync::broadcast::error::RecvError;
        let mut events = self.jobs.subscribe();
        let app = self.clone();
        self.wake_line();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Job { job })
                        if job.state != JobState::Running
                            && !matches!(job.kind, "build" | "captions") =>
                    {
                        app.wake_line()
                    }
                    Ok(Event::Library) | Err(RecvError::Lagged(_)) => app.wake_line(),
                    Ok(_) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        });
    }

    fn can(&self, entry: &Entry, pen: bool) -> Can {
        if self.library().is_none() {
            return Can::Wait;
        }
        let there = |folder: PathBuf| folder.join("trip.json").is_file();
        if !self.trips.folder(&entry.trip).is_ok_and(there) {
            return Can::Never;
        }
        // Its photos are in another folder: it goes on when that is open.
        if self
            .trips
            .load(&entry.trip)
            .is_ok_and(|trip| self.is_elsewhere(&trip))
        {
            return Can::Wait;
        }
        let trip = match self.current_trip(&entry.trip) {
            Ok(trip) => trip,
            Err(e) => {
                tracing::warn!("trip {} has to wait: {e:#}", entry.trip);
                return Can::Wait;
            }
        };
        let gone = trip.photos().filter(|p| p.missing).count();
        if trip.photos().next().is_none() {
            return Can::Never;
        }
        // Another folder is open, or this one is still being read: a site made
        // now would lose its photos.
        if gone == trip.photos().count() || (gone > 0 && self.reading_photos()) {
            return Can::Wait;
        }
        if entry.stage == Stage::Captions && !pen {
            return Can::Wait;
        }
        let photo = match &entry.photo {
            None => None,
            Some(hash) => match trip.photos().find(|p| p.photo.hash == *hash) {
                Some(p) if p.missing => return Can::Wait,
                Some(p) => Some(p.photo.id),
                None => return Can::Never,
            },
        };
        Can::Go(Box::new(trip), photo)
    }

    /// Start the next step there is. None when there is nothing to do now.
    fn next_step(&self) -> Option<(Entry, Option<Job>)> {
        let mut entries = {
            let mut line = self.making.line();
            line.changed = false;
            line.entries.clone()
        };
        entries.retain(|e| !e.stopped);
        // What someone is waiting for, then a site for every trip, and then
        // what takes long.
        entries.sort_by_key(|e| (e.photo.is_none(), e.stage != Stage::Site));
        let pen = entries.iter().any(|e| e.stage == Stage::Captions) && ai::run::ready(self);
        let mut found = None;
        let mut never = Vec::new();
        let mut parked = Vec::new();
        for entry in entries {
            match self.can(&entry, pen) {
                Can::Go(trip, photo) => {
                    found.get_or_insert((entry, trip, photo));
                }
                Can::Wait => parked.push(entry),
                Can::Never => never.push(entry),
            }
        }

        let mut line = self.making.line();
        if !never.is_empty() {
            line.entries.retain(|e| !never.iter().any(|n| n.is(e)));
            self.making.save(&line);
        }
        for e in &mut line.entries {
            e.parked = parked.iter().any(|p| p.is(e));
        }
        let still = found.filter(|(entry, ..)| {
            let same = |e: &Entry| e.is(entry) && e.turn == entry.turn && e.stage == entry.stage;
            line.held == 0 && line.entries.iter().any(|e| same(e) && !e.stopped)
        });
        let Some((entry, trip, photo)) = still else {
            self.tell_line(&line);
            return None;
        };
        let job = match entry.stage {
            Stage::Captions => ai::run::start(self, &entry.trip, photo, entry.again),
            _ if self.site_is_made(&trip) => return Some((entry, None)),
            _ => site::start(self, &entry.trip),
        };
        line.now = Some(Now {
            trip: entry.trip.clone(),
            title: trip.title.clone(),
            stage: entry.stage,
            photo: entry.photo.clone(),
            job: job.id,
            stopping: false,
        });
        self.tell_line(&line);
        Some((entry, Some(job)))
    }

    /// Note how a step ended.
    fn step_ended(&self, was: &Entry, ended: JobState) {
        let pen = was.stage != Stage::Site || ai::run::ready(self);
        let title = self.trips.load(&was.trip).map(|t| t.title);
        let mut line = self.making.line();
        line.now = None;
        let mut made = false;
        let at = line.entries.iter().position(|e| e.is(was));
        if let Some(at) = at.filter(|at| line.entries[*at].turn == was.turn) {
            let entry = &mut line.entries[at];
            match (ended, was.stage) {
                (JobState::Done | JobState::Running, Stage::Site) => {
                    entry.stage = Stage::Captions;
                    // Without a model, this is all there is for now.
                    made = !pen;
                }
                (JobState::Done | JobState::Running, Stage::Captions) => {
                    entry.stage = Stage::Finish
                }
                (JobState::Done | JobState::Running, Stage::Finish) => {
                    made = was.photo.is_none();
                    line.entries.remove(at);
                }
                (JobState::Failed, _) if was.photo.is_some() => {
                    line.entries.remove(at);
                }
                (JobState::Failed, _) => entry.stopped = true,
                // By the person, and then it says so already, or because the
                // photo folder is changing: it goes on after that.
                (JobState::Stopped, _) => {}
            }
        }
        self.making.save(&line);
        self.tell_line(&line);
        drop(line);
        if let (true, Ok(title)) = (made, title) {
            self.jobs.send(Event::Made {
                trip: was.trip.clone(),
                title,
            });
        }
    }
}

impl Line {
    fn whole(&mut self, trip: &str) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|e| e.trip == trip && e.photo.is_none())
    }
}

async fn work(app: App) {
    loop {
        let own = app.clone();
        let step = tokio::task::spawn_blocking(move || own.next_step()).await;
        let Ok(Some((entry, job))) = step else {
            let mut line = app.making.line();
            // Something came in while the line was being looked over.
            if line.changed && line.held == 0 && step.is_ok() {
                continue;
            }
            line.working = false;
            return;
        };
        let ended = match job {
            Some(job) => how_it_ended(&app, job.id).await,
            None => JobState::Done,
        };
        let own = app.clone();
        let noted = tokio::task::spawn_blocking(move || own.step_ended(&entry, ended)).await;
        if noted.is_err() {
            app.making.line().working = false;
            return;
        }
    }
}

async fn how_it_ended(app: &App, id: u64) -> JobState {
    loop {
        match app.jobs.get(id) {
            Some(job) if job.state == JobState::Running => {
                tokio::time::sleep(Duration::from_millis(50)).await
            }
            Some(job) => return job.state,
            // The trip's page started the next of its kind already.
            None => return JobState::Done,
        }
    }
}

impl App {
    /// A trip as it is now, with its photos found again in the open folder.
    pub fn current_trip(&self, id: &str) -> Result<Trip> {
        let trip = self.trips.load(id)?;
        let Some(library) = self.library() else {
            return Ok(trip);
        };
        let places = |t: &Trip| -> Vec<_> {
            t.photos()
                .map(|p| (p.photo.city.clone(), p.photo.country.clone()))
                .collect()
        };
        let mut fresh = trip.clone();
        if !crate::trips::relink(&mut fresh, &library)? {
            return Ok(trip);
        }
        if places(&fresh) != places(&trip) {
            if let Ok(folder) = self.trips.folder(id) {
                let tracks = crate::story::read_tracks(&folder, &fresh);
                let _ = crate::story::retell(&library, &mut fresh, &tracks);
            }
        }
        match self.trips.renew(&trip, fresh)? {
            Some(fresh) => Ok(fresh),
            None => self.trips.load(id),
        }
    }
}
