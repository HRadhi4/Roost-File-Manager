//! Long work (copying, zipping, extracting, scanning) runs as a job the screen can follow,
//! pause and cancel.
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Jobs {
    map: Mutex<HashMap<String, Arc<Job>>>,
}

pub struct Job {
    pub id: String,
    pub kind: String,
    pub owner: String,
    pub title: String,
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub paused: AtomicBool,
    pub cancelled: AtomicBool,
    pub state: Mutex<JobState>,
    pub started: Instant,
    pub current: Mutex<String>,
    pub result: Mutex<Option<serde_json::Value>>,
}

#[derive(Clone, Serialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Running,
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Serialize)]
pub struct JobView {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub total: u64,
    pub done: u64,
    pub percent: u32,
    pub paused: bool,
    pub state: String,
    pub error: Option<String>,
    pub current: String,
    pub seconds_left: Option<u64>,
    pub result: Option<serde_json::Value>,
}

/// Raised inside a job when the person cancels it.
#[derive(Debug)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("cancelled") }
}
impl std::error::Error for Cancelled {}

impl Job {
    pub fn add_total(&self, n: u64) { self.total.fetch_add(n, Ordering::Relaxed); }
    pub fn add_done(&self, n: u64) { self.done.fetch_add(n, Ordering::Relaxed); }
    pub fn set_current(&self, s: &str) { *self.current.lock().unwrap() = s.to_string(); }

    /// Call often inside the work: waits while paused and stops when cancelled.
    pub fn checkpoint(&self) -> Result<(), Cancelled> {
        loop {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(Cancelled);
            }
            if !self.paused.load(Ordering::Relaxed) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    pub fn view(&self) -> JobView {
        let total = self.total.load(Ordering::Relaxed);
        let done = self.done.load(Ordering::Relaxed).min(total.max(1));
        let state = self.state.lock().unwrap().clone();
        let percent = if total == 0 { if state == JobState::Done { 100 } else { 0 } } else { ((done as f64 / total as f64) * 100.0) as u32 };
        let el = self.started.elapsed().as_secs_f64();
        let seconds_left = if done > 0 && total > done && el > 1.0 { Some(((total - done) as f64 / (done as f64 / el)) as u64) } else { None };
        let (state_s, error) = match &state {
            JobState::Running => ("running", None),
            JobState::Done => ("done", None),
            JobState::Failed(e) => ("failed", Some(e.clone())),
            JobState::Cancelled => ("cancelled", None),
        };
        JobView {
            id: self.id.clone(),
            kind: self.kind.clone(),
            title: self.title.clone(),
            total,
            done,
            percent: percent.min(100),
            paused: self.paused.load(Ordering::Relaxed),
            state: state_s.into(),
            error,
            current: self.current.lock().unwrap().clone(),
            seconds_left,
            result: self.result.lock().unwrap().clone(),
        }
    }
}

impl Jobs {
    /// Start work on a worker thread. `work` gets the job to report progress on.
    pub fn start<F>(&self, kind: &str, owner: &str, title: &str, work: F) -> Arc<Job>
    where
        F: FnOnce(&Job) -> anyhow::Result<Option<serde_json::Value>> + Send + 'static,
    {
        let job = Arc::new(Job {
            id: crate::util::random_id(12),
            kind: kind.into(),
            owner: owner.into(),
            title: title.into(),
            total: AtomicU64::new(0),
            done: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            state: Mutex::new(JobState::Running),
            started: Instant::now(),
            current: Mutex::new(String::new()),
            result: Mutex::new(None),
        });
        {
            let mut m = self.map.lock().unwrap();
            m.retain(|_, j| j.started.elapsed() < Duration::from_secs(6 * 3600) || *j.state.lock().unwrap() == JobState::Running);
            m.insert(job.id.clone(), job.clone());
        }
        let j = job.clone();
        tokio::task::spawn_blocking(move || {
            let r = work(&j);
            let mut st = j.state.lock().unwrap();
            *st = match r {
                Ok(v) => {
                    *j.result.lock().unwrap() = v;
                    JobState::Done
                }
                Err(e) if e.downcast_ref::<Cancelled>().is_some() => JobState::Cancelled,
                Err(e) => {
                    let msg = e.downcast_ref::<crate::error::ApiError>().map(|a| a.msg.clone()).unwrap_or_else(|| friendly(&e));
                    JobState::Failed(msg)
                }
            };
        });
        job
    }

    pub fn running(&self) -> usize {
        self.map.lock().unwrap().values().filter(|j| *j.state.lock().unwrap() == JobState::Running).count()
    }

    pub fn get(&self, id: &str, owner: &str) -> Option<Arc<Job>> {
        self.map.lock().unwrap().get(id).filter(|j| j.owner == owner).cloned()
    }

    pub fn list(&self, owner: &str) -> Vec<JobView> {
        let mut v: Vec<_> = self.map.lock().unwrap().values().filter(|j| j.owner == owner).map(|j| (j.started, j.view())).collect();
        v.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
        v.into_iter().map(|(_, j)| j).take(20).collect()
    }
}

fn friendly(e: &anyhow::Error) -> String {
    if let Some(io) = e.downcast_ref::<std::io::Error>() {
        use std::io::ErrorKind::*;
        return match io.kind() {
            StorageFull => "The drive is full.".into(),
            PermissionDenied => "The system did not allow it.".into(),
            NotFound => "A file went missing while working.".into(),
            _ => format!("It stopped: {io}"),
        };
    }
    // Archive libraries word a wrong password in different ways.
    let text = format!("{e:#}").to_lowercase();
    if text.contains("password") && (text.contains("incorrect") || text.contains("wrong") || text.contains("invalid") || text.contains("bad")) {
        return "That password didn't match.".into();
    }
    format!("It stopped: {e}")
}
