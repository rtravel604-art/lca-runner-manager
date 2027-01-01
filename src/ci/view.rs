use super::*;

fn ink(ui: &Ui, day: [u8; 3], night: [u8; 3]) -> Color32 {
    let [r, g, b] = if ui.visuals().dark_mode { night } else { day };
    Color32::from_rgb(r, g, b)
}
fn subtle(ui: &Ui) -> Color32 {
    ink(ui, [79, 95, 117], [172, 187, 208])
}
fn muted(ui: &mut Ui, s: impl Into<String>) {
    ui.label(RichText::new(s).size(12.).color(subtle(ui)));
}
fn panel(ui: &Ui) -> Frame {
    Frame::new()
        .fill(ink(ui, [253, 254, 255], [35, 39, 47]))
        .stroke(Stroke::new(1_f32, ink(ui, [214, 222, 232], [63, 70, 82])))
        .corner_radius(8)
        .inner_margin(12)
}
fn line(ui: &mut Ui, space: f32) {
    ui.add_space(space);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
    ui.painter().hline(
        r.x_range(),
        r.center().y,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.add_space(space);
}
fn short(ui: &mut Ui, width: f32, s: &str, strong: bool) {
    let text = RichText::new(s);
    ui.allocate_ui_with_layout(
        vec2(width.max(8.), 21.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width.max(8.));
            ui.add(Label::new(if strong { text.strong() } else { text }).truncate())
                .on_hover_text(s);
        },
    );
}
fn heading(ui: &mut Ui, label: &str, count: Option<usize>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(18.).strong());
        if let Some(n) = count {
            muted(ui, n.to_string());
        }
    });
}
impl State {
    fn color(self, ui: &Ui) -> Color32 {
        match self {
            Self::Running => ink(ui, [20, 94, 191], [103, 184, 255]),
            Self::Successful => ink(ui, [19, 120, 80], [76, 211, 151]),
            Self::Queued => ink(ui, [157, 91, 5], [253, 190, 68]),
            Self::Failed => ink(ui, [188, 44, 52], [255, 126, 131]),
            _ => subtle(ui),
        }
    }
    fn badge(self, ui: &mut Ui) {
        let color = self.color(ui);
        Frame::new()
            .fill(color.gamma_multiply(0.105))
            .corner_radius(5)
            .inner_margin(Margin::symmetric(7, 3))
            .show(ui, |ui| {
                ui.label(RichText::new(self.label()).size(12.).color(color).strong());
            });
    }
}
fn runner(ui: &mut Ui, r: &Value) {
    let status = runner_state(r);
    let color = match status {
        "Busy" => State::Running,
        "Offline" => State::Failed,
        "Idle" | "Online" => State::Successful,
        _ => State::Unknown,
    }
    .color(ui);
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
        ui.painter().circle_filled(rect.center(), 4., color);
        ui.strong(title(r));
        ui.label(RichText::new(status).color(color).strong());
    });
}
fn link(ui: &mut Ui, repo: &str, r: &Value, j: Option<&Value>) {
    let Some(id) = r["id"].as_u64() else { return };
    let mut url = format!("https://github.com/{repo}/actions/runs/{id}");
    if let Some(jid) = j.and_then(|j| j["id"].as_u64()) {
        url.push_str(&format!("/job/{jid}"));
    }
    ui.hyperlink_to(
        if j.is_some_and(|j| phase(j) == State::Running) {
            "Live workflow logs ↗"
        } else {
            "Workflow logs ↗"
        },
        url,
    )
    .on_hover_text("Open on GitHub with your browser session");
}
fn steps(ui: &mut Ui, j: &Value) {
    let all = list(j, "steps");
    if all.is_empty() {
        muted(ui, "Step information unavailable")
    }
    for step in all {
        ui.horizontal_wrapped(|ui| {
            State::parse(if step["status"] == "completed" {
                field(step, "conclusion")
            } else {
                field(step, "status")
            })
            .badge(ui);
            ui.label(title(step));
        });
    }
}
fn failed(ui: &mut Ui, j: &Value) {
    let failure = list(j, "steps")
        .iter()
        .find(|s| s["conclusion"] == "failure");
    ui.colored_label(
        State::Failed.color(ui),
        format!(
            "{}  /  {}",
            title(j),
            failure.map_or("Failed step unavailable", title)
        ),
    );
    let code = j["exit"]
        .as_i64()
        .map_or("Unavailable".into(), |n| n.to_string());
    ui.label(format!("Exit code: {code}"));
    if j["exit"].is_null() {
        muted(
            ui,
            "Error summary unavailable. Review the original job log on GitHub.",
        )
    } else {
        ui.label(format!("Process exited with code {code}."));
    }
}
struct Context<'a> {
    repo: &'a str,
    board: &'a Value,
    stale: bool,
    snapshot: Option<u64>,
    write: bool,
    action: Option<(&'static str, u64)>,
}
impl Context<'_> {
    fn action(&mut self, ui: &mut Ui, r: &Value) {
        let (verb, label) = match result(r) {
            State::Failed => ("rerun-failed-jobs", "Rerun failed jobs"),
            State::Running | State::Queued => ("cancel", "Cancel run"),
            _ => return,
        };
        if let Some(id) = r["id"].as_u64()
            && ui
                .add_enabled(self.write, Button::new(label))
                .on_disabled_hover_text("Requires a fresh snapshot and Actions write permission")
                .clicked()
        {
            self.action = Some((verb, id))
        }
    }
    fn active(&mut self, ui: &mut Ui, r: &Value, j: &Value, queued: bool) {
        let kind = if queued {
            State::Queued
        } else {
            State::Running
        };
        let job_host = host(self.board, j);
        let mut linked = false;
        panel(ui).inner_margin(10).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if !queued && self.stale {
                    ui.colored_label(State::Queued.color(ui), "Last seen running");
                } else if !queued {
                    running_indicator(ui);
                } else {
                    kind.badge(ui);
                }
                ui.label(RichText::new(title(r)).strong().size(15.));
                ui.weak("/");
                ui.strong(title(j));
                ui.separator();
                ui.label(reference(r));
                if ui.available_width() > 265. {
                    linked = true;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.action(ui, r);
                        link(ui, self.repo, r, Some(j));
                    });
                }
            });
            if !linked {
                ui.horizontal_wrapped(|ui| {
                    link(ui, self.repo, r, Some(j));
                    self.action(ui, r)
                });
            }
            ui.add_space(4.);
            if !queued {
                purpose(ui, r)
            }
            if queued {
                ui.horizontal_wrapped(|ui| {
                    let labels = list(j, "labels")
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !matches!(*s, "null" | ""))
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.label(if labels.is_empty() {
                        "Requested labels unavailable".into()
                    } else {
                        format!("Requested: {labels}")
                    });
                    ui.separator();
                    ui.label(format!(
                        "Waiting: {}",
                        elapsed(j["created"].as_u64(), self.snapshot)
                    ));
                    ui.separator();
                    ui.label(availability(self.board, j));
                });
                let reason = field(j, "reason");
                if !reason.is_empty() {
                    ui.label(format!("GitHub: {}", reason.replace('_', " ")));
                } else {
                    muted(ui, "GitHub has not provided a waiting reason.");
                }
            } else {
                let runner = field(j, "runner");
                ui.horizontal_wrapped(|ui| {
                    ui.strong(execution(j, job_host));
                    ui.separator();
                    ui.label(if runner.is_empty() {
                        "Runner name unavailable"
                    } else {
                        runner
                    });
                    ui.separator();
                    ui.label(format!(
                        "Elapsed: {}",
                        elapsed(j["start"].as_u64(), self.snapshot)
                    ));
                });
                progress(ui, j);
            }
            if !queued {
                CollapsingHeader::new("Job steps")
                    .id_salt(("live", r["id"].as_u64(), j["id"].as_u64()))
                    .show(ui, |ui| steps(ui, j));
            }
        });
    }
    fn detail(&mut self, ui: &mut Ui, run: &Value) {
        purpose(ui, run);
        let jobs = list(run, "jobs");
        if result(run) == State::Failed && !jobs.iter().any(|j| phase(j) == State::Failed) {
            muted(
                ui,
                "Failed job details unavailable. Check the workflow log.",
            )
        }
        for j in jobs {
            ui.horizontal_wrapped(|ui| {
                phase(j).badge(ui);
                ui.strong(title(j));
                ui.label(field(j, "runner"));
                link(ui, self.repo, run, Some(j));
            });
            if phase(j) == State::Failed {
                failed(ui, j)
            }
            CollapsingHeader::new("Steps and diagnostics")
                .id_salt(j["id"].as_u64())
                .show(ui, |ui| steps(ui, j));
        }
        ui.horizontal_wrapped(|ui| {
            link(ui, self.repo, run, None);
            self.action(ui, run);
        });
        let sha = field(run, "sha");
        muted(
            ui,
            format!(
                "Run #{}   •   {}   •   Commit {}",
                run["id"].as_u64().unwrap_or_default(),
                trigger(field(run, "event")),
                if sha.is_empty() { "unavailable" } else { sha }
            ),
        );
    }
    fn row(&mut self, ui: &mut Ui, r: &Value) {
        let w = ui.available_width();
        let wide = w >= 835.;
        let id = ui.make_persistent_id(("execution", self.repo, r["id"].as_u64()));
        let mut open =
            collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        let time = utc(complete(r));
        let duration = elapsed(r["start"].as_u64(), complete(r));
        let class = location(self.board, r).label();
        let outcome = result(r);
        let branch = reference(r);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            ui.allocate_ui_with_layout(
                vec2(97., 23.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(97.);
                    outcome.badge(ui)
                },
            );
            if wide {
                let room = w - 573.;
                short(ui, room * 0.57, title(r), true);
                short(ui, room * 0.43, &branch, false);
                short(ui, 113., class, false);
                short(ui, 92., &duration, false);
                short(ui, 161., &time, false);
            } else {
                ui.vertical(|ui| {
                    ui.set_width((w - 185.).max(120.));
                    short(
                        ui,
                        ui.available_width(),
                        &format!("{}   /   {branch}", title(r)),
                        true,
                    );
                    muted(ui, format!("{class}    •    {duration}    •    {time}"));
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(if open.is_open() { "Less" } else { "Details" })
                    .on_hover_text("Show jobs and technical details")
                    .clicked()
                {
                    open.toggle(ui)
                }
            });
        });
        open.show_body_unindented(ui, |ui| {
            ui.push_id(id, |ui| self.detail(ui, r));
        });
    }
}
impl Board {
    pub fn overview(&self, ui: &mut Ui, repo: &str) {
        if self.last.is_none() {
            ui.weak("Enter a repository to load recent runs.");
            return;
        }
        ui.label(&self.warning);
        for r in list(&self.data, "runners") {
            runner(ui, r);
        }
        for run in list(&self.data, "runs").iter().take(3) {
            ui.horizontal_wrapped(|ui| {
                result(run).badge(ui);
                ui.strong(title(run));
                ui.label(reference(run));
                link(ui, repo, run, None);
            });
        }
    }
    fn summary(&self, ui: &mut Ui) {
        let n = counts(&self.data);
        let end = list(&self.data, "runs")
            .iter()
            .filter(|r| r["status"] == "completed")
            .count();
        let note = if self.last.is_none() {
            "Awaiting GitHub data".into()
        } else {
            format!(
                "Running and queued now    •    Outcomes from the latest {end} completed workflow runs"
            )
        };
        muted(ui, note);
        ui.add_space(3.);
        ui.columns(5, |cols| {
            for ((col, kind), number) in cols
                .iter_mut()
                .zip([
                    State::Running,
                    State::Queued,
                    State::Successful,
                    State::Failed,
                    State::Cancelled,
                ])
                .zip(n)
            {
                let c = kind.color(col);
                panel(col).inner_margin(9).show(col, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(7., 7.), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, c);
                        ui.label(RichText::new(kind.label()).size(12.).strong());
                    });
                    let s = if self.last.is_some() {
                        number.to_string()
                    } else {
                        "—".into()
                    };
                    ui.label(RichText::new(s).size(24.).strong().color(c));
                });
            }
        });
    }
    fn header(&self, ui: &mut Ui, service: &str) {
        let board = &self.data;
        let runners = list(board, "runners");
        let local = field(board, "local");
        let selected = runners
            .iter()
            .find(|r| field(r, "name") == local && !local.is_empty());
        panel(ui).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if let Some(r) = selected {
                    runner(ui, r);
                    ui.separator();
                    ui.label("Local runner");
                } else if !local.is_empty() {
                    ui.strong(local);
                    ui.label("Local • connection unknown");
                } else if !runners.is_empty() {
                    ui.strong("Repository runners");
                    for r in runners {
                        runner(ui, r)
                    }
                } else if board["runners"].is_array() {
                    ui.strong("No repository runners registered");
                } else {
                    ui.strong("Runner availability unknown");
                }
                ui.separator();
                ui.label(format!(
                    "Windows service: {}",
                    if service.is_empty() || service.ends_with("required") {
                        "Not configured"
                    } else {
                        service
                    }
                ));
            });
            ui.horizontal_wrapped(|ui| {
                muted(
                    ui,
                    format!("Last successful refresh: {} UTC", utc(self.last)),
                );
                ui.separator();
                muted(
                    ui,
                    format!(
                        "API requests left: {}",
                        board["remaining"]
                            .as_u64()
                            .map_or("Unknown".into(), |n| n.to_string())
                    ),
                );
                let places = list(board, "runs")
                    .iter()
                    .map(|r| location(board, r))
                    .filter(|h| *h != Host::Unknown)
                    .reduce(|a, b| if a == b { a } else { Host::Mixed });
                if let Some(p) = places {
                    ui.separator();
                    muted(ui, format!("Execution: {}", p.label()))
                }
            });
            if selected.is_some() && runners.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    for r in runners.iter().filter(|r| field(r, "name") != local) {
                        runner(ui, r)
                    }
                });
            }
        });
    }
    fn filters(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for state in [
                State::All,
                State::Running,
                State::Queued,
                State::Successful,
                State::Failed,
                State::Cancelled,
            ] {
                ui.selectable_value(&mut self.state, state, state.label());
            }
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text("Search workflows or jobs")
                    .desired_width(194.),
            );
            CollapsingHeader::new("More filters")
                .id_salt("advanced")
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for h in [Host::Any, Host::Local, Host::Hosted, Host::Other] {
                            ui.selectable_value(&mut self.host, h, h.label());
                        }
                        ui.add(
                            TextEdit::singleline(&mut self.branch)
                                .hint_text("Branch or PR #")
                                .desired_width(135.),
                        );
                        if ui.button("Clear").clicked() {
                            self.state = State::All;
                            self.host = Host::Any;
                            self.branch.clear();
                            self.query.clear();
                        }
                    });
                });
        });
    }
    pub fn toolbar(&mut self, ui: &mut Ui, repo: &mut String, loading: bool) {
        ui.horizontal_wrapped(|ui| {
            ui.heading(RichText::new("CI Jobs").size(25.));
            ui.separator();
            ui.label("Repository");
            ui.add(
                TextEdit::singleline(repo)
                    .hint_text("owner/repository")
                    .desired_width(230.),
            );
            if ui
                .button("Refresh")
                .on_hover_text("Queue a refresh if another request is running")
                .clicked()
            {
                self.manual = true
            }
            if loading {
                ui.spinner();
            }
            ui.menu_button("Refresh settings", |ui| {
                ui.label("Polling interval");
                ui.add(
                    DragValue::new(&mut self.interval)
                        .range(10..=15)
                        .prefix("Active   ")
                        .suffix(" s"),
                );
                ui.add(
                    DragValue::new(&mut self.quiet)
                        .range(30..=600)
                        .prefix("Idle   ")
                        .suffix(" s"),
                );
                if self.last.is_some() && self.attempts == 0 {
                    self.due = self.started + Duration::from_secs(self.pace())
                }
            });
        });
        if !self.warning.is_empty() {
            ui.colored_label(State::Failed.color(ui), &self.warning);
        }
        if self.waiting() > 0 {
            ui.label(format!(
                "Rate limit protection • refresh resumes in {} s",
                self.waiting()
            ));
        } else if self.manual {
            ui.weak("Refresh requested");
        } else if self.attempts > 0 {
            ui.weak(format!(
                "Retry in {} s",
                self.due.saturating_duration_since(Instant::now()).as_secs()
            ));
        }
        if self.data["partial"] == true {
            ui.label("Large response truncated • totals cover loaded jobs only.");
        }
    }
    pub fn render(
        &mut self,
        ui: &mut Ui,
        repo: &str,
        service: &str,
        enabled: bool,
    ) -> Option<(&'static str, u64)> {
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        self.header(ui, service);
        if !self.warning.is_empty() && self.last.is_some() {
            ui.label("Last known status • elapsed times paused until the next successful refresh.");
        }
        if self.data["runs"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| list(r, "jobs").is_empty()))
        {
            ui.weak("Some job details are unavailable. Counts include reported jobs only.");
        }
        ui.add_space(5.);
        self.summary(ui);
        ui.add_space(4.);
        self.filters(ui);
        if self.last.is_none() {
            ui.label(
                "Enter owner/repository and refresh. Sign in with GitHub CLI using gh auth login.",
            );
            return None;
        }
        let board = &self.data;
        let runs = list(board, "runs");
        let mut ctx = Context {
            repo,
            board,
            stale: !self.warning.is_empty(),
            snapshot: if self.warning.is_empty() {
                Some(now())
            } else {
                self.last
            },
            write: enabled
                && board["write"] == true
                && self.warning.is_empty()
                && self.waiting() == 0,
            action: None,
        };
        let missing = runs
            .iter()
            .any(|r| r["status"] != "completed" && list(r, "jobs").is_empty())
            || board["partial"] == true
            || !self.warning.is_empty();
        let view = &*self;
        let active = |state| {
            runs.iter()
                .flat_map(|r| {
                    list(r, "jobs")
                        .iter()
                        .filter(move |j| phase(j) == state && view.matches(r, Some(j)))
                        .map(move |j| (r, j))
                })
                .collect::<Vec<_>>()
        };
        let running = active(State::Running);
        let queued = active(State::Queued);
        ui.add_space(4.);
        heading(ui, "Currently running", Some(running.len()));
        if running.is_empty() {
            if missing {
                ui.label("Job information pending or incomplete.");
            } else if counts(board)[0] > 0 {
                ui.label("No running jobs match the filters.");
            } else if list(board, "runners")
                .iter()
                .any(|r| runner_state(r) == "Idle" && field(r, "name") == field(board, "local"))
            {
                ui.label("No active jobs — runner is idle.");
            } else {
                ui.weak("No running jobs reported for this repository.");
            }
        }
        for (r, j) in running {
            ui.push_id(j["id"].as_u64(), |ui| ctx.active(ui, r, j, false));
        }
        ui.add_space(4.);
        CollapsingHeader::new(
            RichText::new(format!("Queued jobs   {}", queued.len()))
                .strong()
                .size(16.)
                .color(State::Queued.color(ui)),
        )
        .id_salt("queue")
        .default_open(true)
        .show(ui, |ui| {
            if queued.is_empty() {
                ui.weak(if missing {
                    "Queue information incomplete"
                } else if counts(board)[1] > 0 {
                    "No matching queued jobs"
                } else {
                    "No jobs queued."
                });
            }
            for (r, j) in queued {
                ui.push_id(j["id"].as_u64(), |ui| ctx.active(ui, r, j, true));
            }
        });
        ui.add_space(7.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Recent workflow runs").size(18.).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ComboBox::from_id_salt("history-range")
                    .selected_text(format!("Latest {}", self.limit))
                    .width(100.)
                    .show_ui(ui, |ui| {
                        for count in [5, 10, 25, 50] {
                            if ui
                                .selectable_value(&mut self.limit, count, format!("Latest {count}"))
                                .changed()
                            {
                                self.manual = true;
                            }
                        }
                    });
                muted(ui, "Times in UTC");
            });
        });
        let mut finished: Vec<_> = runs
            .iter()
            .filter(|r| r["status"] == "completed" && self.matches(r, None))
            .collect();
        finished.sort_by_key(|r| std::cmp::Reverse(complete(r).or(r["updated"].as_u64())));
        panel(ui)
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if finished.is_empty() {
                    ui.weak("No completed workflow runs to display.");
                } else {
                    if ui.available_width() >= 835. {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.;
                            let room = ui.available_width() - 573.;
                            for (w, t) in [
                                (97., "Result"),
                                (room * 0.57, "Workflow"),
                                (room * 0.43, "Branch or PR"),
                                (113., "Runner"),
                                (92., "Duration"),
                                (161., "Completed (UTC)"),
                            ] {
                                short(ui, w, t, true)
                            }
                        });
                        line(ui, 2.);
                    }
                    for (idx, r) in finished.iter().take(self.limit).enumerate() {
                        if idx != 0 {
                            line(ui, 1.)
                        }
                        ctx.row(ui, r);
                    }
                }
            });
        ctx.action
    }
}

fn running_indicator(ui: &mut Ui) {
    let c = State::Running.color(ui);
    Frame::new()
        .fill(c.gamma_multiply(0.12))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(15., 15.), Sense::hover());
                let pulse = if ui.is_enabled()
                    && ui.is_rect_visible(rect)
                    && ui.style().animation_time > 0.
                {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                    ui.input(|i| ((i.time * 4.).sin() as f32 + 1.) / 2.)
                } else {
                    0.5
                };
                ui.painter()
                    .circle_filled(rect.center(), 5. + pulse * 2., c.gamma_multiply(0.22));
                ui.painter().circle_filled(rect.center(), 3.5, c);
                ui.label(RichText::new("RUNNING").color(c).strong().size(13.));
            });
        });
}
fn trigger(s: &str) -> &str {
    match s {
        "pull_request" | "pull_request_target" => "Pull request",
        "workflow_dispatch" => "Manually started",
        "push" => "New changes",
        "schedule" => "Scheduled check",
        "workflow_run" => "Follow-up workflow",
        "merge_group" => "Merge queue",
        "release" => "Release",
        _ => "Trigger unavailable",
    }
}
fn execution(job: &Value, host: Host) -> &'static str {
    let windows = list(job, "labels")
        .iter()
        .filter_map(Value::as_str)
        .any(|v| {
            v.eq_ignore_ascii_case("windows") || v.to_ascii_lowercase().starts_with("windows-")
        });
    match host {
        Host::Local => "Local Windows runner",
        Host::Hosted if windows => "GitHub-hosted Windows",
        Host::Other if windows => "Self-hosted Windows",
        _ => host.label(),
    }
}
fn purpose(ui: &mut Ui, run: &Value) {
    let pr = &run["pull"];
    let subject = field(pr, "title");
    let branch = field(run, "branch");
    let summary = field(run, "summary");
    ui.horizontal_wrapped(|ui| {
        if run["pr"].is_u64() {
            ui.strong(if subject.is_empty() {
                "PR title unavailable"
            } else {
                subject
            });
        } else {
            ui.strong(trigger(field(run, "event")));
        }
        ui.separator();
        ui.label(if branch.is_empty() {
            "Branch unavailable".into()
        } else {
            format!("Branch: {branch}")
        });
    });
    if !summary.is_empty() && summary != subject && summary != title(run) {
        ui.label(format!("Workflow: {summary}"));
    } else if subject.is_empty() {
        muted(ui, "Workflow summary unavailable")
    }
    if run["pr"].is_u64() {
        let body = field(pr, "description");
        let lines: Vec<_> = body
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with("<!--"))
            .collect();
        if let Some(line) = lines.first() {
            let text = line.trim_start_matches(['#', ' ', '*', '-']);
            let snippet: String = text.chars().take(140).collect();
            ui.horizontal_wrapped(|ui| {
                muted(ui, "Purpose");
                ui.label(&snippet);
                if lines.len() > 1 || snippet.len() < text.len() || pr["long"] == true {
                    CollapsingHeader::new("PR description")
                        .id_salt(("body", run["id"].as_u64()))
                        .show(ui, |ui| {
                            ui.label(body);
                            if pr["long"] == true {
                                muted(
                                    ui,
                                    "Long description shortened. See the pull request on GitHub.",
                                )
                            }
                        });
                }
            });
        } else {
            muted(ui, "PR description unavailable");
        }
    }
}
fn progress(ui: &mut Ui, j: &Value) {
    let all = list(j, "steps");
    if all.is_empty() {
        ui.label("Current step and progress unavailable");
        return;
    }
    let group = |state: &str| {
        all.iter()
            .filter(|s| field(s, "status") == state)
            .map(title)
            .collect::<Vec<_>>()
    };
    let current = group("in_progress");
    let finished = group("completed");
    let pending = all
        .iter()
        .filter(|v| {
            matches!(
                field(v, "status"),
                "pending" | "queued" | "waiting" | "requested"
            )
        })
        .map(title)
        .collect::<Vec<_>>();
    let line = |ui: &mut Ui, name: &str, parts: &[&str], empty: &str| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(name).color(subtle(ui)).size(12.).strong());
            if parts.is_empty() {
                ui.label(empty);
            } else {
                ui.label(parts.join("  •  "));
            }
        });
    };
    ui.horizontal_wrapped(|ui| {
        ui.strong("Current step");
        ui.colored_label(
            State::Running.color(ui),
            if current.is_empty() {
                "Unavailable".into()
            } else {
                current.join(", ")
            },
        );
        ui.separator();
        ui.label(format!(
            "{} of {} known steps completed",
            finished.len(),
            all.len()
        ));
    });
    line(ui, "Completed", &finished, "No steps completed yet");
    line(ui, "Pending", &pending, "No pending steps reported");
    if current.len() + finished.len() + pending.len() < all.len() {
        muted(ui, "Some steps have no reported status.")
    }
}
