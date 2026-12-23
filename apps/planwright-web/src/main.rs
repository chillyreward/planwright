//! Planwright in the browser. Built with `trunk build` (see Trunk.toml); the same UI as the desktop app.

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    let options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("no document");
            return;
        };
        let Some(canvas) = document
            .get_element_by_id("planwright")
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            log::error!("canvas #planwright is missing from index.html");
            return;
        };
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(|cc| Ok(Box::new(pw_ui::PlanwrightApp::new(cc)))),
            )
            .await;
        if let Some(loading) = document.get_element_by_id("loading") {
            match started {
                Ok(()) => loading.remove(),
                Err(e) => {
                    let detail = e.as_string().unwrap_or_else(|| format!("{e:?}"));
                    loading.set_text_content(Some(&format!(
                        "Planwright could not start in this browser. Try an up-to-date Chrome, Edge or Firefox \
                         with hardware acceleration on. ({detail})"
                    )));
                    log::error!("failed to start: {e:?}");
                }
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("planwright-web only runs in a browser: build it with `trunk build` in apps/planwright-web.");
}
