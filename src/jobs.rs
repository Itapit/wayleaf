//! Long work (scanning, building a site, writing captions) with progress the
//! page can follow and a way to stop it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Running,
    Done,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
pub struct Job {
    pub id: u64,
    /// "scan", "faces", "build", "captions", "eye", "pen", "home".
    pub kind: &'static str,
    pub trip: Option<String>,
    pub state: JobState,
    /// What it is doing now, in words for the person.
    pub step: String,
    pub done: u64,
    /// 0 when it isn't known.
    pub total: u64,
    pub error: Option<String>,
    /// What came out of it (a built site, say).
    pub result: Option<serde_json::Value>,
}

/// Something the page should know about.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Job {
        job: Job,
    },
    /// The library changed: photos or found trips.
    Library,
    Trip {
        id: String,
    },
    /// Who is in the photos changed.
    People,
    /// Favourites or albums changed.
    Albums,
    /// Another device was added.
    Devices,
    /// What trips are being made, and which wait.
    Making {
        making: crate::making::Status,
    },
    /// A trip's site is ready, with all it gets.
    Made {
        trip: String,
        title: String,
    },
}

/// Jobs by id, each with the switch that stops it.
type Running = HashMap<u64, (Job, Arc<AtomicBool>)>;

#[derive(Default)]
struct Timings {
    active: HashMap<u64, (String, Instant)>,
    steps: Vec<(String, Duration)>,
}

impl Timings {
    fn add(&mut self, label: String, elapsed: Duration) {
        if let Some((_, existing)) = self.steps.iter_mut().find(|(k, _)| k == &label) {
            *existing += elapsed;
        } else {
            self.steps.push((label, elapsed));
        }
    }

    fn note_step(&mut self, id: u64, raw: &str) {
        let label = normalize_step(raw);
        if label.is_empty() {
            return;
        }
        let now = Instant::now();
        if let Some((prev, started)) = self.active.get(&id) {
            if prev == &label {
                return;
            }
            let elapsed = now.saturating_duration_since(*started);
            let prev_label = prev.clone();
            self.add(prev_label, elapsed);
        }
        self.active.insert(id, (label, now));
    }

    fn finish(&mut self, id: u64) {
        if let Some((label, started)) = self.active.remove(&id) {
            self.add(label, started.elapsed());
        }
    }
}

fn normalize_step(raw: &str) -> String {
    raw.split(':').next().unwrap_or(raw).trim().to_string()
}

fn is_library_job(kind: &str) -> bool {
    matches!(kind, "scan" | "places" | "reread" | "look" | "faces")
}

#[derive(Clone)]
pub struct Jobs {
    next: Arc<AtomicU64>,
    running: Arc<Mutex<Running>>,
    timings: Arc<Mutex<Timings>>,
    events: broadcast::Sender<Event>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self {
            next: Arc::new(AtomicU64::new(1)),
            running: Default::default(),
            timings: Default::default(),
            events: broadcast::channel(512).0,
        }
    }
}

/// The work's own side of a job.
#[derive(Clone)]
pub struct Handle {
    id: u64,
    jobs: Jobs,
    pub cancel: Arc<AtomicBool>,
}

impl Handle {
    pub fn step(&self, step: impl Into<String>, done: u64, total: u64) {
        let step = step.into();
        let track = self
            .jobs
            .lock()
            .get(&self.id)
            .is_some_and(|(j, _)| is_library_job(j.kind));
        if track {
            self.jobs.lock_timings().note_step(self.id, &step);
        }
        self.jobs.update(self.id, |j| {
            j.step = step;
            j.done = done;
            j.total = total;
        });
    }

    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// For `?` in loops: an error once the person stopped the job.
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.stopped(), "Stopped");
        Ok(())
    }

    /// The same job, but no longer stopped by the person: for a last step that
    /// would leave things half done.
    pub fn unstoppable(&self) -> Self {
        Self {
            cancel: Default::default(),
            ..self.clone()
        }
    }

    /// A handle that reports to nobody, for tests and the command line.
    pub fn quiet() -> Self {
        Self {
            id: 0,
            jobs: Jobs::default(),
            cancel: Default::default(),
        }
    }
}

impl Jobs {
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn list(&self) -> Vec<Job> {
        let mut jobs: Vec<Job> = self.lock().values().map(|(j, _)| j.clone()).collect();
        jobs.sort_by_key(|j| j.id);
        jobs
    }

    pub fn get(&self, id: u64) -> Option<Job> {
        self.lock().get(&id).map(|(j, _)| j.clone())
    }

    pub fn running(&self, kind: &str) -> bool {
        self.lock()
            .values()
            .any(|(j, _)| j.kind == kind && j.state == JobState::Running)
    }

    pub fn busy(&self) -> bool {
        self.lock()
            .values()
            .any(|(j, _)| j.state == JobState::Running)
    }

    /// Time spent in each library job step during this session, including any
    /// step currently in progress.
    pub fn step_timings(&self) -> Vec<(String, Duration)> {
        let t = self.lock_timings();
        let mut out = t.steps.clone();
        for (label, started) in t.active.values() {
            let elapsed = started.elapsed();
            if let Some((_, existing)) = out.iter_mut().find(|(k, _)| k == label) {
                *existing += elapsed;
            } else {
                out.push((label.clone(), elapsed));
            }
        }
        out
    }

    pub fn stop(&self, id: u64) -> bool {
        match self.lock().get(&id) {
            Some((_, cancel)) => {
                cancel.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Stop this kind of work on a trip, and wait until it has let go of its files.
    pub async fn end(&self, kind: &str, trip: &str) {
        let find = || {
            self.lock()
                .values()
                .find(|(j, _)| {
                    j.kind == kind
                        && j.trip.as_deref() == Some(trip)
                        && j.state == JobState::Running
                })
                .map(|(j, _)| j.id)
        };
        while let Some(id) = find() {
            self.stop(id);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub fn stop_all(&self) {
        for (_, cancel) in self.lock().values() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Start `work` unless the same kind is already running for the same
    /// trip; then the running one is returned.
    pub fn start<F, Fut>(&self, kind: &'static str, trip: Option<String>, work: F) -> Job
    where
        F: FnOnce(Handle) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = anyhow::Result<Option<serde_json::Value>>>
            + Send
            + 'static,
    {
        let (job, handle) = {
            let mut running = self.lock();
            if let Some((job, _)) = running
                .values()
                .find(|(j, _)| j.kind == kind && j.trip == trip && j.state == JobState::Running)
            {
                return job.clone();
            }
            // Finished ones are only kept until the next of their kind.
            running.retain(|_, (j, _)| {
                j.state == JobState::Running || j.kind != kind || j.trip != trip
            });
            if matches!(kind, "scan" | "reread" | "look") {
                self.lock_timings().steps.clear();
            }
            let job = Job {
                id: self.next.fetch_add(1, Ordering::Relaxed),
                kind,
                trip,
                state: JobState::Running,
                step: String::new(),
                done: 0,
                total: 0,
                error: None,
                result: None,
            };
            let cancel = Arc::new(AtomicBool::new(false));
            running.insert(job.id, (job.clone(), cancel.clone()));
            let handle = Handle {
                id: job.id,
                jobs: self.clone(),
                cancel,
            };
            (job, handle)
        };
        self.send(Event::Job { job: job.clone() });
        let jobs = self.clone();
        let id = job.id;
        tokio::spawn(async move {
            // Its own task, so a panic in the work ends as a failed job.
            let watch = handle.clone();
            let outcome = tokio::spawn(work(handle)).await;
            jobs.lock_timings().finish(id);
            jobs.update(id, |j| match outcome {
                Ok(Ok(result)) => {
                    j.state = JobState::Done;
                    j.result = result;
                }
                Ok(Err(_)) if watch.stopped() => j.state = JobState::Stopped,
                Ok(Err(e)) => {
                    tracing::warn!("{} failed: {e:#}", j.kind);
                    j.state = JobState::Failed;
                    j.error = Some(format!("{e:#}"));
                }
                Err(e) => {
                    tracing::error!("{} crashed: {e}", j.kind);
                    j.state = JobState::Failed;
                    j.error =
                        Some("Something went wrong inside Wayleaf. The log has details.".into());
                }
            });
        });
        job
    }

    fn update(&self, id: u64, change: impl FnOnce(&mut Job)) {
        let job = {
            let mut running = self.lock();
            let Some((job, _)) = running.get_mut(&id) else {
                return;
            };
            change(job);
            job.clone()
        };
        self.send(Event::Job { job });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, (Job, Arc<AtomicBool>)>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_timings(&self) -> std::sync::MutexGuard<'_, Timings> {
        self.timings.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn settled(jobs: &Jobs, id: u64) -> Job {
        for _ in 0..200 {
            let job = jobs.get(id).unwrap();
            if job.state != JobState::Running {
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        panic!("job never ended");
    }

    #[tokio::test]
    async fn a_job_ends_done_failed_stopped_or_crashed() {
        let jobs = Jobs::default();
        let ok = jobs.start("a", None, |h| async move {
            h.step("Working", 1, 2);
            Ok(Some(serde_json::json!(5)))
        });
        let done = settled(&jobs, ok.id).await;
        assert_eq!(done.state, JobState::Done);
        assert_eq!(
            (done.step.as_str(), done.result),
            ("Working", Some(5.into()))
        );

        let bad = jobs.start("b", None, |_| async { anyhow::bail!("disk full") });
        let bad = settled(&jobs, bad.id).await;
        assert_eq!(bad.error.as_deref(), Some("disk full"));

        let crash = jobs.start("c", None, |_| async { panic!("boom") });
        assert_eq!(settled(&jobs, crash.id).await.state, JobState::Failed);

        let slow = jobs.start("d", None, |h| async move {
            loop {
                h.check()?;
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        });
        // The same work isn't started twice.
        let again = jobs.start("d", None, |_| async { Ok(None) });
        assert_eq!(again.id, slow.id);
        assert!(jobs.stop(slow.id));
        assert_eq!(settled(&jobs, slow.id).await.state, JobState::Stopped);
        assert!(!jobs.busy());

        let work = |h: Handle| async move {
            while !h.stopped() {
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
            h.check()?;
            Ok(None)
        };
        let mine = jobs.start("build", Some("a".into()), work);
        let other = jobs.start("build", Some("b".into()), work);
        jobs.end("build", "a").await;
        assert_eq!(jobs.get(mine.id).unwrap().state, JobState::Stopped);
        assert_eq!(jobs.get(other.id).unwrap().state, JobState::Running);
    }
}
