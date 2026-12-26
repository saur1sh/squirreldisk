use super::fx::{Drag, Particles, Toasts};
use super::shader::SunburstGl;
use super::sunburst::{Animator, View};
use super::theme::{self, Theme};
use super::widgets;
use crate::delete::DeleteProgress;
use crate::disks::{self, Volume};
use crate::scan::{self, Progress, SharedTree};
use crate::settings::Settings;
use crate::sound::{Sfx, Sounds};
use crate::tree::{Kind, Source};
use crate::watch::FsWatch;
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, Pos2, Rect};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Volume(Volume),
    Folder(PathBuf),
}

impl Target {
    pub fn title(&self) -> String {
        match self {
            Target::Volume(v) => v.name.clone(),
            Target::Folder(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned()),
        }
    }
    pub fn same_place(&self, other: &Target) -> bool {
        match (self, other) {
            (Target::Volume(a), Target::Volume(b)) => a.mount == b.mount,
            _ => self == other,
        }
    }
}

pub struct Session {
    pub target: Target,
    pub title: String,
    pub tree: SharedTree,
    pub progress: Arc<Progress>,
    pub view: View,
    pub back: Vec<View>,
    pub fwd: Vec<View>,
    pub anim: Animator,
    pub treemap: super::treemap::TreemapState,
    pub layout_sig: (u64, View, usize, i32, String),
    pub last_layout: Instant,
    pub collector: Vec<u32>,
    /// Node whose content is shown in the side panel.
    pub panel_view: View,
    pub hovered_key: Option<u64>,
    pub list_hover: Option<u32>,
    pub selected: Option<u32>,
    pub watch: Option<FsWatch>,
    pub pending: HashSet<PathBuf>,
    pub last_event: Instant,
    pub refreshing: Arc<AtomicBool>,
    pub delete: Option<Arc<DeleteProgress>>,
    pub intro: bool,
    pub was_done: bool,
    pub verts: Vec<f32>,
    pub idx: Vec<u32>,
    pub watch_focus: Option<View>,
    pub expanding: Arc<AtomicBool>,
    /// Progress of the last folder scanned again (see [`App::rescan`]).
    pub rescan: Option<Arc<Progress>>,

    /// Free bytes on the scanned volume (disk scans only), refreshed periodically.
    pub free_space: u64,
    pub free_at: Instant,
    /// Nodes whose names have been checked for the fonts they need, and the
    /// scripts found in them (see [`crate::i18n::scripts_of`]).
    pub names_checked: usize,
    pub name_scripts: u32,
    /// What can be cleaned in it (local scans): striped in the charts.
    pub junk: super::cleanup::Junk,
}

impl Session {
    pub fn new(target: Target) -> Session {
        let handle = match &target {
            _ if scan::demo::enabled() => match &target {
                Target::Volume(v) => scan::demo::start(v.name.clone(), v.mount.clone()),
                other => scan::demo::start(other.title(), "/Volumes/Demo".into()),
            },
            Target::Volume(v) => scan::local::start(PathBuf::from(&v.mount), v.name.clone()),
            Target::Folder(p) => scan::local::start(p.clone(), target.title()),
        };
        let root = View::node(0);
        Session {
            title: target.title(),
            target,
            tree: handle.tree,
            progress: handle.progress,
            view: root,
            back: Vec::new(),
            fwd: Vec::new(),
            anim: Animator::default(),
            treemap: Default::default(),
            layout_sig: (0, root, 0, 0, String::new()),
            last_layout: Instant::now() - Duration::from_secs(1),
            collector: Vec::new(),
            panel_view: root,
            hovered_key: None,
            list_hover: None,
            selected: None,
            watch: None,
            pending: HashSet::new(),
            last_event: Instant::now(),
            refreshing: Arc::new(AtomicBool::new(false)),
            delete: None,
            intro: true,
            was_done: false,
            verts: Vec::new(),
            idx: Vec::new(),
            watch_focus: None,
            expanding: Arc::new(AtomicBool::new(false)),
            rescan: None,

            free_space: 0,
            free_at: Instant::now() - Duration::from_secs(60),
            names_checked: 0,
            name_scripts: 0,
            junk: Default::default(),
        }
    }

    pub fn is_scanning(&self) -> bool {
        !self.progress.is_done()
    }

    /// A folder is being scanned again (the whole scan is over).
    pub fn is_rescanning(&self) -> bool {
        self.rescan.as_ref().is_some_and(|p| !p.is_done())
    }

    /// The scan running now, whole or of one folder.
    pub fn live_progress(&self) -> Option<&Arc<Progress>> {
        if self.is_scanning() {
            Some(&self.progress)
        } else {
            self.rescan.as_ref().filter(|p| !p.is_done())
        }
    }

    pub fn source(&self) -> Source {
        self.tree.read().unwrap().source.clone()
    }

    /// Can the view go into `node`? (see [`crate::tree::Tree::can_enter`])
    pub fn can_enter(&self, node: u32) -> bool {
        let t = self.tree.read().unwrap();
        t.is_alive(node) && t.can_enter(node)
    }

    pub fn navigate(&mut self, v: View) {
        if v != self.view {
            self.back.push(self.view);
            self.fwd.clear();
            self.view = v;
            self.panel_view = v;
        }
    }

    pub fn go_back(&mut self) -> bool {
        if let Some(v) = self.back.pop() {
            self.fwd.push(self.view);
            self.view = v;
            self.panel_view = v;
            true
        } else {
            false
        }
    }

    pub fn go_forward(&mut self) -> bool {
        if let Some(v) = self.fwd.pop() {
            self.back.push(self.view);
            self.view = v;
            self.panel_view = v;
            true
        } else {
            false
        }
    }

    pub fn go_up(&mut self) -> bool {
        let t = self.tree.read().unwrap();
        let parent = if self.view.skip > 0 { self.view.node } else { t.get(self.view.node).parent };
        drop(t);
        if parent == crate::tree::NONE {
            return false;
        }
        self.navigate(View::node(parent));
        true
    }

    /// Adds a node to the collector, keeping the set minimal.
    /// Returns false if already covered.
    pub fn collect(&mut self, node: u32) -> bool {
        let t = self.tree.read().unwrap();
        if !t.is_alive(node) || node == t.root {
            return false;
        }
        if matches!(t.get(node).kind, Kind::Hidden | Kind::Mount | Kind::SmallFiles) {
            return false;
        }
        if self.collector.iter().any(|c| *c == node || t.is_ancestor(*c, node)) {
            return false;
        }
        let keep: Vec<u32> = self.collector.iter().copied().filter(|c| !t.is_ancestor(node, *c)).collect();
        drop(t);
        self.collector = keep;
        self.collector.push(node);
        true
    }

    pub fn collected_size(&self) -> u64 {
        let t = self.tree.read().unwrap();
        self.collector.iter().filter(|c| t.is_alive(**c)).map(|c| t.get(*c).size).sum()
    }

    pub fn is_collected(&self, t: &crate::tree::Tree, node: u32) -> bool {
        self.collector.iter().any(|c| *c == node || t.is_ancestor(*c, node))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Home,
    Session(usize),
    Dupes,
    /// "Free up space" (see [`super::cleanup`]).
    Cleanup,
}

pub enum Modal {
    Settings,
    Review(super::modals::ReviewDialog),
    Deleting { session: Option<usize>, job: Arc<DeleteProgress> },
    Error { title: String, message: String },
}

/// Drives the animated Dock tile on macOS.
#[derive(Default)]
pub struct DockState {
    shown: bool,
    scanning: bool,
    last: Option<Instant>,
    done_at: Option<Instant>,
}

pub struct CtxMenu {
    pub session: usize,
    pub node: u32,
    pub pos: Pos2,
    pub opened: Instant,
}

pub struct App {
    pub settings: Settings,
    pub theme: Theme,
    pub themes: Vec<Theme>,
    pub sounds: Option<Sounds>,
    pub gl: Option<Arc<Mutex<SunburstGl>>>,
    pub screen: Screen,
    pub sessions: Vec<Session>,
    pub volumes: Vec<Volume>,
    pub volumes_at: Instant,
    pub modal: Option<Modal>,
    pub modal_opened: Instant,
    pub toasts: Toasts,
    pub drag: Option<Drag>,
    pub particles: Particles,
    pub time: f64,
    pub dt: f32,
    pub last_frame: Instant,
    pub ctx_menu: Option<CtxMenu>,
    /// The chart item under a still pointer: its key, where the pointer
    /// settled and since when (the full-path tooltip shows after a pause).
    pub path_tip: Option<(u64, Pos2, Instant)>,
    pub bin_rect: Rect,
    pub bin_open: bool,
    pub bin_bounce: f32,
    pub applied_theme: String,
    pub gl_error: Option<String>,
    /// (vertical center, right edge) of the macOS traffic lights, in points.
    pub chrome: (f32, f32),
    /// Language picker popover open in Settings.
    pub lang_picker: bool,
    /// Settings modal scroll offset and measured content height.
    pub settings_scroll: f32,
    pub settings_content_h: f32,
    /// Home page scroll offset and measured content height.
    pub home_scroll: f32,
    pub home_content_h: f32,
    /// App icon as a texture, for the home header.
    pub logo: Option<egui::TextureHandle>,
    pub dock: DockState,
    /// Scripts of file names that the installed fonts cover.
    pub font_scripts: u32,
    /// Frames spent placing the window on the screen (done at 255).
    pub placing: u8,
    /// Folder to scan once the window is up (`squirreldisk <folder>`).
    pub open_at_start: Option<PathBuf>,
    /// The duplicate finder, once opened.
    pub dupes: Option<super::dupes::DupesUi>,
    pub cleanup: Option<super::cleanup::CleanupUi>,
}

const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");

/// Where a font's baseline sits below the middle of its line box, in ems.
/// Read the way egui reads it, so the two agree.
fn baseline_drop(bytes: &[u8], index: u32) -> Option<f32> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(bytes, index).ok()?;
    let m = font.metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default());
    if m.units_per_em == 0 {
        return None;
    }
    Some((m.ascent + m.descent - m.leading) / 2.0 / m.units_per_em as f32)
}

/// How far down to draw a system font's glyphs, as a fraction of the font
/// size, so they share Inter's baseline. egui lines a fallback font up by the
/// middle of its line box, and system fonts split theirs differently from
/// Inter (a tall line gap, a deep descent), which left their text a few
/// pixels too high or too low next to Latin.
fn baseline_shift(bytes: &[u8], index: u32) -> f32 {
    match (baseline_drop(INTER, 0), baseline_drop(bytes, index)) {
        (Some(inter), Some(font)) => inter - font,
        _ => 0.0,
    }
}

/// The system font for `code`'s script. Fonts still installed are reused
/// rather than read again from disk (installs happen on the UI thread, e.g.
/// each time a scan meets a new script); the cache holds weak references so
/// a font is freed once no installed font set uses it.
fn system_font_data(code: &str) -> Option<Arc<FontData>> {
    static CACHE: Mutex<Vec<(String, std::sync::Weak<FontData>)>> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap();
    cache.retain(|(_, w)| w.strong_count() > 0);
    if let Some(fd) = cache.iter().find(|(c, _)| c == code).and_then(|(_, w)| w.upgrade()) {
        return Some(fd);
    }
    let (bytes, index) = crate::i18n::system_font(code)?;
    // egui panics on a font it can't parse (#84): skip it, the text falls
    // back to boxes instead of the app closing
    if skrifa::FontRef::from_index(&bytes, index).is_err() {
        return None;
    }
    let shift = baseline_shift(&bytes, index);
    let mut fd = FontData::from_owned(bytes);
    fd.index = index;
    fd.tweak.y_offset_factor = shift;
    let fd = Arc::new(fd);
    cache.push((code.to_string(), Arc::downgrade(&fd)));
    Some(fd)
}

/// Installs the bundled fonts plus, for non-Latin languages, a system font
/// that covers the script (loaded at runtime to keep the app small). The
/// scripts used by file names get a font too, whatever the UI language.
pub fn install_fonts(ctx: &egui::Context, lang: &str, all_scripts: bool) {
    let mut fonts = FontDefinitions::default();
    // The current language's script first, then the ones file names use;
    // with `all_scripts` (language picker open) one font per script so every
    // native name renders.
    let name_scripts = crate::i18n::name_scripts();
    let mut codes: Vec<&str> = vec![lang];
    let mut seen = vec![crate::i18n::lang(lang).script];
    for l in crate::i18n::LANGS.iter() {
        // Windows has no font covering both Chinese and Japanese (Yu Gothic
        // lacks simplified forms like 简, YaHei lacks some kana): load both
        let windows_cjk = cfg!(windows) && l.script == crate::i18n::Script::Cjk && !codes.contains(&l.code);
        if (all_scripts || name_scripts & l.script.bit() != 0) && (!seen.contains(&l.script) || windows_cjk) {
            seen.push(l.script);
            codes.push(l.code);
        }
    }
    let mut script_names: Vec<String> = Vec::new();
    for (k, code) in codes.iter().enumerate() {
        if let Some(fd) = system_font_data(code) {
            let name = format!("system-script-{k}");
            fonts.font_data.insert(name.clone(), fd);
            script_names.push(name);
        }
    }
    fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(INTER)));
    fonts.font_data.insert("inter-bold".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"))));
    fonts.font_data.insert("fredoka".into(), Arc::new(FontData::from_static(include_bytes!("../../assets/fonts/Fredoka-SemiBold.ttf"))));
    let mut fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // Inter itself covers Latin (Vietnamese included) and Cyrillic; after it come
    // egui's defaults for Greek and symbols, then the system fonts for CJK,
    // Arabic, Indic scripts and Thai
    fallback.extend(script_names);
    let mut prop = vec!["inter".to_string()];
    prop.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);
    let mut b = vec!["inter-bold".to_string()];
    b.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Name("bold".into()), b);
    let mut d = vec!["inter-bold".to_string()];
    d.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Name("display".into()), d);
    let mut br = vec!["fredoka".to_string(), "inter-bold".to_string()];
    br.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Name("brand".into()), br);
    ctx.set_fonts(fonts);
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut settings = Settings::load();
        if let Ok(style) = std::env::var("SQUIRRELDISK_CHART") {
            settings.chart_style = style;
        }
        let lang = crate::i18n::resolve(&std::env::var("SQUIRRELDISK_LANG").unwrap_or_else(|_| settings.language.clone()));
        crate::i18n::set_language(lang);
        install_fonts(&cc.egui_ctx, lang, false);
        let theme = theme::by_name(&settings.theme);
        let (gl, gl_error) = match cc.gl.as_ref().map(|gl| SunburstGl::new(gl)) {
            Some(Ok(r)) => (Some(Arc::new(Mutex::new(r))), None),
            Some(Err(e)) => (None, Some(e)),
            None => (None, Some("no OpenGL context".into())),
        };
        if let Some(e) = &gl_error {
            eprintln!("SquirrelDisk: falling back to CPU rendering: {e}");
        }
        App {
            themes: theme::all(),
            theme,
            sounds: Some(Sounds::new(Some(cc.egui_ctx.clone()))),
            gl,
            screen: Screen::Home,
            sessions: Vec::new(),
            volumes: disks::list(),
            volumes_at: Instant::now(),
            modal: None,
            modal_opened: Instant::now(),
            toasts: Toasts::default(),
            drag: None,
            particles: Particles::default(),
            time: 0.0,
            dt: 0.016,
            last_frame: Instant::now(),
            ctx_menu: None,
            path_tip: None,
            bin_rect: Rect::NOTHING,
            bin_open: false,
            bin_bounce: 0.0,
            applied_theme: String::new(),
            gl_error,
            lang_picker: false,
            settings_scroll: 0.0,
            settings_content_h: 640.0,
            home_scroll: 0.0,
            home_content_h: 0.0,
            logo: None,
            dock: DockState::default(),
            open_at_start: None,
            placing: if std::env::var("SQD_WINDOW").is_ok() { u8::MAX } else { 0 },
            font_scripts: 0,
            chrome: if cfg!(target_os = "macos") { (15.0, 68.0) } else { (22.0, 0.0) },
            dupes: None,
            cleanup: None,
            settings,
        }
    }

    /// Mirrors scan progress in the Dock icon: the ring fills up and the acorn
    /// wobbles while scanning, then it hops once and returns to the full icon.
    #[allow(unused_variables)]
    fn update_dock(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        {
            use crate::icon;
            let now = Instant::now();
            let due = |every: u64, d: &DockState| d.last.is_none_or(|l| now.duration_since(l).as_millis() as u64 >= every);
            let focus = match self.screen {
                Screen::Session(i) => self.sessions.get(i).filter(|s| s.is_scanning()),
                Screen::Home | Screen::Dupes | Screen::Cleanup => None,
            };
            let scanning = focus.or_else(|| self.sessions.iter().find(|s| s.is_scanning()));
            let frame = if let Some(s) = scanning {
                self.dock.scanning = true;
                self.dock.done_at = None;
                due(80, &self.dock).then(|| icon::scanning_frame(s.progress.fraction(), self.time as f32))
            } else {
                if self.dock.scanning {
                    self.dock.scanning = false;
                    self.dock.done_at = Some(now);
                }
                match self.dock.done_at {
                    Some(d) if d.elapsed().as_secs_f32() < 1.2 => {
                        ctx.request_repaint();
                        due(40, &self.dock).then(|| icon::done_frame(d.elapsed().as_secs_f32()))
                    }
                    Some(_) => {
                        self.dock.done_at = None;
                        Some(icon::Frame::IDLE)
                    }
                    None if !self.dock.shown => Some(icon::Frame::IDLE),
                    None => None,
                }
            };
            if let Some(f) = frame {
                super::macos::set_dock_icon(&icon::png(256, f, true));
                self.dock.shown = true;
                self.dock.last = Some(now);
            }
        }
    }

    /// Switches the UI language ("auto" follows the system).
    pub fn set_language(&mut self, ctx: &egui::Context, setting: &str) {
        self.settings.language = setting.to_string();
        let code = crate::i18n::resolve(setting);
        crate::i18n::set_language(code);
        install_fonts(ctx, code, false);
        self.settings.save();
    }

    /// File and volume names can be in any script: loads fonts for the ones
    /// they use, else e.g. Chinese folder names show as boxes in English.
    fn fonts_for_names(&mut self, ctx: &egui::Context) {
        use crate::i18n::scripts_of;
        let mut scripts = self.volumes.iter().fold(0, |bits, v| bits | scripts_of(&v.name));
        for s in self.sessions.iter_mut() {
            let t = s.tree.read().unwrap();
            // nodes are only ever appended: each name is checked once
            let new = t.nodes.get(s.names_checked..).unwrap_or_default();
            s.name_scripts = new.iter().fold(s.name_scripts | scripts_of(&t.root_path), |bits, n| bits | scripts_of(&n.name));
            s.names_checked = t.nodes.len();
            scripts |= s.name_scripts;
        }
        // recomputed from what is open, so closing a session frees its fonts
        if scripts != self.font_scripts {
            self.font_scripts = scripts;
            crate::i18n::set_name_scripts(scripts);
            install_fonts(ctx, crate::i18n::current(), self.lang_picker);
            ctx.request_repaint(); // the new fonts apply from the next frame
        }
    }

    /// Opens the window centred on the screen the user is working on and
    /// sized to it (see [`super::placement`]). The screen is only known once
    /// the window exists, hence here, on the first frames.
    fn place_window(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        use super::placement::{fit, on_active_screen, Placed};
        if self.placing == u8::MAX {
            return;
        }
        self.placing = self.placing.saturating_add(1);
        ctx.request_repaint();
        match on_active_screen(frame) {
            Placed::Done => self.placing = u8::MAX,
            Placed::Again if self.placing < 5 => {}
            _ => {
                // fallback: the screen egui reports (the primary one, where
                // `centered` opened the window), in points
                let (monitor, inner, outer) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().inner_rect, i.viewport().outer_rect));
                let (Some(monitor), Some(inner), Some(outer)) = (monitor, inner, outer) else {
                    // not reported yet: try again for a few frames, then keep the default
                    if self.placing > 30 {
                        self.placing = u8::MAX;
                    }
                    return;
                };
                self.placing = u8::MAX;
                if monitor.x < 1.0 || monitor.y < 1.0 {
                    return;
                }
                let (w, h) = fit((monitor.x as f64, monitor.y as f64), 1.0);
                let size = egui::vec2(w as f32, h as f32);
                let frame = outer.size() - inner.size(); // title bar and borders
                let pos = ((monitor - size - frame) / 2.0).max(egui::Vec2::ZERO);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos.to_pos2()));
            }
        }
    }

    pub fn sfx(&mut self, s: Sfx) {
        if self.settings.sound {
            let vol = self.settings.volume;
            if let Some(snd) = self.sounds.as_mut() {
                snd.play(s, vol);
            }
        }
    }

    pub fn open_modal(&mut self, m: Modal) {
        self.modal = Some(m);
        self.modal_opened = Instant::now();
    }

    pub fn start_session(&mut self, target: Target) {
        let path = match &target {
            Target::Folder(p) => p.as_path(),
            Target::Volume(v) => std::path::Path::new(&v.mount),
        };
        if !scan::demo::enabled() && !crate::storage::folder(path) {
            self.open_modal(Modal::Error { title: "Unavailable folder".into(), message: crate::storage::SKIP.into() });
            return;
        }
        if self.screen == Screen::Dupes {
            if crate::safety::private_path(path) {
                self.open_modal(Modal::Error { title: "Protected folder".into(), message: crate::safety::PRIVATE.into() });
                return;
            }
            if let Some(d) = self.dupes.as_mut() {
                d.add_place(super::dupes::place_for(&target));
                self.sfx(Sfx::Blip);
                return;
            }
        }
        // on the cleanup screen, what is picked is what to clean
        if self.screen == Screen::Cleanup {
            if let Some(c) = self.cleanup.as_mut() {
                c.reset();
                c.target = Some(target.clone());
            }
            if self.sessions.iter().any(|s| s.target.same_place(&target)) {
                return;
            }
        }
        self.begin_session(target);
    }

    /// Starts (or restarts) the scan of `target`, with no questions asked.
    pub fn begin_session(&mut self, target: Target) {
        if let Some(i) = self.sessions.iter().position(|s| s.target.same_place(&target)) {
            // the cleanup screen shows the scan itself
            let stay = self.screen == Screen::Cleanup;
            if self.sessions[i].is_scanning() {
                if !stay {
                    self.screen = Screen::Session(i);
                }
                return;
            }
            if let Some(cleanup) = self.cleanup.as_mut() {
                if cleanup.target.as_ref().is_some_and(|t| t.same_place(&target)) {
                    cleanup.reset();
                }
            }
            self.sessions[i] = Session::new(target);
            if !stay {
                self.screen = Screen::Session(i);
            }
        } else {
            self.sessions.push(Session::new(target));
            if self.screen != Screen::Cleanup {
                self.screen = Screen::Session(self.sessions.len() - 1);
            }
        }
        self.sfx(Sfx::Blip);
    }

    pub fn cancel_session(&mut self, i: usize) {
        if let Some(s) = self.sessions.get(i) {
            s.progress.cancel.store(true, Ordering::Relaxed);
        }
        self.sessions.remove(i);
        self.screen = Screen::Home;
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme == self.theme.name {
            return;
        }
        self.applied_theme = self.theme.name.to_string();
        let t = &self.theme;
        let mut v = if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.selection.bg_fill = theme::with_alpha(t.accent, 0.45);
        v.selection.stroke = egui::Stroke::new(1.0, t.text);
        v.text_cursor.stroke = egui::Stroke::new(2.0, t.accent);
        v.extreme_bg_color = t.bg_bottom;
        v.panel_fill = t.bg_bottom;
        v.window_fill = t.surface;
        v.override_text_color = Some(t.text);
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.interaction.selectable_labels = false;
            s.spacing.item_spacing = egui::vec2(0.0, 0.0);
        });
    }

    /// Per-frame housekeeping for all sessions: watcher events, deletions, scan completion.
    fn poll_sessions(&mut self, ctx: &egui::Context) {
        let mut sounds: Vec<Sfx> = Vec::new();
        let mut toasts: Vec<(String, Color32)> = Vec::new();
        let watch_enabled = self.settings.watch_fs;
        for s in self.sessions.iter_mut() {
            if !watch_enabled {
                s.watch = None;
                s.pending.clear();
            }
            // scan finished?
            if !s.was_done && s.progress.is_done() {
                s.was_done = true;
                if s.progress.cancelled() {
                    toasts.push(("Scan stopped. Results may be incomplete.".into(), self.theme.warn));
                } else if let Some(e) = s.progress.error.lock().unwrap().clone() {
                    if e != "cancelled" {
                        toasts.push((format!("{}: {e}", s.title), self.theme.danger));
                        sounds.push(Sfx::Error);
                    }
                } else {
                    // A finished scan speaks for itself: no toast, just the (optional) sound.
                    sounds.push(Sfx::Success);
                    let skipped = s.progress.errors.load(Ordering::Relaxed);
                    if skipped > 0 {
                        toasts.push((format!("{skipped} entries skipped · Limited access or unavailable files"), self.theme.warn));
                    }
                    if watch_enabled && s.source().is_local() {
                        let root = s.tree.read().unwrap().root_path.clone();
                        s.watch = FsWatch::new(std::path::Path::new(&root));
                        if s.watch.is_none() {
                            toasts.push(("Live updates unavailable. Use ⌘R to rescan.".into(), self.theme.warn));
                        }
                    }
                }
            }
            // filesystem events
            if let Some(w) = &s.watch {
                let root = s.tree.read().unwrap().root_path.clone();
                let mut got = false;
                while let Ok(p) = w.rx.try_recv() {
                    if s.pending.len() < 4096 {
                        s.pending.insert(crate::watch::normalize_event_path(p, &root));
                    }
                    got = true;
                }
                if got {
                    s.last_event = Instant::now();
                }
            }
            if !s.pending.is_empty()
                && s.last_event.elapsed() > Duration::from_millis(600)
                && !s.refreshing.load(Ordering::Relaxed)
                && s.delete.is_none()
            {
                let paths: Vec<PathBuf> = s.pending.drain().collect();
                let tree = s.tree.clone();
                let flag = s.refreshing.clone();
                flag.store(true, Ordering::Relaxed);
                std::thread::spawn(move || {
                    apply_fs_changes(&tree, paths);
                    flag.store(false, Ordering::Relaxed);
                });
            }
            // what can be cleaned: searched again once the tree is still
            let busy = s.delete.as_ref().is_some_and(|d| !d.finished.load(Ordering::Relaxed))
                || s.refreshing.load(Ordering::Relaxed)
                || s.expanding.load(Ordering::Relaxed);
            let settled = s.was_done
                && !s.progress.cancelled()
                && s.progress.error.lock().unwrap().is_none()
                && s.source().is_local()
                && !scan::demo::enabled()
                && !busy;
            s.junk.poll(&s.tree, settled, ctx);
            // deletion progress
            if let Some(d) = &s.delete {
                let done: Vec<u32> = std::mem::take(&mut *d.completed.lock().unwrap());
                if !done.is_empty() {
                    let mut t = s.tree.write().unwrap();
                    for n in &done {
                        t.remove(*n);
                    }
                    drop(t);
                    s.collector.retain(|c| !done.contains(c));
                    // once per job: completions arrive frame after frame
                    if !d.sounded.swap(true, Ordering::Relaxed) {
                        let colors: Vec<Color32> = self.theme.wheel.iter().map(|c| Color32::from_rgb(c[0], c[1], c[2])).collect();
                        self.particles.confetti(ctx.content_rect(), &colors);
                        sounds.push(Sfx::Crunch);
                    }
                }
                if d.finished.load(Ordering::Relaxed) && d.completed.lock().unwrap().is_empty() {
                    // keep the job around for the modal until it is closed
                }
            }
        }
        for (t, c) in toasts {
            self.toasts.push(t, c);
        }
        for snd in sounds {
            self.sfx(snd);
        }
    }
}

/// Maps a batch of changed paths to tree updates.
fn apply_fs_changes(tree: &SharedTree, paths: Vec<PathBuf>) {
    let mut dirs: HashSet<u32> = HashSet::new();
    let mut removed: Vec<u32> = Vec::new();
    {
        let t = tree.read().unwrap();
        for p in paths {
            let ps = p.to_string_lossy();
            let (id, exact) = t.find_path(&ps);
            if id == crate::tree::NONE {
                continue;
            }
            let md = crate::storage::checked(&p);
            if exact && md.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) && id != t.root {
                removed.push(id);
                continue;
            }
            let dir = if exact && t.get(id).kind == Kind::Dir && md.is_ok_and(|m| m.is_dir()) {
                id
            } else if exact {
                t.get(id).parent
            } else {
                id
            };
            if dir != crate::tree::NONE && t.get(dir).kind == Kind::Dir {
                dirs.insert(dir);
            }
        }
    }
    if !removed.is_empty() {
        let mut t = tree.write().unwrap();
        for r in removed {
            t.remove(r);
        }
    }
    for d in dirs.into_iter().take(64) {
        scan::local::refresh_dir(tree, d);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "macos")]
        match super::macos::traffic_lights(frame) {
            Some(Some(c)) => self.chrome = c,
            // full screen: same bar, starting at the window's edge
            Some(None) => self.chrome.1 = 0.0,
            None => {}
        }
        let _ = &frame;
        self.place_window(&ctx, frame);
        if let Some(folder) = self.open_at_start.take() {
            let mount = folder.to_string_lossy();
            match self.volumes.iter().find(|v| v.mount == mount).cloned() {
                Some(v) => self.start_session(Target::Volume(v)),
                None => self.start_session(Target::Folder(folder)),
            }
        }
        let now = Instant::now();
        self.dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.001, 0.1);
        self.last_frame = now;
        self.time += self.dt as f64;
        self.apply_theme(&ctx);
        self.poll_sessions(&ctx);
        self.fonts_for_names(&ctx);
        self.update_dock(&ctx);
        if let Some(snd) = self.sounds.as_mut() {
            snd.tick();
        }
        if self.screen == Screen::Home {
            disks::refresh(&mut self.volumes, &mut self.volumes_at, now);
        }

        // dropped folders → scan
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.into_iter().next().filter(|_| self.modal.is_none()) {
            self.start_session(Target::Folder(p));
        }

        let screen = ctx.content_rect();
        widgets::vgradient(ui.painter(), screen, self.theme.bg_top, self.theme.bg_bottom);

        match self.screen {
            Screen::Home => self.home_ui(ui, screen),
            Screen::Dupes => self.dupes_ui(ui, screen),
            Screen::Cleanup => self.cleanup_ui(ui, screen),
            Screen::Session(i) => {
                if i < self.sessions.len() {
                    self.session_ui(ui, screen, i)
                } else {
                    self.screen = Screen::Home;
                }
            }
        }

        self.context_menu_ui(&ctx);
        self.modal_ui(&ctx);
        self.drag_overlay(&ctx);
        let theme = self.theme.clone();
        self.particles.step_and_draw(&ctx, self.dt, &theme);
        self.toasts.draw(&ctx, &theme, self.dt);

        // keyboard shortcuts
        // ⌘, (Ctrl+, elsewhere) opens Settings from anywhere, like every Mac app.
        let open_settings = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Comma));
        if open_settings && self.modal.is_none() {
            self.ctx_menu = None;
            self.open_modal(Modal::Settings);
        }
        // ⌘R (Ctrl+R elsewhere) scans the folder on screen again
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::R)) && self.modal.is_none() && !ctx.egui_wants_keyboard_input() {
            if let Screen::Session(i) = self.screen {
                self.ctx_menu = None;
                self.rescan(i, self.sessions[i].view.node);
            }
        }
        let (esc, back) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Backspace)));
        if esc && !matches!(self.modal, Some(Modal::Deleting { .. })) {
            if self.ctx_menu.is_some() {
                self.ctx_menu = None;
            } else if self.modal.as_ref().is_some_and(|m| !matches!(m, Modal::Deleting { .. })) {
                self.modal = None;
            } else if self.drag.is_some() {
                self.drag = None;
            } else if self.screen == Screen::Dupes {
                self.dupes_escape();
            } else if self.screen == Screen::Cleanup {
                self.cleanup_escape();
            } else if let Screen::Session(i) = self.screen {
                if !self.sessions[i].go_up() {
                    self.screen = Screen::Home;
                } else {
                    self.sfx(Sfx::BlipDown);
                }
            }
        }
        if back && self.modal.is_none() && !ctx.egui_wants_keyboard_input() {
            if let Screen::Session(i) = self.screen {
                if self.sessions[i].go_up() {
                    self.sfx(Sfx::BlipDown);
                }
            }
        }

        // repaint policy: animate when something moves, poll slowly while scanning
        let scanning = self.sessions.iter().any(|s| s.is_scanning() || s.delete.is_some() || s.is_rescanning());
        let animating = self.drag.is_some()
            || !self.particles.is_empty()
            || !self.toasts.is_empty()
            || match self.screen {
                Screen::Session(i) => {
                    self.sessions.get(i).is_some_and(|s| if self.settings.chart_style == "treemap" { !s.treemap.settled } else { !s.anim.settled })
                }
                Screen::Home | Screen::Cleanup => false,
                Screen::Dupes => self.dupes.as_ref().is_some_and(|d| d.is_scanning()),
            };
        // the shader backdrop is ambient: 30 fps is plenty, and nothing while
        // the window is in the background (#81: uncapped it kept the GPU busy)
        let fx = self.settings.shader_fx
            && matches!(self.screen, Screen::Session(_))
            && ctx.input(|i| i.viewport().focused.unwrap_or(true) && !i.viewport().minimized.unwrap_or(false));
        if animating {
            ctx.request_repaint();
        } else if fx {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if scanning {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.modal = None;
        if let Some(mut d) = self.dupes.take() {
            d.stop();
            if let Some(job) = d.removing {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
        for s in &mut self.sessions {
            s.watch = None;
            if let Some(p) = &s.rescan {
                p.cancel.store(true, Ordering::Relaxed);
            }
            if let Some(p) = &s.delete {
                p.cancel.store(true, Ordering::Relaxed);
            }
        }
        if let (Some(gl), Some(r)) = (gl, &self.gl) {
            if let Ok(r) = r.lock() {
                r.destroy(gl);
            }
        }
        for s in &self.sessions {
            s.progress.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.theme.bg_bottom;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

/// Reveal only. Opening arbitrary content could launch apps or URLs.
pub fn reveal(path: &str) {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSArray, NSString, NSURL};
    if !scan::demo::enabled() && crate::storage::checked(path.as_ref()).is_ok() {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_slice(&[&*url]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_fonts_share_inters_baseline() {
        assert_eq!(baseline_shift(INTER, 0), 0.0);
        assert_eq!(baseline_shift(b"not a font", 0), 0.0);
        // every script's font on this machine: a shift is a fraction of an em
        for l in crate::i18n::LANGS.iter() {
            if let Some((bytes, index)) = crate::i18n::system_font(l.code) {
                let shift = baseline_shift(&bytes, index);
                assert!(shift.abs() < 0.5, "{}: {shift}", l.code);
            }
        }
    }
}

#[cfg(test)]
mod offline_tests {
    use super::*;
    use crate::ui::{sunburst, treemap};
    use std::fs;
    #[test]
    fn layouts_drilldown_and_cancellation() {
        let root = crate::storage::test_dir().join(format!("sqd-layouts-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("folder")).unwrap();
        let file = root.join("folder/data");
        fs::write(&file, vec![8; 160_000]).unwrap();
        fs::hard_link(&file, root.join("folder/hardlink")).unwrap();
        let mut session = Session::new(Target::Folder(root.clone()));
        let start = Instant::now();
        while session.is_scanning() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
        let theme = theme::by_name("Hazelnut");
        let area = Rect::from_min_max(Pos2::ZERO, Pos2::new(620.0, 620.0));
        let geo = sunburst::Geometry::new(area.center(), 300.0, 6);
        let folder = {
            use std::os::unix::fs::MetadataExt;
            let t = session.tree.read().unwrap();
            assert_eq!(t.get(0).size, file.metadata().unwrap().blocks() * 512);
            t.find_child(0, "folder").unwrap()
        };
        session.navigate(View::node(folder));
        assert!(session.go_back() && session.go_forward());
        {
            let t = session.tree.read().unwrap();
            let segments = sunburst::layout(&t, session.view, &geo, 6, &theme, 0);
            let tiles = treemap::layout(&t, session.view, area, 6, &theme, 0);
            assert!(segments.iter().any(|s| s.node != folder && s.size > 0));
            assert!(tiles.iter().any(|tile| tile.node != folder && tile.size > 0));
        }
        assert!(session.go_up());
        let p = Arc::new(Progress::default());
        p.cancel.store(true, Ordering::Relaxed);
        let empty = scan::local::scan_blocking(&root, Default::default(), p);
        assert_eq!(empty.get(0).files, 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn live_change_updates_tree() {
        let root = crate::storage::test_dir().join(format!("sqd-live-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let tree = Arc::new(std::sync::RwLock::new(scan::local::scan_blocking(&root, Default::default(), Arc::default())));
        let watch = FsWatch::new(&root).expect("FSEvents registration");
        let file = root.join("changed");
        fs::write(&file, vec![9; 140_000]).unwrap();
        let start = Instant::now();
        while tree.read().unwrap().find_child(0, "changed").is_none() {
            assert!(start.elapsed() < Duration::from_secs(8));
            let event = watch.rx.recv_timeout(Duration::from_secs(6)).expect("FSEvents delivery");
            apply_fs_changes(&tree, vec![event]);
        }
        drop(watch);
        fs::remove_dir_all(root).unwrap();
    }
}
