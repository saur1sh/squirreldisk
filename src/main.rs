mod cleanup;
mod cli;
mod delete;
mod disks;
mod dupes;
mod i18n;
mod icon;
mod safety;
mod scan;
mod settings;
mod sound;
mod storage;
mod tree;
mod ui;
mod watch;

fn main() {
    if let Err(e) = storage::configure() {
        eprintln!("Cannot enable offline file policy: {e}");
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).map(cli::clean_arg).collect();
    if cli::handles(&args) {
        std::process::exit(cli::main(&args));
    }
    let folder = args.iter().find(|a| !a.starts_with('-')).map(|p| cli::absolute(p.as_ref()));
    run_gui(folder);
}
fn run_gui(folder: Option<std::path::PathBuf>) {
    use eframe::egui;
    let icon = app_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("SquirrelDisk Offline")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([860.0, 560.0])
        .with_drag_and_drop(true)
        .with_icon(icon);
    // SQD_WINDOW=WxH (development: check layouts at a given size)
    if let Some((w, h)) = std::env::var("SQD_WINDOW").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_inner_size([w, h]);
    }
    if cfg!(target_os = "macos") {
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    // centred at the default size; the app then sizes it to the screen
    let options = eframe::NativeOptions { viewport, multisampling: 0, centered: true, ..Default::default() };
    if let Err(e) = eframe::run_native(
        "SquirrelDisk Offline",
        options,
        Box::new(|cc| {
            let mut app = ui::app::App::new(cc);
            app.open_at_start = folder;
            Ok(Box::new(app))
        }),
    ) {
        eprintln!("SquirrelDisk failed to start: {e}");
        std::process::exit(1);
    }
}

/// Window icon, rendered from the same code as every other icon.
fn app_icon() -> eframe::egui::IconData {
    let pm = icon::render(256, icon::Frame::IDLE, false);
    eframe::egui::IconData { rgba: icon::rgba(&pm), width: 256, height: 256 }
}
