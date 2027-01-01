use eframe::egui::*;
use std::fs::File;
pub fn capture(ctx: &Context, page: &mut usize) {
    if std::env::var_os("MANAGER_ACCEPTANCE").is_none() {
        return;
    }
    let mut frame = ctx
        .data(|d| d.get_temp::<usize>(Id::new("acceptance")))
        .unwrap_or(0);
    ctx.request_repaint_after(std::time::Duration::from_millis(150));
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
