//! Actions snapshots are repository-scoped. The board never schedules mutations.
use eframe::egui::*;
use serde_json::Value;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(any(test, feature = "acceptance"))]
pub mod fixtures;
#[cfg(test)]
mod tests;
mod view;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum State {
    #[default]
    All,
    Running,
    Queued,
    Successful,
    Failed,
    Cancelled,
    Skipped,
    Unknown,
}
impl State {
    fn parse(value: &str) -> Self {
        match value {
            "in_progress" => Self::Running,
            "waiting" | "pending" | "queued" | "requested" => Self::Queued,
            "success" => Self::Successful,
            "failure" | "timed_out" | "startup_failure" | "action_required" | "stale" => {
                Self::Failed
            }
            "cancelled" => Self::Cancelled,
            "skipped" => Self::Skipped,
            _ => Self::Unknown,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::All => "All jobs",
            Self::Running => "Running",
            Self::Queued => "Queued",
            Self::Successful => "Successful",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::Skipped => "Skipped",
            Self::Unknown => "Unavailable",
        }
    }
}
fn field<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !matches!(s.trim(), "null" | "undefined"))
        .unwrap_or("")
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn result(v: &Value) -> State {
    let status = field(v, "status");
    if status == "completed" || status.is_empty() {
        State::parse(field(v, "conclusion"))
    } else {
        State::parse(status)
    }
}
fn phase(job: &Value) -> State {
    match field(job, "state") {
        "completed" | "" => State::parse(field(job, "result")),
        s => State::parse(s),
    }
}
fn title(v: &Value) -> &str {
    let s = field(v, "name");
    if s.is_empty() { "Name unavailable" } else { s }
}
fn reference(run: &Value) -> String {
    if let Some(pr) = run["pr"].as_u64() {
        format!("PR #{pr}")
    } else if !field(run, "branch").is_empty() {
        field(run, "branch").into()
    } else {
        "Ref unavailable".into()
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn utc(stamp: Option<u64>) -> String {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::FileTimeToSystemTime,
    };
    let Some(n) = stamp.filter(|v| *v <= 253402300799) else {
        return "Unavailable".into();
    };
    let ticks = (n + 11644473600) * 10000000;
    let input = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut out = SYSTEMTIME::default();
    // Both structures live for the duration of the conversion.
    if unsafe { FileTimeToSystemTime(&input, &mut out) } == 0 {
        return "Unavailable".into();
    }
    format!(
        "{} {} {}  {:02}:{:02}:{:02}",
        out.wDay,
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
        ][out.wMonth as usize - 1],
        out.wYear,
        out.wHour,
        out.wMinute,
        out.wSecond
    )
}
fn elapsed(start: Option<u64>, end: Option<u64>) -> String {
    let Some(s) = end.and_then(|end| end.checked_sub(start?)) else {
        return "Unavailable".into();
    };
    if s >= 3600 {
        format!("{}h {:02}m {:02}s", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}m {:02}s", s / 60, s % 60)
    }
}
fn complete(run: &Value) -> Option<u64> {
    let jobs = list(run, "jobs");
    if jobs.is_empty() {
        return None;
    }
    jobs.iter()
        .try_fold(0, |last, j| Some(last.max(j["end"].as_u64()?)))
}
#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Host {
    #[default]
    Any,
    Local,
    Hosted,
    Other,
    Unknown,
    Mixed,
}
impl Host {
    fn label(self) -> &'static str {
        match self {
            Self::Any => "All runners",
            Self::Local => "Local",
            Self::Hosted => "GitHub-hosted",
            Self::Other => "Self-hosted",
            Self::Unknown => "Unassigned",
            Self::Mixed => "Mixed",
        }
    }
}
fn host(board: &Value, j: &Value) -> Host {
    let name = field(j, "runner");
    if field(j, "pool") == "GitHub Actions"
        || (field(j, "pool").is_empty()
            && name.starts_with("GitHub Actions ")
            && !list(j, "labels").iter().any(|l| l == "self-hosted"))
    {
        Host::Hosted
    } else if !name.is_empty() && name.eq_ignore_ascii_case(field(board, "local")) {
        Host::Local
    } else if list(board, "runners")
        .iter()
        .any(|r| !name.is_empty() && field(r, "name") == name)
        || list(j, "labels").iter().any(|l| l == "self-hosted")
    {
        Host::Other
    } else {
        Host::Unknown
    }
}
fn location(board: &Value, run: &Value) -> Host {
    list(run, "jobs")
        .iter()
        .map(|j| host(board, j))
        .reduce(|a, b| if a == b { a } else { Host::Mixed })
        .unwrap_or(Host::Unknown)
}
fn availability(board: &Value, job: &Value) -> &'static str {
    if host(board, job) == Host::Hosted {
        return "GitHub manages capacity";
    }
    let labels = list(job, "labels");
    if !board["runners"].is_array() || labels.is_empty() {
        return "Availability unknown";
    }
    let mut busy = false;
    let mut offline = false;
    for r in list(board, "runners") {
        if labels
            .iter()
            .all(|l| list(r, "labels").iter().any(|s| s == l))
        {
            match (field(r, "status"), r["busy"].as_bool()) {
                ("online", Some(false)) => return "Matching runner idle",
                ("online", Some(true)) => busy = true,
                ("offline", _) => offline = true,
                _ => {}
            }
        }
    }
    if busy {
        "Matching runner busy"
    } else if offline {
        "Matching runner offline"
    } else {
        "No visible match"
    }
}
fn runner_state(r: &Value) -> &'static str {
    match (field(r, "status"), r["busy"].as_bool()) {
        ("offline", _) => "Offline",
        ("online", Some(true)) => "Busy",
        ("online", Some(false)) => "Idle",
        ("online", None) => "Online",
        _ => "Unknown",
    }
}
fn live(v: &Value) -> bool {
    list(v, "runs").iter().any(|r| {
        field(r, "status") != "completed"
            || list(r, "jobs")
                .iter()
                .any(|j| matches!(phase(j), State::Running | State::Queued))
    })
}
fn counts(board: &Value) -> [usize; 5] {
    let mut n = [0; 5];
    for run in list(board, "runs") {
        for j in list(run, "jobs") {
            match phase(j) {
                State::Running => n[0] += 1,
                State::Queued => n[1] += 1,
                State::Successful if run["status"] == "completed" => n[2] += 1,
                State::Failed if run["status"] == "completed" => n[3] += 1,
                State::Cancelled if run["status"] == "completed" => n[4] += 1,
                _ => {}
            }
        }
    }
    n
}
pub struct Board {
    pub data: Value,
    pub limit: usize,
    pub due: Instant,
    pub last: Option<u64>,
    pub warning: String,
    pub manual: bool,
    pulls: std::collections::HashMap<u64, (Instant, Value)>,
    started: Instant,
    attempts: u32,
    blocked: u64,
    interval: u64,
    quiet: u64,
    state: State,
    host: Host,
    query: String,
    branch: String,
}
impl Default for Board {
    fn default() -> Self {
        let t = Instant::now();
        Self {
            data: Value::Null,
            limit: 5,
            due: t + Duration::from_secs(1),
            last: None,
            warning: String::new(),
            manual: false,
            pulls: Default::default(),
            started: t,
            attempts: 0,
            blocked: 0,
            interval: 12,
            quiet: 60,
            state: State::All,
            host: Host::Any,
            query: String::new(),
            branch: String::new(),
        }
    }
}
impl Board {
    pub fn reset(&mut self) {
        let limit = self.limit;
        let interval = self.interval;
        let quiet = self.quiet;
        let blocked = self.blocked;
        *self = Self {
            limit,
            interval,
            quiet,
            blocked,
            ..Default::default()
        };
    }
    pub fn cache(&self) -> String {
        if self.data["partial"] == true {
            return String::new();
        }
        list(&self.data, "runs")
            .iter()
            .filter(|r| r["status"] == "completed" && !list(r, "jobs").is_empty())
            .map(|r| field(r, "key"))
            .filter(|k| !k.is_empty())
            .map(str::to_owned)
            .chain(
                self.pulls
                    .iter()
                    .filter(|(_, v)| v.0.elapsed() < Duration::from_secs(300))
                    .map(|(id, _)| format!("pr-{id}")),
            )
            .collect::<Vec<_>>()
            .join(",")
    }
    pub fn begin(&mut self) {
        self.manual = false;
        self.started = Instant::now()
    }
    pub fn waiting(&self) -> u64 {
        self.blocked.saturating_sub(now())
    }
    pub fn schedule(&self) -> String {
        if self.last.is_none() && self.warning.is_empty() {
            return "Waiting for repository data".into();
        }
        if self.waiting() > 0 {
            return "Automatic refresh paused by GitHub".into();
        }
        format!("Auto-refresh every {} seconds", self.pace())
    }
    pub fn ready(&self) -> bool {
        #[cfg(feature = "acceptance")]
        if std::env::var_os("MANAGER_CI_FIXTURE").is_some() {
            return false;
        }
        self.waiting() == 0 && (self.manual || Instant::now() >= self.due)
    }
    fn pace(&self) -> u64 {
        if live(&self.data)
            || list(&self.data, "runners")
                .iter()
                .any(|r| r["busy"] == true)
        {
            self.interval
        } else {
            self.quiet
        }
    }
    pub fn accept(&mut self, answer: Result<String, String>) -> String {
        let mut board: Value = answer
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let ts = now();
        if let Some(rows) = board["runs"].as_array_mut() {
            for row in rows {
                let sha = row["sha"].take();
                redact(row);
                row["sha"] = sha;
            }
        }
        redact(&mut board["runners"]);
        redact(&mut board["local"]);
        let reset = board["reset"].as_u64().unwrap_or_default().min(ts + 86400);
        if board["remaining"] == 0 || board["retry"].as_u64().is_some_and(|n| n > 0) {
            self.blocked = if board["remaining"] == 0 {
                reset.max(ts + 60)
            } else {
                ts + board["retry"].as_u64().unwrap_or(60).min(86400)
            };
        }
        let mut valid = board["runs"].is_array() && board.get("error").is_none();
        let mut seen = std::collections::HashSet::new();
        if let Some(rows) = board["runs"].as_array_mut() {
            for row in rows {
                if row["cached"] == true {
                    if let Some(old) = list(&self.data, "runs")
                        .iter()
                        .find(|r| r["key"] == row["key"] && !field(r, "key").is_empty())
                    {
                        row["jobs"] = old["jobs"].clone()
                    } else {
                        valid = false
                    }
                }
                valid &= row["id"].as_u64().is_some_and(|n| n > 0 && seen.insert(n))
                    && row["jobs"].is_array();
            }
        }
        if !valid {
            self.attempts = (self.attempts + 1).min(6);
            let delay = (15u64 << self.attempts)
                .min(900)
                .max(self.waiting().min(86400));
            self.due = Instant::now() + Duration::from_secs(delay);
            self.warning = if self.waiting() > 0 {
                "API rate limit reached".into()
            } else {
                "Refresh failed • Check connection, gh sign-in and repository access".into()
            };
            if self.last.is_some() {
                self.warning.push_str(" • Showing stale results")
            }
            return self.warning.clone();
        }
        self.pulls
            .retain(|_, v| v.0.elapsed() < Duration::from_secs(300));
        if let Some(rows) = board["runs"].as_array_mut() {
            for run in rows {
                if let Some(pr) = run["pr"].as_u64() {
                    if run["pull"].is_object() {
                        self.pulls.insert(pr, (Instant::now(), run["pull"].clone()));
                    } else if let Some((_, prior)) = self.pulls.get(&pr) {
                        run["pull"] = prior.clone()
                    }
                }
            }
        }
        self.data = board;
        self.last = Some(ts);
        self.warning.clear();
        self.attempts = 0;
        if self.data["remaining"].as_u64().is_some_and(|v| v < 15) {
            self.blocked = reset.max(ts + 60)
        }
        self.due = (self.started + Duration::from_secs(self.pace()))
            .max(Instant::now() + Duration::from_secs(1));
        "Updated".into()
    }
    fn matches(&self, run: &Value, job: Option<&Value>) -> bool {
        let text = |v: &Value| {
            format!(
                "{} {} {} {}",
                title(v),
                field(v, "branch"),
                reference(v),
                field(&v["pull"], "title")
            )
            .to_lowercase()
        };
        let q = self.query.trim().to_lowercase();
        let jobs = list(run, "jobs");
        (text(run).contains(&q)
            || job.map_or_else(
                || jobs.iter().any(|j| text(j).contains(&q)),
                |j| text(j).contains(&q),
            ))
            && (self.branch.is_empty()
                || format!("{} {}", field(run, "branch"), reference(run))
                    .to_lowercase()
                    .contains(&self.branch.to_lowercase()))
            && (self.state == State::All || self.state == job.map_or_else(|| result(run), phase))
            && (self.host == Host::Any
                || job.map_or_else(
                    || jobs.iter().any(|j| host(&self.data, j) == self.host),
                    |j| host(&self.data, j) == self.host,
                ))
    }
}

/// Only projected display fields reach this boundary. Hide recognizable GitHub
/// credential prefixes even if a workflow author embeds them in a name.
fn redact(value: &mut Value) {
    match value {
        Value::String(s)
            if [
                "ghp_",
                "gho_",
                "ghu_",
                "ghs_",
                "ghr_",
                "github_pat_",
                "Bearer ",
                "Authorization:",
            ]
            .iter()
            .any(|key| s.contains(key)) =>
        {
            *s = "[redacted]".into()
        }
        Value::String(s) => {
            let plain = s.trim().trim_matches('"');
            if plain.starts_with(['{', '[']) && serde_json::from_str::<Value>(plain).is_ok() {
                *s = "Metadata hidden".into()
            } else if plain
                .split_whitespace()
                .any(|p| p.len() >= 40 && p.bytes().all(|c| c.is_ascii_hexdigit()))
            {
                *s = "Commit information in details".into()
            } else if plain.len() != s.len() {
                *s = plain.to_string()
            }
        }
        Value::Array(values) => values.iter_mut().for_each(redact),
        Value::Object(map) => map.values_mut().for_each(redact),
        _ => {}
    }
}
