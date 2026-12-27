//! Designs in the cloud (stage 8): sign in, save versions, open a project or an older version,
//! and share a read-only walkthrough link. The backend is a Supabase project set up with the
//! migrations in `supabase/` (its address and publishable key come from the build, or are typed
//! in under Cloud › Settings; they are not secrets, but are never committed).
//!
//! Every request runs in the background (desktop and browser alike); answers arrive in an inbox
//! the window checks each frame. A design from the cloud is opened with the engine's `file.load`,
//! like any file, so it is checked and repaired the same way.

use std::sync::{Arc, Mutex};

use egui::{Id, RichText, Ui};
use pw_engine::Session;
use serde_json::{Value, json};

use crate::theme::{self, TOKENS};

pub const CONFIG_KEY: &str = "planwright.cloud.config";
pub const SESSION_KEY: &str = "planwright.cloud.session";
pub const PROJECT_KEY: &str = "planwright.cloud.project";

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Config {
    /// `https://<project>.supabase.co`
    pub url: String,
    /// The project's publishable (anon) key.
    pub key: String,
    /// Where the web app is served, for share links (`https://…`).
    pub web: String,
}

impl Config {
    /// From the build (`PLANWRIGHT_SUPABASE_URL`, `PLANWRIGHT_SUPABASE_KEY`, `PLANWRIGHT_WEB_URL`).
    pub fn from_build() -> Self {
        Self {
            url: option_env!("PLANWRIGHT_SUPABASE_URL")
                .unwrap_or_default()
                .to_owned(),
            key: option_env!("PLANWRIGHT_SUPABASE_KEY")
                .unwrap_or_default()
                .to_owned(),
            web: option_env!("PLANWRIGHT_WEB_URL").unwrap_or_default().to_owned(),
        }
    }

    /// The desktop also reads `PLANWRIGHT_SUPABASE_URL`, `PLANWRIGHT_SUPABASE_KEY` and
    /// `PLANWRIGHT_WEB_URL` when it starts (a self-hosted backend, or a local test one).
    pub fn from_build_or_env() -> Self {
        #[allow(unused_mut)]
        let mut c = Self::from_build();
        #[cfg(not(target_arch = "wasm32"))]
        for (var, slot) in [
            ("PLANWRIGHT_SUPABASE_URL", &mut c.url),
            ("PLANWRIGHT_SUPABASE_KEY", &mut c.key),
            ("PLANWRIGHT_WEB_URL", &mut c.web),
        ] {
            if let Ok(v) = std::env::var(var)
                && !v.is_empty()
            {
                *slot = v;
            }
        }
        c
    }

    /// HTTPS, or plain HTTP to this computer only (a local test backend).
    pub fn ready(&self) -> bool {
        let local = self.url.starts_with("http://127.0.0.1") || self.url.starts_with("http://localhost");
        (self.url.starts_with("https://") || local) && !self.key.is_empty()
    }

    pub fn share_url(&self, token: &str) -> String {
        format!("{}/?share={token}", self.web.trim_end_matches('/'))
    }
}

/// A signed-in designer. The refresh token is kept in the app's own storage (a file on the
/// desktop, local storage in the browser) so the next start stays signed in; Sign out forgets it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Auth {
    pub access: String,
    pub refresh: String,
    pub email: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub latest_version: i64,
}

#[derive(Clone, Debug)]
pub struct Version {
    pub version: i64,
    pub note: String,
    pub at: String,
}

#[derive(Clone, Debug)]
pub struct Share {
    pub token: String,
    pub label: String,
    pub version: Option<i64>,
    pub revoked: bool,
}

/// What a request was for, so its answer can be put in the right place.
#[derive(Clone, Debug)]
enum Ask {
    SignIn,
    SignUp,
    Refresh,
    Projects,
    Create { note: String },
    Save { project: Project },
    Versions,
    Open { project: Project, version: i64 },
    Shares,
    MakeShare,
    Revoke,
    Shared,
}

type Inbox = Arc<Mutex<Vec<(Ask, Result<Value, String>)>>>;

#[derive(Default, PartialEq, Clone, Copy)]
enum Window {
    #[default]
    None,
    Settings,
    SignIn,
    Projects,
    Save,
    History,
    Share,
}

/// A design to open, handed to the window (which checks for unsaved changes first).
pub struct Opened {
    pub name: String,
    pub text: String,
}

pub struct Cloud {
    pub config: Config,
    pub auth: Option<Auth>,
    /// The cloud project the open design belongs to, and the version it was opened at or saved as.
    pub project: Option<Project>,
    pub version: Option<i64>,
    inbox: Inbox,
    busy: usize,
    window: Window,
    draft: Config,
    email: String,
    password: String,
    name: String,
    note: String,
    projects: Vec<Project>,
    versions: Vec<Version>,
    shares: Vec<Share>,
    message: Option<(bool, String)>,
    /// A design that arrived and waits to be opened.
    pub opened: Option<Opened>,
    /// The shared design for the read-only viewer: name, version, document text.
    pub shared: Option<Result<(String, i64, String), String>>,
    /// Set when a save finished, so the window can mark the design as saved.
    pub just_saved: bool,
    /// Retried once after refreshing the sign-in.
    retry: Option<(Ask, ehttp::Method, String, Vec<u8>)>,
}

impl Default for Cloud {
    fn default() -> Self {
        Self {
            config: Config::from_build_or_env(),
            auth: None,
            project: None,
            version: None,
            inbox: Arc::new(Mutex::new(Vec::new())),
            busy: 0,
            window: Window::None,
            draft: Config::default(),
            email: String::new(),
            password: String::new(),
            name: String::new(),
            note: String::new(),
            projects: Vec::new(),
            versions: Vec::new(),
            shares: Vec::new(),
            message: None,
            opened: None,
            shared: None,
            just_saved: false,
            retry: None,
        }
    }
}

fn err_text(bytes: &[u8], status: u16) -> String {
    let v: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    for k in ["msg", "message", "error_description", "error"] {
        if let Some(t) = v[k].as_str() {
            return t.to_owned();
        }
    }
    format!("the server said {status}")
}

impl Cloud {
    pub fn restore(&mut self, storage: Option<&dyn eframe::Storage>) {
        let Some(s) = storage else { return };
        if let Some(c) = s
            .get_string(CONFIG_KEY)
            .and_then(|t| serde_json::from_str::<Config>(&t).ok())
            .filter(Config::ready)
        {
            self.config = c;
        }
        self.auth = s
            .get_string(SESSION_KEY)
            .and_then(|t| serde_json::from_str::<Auth>(&t).ok())
            .filter(|a| !a.refresh.is_empty());
        self.project = s
            .get_string(PROJECT_KEY)
            .and_then(|t| serde_json::from_str::<Project>(&t).ok());
    }

    pub fn persist(&self, storage: &mut dyn eframe::Storage) {
        if let Ok(t) = serde_json::to_string(&self.config) {
            storage.set_string(CONFIG_KEY, t);
        }
        let auth = self
            .auth
            .as_ref()
            .and_then(|a| serde_json::to_string(a).ok())
            .unwrap_or_default();
        storage.set_string(SESSION_KEY, auth);
        let project = self
            .project
            .as_ref()
            .and_then(|p| serde_json::to_string(p).ok())
            .unwrap_or_default();
        storage.set_string(PROJECT_KEY, project);
    }

    fn send(
        &mut self,
        ctx: &egui::Context,
        ask: Ask,
        method: ehttp::Method,
        path: &str,
        body: Option<Value>,
    ) {
        let url = format!("{}{path}", self.config.url.trim_end_matches('/'));
        let bytes = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        self.retry = Some((ask.clone(), method.clone(), path.to_owned(), bytes.clone()));
        self.request(ctx, ask, method, url, bytes);
    }

    fn request(&mut self, ctx: &egui::Context, ask: Ask, method: ehttp::Method, url: String, body: Vec<u8>) {
        let mut req = ehttp::Request::new(method, url, &[("Accept", "application/json")]);
        req.body = body;
        req.headers.insert("Content-Type", "application/json");
        req.headers.insert("apikey", &self.config.key);
        let bearer = match (&self.auth, &ask) {
            (Some(a), _) if !a.access.is_empty() => a.access.clone(),
            _ => self.config.key.clone(),
        };
        req.headers.insert("Authorization", format!("Bearer {bearer}"));
        req.headers.insert("Prefer", "return=representation");
        let inbox = self.inbox.clone();
        let ctx = ctx.clone();
        self.busy += 1;
        ehttp::fetch(req, move |r| {
            let v = match r {
                Ok(resp) if resp.ok => {
                    if resp.bytes.is_empty() {
                        Ok(Value::Null)
                    } else {
                        serde_json::from_slice::<Value>(&resp.bytes).map_err(|e| e.to_string())
                    }
                }
                Ok(resp) if resp.status == 401 => Err("401".to_owned()),
                Ok(resp) => Err(err_text(&resp.bytes, resp.status)),
                Err(e) => Err(format!("cannot reach the cloud ({e})")),
            };
            if let Ok(mut g) = inbox.lock() {
                g.push((ask, v));
            }
            ctx.request_repaint();
        });
    }

    /// Fetches a shared design for the read-only viewer (no sign-in).
    pub fn fetch_shared(&mut self, ctx: &egui::Context, token: &str) {
        if !self.config.ready() {
            self.shared = Some(Err("this copy of Planwright is not connected to a cloud".into()));
            return;
        }
        self.send(
            ctx,
            Ask::Shared,
            ehttp::Method::POST,
            "/rest/v1/rpc/shared_design",
            Some(json!({ "p_token": token })),
        );
    }

    fn signed_in(&self) -> bool {
        self.auth.is_some()
    }

    /// Answers that arrived since the last frame.
    pub fn poll(&mut self, ctx: &egui::Context, session: &Session) {
        let answers: Vec<(Ask, Result<Value, String>)> = self
            .inbox
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        for (ask, r) in answers {
            self.busy = self.busy.saturating_sub(1);
            // An expired sign-in: refresh once, then repeat the request.
            if matches!(&r, Err(e) if e == "401") && !matches!(ask, Ask::Refresh | Ask::SignIn) {
                if let Some(a) = &self.auth {
                    let refresh = a.refresh.clone();
                    if let Some(a) = &mut self.auth {
                        a.access.clear();
                    }
                    self.send(
                        ctx,
                        Ask::Refresh,
                        ehttp::Method::POST,
                        "/auth/v1/token?grant_type=refresh_token",
                        Some(json!({ "refresh_token": refresh })),
                    );
                } else {
                    self.message = Some((false, "Sign in first.".into()));
                }
                continue;
            }
            self.answer(ctx, session, ask, r);
        }
        if self.busy > 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn answer(&mut self, ctx: &egui::Context, session: &Session, ask: Ask, r: Result<Value, String>) {
        let r = match r {
            Ok(v) => v,
            Err(e) => {
                let e = if e == "401" {
                    "your sign-in has expired: sign in again".to_owned()
                } else {
                    e
                };
                if matches!(ask, Ask::Refresh) {
                    self.auth = None;
                    self.window = Window::SignIn;
                }
                if matches!(ask, Ask::Shared) {
                    self.shared = Some(Err(e));
                } else {
                    self.message = Some((false, e));
                }
                return;
            }
        };
        match ask {
            Ask::SignIn | Ask::Refresh => {
                let access = r["access_token"].as_str().unwrap_or_default().to_owned();
                let refresh = r["refresh_token"].as_str().unwrap_or_default().to_owned();
                if access.is_empty() {
                    self.message = Some((false, "the sign-in did not work".into()));
                    return;
                }
                let email = r["user"]["email"].as_str().unwrap_or_default().to_owned();
                self.auth = Some(Auth {
                    access,
                    refresh,
                    email: if email.is_empty() {
                        self.auth.as_ref().map(|a| a.email.clone()).unwrap_or_default()
                    } else {
                        email
                    },
                });
                if matches!(ask, Ask::SignIn) {
                    self.password.clear();
                    self.window = Window::None;
                    self.message = Some((true, "Signed in.".into()));
                } else if let Some((a, m, p, b)) = self.retry.take() {
                    // Repeat what failed, now with a fresh sign-in.
                    let url = format!("{}{p}", self.config.url.trim_end_matches('/'));
                    self.request(ctx, a, m, url, b);
                }
            }
            Ask::SignUp => {
                self.password.clear();
                if r["access_token"].as_str().is_some() {
                    self.answer(ctx, session, Ask::SignIn, Ok(r));
                } else {
                    self.message = Some((
                        true,
                        "Account made. Confirm it from the email, then sign in.".into(),
                    ));
                }
            }
            Ask::Projects => {
                self.projects = r
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| serde_json::from_value(p.clone()).ok())
                    .collect();
            }
            Ask::Create { note } => {
                let Some(p) = r
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|p| serde_json::from_value::<Project>(p.clone()).ok())
                else {
                    self.message = Some((false, "the project was not made".into()));
                    return;
                };
                self.save_to(ctx, session, p, note);
            }
            Ask::Save { mut project } => {
                if let Some(v) = r.as_i64() {
                    project.latest_version = v;
                    self.message = Some((true, format!("Saved {} as version {v}.", project.name)));
                    self.version = Some(v);
                    self.project = Some(project);
                    self.window = Window::None;
                    self.note.clear();
                    self.just_saved = true;
                }
            }
            Ask::Versions => {
                self.versions = r
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|v| Version {
                        version: v["version"].as_i64().unwrap_or(0),
                        note: v["note"].as_str().unwrap_or_default().to_owned(),
                        at: v["created_at"]
                            .as_str()
                            .unwrap_or_default()
                            .chars()
                            .take(16)
                            .collect::<String>()
                            .replace('T', " "),
                    })
                    .collect();
            }
            Ask::Open { project, version } => {
                let doc = r
                    .as_array()
                    .and_then(|a| a.first())
                    .map(|v| v["document"].clone());
                match doc {
                    Some(d) if d.is_object() => {
                        self.opened = Some(Opened {
                            name: format!("{} (v{version})", project.name),
                            text: d.to_string(),
                        });
                        self.project = Some(project);
                        self.version = Some(version);
                        self.window = Window::None;
                    }
                    _ => self.message = Some((false, "that version was not found".into())),
                }
            }
            Ask::Shares => {
                self.shares = r
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|s| Share {
                        token: s["token"].as_str().unwrap_or_default().to_owned(),
                        label: s["label"].as_str().unwrap_or_default().to_owned(),
                        version: s["version"].as_i64(),
                        revoked: !s["revoked_at"].is_null(),
                    })
                    .collect();
            }
            Ask::MakeShare | Ask::Revoke => self.list_shares(ctx),
            Ask::Shared => {
                self.shared = Some(if r.is_null() {
                    Err("this link does not work: it may have been withdrawn".into())
                } else {
                    Ok((
                        r["name"].as_str().unwrap_or("Shared design").to_owned(),
                        r["version"].as_i64().unwrap_or(0),
                        r["document"].to_string(),
                    ))
                });
            }
        }
    }

    fn save_to(&mut self, ctx: &egui::Context, session: &Session, project: Project, note: String) {
        let doc = serde_json::to_value(session.document()).unwrap_or(Value::Null);
        self.send(
            ctx,
            Ask::Save {
                project: project.clone(),
            },
            ehttp::Method::POST,
            "/rest/v1/rpc/save_version",
            Some(json!({ "p_project": project.id, "p_document": doc, "p_note": note })),
        );
    }

    fn list_projects(&mut self, ctx: &egui::Context) {
        self.send(
            ctx,
            Ask::Projects,
            ehttp::Method::GET,
            "/rest/v1/projects?select=id,name,latest_version&order=updated_at.desc",
            None,
        );
    }

    fn list_versions(&mut self, ctx: &egui::Context) {
        if let Some(p) = &self.project {
            let path = format!(
                "/rest/v1/project_versions?project_id=eq.{}&select=version,note,created_at&order=version.desc",
                p.id
            );
            self.send(ctx, Ask::Versions, ehttp::Method::GET, &path, None);
        }
    }

    fn open_version(&mut self, ctx: &egui::Context, project: Project, version: i64) {
        let path = format!(
            "/rest/v1/project_versions?project_id=eq.{}&version=eq.{version}&select=document",
            project.id
        );
        self.send(
            ctx,
            Ask::Open { project, version },
            ehttp::Method::GET,
            &path,
            None,
        );
    }

    fn list_shares(&mut self, ctx: &egui::Context) {
        if let Some(p) = &self.project {
            let path = format!(
                "/rest/v1/shares?project_id=eq.{}&select=token,label,version,revoked_at&order=created_at.desc",
                p.id
            );
            self.send(ctx, Ask::Shares, ehttp::Method::GET, &path, None);
        }
    }

    /// "Saved as version 3 of Wanjiku kitchen", for the title bar.
    pub fn caption(&self) -> Option<String> {
        let p = self.project.as_ref()?;
        Some(match self.version {
            Some(v) => format!("{} · v{v} in the cloud", p.name),
            None => format!("{} in the cloud", p.name),
        })
    }

    pub fn menu(&mut self, ui: &mut Ui, session: &Session) {
        let ctx = ui.ctx().clone();
        if !self.config.ready() {
            ui.label(RichText::new("Not connected to a cloud yet.").color(TOKENS.ink_muted));
            if ui.button("Settings…").clicked() {
                self.draft = self.config.clone();
                self.window = Window::Settings;
                ui.close();
            }
            return;
        }
        if !self.signed_in() {
            if ui.button("Sign in…").clicked() {
                self.window = Window::SignIn;
                ui.close();
            }
        } else {
            let save = match &self.project {
                Some(p) => format!("Save to cloud ({})", p.name),
                None => "Save to cloud…".to_owned(),
            };
            if ui
                .button(save)
                .on_hover_text("A new version; older ones stay in the history")
                .clicked()
            {
                if self.name.is_empty() {
                    self.name = self.project.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                }
                self.window = Window::Save;
                ui.close();
            }
            if ui.button("Open from cloud…").clicked() {
                self.list_projects(&ctx);
                self.window = Window::Projects;
                ui.close();
            }
            if ui
                .add_enabled(self.project.is_some(), egui::Button::new("Version history…"))
                .clicked()
            {
                self.list_versions(&ctx);
                self.window = Window::History;
                ui.close();
            }
            if ui
                .add_enabled(
                    self.project.is_some(),
                    egui::Button::new("Share walkthrough link…"),
                )
                .on_hover_text("A read-only link: the client walks through the design on a phone or computer")
                .clicked()
            {
                self.list_shares(&ctx);
                self.window = Window::Share;
                ui.close();
            }
            ui.separator();
            if ui.button("Sign out").clicked() {
                self.auth = None;
                self.project = None;
                self.version = None;
                self.message = Some((true, "Signed out.".into()));
                ui.close();
            }
        }
        if ui.button("Settings…").clicked() {
            self.draft = self.config.clone();
            self.window = Window::Settings;
            ui.close();
        }
        let _ = session;
    }

    pub fn windows(&mut self, ctx: &egui::Context, session: &Session) {
        self.poll(ctx, session);
        let mut open = self.window != Window::None;
        let title = match self.window {
            Window::None => return,
            Window::Settings => "Cloud settings",
            Window::SignIn => "Sign in",
            Window::Projects => "Open from cloud",
            Window::Save => "Save to cloud",
            Window::History => "Version history",
            Window::Share => "Share a walkthrough",
        };
        let which = self.window;
        egui::Window::new(title)
            .id(Id::unique("cloud-window"))
            .collapsible(false)
            .resizable(false)
            .min_width(420.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_min_width(420.0);
                match which {
                    Window::Settings => self.settings_ui(ui),
                    Window::SignIn => self.sign_in_ui(ui),
                    Window::Projects => self.projects_ui(ui, ctx),
                    Window::Save => self.save_ui(ui, ctx, session),
                    Window::History => self.history_ui(ui, ctx),
                    Window::Share => self.share_ui(ui, ctx),
                    Window::None => {}
                }
                if self.busy > 0 {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Working…").color(TOKENS.ink_muted));
                    });
                }
                if let Some((ok, m)) = &self.message {
                    let colour = if *ok { TOKENS.ink } else { TOKENS.danger };
                    let text = if *ok { m.clone() } else { format!("⚠ {m}") };
                    ui.label(RichText::new(text).color(colour));
                }
            });
        if !open {
            self.window = Window::None;
            self.message = None;
        }
    }

    /// The last result, for the status bar, once its window is closed.
    pub fn take_message(&mut self) -> Option<(bool, String)> {
        if self.window == Window::None {
            self.message.take()
        } else {
            None
        }
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        ui.label("Your Supabase project's address and publishable key (Project settings › API), and where the web app is served, for share links. Set up the project with the SQL in the repository's supabase folder.");
        for (label, value, hint) in [
            ("Project address", &mut self.draft.url, "https://….supabase.co"),
            ("Publishable key", &mut self.draft.key, ""),
            ("Web app address", &mut self.draft.web, "https://…"),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized([110.0, 20.0], egui::Label::new(label));
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(280.0),
                );
            });
        }
        if ui.button("Use these").clicked() {
            if self.draft.ready() {
                self.config = self.draft.clone();
                self.message = Some((true, "Saved. Sign in from the Cloud menu.".into()));
            } else {
                self.message = Some((
                    false,
                    "the address starts with https:// and the key is needed".into(),
                ));
            }
        }
    }

    fn sign_in_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.add_sized([80.0, 20.0], egui::Label::new("Email"));
            ui.add(egui::TextEdit::singleline(&mut self.email).desired_width(260.0));
        });
        ui.horizontal(|ui| {
            ui.add_sized([80.0, 20.0], egui::Label::new("Password"));
            ui.add(
                egui::TextEdit::singleline(&mut self.password)
                    .password(true)
                    .desired_width(260.0),
            );
        });
        let ready = self.email.contains('@') && self.password.chars().count() >= 8;
        ui.horizontal(|ui| {
            let body = json!({ "email": self.email.trim(), "password": self.password });
            if ui.add_enabled(ready, egui::Button::new("Sign in")).clicked() {
                self.send(
                    &ctx,
                    Ask::SignIn,
                    ehttp::Method::POST,
                    "/auth/v1/token?grant_type=password",
                    Some(body.clone()),
                );
            }
            if ui
                .add_enabled(ready, egui::Button::new("Make an account"))
                .clicked()
            {
                self.send(
                    &ctx,
                    Ask::SignUp,
                    ehttp::Method::POST,
                    "/auth/v1/signup",
                    Some(body),
                );
            }
        });
        ui.label(RichText::new("Passwords are at least 8 characters.").color(TOKENS.ink_muted));
    }

    fn projects_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if self.projects.is_empty() && self.busy == 0 {
            ui.label(RichText::new("No projects yet: save one first.").color(TOKENS.ink_muted));
        }
        let mut open = None;
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for p in &self.projects {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&p.name).family(theme::strong()));
                    ui.label(RichText::new(format!("v{}", p.latest_version)).color(TOKENS.ink_muted));
                    if p.latest_version > 0 && ui.button("Open").clicked() {
                        open = Some(p.clone());
                    }
                });
            }
        });
        if let Some(p) = open {
            let v = p.latest_version;
            self.open_version(ctx, p, v);
        }
    }

    fn save_ui(&mut self, ui: &mut Ui, ctx: &egui::Context, session: &Session) {
        let new = self.project.is_none();
        if new {
            ui.horizontal(|ui| {
                ui.label("Project name");
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .desired_width(240.0)
                        .hint_text("Client and room"),
                );
            });
        }
        ui.horizontal(|ui| {
            ui.label("Note");
            ui.add(
                egui::TextEdit::singleline(&mut self.note)
                    .desired_width(240.0)
                    .hint_text("What changed (optional)"),
            );
        });
        ui.horizontal(|ui| {
            if new {
                let ok = !self.name.trim().is_empty() && self.name.chars().count() <= 120;
                if ui.add_enabled(ok, egui::Button::new("Save")).clicked() {
                    let note = self.note.clone();
                    self.send(
                        ctx,
                        Ask::Create { note },
                        ehttp::Method::POST,
                        "/rest/v1/projects?select=id,name,latest_version",
                        Some(json!({ "name": self.name.trim() })),
                    );
                }
            } else if let Some(p) = self.project.clone() {
                if ui
                    .button(format!("Save as version {}", p.latest_version + 1))
                    .clicked()
                {
                    let note = self.note.clone();
                    self.save_to(ctx, session, p, note);
                }
                if ui.button("Save as a new project…").clicked() {
                    self.project = None;
                    self.version = None;
                }
            }
        });
    }

    fn history_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(p) = self.project.clone() else { return };
        ui.label(format!(
            "{}: open any version; saving after that makes it the newest.",
            p.name
        ));
        let mut open = None;
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            egui::Grid::new("cloud-history")
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for v in &self.versions {
                        ui.label(RichText::new(format!("v{}", v.version)).family(theme::numbers()));
                        ui.label(RichText::new(&v.at).color(TOKENS.ink_muted));
                        ui.label(if v.note.is_empty() { "—" } else { v.note.as_str() });
                        let here = self.version == Some(v.version);
                        if here {
                            ui.label(RichText::new("open").color(TOKENS.ink_muted));
                        } else if ui.button("Open").clicked() {
                            open = Some(v.version);
                        }
                        ui.end_row();
                    }
                });
        });
        if let Some(v) = open {
            self.open_version(ctx, p, v);
        }
    }

    fn share_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(p) = self.project.clone() else { return };
        ui.label(format!(
            "Anyone with a link can walk through {} (read only) on a phone or computer, until you withdraw the link. Save first: the link shows the newest saved version.",
            p.name
        ));
        if self.config.web.is_empty() {
            ui.label(
                RichText::new("Set the web app address under Settings to make links.").color(TOKENS.danger),
            );
        } else if ui.button("Make a link").clicked() {
            self.send(
                ctx,
                Ask::MakeShare,
                ehttp::Method::POST,
                "/rest/v1/shares?select=token",
                Some(json!({ "project_id": p.id })),
            );
        }
        let mut revoke = None;
        for s in self.shares.iter().filter(|s| !s.revoked) {
            let url = self.config.share_url(&s.token);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut url.clone())
                        .desired_width(300.0)
                        .font(egui::FontId::new(12.0, theme::numbers())),
                );
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(url.clone());
                    self.message = Some((true, "Link copied.".into()));
                }
                if ui
                    .button("Withdraw")
                    .on_hover_text("The link stops working at once")
                    .clicked()
                {
                    revoke = Some(s.token.clone());
                }
            });
            if let Some(v) = s.version {
                ui.label(RichText::new(format!("Fixed at version {v}")).color(TOKENS.ink_muted));
            }
            if !s.label.is_empty() {
                ui.label(RichText::new(&s.label).color(TOKENS.ink_muted));
            }
        }
        if let Some(t) = revoke {
            self.send(
                ctx,
                Ask::Revoke,
                ehttp::Method::POST,
                "/rest/v1/rpc/revoke_share",
                Some(json!({ "p_token": t })),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_this_computer_counts_as_a_cloud() {
        let mut c = Config {
            url: "https://abc.supabase.co".into(),
            key: "k".into(),
            web: "https://planwright.example/".into(),
        };
        assert!(c.ready());
        assert_eq!(c.share_url("ab12"), "https://planwright.example/?share=ab12");
        c.url = "http://abc.supabase.co".into();
        assert!(
            !c.ready(),
            "plain HTTP to another machine would send passwords in the clear"
        );
        c.url = "http://127.0.0.1:54321".into();
        assert!(c.ready());
        c.key.clear();
        assert!(!c.ready());
    }

    #[test]
    fn server_errors_are_read_from_whichever_field_they_use() {
        assert_eq!(
            err_text(br#"{"msg":"User already registered"}"#, 422),
            "User already registered"
        );
        assert_eq!(
            err_text(br#"{"error_description":"Invalid login credentials"}"#, 400),
            "Invalid login credentials"
        );
        assert_eq!(err_text(b"<html>", 502), "the server said 502");
    }
}
