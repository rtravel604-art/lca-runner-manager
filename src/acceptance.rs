use eframe::egui::*;
use std::fs::File;
pub fn capture(ctx: &Context, page: &mut usize, app: &mut crate::console::Console) {
    if std::env::var_os("MANAGER_ACCEPTANCE").is_none() {
        return;
    }
    let mut frame = ctx
        .data(|d| d.get_temp::<usize>(Id::new("acceptance")))
        .unwrap_or(0);
    ctx.request_repaint_after(std::time::Duration::from_millis(150));
    if let Ok(input) = std::env::var("MANAGER_CI_FIXTURE") {
        if frame == 0 {
            app.repo = "demo/desktop-tools".into();
            app.board
                .accept(Ok(crate::ci::fixtures::sample().to_string()));
            if input == "hosted" {
                let j = &mut app.board.data["runs"][0]["jobs"][0];
                j["runner"] = "GitHub Actions 7".into();
                j["pool"] = "GitHub Actions".into();
                j["labels"] = serde_json::json!(["windows-latest"]);
                app.board.data["runners"][0]["busy"] = false.into();
            }
            if input == "incomplete" {
                app.board.data["runs"][0]["pull"] = serde_json::Value::Null;
                app.board.data["runs"][0]["jobs"][0]["steps"] = serde_json::Value::Null;
            }
            if input == "limited" {
                app.board.accept(Ok(serde_json::json!({"error":"unavailable","remaining":0,"reset":app.board.last.unwrap_or_default()+120}).to_string()));
            }
            if input == "idle" {
                app.board.data["runs"].as_array_mut().unwrap().remove(0);
                app.board.data["runners"][0]["busy"] = false.into();
            }
            if input == "offline" {
                app.board.data["runners"][0]["status"] = "offline".into();
                app.board.accept(Err("offline".into()));
            }
        }
        app.local = "Running".into();
        app.online = "Synthetic acceptance fixture".into();
    }
    if frame == 0 {
        ctx.set_theme(ThemePreference::Light)
    }
    if frame == 14 {
        ctx.set_theme(ThemePreference::Dark);
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(900., 600.)));
    }
    if frame >= 28 {
        ctx.send_viewport_cmd(ViewportCommand::Close);
        return;
    }
    *page = (frame / 2) % 7;
    if frame.is_multiple_of(2) {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
        frame += 1;
    } else if let Some(image) = ctx.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    }) {
        let output = File::create(format!("screen-{}-{}.png", frame / 14, page)).unwrap();
        let mut encoder = png::Encoder::new(output, image.width() as u32, image.height() as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let bytes: Vec<_> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
        writer.write_image_data(&bytes).unwrap();
        frame += 1;
    }
    ctx.data_mut(|d| d.insert_temp(Id::new("acceptance"), frame));
}
