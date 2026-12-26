//! Planwright desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use pw_ui::{Host, Opened};

/// Real file dialogs and paths.
struct DesktopFiles {
    opened: Option<Result<Opened, String>>,
    image: Option<Result<(String, Vec<u8>), String>>,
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
}

/// A design named on the command line (`planwright kitchen.planwright`), as a file manager passes
/// it when a design is double-clicked.
fn opened_from_args() -> Option<Result<Opened, String>> {
    let path = std::path::PathBuf::from(std::env::args_os().nth(1)?);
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

fn main() -> eframe::Result {
    env_logger::init();
    let opened = opened_from_args();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(pw_ui::PRODUCT_NAME)
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        pw_ui::PRODUCT_NAME,
        options,
        Box::new(|cc| {
            Ok(Box::new(pw_ui::PlanwrightApp::new(
                cc,
                Box::new(DesktopFiles { opened, image: None }),
            )))
        }),
    )
}
