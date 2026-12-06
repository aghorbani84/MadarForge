//! Render the workbench to a PNG for visual verification.
//!
//! This drives the **real** application — the same panels, theme and drawing code
//! users see — then asks egui for a screenshot and writes it out. CI runs it
//! under Xvfb with a software GL driver so the UI's appearance can be reviewed
//! from a build artifact rather than taken on trust.
//!
//! Usage: `cargo run -p madarforge-ui --example screenshot -- out.png`

use eframe::egui;

fn main() -> eframe::Result<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "workbench.png".to_string());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1440.0, 900.0]),
        ..Default::default()
    };

    eframe::run_native(
        "MadarForge screenshot",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(madarforge_ui::theme::visuals());
            Ok(Box::new(CaptureApp {
                inner: madarforge_ui::WorkbenchApp::new(None),
                frames: 0,
                requested: false,
                out,
            }))
        }),
    )
}

struct CaptureApp {
    inner: madarforge_ui::WorkbenchApp,
    frames: u32,
    requested: bool,
    out: String,
}

impl eframe::App for CaptureApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.frames += 1;

        // Drain any screenshot reply first.
        let shot = ctx.input(|i| {
            i.events
                .iter()
                .find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
                .filter(|_| true)
        });
        if let Some(image) = shot {
            let size = [image.size[0], image.size[1]];
            match image::save_buffer(
                &self.out,
                image.as_raw(),
                size[0] as u32,
                size[1] as u32,
                image::ColorType::Rgba8,
            ) {
                Ok(()) => println!("wrote {} ({}x{})", self.out, size[0], size[1]),
                Err(err) => eprintln!("could not write {}: {err}", self.out),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        <madarforge_ui::WorkbenchApp as eframe::App>::update(&mut self.inner, ctx, frame);

        // Let a few frames settle (fonts, layout), then ask for the capture.
        if self.frames == 6 && !self.requested {
            self.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        ctx.request_repaint();
    }
}
