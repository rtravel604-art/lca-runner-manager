#![windows_subsystem = "windows"]
mod storage;
mod windows;
use eframe::egui::*;
use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};
use storage::*;
const NAV: [&str; 7] = [
    "Overview",
    "CI Jobs",
    "Resources",
    "Storage",
    "Security",
    "Logs",
    "Settings",
];
fn size(n: u64) -> String {
    if n < 1048576 {
        format!("{n} B")
    } else if n < 1073741824 {
        format!("{:.1} MiB", n as f64 / 1048576.)
    } else {
        format!("{:.2} GiB", n as f64 / 1073741824.)
    }
}
struct Report {
    scan: Scan,
    status: String,
    rules: Policy,
    history: Vec<String>,
}
struct Manager {
    policy: Policy,
    report: Report,
    pending: Option<Receiver<Report>>,
    preview: Option<Vec<Entry>>,
    next: Instant,
    page: usize,
    collapsed: bool,
    updated: Option<Instant>,
    file: PathBuf,
}
impl Manager {
    fn new() -> Self {
        let file = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("Local profile required"))
            .join("LcaRunnerManager/storage.json");
        let (policy, history) = fs::read(&file)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let mut app = Self {
            policy,
            report: Report {
                scan: Scan::default(),
                status: String::new(),
                rules: Policy::default(),
                history,
            },
            pending: None,
            preview: None,
            next: Instant::now(),
            page: 3,
            collapsed: false,
            updated: None,
            file,
        };
        app.run(None, false);
        app
    }
    fn run(&mut self, plan: Option<Vec<Entry>>, automatic: bool) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.pending = Some(rx);
        let policy = self.policy.clone();
        let mut history = self.report.history.clone();
        let file = self.file.clone();
        self.next =
            Instant::now() + Duration::from_secs(3600 * u64::from(policy.hours.clamp(1, 8760)));
        std::thread::spawn(move || {
            let mut rules = policy.clone();
            if automatic {
                rules.mode = 3;
            }
            let mut scan = scan(&rules);
            let mut status = windows::idle(&policy.service, ROOT.as_ref())
                .map_or_else(|e| e.to_string(), |_| "Stopped • disabled".into());
            if automatic || plan.is_some() {
                let candidates = scan.selected(if automatic {
                    policy.auto
                } else {
                    policy.manual
                });
                let mut lines = if plan.is_some_and(|old| old != candidates) {
                    vec!["Preview changed. Review again.".into()]
                } else {
                    clean(&policy, candidates)
                };
                lines.extend(scan.issues.clone());
                lines.append(&mut history);
                history = lines;
                history.truncate(5000);
                rules = policy.clone();
                scan = storage::scan(&policy);
            }
            if let Err(e) = fs::create_dir_all(file.parent().unwrap())
                .and_then(|_| fs::write(file, serde_json::to_vec(&(policy, &history))?))
            {
                status = format!("Settings save failed: {e}")
            }
            let _ = tx.send(Report {
                scan,
                status,
                rules,
                history,
            });
        });
    }
    fn dashboard(&mut self, ui: &mut Ui) {
        let p = &mut self.policy;
        let s = &self.report.scan;
        let total = s.sizes.iter().sum::<u64>();
        let chosen = s.selected(p.manual);
        let estimate = chosen.iter().map(|f| f.size).sum::<u64>();
        ui.horizontal_wrapped(|ui| {
            for (k, v) in [
                ("Managed", size(total)),
                (
                    "Free on C:",
                    s.free.map(size).unwrap_or_else(|| "Unavailable".into()),
                ),
                ("Recoverable", size(estimate)),
                ("Projected usage", size(total.saturating_sub(estimate))),
            ] {
                Frame::group(ui.style()).inner_margin(12.).show(ui, |ui| {
                    ui.set_min_width(122.);
                    ui.vertical(|ui| {
                        ui.weak(k);
                        ui.heading(v);
                    });
                });
            }
        });
        if let Some(n) = s.free {
            let gb = n / 1_000_000_000;
            if gb < u64::from(p.critical) {
                ui.colored_label(Color32::RED, "Critical disk space");
            } else if gb < u64::from(p.low) {
                ui.colored_label(Color32::ORANGE, "Low disk space");
            }
        }
        if total > u64::from(p.budget) * 1_000_000_000 {
            ui.label("Storage budget exceeded");
        }
        ui.add_space(12.);
        ui.horizontal_wrapped(|ui| {
            for (i, m) in MODES.iter().enumerate() {
                if ui.selectable_label(p.mode == i, *m).clicked() {
                    p.mode = i;
                    if i != 3 {
                        p.manual = preset(i)
                    }
                }
            }
        });
        ui.label(
            "Deep includes Cargo archives. Full Build Reset ignores build age for manual cleanup.",
        );
        ui.separator();
        Grid::new("categories")
            .striped(true)
            .spacing([14., 9.])
            .show(ui, |ui| {
                for title in [
                    "Manual",
                    "Auto",
                    "Category and boundary",
                    "Measured",
                    "Eligible",
                ] {
                    ui.strong(title);
                }
                ui.end_row();
                for i in 0..7 {
                    if i < 5 {
                        if ui.checkbox(&mut p.manual[i], "").changed() {
                            p.mode = 3
                        }
                        if ui.checkbox(&mut p.auto[i], "").changed() {
                            p.enabled = false
                        }
                    } else {
                        ui.label("—");
                        ui.label("—");
                    }
                    ui.vertical(|ui| {
                        ui.strong(LABELS[i]);
                        ui.small(format!(r"{}\{}", ROOT, DIRS[i]));
                    });
                    ui.label(size(s.sizes[i]));
                    ui.label(size(
                        s.files
                            .iter()
                            .filter(|f| f.group == i)
                            .map(|f| f.size)
                            .sum(),
                    ));
                    ui.end_row();
                }
            });
        ui.separator();
        ui.collapsing("Schedule and retention",|ui|{
for (v,name,min) in [(&mut p.hours,"Frequency (hours)",1),(&mut p.temp,"Temporary (days)",0),(&mut p.cache,"Build and Cargo cache (days)",0),(&mut p.logs,"Logs (days)",0),(&mut p.low,"Low free space (GB)",1),(&mut p.critical,"Critical (GB)",1),(&mut p.budget,"Budget (GB)",1)]{
if ui.add(DragValue::new(v).range(min..=8760).prefix(format!("{name}    "))).changed(){p.enabled=false}
}
ui.label("Automatic cleanup runs only while open. Save to apply. Requires exclusive maintenance.");
ui.add_enabled(p.auto.contains(&true)&&p.service.starts_with("actions.runner."),Checkbox::new(&mut p.enabled,"I approve scheduled deletion for checked Auto paths"));
});
        let changed = p.mode != self.report.rules.mode
            || p.cache != self.report.rules.cache
            || p.temp != self.report.rules.temp
            || p.logs != self.report.rules.logs;
        ui.horizontal_wrapped(|ui| {
            if changed {
                ui.label("Reanalyze to update estimates");
            }
            if ui.button("Analyze and save settings").clicked() {
                self.run(None, false)
            }
            if ui
                .add_enabled(
                    !changed && !chosen.is_empty(),
                    Button::new("Preview cleanup"),
                )
                .clicked()
            {
                self.preview = Some(chosen)
            }
            if ui.button("Open runner folder").clicked() {
                open(ROOT)
            }
        });
        for e in s_issues(&self.report) {
            ui.colored_label(Color32::ORANGE, e);
        }
    }
}
fn s_issues(report: &Report) -> impl Iterator<Item = &String> {
    report.scan.issues.iter().take(15)
}
fn open(path: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}
impl eframe::App for Manager {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_secs(1));
        if let Some(rx) = &self.pending
            && let Ok(report) = rx.try_recv()
        {
            self.report = report;
            self.updated = Some(Instant::now());
            self.pending = None
        }
        if self.pending.is_none()
            && self.policy.enabled
            && self.preview.is_none()
            && Instant::now() >= self.next
        {
            self.run(None, true)
        }
        TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                if ui.button("☰").clicked() {
                    self.collapsed = !self.collapsed
                }
                ui.heading("LCA Runner Manager");
                ui.separator();
                ui.label("GitHub • unknown");
                ui.label(&self.report.status);
            });
            ui.add_space(8.);
        });
        SidePanel::left("navigation")
            .default_width(if self.collapsed { 55. } else { 165. })
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(18.);
                for (i, name) in NAV.iter().enumerate() {
                    if ui
                        .selectable_label(
                            self.page == i,
                            RichText::new(if self.collapsed { &name[..2] } else { name }).size(16.),
                        )
                        .clicked()
                    {
                        self.page = i
                    }
                    ui.add_space(12.);
                }
            });
        TopBottomPanel::bottom("footer").show(ctx, |ui| {
            ui.label(format!(
                "v{}    •    Last analysis: {}    •    Automatic cleanup: {}",
                env!("CARGO_PKG_VERSION"),
                self.updated.map_or("pending".into(), |t| format!(
                    "{} seconds ago",
                    t.elapsed().as_secs()
                )),
                self.policy.enabled
            ));
        });
        CentralPanel::default().show(ctx,|ui|{
ui.add_space(12.);ui.heading(RichText::new(NAV[self.page]).size(26.));ui.add_space(10.);
if self.pending.is_some(){ui.spinner();ui.label("Working…");return}
ScrollArea::both().show(ui,|ui|{
if let Some(plan)=&self.preview{
ui.heading(format!("Confirm deletion • {} files • {}",plan.len(),size(plan.iter().map(|f|f.size).sum())));
ui.label("Confirm the service is disabled, all jobs have exited and no interactive runner can start. Permanent deletion.");
let mut confirm=false;
ui.horizontal(|ui|{if ui.button("Cancel").clicked(){self.preview=None}else{confirm=ui.button("Confirm permanent deletion").clicked()}});
if confirm{let files=self.preview.take();self.run(files,false)}else if let Some(files)=&self.preview{for f in files{ui.label(format!("{} • {} • {}",LABELS[f.group],size(f.size),f.path.display()));}}
return
}
match self.page{
3=>self.dashboard(ui),
5=>{ui.heading("Cleanup history");for line in &self.report.history{ui.label(line);}},
6=>{ui.label("Official Windows service name");if ui.text_edit_singleline(&mut self.policy.service).changed(){self.policy.enabled=false}
ui.horizontal(|ui|{for (name,t) in [("System",ThemePreference::System),("Light",ThemePreference::Light),("Dark",ThemePreference::Dark)]{if ui.button(name).clicked(){ctx.set_theme(t)}}});
if ui.button("Apply and refresh").clicked(){self.run(None,false)}},
_=>{ui.label(ROOT);ui.label(&self.report.status);ui.label("Runner integration unavailable");}
}
});
});
    }
}
fn main() -> eframe::Result {
    eframe::run_native(
        "LCA Runner Manager",
        eframe::NativeOptions {
            viewport: ViewportBuilder::default()
                .with_inner_size([1280., 800.])
                .with_min_inner_size([900., 600.]),
            ..Default::default()
        },
        Box::new(|cc| {
            cc.egui_ctx
                .all_styles_mut(|s| s.spacing.button_padding = vec2(10., 7.));
            Ok(Box::new(Manager::new()))
        }),
    )
}
