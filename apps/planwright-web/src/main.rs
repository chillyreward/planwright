//! Planwright in the browser. Built with `trunk build` (see Trunk.toml); the same UI as the desktop app.

#[cfg(target_arch = "wasm32")]
mod files {
    use std::cell::RefCell;
    use std::rc::Rc;

    use eframe::wasm_bindgen::JsCast as _;
    use eframe::wasm_bindgen::JsValue;
    use eframe::wasm_bindgen::closure::Closure;
    use pw_ui::{Host, Opened};

    type Inbox = Rc<RefCell<Option<Result<Opened, String>>>>;
    type ImageInbox = Rc<RefCell<Option<Result<(String, Vec<u8>), String>>>>;

    /// Opening uses the browser's file picker; saving and exporting download a file.
    pub struct WebFiles {
        inbox: Inbox,
        images: ImageInbox,
        plans: ImageInbox,
        ctx: eframe::egui::Context,
    }

    impl WebFiles {
        pub fn new(ctx: eframe::egui::Context) -> Self {
            Self {
                inbox: Rc::new(RefCell::new(None)),
                images: Rc::new(RefCell::new(None)),
                plans: Rc::new(RefCell::new(None)),
                ctx,
            }
        }
    }

    fn js_err(e: JsValue) -> String {
        e.as_string().unwrap_or_else(|| format!("{e:?}"))
    }

    /// The browser's file picker for bytes (pictures, PDFs): the file arrives in `inbox`.
    fn pick_bytes(accept: &str, inbox: ImageInbox, ctx: eframe::egui::Context) {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let Some(input) = doc
            .create_element("input")
            .ok()
            .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        input.set_type("file");
        input.set_accept(accept);
        let picker = input.clone();
        let on_change = Closure::once(move |_: web_sys::Event| {
            let Some(file) = picker.files().and_then(|f| f.get(0)) else {
                return;
            };
            let name = file.name();
            wasm_bindgen_futures::spawn_local(async move {
                let read = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await;
                let result = match read {
                    Ok(buf) => Ok((name.clone(), js_sys::Uint8Array::new(&buf).to_vec())),
                    Err(e) => Err(format!("Could not read {name}: {}", js_err(e))),
                };
                *inbox.borrow_mut() = Some(result);
                ctx.request_repaint();
            });
        });
        input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
        on_change.forget();
        input.click();
    }

    impl Host for WebFiles {
        fn has_paths(&self) -> bool {
            false
        }

        fn choose_open(&mut self) {
            let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
                return;
            };
            let Some(input) = doc
                .create_element("input")
                .ok()
                .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
            else {
                return;
            };
            input.set_type("file");
            input.set_accept(".planwright,.json,application/json");
            let picker = input.clone();
            let inbox = self.inbox.clone();
            let ctx = self.ctx.clone();
            let on_change = Closure::once(move |_: web_sys::Event| {
                let Some(file) = picker.files().and_then(|f| f.get(0)) else {
                    return;
                };
                let name = file.name();
                wasm_bindgen_futures::spawn_local(async move {
                    let read = wasm_bindgen_futures::JsFuture::from(file.text()).await;
                    let result = match read {
                        Ok(v) => v
                            .as_string()
                            .map(|text| Opened {
                                name: name.clone(),
                                path: None,
                                text,
                            })
                            .ok_or_else(|| format!("{name} is not a text file")),
                        Err(e) => Err(format!("Could not read {name}: {}", js_err(e))),
                    };
                    *inbox.borrow_mut() = Some(result);
                    ctx.request_repaint();
                });
            });
            input.set_onchange(Some(on_change.as_ref().unchecked_ref()));
            on_change.forget();
            input.click();
        }

        fn choose_save_path(&mut self, _: &str, _: &str, _: &str) -> Option<String> {
            None
        }

        fn deliver(&mut self, name: &str, mime: &str, text: &str) -> Result<(), String> {
            let doc = web_sys::window()
                .and_then(|w| w.document())
                .ok_or("no document")?;
            let parts = js_sys::Array::new();
            parts.push(&JsValue::from_str(text));
            let opts = web_sys::BlobPropertyBag::new();
            opts.set_type(mime);
            let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).map_err(js_err)?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js_err)?;
            let a = doc
                .create_element("a")
                .map_err(js_err)?
                .dyn_into::<web_sys::HtmlAnchorElement>()
                .map_err(|_| "could not create a download link".to_owned())?;
            a.set_href(&url);
            a.set_download(name);
            a.click();
            web_sys::Url::revoke_object_url(&url).map_err(js_err)?;
            Ok(())
        }

        fn poll_opened(&mut self) -> Option<Result<Opened, String>> {
            self.inbox.borrow_mut().take()
        }

        fn choose_image(&mut self) {
            pick_bytes("image/png,image/jpeg", self.images.clone(), self.ctx.clone());
        }

        fn choose_plan(&mut self) {
            pick_bytes(
                "image/png,image/jpeg,application/pdf",
                self.plans.clone(),
                self.ctx.clone(),
            );
        }

        fn poll_plan(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
            self.plans.borrow_mut().take()
        }

        fn deliver_bytes(&mut self, name: &str, mime: &str, bytes: &[u8]) -> Result<(), String> {
            let doc = web_sys::window()
                .and_then(|w| w.document())
                .ok_or("no document")?;
            let parts = js_sys::Array::new();
            parts.push(&js_sys::Uint8Array::from(bytes));
            let opts = web_sys::BlobPropertyBag::new();
            opts.set_type(mime);
            let blob =
                web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(js_err)?;
            let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js_err)?;
            let a = doc
                .create_element("a")
                .map_err(js_err)?
                .dyn_into::<web_sys::HtmlAnchorElement>()
                .map_err(|_| "could not create a download link".to_owned())?;
            a.set_href(&url);
            a.set_download(name);
            a.click();
            web_sys::Url::revoke_object_url(&url).map_err(js_err)?;
            Ok(())
        }

        fn poll_image(&mut self) -> Option<Result<(String, Vec<u8>), String>> {
            self.images.borrow_mut().take()
        }
    }
}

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
        let share = web_sys::window()
            .and_then(|w| w.location().search().ok())
            .and_then(|q| {
                q.trim_start_matches('?')
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("share=").map(str::to_owned))
            })
            .filter(|t| t.len() == 48 && t.chars().all(|c| c.is_ascii_hexdigit()));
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
                Box::new(move |cc| {
                    let files = files::WebFiles::new(cc.egui_ctx.clone());
                    // `?share=<token>`: the client's read-only walkthrough.
                    Ok(Box::new(match share {
                        Some(token) => pw_ui::PlanwrightApp::viewer(cc, Box::new(files), &token),
                        None => pw_ui::PlanwrightApp::new(cc, Box::new(files)),
                    }))
                }),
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
