//! Planwright desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod control;

use pw_ui::{ControlRequest, Host, Opened};

/// Real file dialogs and paths, and the control channel when it is switched on.
struct DesktopFiles {
    opened: Option<Result<Opened, String>>,
    image: Option<Result<(String, Vec<u8>), String>>,
    plan: Option<Result<(String, Vec<u8>), String>>,
    control: Option<control::Channel>,
}

fn read_picked(path: &std::path::Path) -> Result<(String, Vec<u8>), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    std::fs::read(path)
        .map(|b| (name, b))
        .map_err(|e| format!("Could not read {}: {e}", path.display()))
}

impl Host for DesktopFiles {
    fn has_paths(&self) -> bool {
        true
    }

    fn choose_open(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Planwright design", &["planwright", "json"])
            .set_title("Open design")
            .pick_file()
        else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.opened = Some(
            std::fs::read_to_string(&path)
                .map(|text| Opened {
                    name,
                    path: Some(path.to_string_lossy().into_owned()),
                    text,
                })
                .map_err(|e| format!("Could not open {}: {e}", path.display())),
        );
    }

    fn choose_save_path(&mut self, suggested: &str, extension: &str, label: &str) -> Option<String> {
        rfd::FileDialog::new()
            .add_filter(label, &[extension])
            .set_file_name(suggested)
            .save_file()
            .map(|p| {
                let p = if p.extension().is_none() {
                    p.with_extension(extension)
                } else {
                    p
                };
                p.to_string_lossy().into_owned()
            })
    }

    fn deliver(&mut self, name: &str, _mime: &str, text: &str) -> Result<(), String> {
        let ext = name.rsplit('.').next().unwrap_or("txt");
        let Some(path) = self.choose_save_path(name, ext, &ext.to_uppercase()) else {
            return Err("Export cancelled".into());
        };
        std::fs::write(&path, text).map_err(|e| format!("Could not write {path}: {e}"))
    }

    fn poll_opened(&mut self) -> Option<Result<Opened, String>> {
        self.opened.take()
    }

    fn choose_image(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Picture", &["png", "jpg", "jpeg"])
            .set_title("Choose a picture of the material")
            .pick_file()
        else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.image = Some(
            std::fs::read(&path)
                .map(|b| (name, b))
                .map_err(|e| format!("Could not read {}: {e}", path.display())),
        );
    }

    fn poll_image(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
        self.image.take()
    }

    fn choose_plan(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Floor plan", &["png", "jpg", "jpeg", "pdf"])
            .set_title("Choose a photo, scan or PDF of a floor plan")
            .pick_file()
        {
            self.plan = Some(read_picked(&path));
        }
    }

    fn poll_plan(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
        self.plan.take()
    }

    fn deliver_bytes(&mut self, name: &str, _mime: &str, bytes: &[u8]) -> Result<(), String> {
        let ext = name.rsplit('.').next().unwrap_or("bin");
        let Some(path) = self.choose_save_path(name, ext, &ext.to_uppercase()) else {
            return Err("Export cancelled".into());
        };
        std::fs::write(&path, bytes).map_err(|e| format!("Could not write {path}: {e}"))
    }

    fn attach(&mut self, ctx: &eframe::egui::Context) {
        if let Some(c) = &self.control {
            c.attach(ctx.clone());
        }
    }

    fn poll_control(&mut self) -> Option<ControlRequest> {
        self.control.as_ref().and_then(control::Channel::poll)
    }
}

/// A design named on the command line (`planwright kitchen.planwright`), as a file manager passes
/// it when a design is double-clicked.
fn opened_from_args() -> Option<Result<Opened, String>> {
    let mut args = std::env::args_os().skip(1);
    let mut first = None;
    while let Some(a) = args.next() {
        if a == "--control" || a == "--share" {
            args.next();
            continue;
        }
        first = Some(a);
        break;
    }
    let path = std::path::PathBuf::from(first?);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Some(
        std::fs::read_to_string(&path)
            .map(|text| Opened {
                name,
                path: Some(path.to_string_lossy().into_owned()),
                text,
            })
            .map_err(|e| format!("Could not open {}: {e}", path.display())),
    )
}

/// The window and taskbar icon.
fn icon() -> Option<eframe::egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icon-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(eframe::egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}

fn main() -> eframe::Result {
    env_logger::init();
    let opened = opened_from_args();
    let share = std::env::args().skip_while(|a| a != "--share").nth(1);
    // `--control 7341` (or PLANWRIGHT_CONTROL=7341): accept commands from the MCP server and
    // scripts on 127.0.0.1 only, with a token.
    let port = std::env::args()
        .skip_while(|a| a != "--control")
        .nth(1)
        .or_else(|| std::env::var("PLANWRIGHT_CONTROL").ok())
        .and_then(|p| p.parse::<u16>().ok());
    let control = match port.map(control::Channel::start) {
        Some(Ok(c)) => {
            eprintln!(
                "Planwright control channel on 127.0.0.1:{} — token {}",
                c.port, c.token
            );
            Some(c)
        }
        Some(Err(e)) => {
            eprintln!("Planwright: no control channel: {e}");
            None
        }
        None => None,
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(pw_ui::PRODUCT_NAME)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(std::sync::Arc::new(icon().unwrap_or_default())),
        ..Default::default()
    };
    eframe::run_native(
        pw_ui::PRODUCT_NAME,
        options,
        Box::new(move |cc| {
            // `--share <token>`: open a shared link's read-only walkthrough, as a client would.
            if let Some(token) = share {
                return Ok(Box::new(pw_ui::PlanwrightApp::viewer(
                    cc,
                    Box::new(DesktopFiles {
                        opened: None,
                        image: None,
                        plan: None,
                        control: None,
                    }),
                    &token,
                )));
            }
            Ok(Box::new(pw_ui::PlanwrightApp::new(
                cc,
                Box::new(DesktopFiles {
                    opened,
                    image: None,
                    plan: None,
                    control,
                }),
            )))
        }),
    )
}
