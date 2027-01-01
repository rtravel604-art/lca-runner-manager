use eframe::egui::*;
use serde_json::Value;
use std::{
    collections::VecDeque,
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use sysinfo::{Networks, System};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};
type Answer = Result<String, String>;
fn execute(action: &str, repo: &str, service: &str, id: u64) -> Answer {
    if matches!(
        action,
        "jobs" | "details" | "cancel" | "rerun-failed-jobs" | "configure"
    ) && !valid_repo(repo)
    {
        return Err("Invalid repository".into());
    }
    let mut process = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
        .creation_flags(0x08000000)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("operations.ps1"),
        ])
        .env("MANAGER_ACTION", action)
        .env("MANAGER_REPO", repo)
        .env("MANAGER_SERVICE", service)
        .env("MANAGER_ID", id.to_string())
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let out = process.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        out.take(2_000_000).read_to_end(&mut bytes).map(|_| bytes)
    });
    let start = Instant::now();
    loop {
        match process.try_wait(){
Ok(Some(status)) if status.success()=>break,
Ok(Some(_))=>return Err("Operation failed. Check permissions, service identity, GitHub CLI authentication and rate limits.".into()),
Err(_)=>return Err("Process status unavailable".into()),
_ if start.elapsed().as_secs()>if action=="configure"{270}else{40}=>{let _=process.kill();let _=process.wait();return Err("Timeout • verify state before retry".into())},
_=>std::thread::sleep(Duration::from_millis(100))
}
    }
    let bytes = reader
        .join()
        .map_err(|_| "Reader failed")?
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).trim().into())
}
fn tray() -> Option<TrayIcon> {
    let menu = Menu::new();
    for (i, title) in [
        "Show dashboard",
        "Start",
        "Stop",
        "Restart",
        "Open Actions",
        "Exit Manager",
    ]
    .iter()
    .enumerate()
    {
        menu.append(&MenuItem::with_id(i.to_string(), *title, true, None))
            .ok()?;
    }
    let mut pixels = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            pixels.extend(
                if (7..12).contains(&x) && (6..26).contains(&y)
                    || (22..26).contains(&y) && (7..25).contains(&x)
                {
                    [255, 255, 255, 255]
                } else {
                    [32, 101, 197, 255]
                },
            )
        }
    }
    TrayIconBuilder::new()
        .with_icon(Icon::from_rgba(pixels, 32, 32).ok()?)
        .with_menu(Box::new(menu))
        .with_tooltip("Runner Manager")
        .build()
        .ok()
}
#[derive(Default)]
struct Metrics {
    cpu: f32,
    used: u64,
    total: u64,
    net: u64,
    disk: u64,
    processes: Vec<String>,
    service: String,
    runner_cpu: f32,
    runner_mem: u64,
}
fn monitor() -> (Receiver<Metrics>, mpsc::SyncSender<String>) {
    let (set, config) = mpsc::sync_channel::<String>(1);
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut sys = System::new();
        let mut service = String::new();
        let mut net = Networks::new_with_refreshed_list();
        loop {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            net.refresh(true);
            if let Ok(name) = config.try_recv() {
                service = name
            }
            let state = crate::windows::service_state(&service, crate::storage::ROOT.as_ref());
            let pid = state.as_ref().ok().map(|s| s.2).unwrap_or(0);
            let mut sample = Metrics {
                service: match state {
                    Ok((4, _, _)) => format!("Running • PID {pid}"),
                    Ok((1, 4, _)) => "Stopped • disabled".into(),
                    Ok((1, _, _)) => "Stopped".into(),
                    Ok((n, _, _)) => format!("Service state {n}"),
                    Err(e) => e.to_string(),
                },
                cpu: sys.global_cpu_usage(),
                used: sys.used_memory(),
                total: sys.total_memory(),
                net: net.values().map(|n| n.received() + n.transmitted()).sum(),
                ..Default::default()
            };
            let mut members = std::collections::HashSet::new();
            if pid != 0
                && let Some(process) = sys.process(sysinfo::Pid::from_u32(pid))
                && process.exe().is_some_and(|e| {
                    e.to_string_lossy()
                        .eq_ignore_ascii_case(r"C:\actions-runner\bin\RunnerService.exe")
                })
            {
                members.insert(sysinfo::Pid::from_u32(pid));
                loop {
                    let old = members.len();
                    for (child, p) in sys.processes() {
                        if let Some(parent) = p.parent()
                            && members.contains(&parent)
                            && sys
                                .process(parent)
                                .is_some_and(|ancestor| ancestor.start_time() <= p.start_time())
                        {
                            members.insert(*child);
                        }
                    }
                    if members.len() == old {
                        break;
                    }
                }
            }
            for (pid, p) in sys.processes() {
                let io = p.disk_usage();
                sample.disk += io.read_bytes + io.written_bytes;
                if members.contains(pid) {
                    sample.runner_cpu += p.cpu_usage() / sys.cpus().len().max(1) as f32;
                    sample.runner_mem += p.memory();
                    sample.processes.push(format!(
                        "{}  PID {}   {:.1}% CPU   {}   {}s",
                        p.name().to_string_lossy(),
                        pid,
                        p.cpu_usage() / sys.cpus().len().max(1) as f32,
                        crate::size(p.memory()),
                        p.run_time()
                    ));
                }
            }
            if tx.send(sample).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(2))
        }
    });
    (rx, set)
}
struct Task {
    action: String,
    target: String,
    rx: Receiver<Answer>,
}
pub struct Console {
    pub repo: String,
    task: Option<Task>,
    confirm: Option<(String, String, String, u64)>,
    pub status: String,
    diagnostics: String,
    jobs: Value,
    details: String,
    filter: String,
    metrics: Receiver<Metrics>,
    config: mpsc::SyncSender<String>,
    pub local: String,
    samples: VecDeque<Metrics>,
    tray: Option<TrayIcon>,
    pub hidden: bool,
    events: VecDeque<String>,
    last: Instant,
    pub online: String,
    pub notify: bool,
}
impl Console {
    pub fn new() -> Self {
        let (metrics, config) = monitor();
        Self {
            repo: String::new(),
            task: None,
            confirm: None,
            status: String::new(),
            diagnostics: String::new(),
            jobs: Value::Null,
            details: String::new(),
            filter: String::new(),
            metrics,
            config,
            local: "Checking local service".into(),
            samples: VecDeque::new(),
            tray: tray(),
            hidden: false,
            events: VecDeque::new(),
            last: Instant::now(),
            online: "Unknown".into(),
            notify: true,
        }
    }
    fn request(&mut self, a: &str, svc: &str, id: u64) {
        if self.task.is_some() {
            return;
        }
        if !matches!(a, "inspect" | "jobs" | "details") {
            self.confirm = Some((a.into(), self.repo.clone(), svc.into(), id));
            return;
        }
        self.start(a.into(), svc.into(), id)
    }
    fn start(&mut self, action: String, service: String, id: u64) {
        let (tx, rx) = mpsc::channel();
        let target = self.repo.clone();
        self.task = Some(Task {
            action: action.clone(),
            target: target.clone(),
            rx,
        });
        self.status = format!("{action} in progress");
        std::thread::spawn(move || {
            let _ = tx.send(execute(&action, &target, &service, id));
        });
    }
    pub fn tick(&mut self, ctx: &Context, service: &str, page: &mut usize, busy: bool) {
        let _ = self.config.try_send(service.to_owned());
        if let Ok(m) = self.metrics.try_recv() {
            self.local = m.service.clone();
            self.samples.push_back(m);
            if self.samples.len() > 90 {
                self.samples.pop_front();
            }
        }
        if let Some(task) = &self.task
            && let Ok(result) = task.rx.try_recv()
        {
            let previous = self.online.clone();
            let last_result = self.jobs["runs"].get(0).cloned();
            self.status = match result {
                Ok(data) if task.action == "jobs" && task.target == self.repo => {
                    self.jobs = serde_json::from_str(&data).unwrap_or_default();
                    self.online = self.jobs["runners"]
                        .as_array()
                        .map(|r| {
                            format!(
                                "{} runners • {} online • {} busy",
                                r.len(),
                                r.iter().filter(|x| x["status"] == "online").count(),
                                r.iter().filter(|x| x["busy"] == true).count()
                            )
                        })
                        .unwrap_or("Unknown".into());
                    format!("GitHub • {} requests remaining", self.jobs["remaining"])
                }
                Ok(data) if task.action == "inspect" => {
                    self.diagnostics = data;
                    "Diagnostics refreshed".into()
                }
                Ok(data) if task.action == "details" => {
                    self.details = data;
                    "Steps loaded".into()
                }
                Ok(data) => data,
                Err(e) => {
                    if task.action == "jobs" {
                        self.online = "Unavailable • results stale".into()
                    }
                    if task.action == "inspect" {
                        self.diagnostics.clear()
                    }
                    e
                }
            };
            self.events.push_front(format!(
                "{:?}  {}  {}",
                std::time::SystemTime::now(),
                task.action,
                self.status
            ));
            self.events.truncate(150);
            self.task = None;
            if let Some(t) = &self.tray {
                let _ = t.set_tooltip(Some(format!("Runner Manager • {}", self.online)));
            }
            if self.notify
                && (previous != self.online
                    || self.status.starts_with("Operation failed")
                    || (last_result != self.jobs["runs"].get(0).cloned()
                        && self.jobs["runs"][0]["status"] == "completed"))
            {
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                    UserAttentionType::Informational,
                ))
            }
        }
        if !busy
            && self.confirm.is_none()
            && !self.repo.is_empty()
            && self.task.is_none()
            && self.last.elapsed() > Duration::from_secs(90)
        {
            self.request("jobs", service, 0);
            self.last = Instant::now()
        }
        if let Ok(event) = MenuEvent::receiver().try_recv() {
            let key = event.id.0.as_str();
            if key == "5" {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            self.hidden = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            *page = 0;
            match key {
                "1" | "2" | "3" if !busy => self.request(
                    match key {
                        "1" => "start",
                        "2" => "stop",
                        _ => "restart",
                    },
                    service,
                    0,
                ),
                "4" => *page = 1,
                _ => {}
            }
        }
    }
    pub fn controls(&mut self, ui: &mut Ui, svc: &str, locked: bool) {
        ui.label(&self.status);
        if let Some((action, repo, s, id)) = self.confirm.clone() {
            ui.colored_label(Color32::ORANGE,format!("Confirm {action} • {repo} • {s} • run {id}. Service changes can interrupt active jobs."));
            ui.horizontal(|ui| {
                if ui.button("Go back").clicked() {
                    self.confirm = None
                }
                if ui
                    .add_enabled(
                        !locked && repo == self.repo && s == svc,
                        Button::new("Confirm action"),
                    )
                    .clicked()
                {
                    self.confirm = None;
                    self.start(action, s, id)
                }
            });
        }
    }
    pub fn page(&mut self, ui: &mut Ui, page: usize, svc: &str) {
        ui.add_enabled_ui(self.task.is_none()&&self.confirm.is_none(),|ui|{
if matches!(page,0|1|4|6){
ui.horizontal_wrapped(|ui|{
ui.label("GitHub.com");
if ui.add(TextEdit::singleline(&mut self.repo).hint_text("owner/repository")).changed(){self.jobs=Value::Null;self.last=Instant::now();self.online="Unknown".into();self.details.clear()}
if ui.button("Refresh jobs and runners").clicked(){self.request("jobs",svc,0)}
if ui.button("Diagnostics").clicked(){self.request("inspect",svc,0)}
});
}
if matches!(page,0|4|6){
ui.heading("Windows service");
ui.label(if svc.is_empty(){"Enter the service name in Settings."}else{svc});
ui.horizontal_wrapped(|ui|{for a in ["start","stop","restart","disable","enable"]{if ui.button(a).clicked(){self.request(a,svc,0)}}});
ui.label("Disable startup and stop after draining jobs. Enable restores Automatic startup.");
ui.label(&self.diagnostics);
if !self.jobs.is_null(){ui.label(format!("Repository private: {}",self.jobs["private"]));}
}
match page{
0|1=>{
if page==0&&let Some(m)=self.samples.back(){ui.heading(format!("CPU {:.1}%    •    RAM {} / {}",m.cpu,crate::size(m.used),crate::size(m.total)));}
if page==1{ui.label("Filter by branch, event, status or conclusion");ui.text_edit_singleline(&mut self.filter);ui.label(&self.details);}
let repo=self.repo.clone();
if self.jobs.is_null(){ui.weak("Enter a repository and refresh to load recent runs. Sign in with gh auth login first.");}
if let Some(runners)=self.jobs["runners"].as_array(){for r in runners{ui.label(format!("{}   {}   busy: {}",r["name"],r["status"],r["busy"]));}}
let mut action=None;
if let Some(runs)=self.jobs["runs"].as_array(){for run in runs.iter().filter(|v|v.to_string().to_lowercase().contains(&self.filter.to_lowercase())).take(if page==0{3}else{25}){
let Some(id)=run["id"].as_u64() else{continue};
ui.group(|ui|{
ui.strong(format!("#{id}   {}   {}   {}",run["name"],run["status"],run["conclusion"]));
ui.label(format!("{} • {} • {} • {}",run["head_branch"],run["event"],run["created_at"],run["head_sha"]));
ui.horizontal_wrapped(|ui|{
ui.hyperlink_to("Workflow logs",format!("https://github.com/{repo}/actions/runs/{id}"));
if ui.button("Job steps").clicked(){action=Some(("details",id))}
if run["status"]=="in_progress"||run["status"]=="queued"{if ui.button("Cancel run").clicked(){action=Some(("cancel",id))}}
else if run["conclusion"]=="failure"&&ui.button("Rerun failed jobs").clicked(){action=Some(("rerun-failed-jobs",id))}
});});
}}
if let Some((a,id))=action{self.request(a,svc,id)}
},
2=>{
if let Some(m)=self.samples.back(){
ui.heading(format!("System CPU  {:.1}%    •    Memory  {} / {}",m.cpu,crate::size(m.used),crate::size(m.total)));
ui.label(format!("Network {} • Process I/O {} per sample • Uptime {}s",crate::size(m.net),crate::size(m.disk),System::uptime()));
for (label,metric) in ["CPU","Memory","Process I/O","Network"].iter().zip(0..){
ui.label(*label);
let values:Vec<f32>=self.samples.iter().map(|s|match metric{0=>s.cpu,1=>100.*s.used as f32/s.total.max(1) as f32,2=>s.disk as f32,_=>s.net as f32}).collect();
let peak=if metric<2{100.}else{values.iter().copied().fold(1.,f32::max)};
let (rect,_)=ui.allocate_exact_size(vec2(ui.available_width().clamp(320.,850.),72.),Sense::hover());
ui.painter().rect_filled(rect,4.,ui.visuals().faint_bg_color);
for (i,v) in values.iter().enumerate(){let x=rect.right()-rect.width()*(values.len()-1-i) as f32/90.;ui.painter().vline(x,rect.bottom()-rect.height()*v/peak..=rect.bottom(),Stroke::new(rect.width()/100.,Color32::from_rgb(55,143,213)));}
}
ui.heading("Service process tree");
if m.processes.is_empty(){ui.label("No verified service process");}else{ui.label(format!("{:.1}% CPU • {}",m.runner_cpu,crate::size(m.runner_mem)));}for line in &m.processes{ui.label(line);}
}else{ui.spinner();}
},
4=>{ui.heading("Installation");ui.label("Use a trusted private repository only. Run diagnostics first. Download verifies the official Windows x64 archive. Fresh setup requires an elevated session and GitHub CLI repository administration rights. Registration starts the service immediately.");
if ui.button("Register computer as a service on this private repository").clicked(){self.request("configure",svc,0)}
ui.monospace("Name: Windows computer name    Label: lca-ci    Service: NETWORK SERVICE");
ui.label("Wizard requests an ephemeral registration token through GitHub CLI. Save the resulting service name in Settings and run diagnostics. Never use public or fork jobs.");
if valid_repo(&self.repo){ui.hyperlink_to("Review runner access",format!("https://github.com/{}/settings/actions/runners",self.repo));}
ui.label("Manager uses GitHub CLI authentication. Network Service is shared and does not isolate untrusted workloads.");
},
5=>{if self.events.is_empty(){ui.weak("No manager events in this session.");}for event in &self.events{ui.label(event);}},
6=>{ui.checkbox(&mut self.notify,"Notify on connectivity changes, completed runs and errors");if self.tray.is_some()&&ui.button("Hide to notification area").clicked(){self.hidden=true;ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false))}},
_=>{}
}
});
    }
}
impl Console {
    pub fn task_idle(&self) -> bool {
        self.task.is_none() && self.confirm.is_none()
    }
}

fn valid_repo(repo: &str) -> bool {
    repo.split_once('/').is_some_and(|(owner, name)| {
        !owner.is_empty()
            && !name.is_empty()
            && !repo.contains("..")
            && owner
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_api_injection() {
        for bad in [
            "",
            "a/../foo",
            "a/b?query",
            "a/b;whoami",
            "org/repo/branches",
            "-foo",
            "a/b\n",
        ] {
            assert!(!valid_repo(bad))
        }
        assert!(valid_repo("org/team.service"));
    }
    #[test]
    fn offline_failure() {
        assert!(execute("jobs", "../", "", 0).is_err());
    }
    #[test]
    fn inspect_local_prerequisites() {
        assert!(execute("inspect", "", "", 0).unwrap().contains("git"));
    }
}
