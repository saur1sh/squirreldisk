//! Custom modal dialogs.

use super::app::{App, Modal};
use super::theme::{lerp_color, with_alpha, Theme};
use super::widgets::{self, bold, cr, display, font, BtnStyle, Icon};
use crate::delete::{DeleteProgress, Review, Selection};
use std::sync::{atomic::AtomicBool, mpsc::Receiver, Arc};
pub struct ReviewDialog {
    session: Option<usize>,
    pending: Receiver<Review>,
    review: Option<Review>,
    cancel: Arc<AtomicBool>,
    enabled: bool,
}
impl Drop for ReviewDialog {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
use crate::i18n::{tr, trf};
use crate::sound::Sfx;
use crate::tree::fmt_size;
use eframe::egui::{self, Align2, Color32, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// Draws backdrop + card; returns whether the backdrop was clicked.
pub(super) fn modal_frame(ctx: &egui::Context, opened: Instant, size: Vec2, theme: &Theme, add: impl FnOnce(&mut Ui, Rect)) -> bool {
    let screen = ctx.content_rect();
    let t = (opened.elapsed().as_secs_f32() / 0.18).min(1.0);
    let e = 1.0 - (1.0 - t).powi(3);
    let mut backdrop_clicked = false;
    egui::Area::new(Id::new("modal")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let resp = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, cr(0.0), with_alpha(Color32::from_rgb(8, 5, 14), 0.55 * e));
        let size = Vec2::new(size.x.min(screen.width() - 32.0), size.y.min(screen.height() - 32.0));
        let card = Rect::from_center_size(screen.center() + Vec2::new(0.0, (1.0 - e) * 8.0), size);
        let p = ui.painter();
        widgets::shadow(p, card, 14.0, 1.3 * e, theme);
        p.rect_filled(card, cr(14.0), with_alpha(lerp_color(theme.surface, theme.bg_top, 0.3), e));
        p.rect_stroke(card, cr(14.0), Stroke::new(1.0, with_alpha(theme.stroke, e)), egui::StrokeKind::Inside);
        // gentle accent glow at the top
        let p2 = p.with_clip_rect(card);
        let _ = &p2;
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                backdrop_clicked = !card.contains(pos);
            }
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| add(ui, card));
    });
    backdrop_clicked
}

pub(super) fn title(ui: &Ui, card: Rect, text: &str, sub: Option<&str>, theme: &Theme) {
    let p = ui.painter();
    p.text(card.left_top() + Vec2::new(28.0, 26.0), Align2::LEFT_TOP, text, display(19.0), theme.text);
    if let Some(s) = sub {
        p.text(card.left_top() + Vec2::new(28.0, 58.0), Align2::LEFT_TOP, s, font(12.5), theme.text_dim);
    }
}

pub(super) fn close_button(ui: &mut Ui, card: Rect, theme: &Theme) -> bool {
    let r = Rect::from_center_size(Pos2::new(card.right() - 30.0, card.top() + 32.0), Vec2::splat(30.0));
    widgets::icon_button(ui, r, Id::new("modal-close"), Icon::Close, theme, true).clicked()
}

pub(super) fn wrapped(ui: &Ui, pos: Pos2, width: f32, text: &str, f: egui::FontId, color: Color32) -> f32 {
    let g = ui.painter().layout(text.to_string(), f, color, width);
    let h = g.size().y;
    ui.painter().galley(pos, g, color);
    h
}

impl App {
    pub fn modal_ui(&mut self, ctx: &egui::Context) {
        let Some(modal) = self.modal.take() else { return };
        let keep = match modal {
            Modal::Settings => self.settings_modal(ctx),
            Modal::Review(d) => self.review_modal(ctx, d),
            Modal::Deleting { session, job } => self.progress_modal(ctx, session, job),
            Modal::Error { title: t, message } => self.error_modal(ctx, t, message),
        };
        // a modal may have opened another one
        if self.modal.is_none() {
            self.modal = keep;
        }
    }

    fn error_modal(&mut self, ctx: &egui::Context, t: String, message: String) -> Option<Modal> {
        let theme = self.theme.clone();
        let mut close = false;
        let bd = modal_frame(ctx, self.modal_opened, Vec2::new(460.0, 220.0), &theme, |ui, card| {
            title(ui, card, &t, None, &theme);
            wrapped(ui, card.left_top() + Vec2::new(28.0, 66.0), card.width() - 56.0, &message, font(13.0), theme.text_dim);
            let b = Rect::from_min_size(Pos2::new(card.right() - 128.0, card.bottom() - 60.0), Vec2::new(100.0, 36.0));
            close = widgets::button(ui, b, Id::new("err-ok"), tr("OK"), None, BtnStyle::Primary, &theme).clicked();
        });
        if close || bd {
            None
        } else {
            Some(Modal::Error { title: t, message })
        }
    }

    fn settings_modal(&mut self, ctx: &egui::Context) -> Option<Modal> {
        let theme = self.theme.clone();
        let themes = self.themes.clone();
        let mut close = false;
        let mut new_theme: Option<String> = None;
        let mut s = self.settings.clone();
        let gl_error = self.gl_error.clone();
        let mut picker = self.lang_picker;
        let mut lang_btn = Rect::NOTHING;
        let mut new_lang: Option<String> = None;
        let mut scroll = self.settings_scroll;
        let mut content_h = self.settings_content_h;
        let bd = modal_frame(ctx, self.modal_opened, Vec2::new(620.0, 760.0), &theme, |ui, card| {
            title(ui, card, tr("Settings"), Some(tr("Appearance, sounds and behaviour.")), &theme);
            close = close_button(ui, card, &theme);
            let x0 = card.left() + 28.0;
            let w = card.width() - 56.0;
            // Scrollable middle: title and footer stay put.
            let body = Rect::from_min_max(Pos2::new(card.left(), card.top() + 88.0), Pos2::new(card.right(), card.bottom() - 66.0));
            let max_scroll = (content_h - body.height()).max(0.0);
            if ui.rect_contains_pointer(body) {
                scroll -= ui.input(|i| i.smooth_scroll_delta.y);
            }
            scroll = scroll.clamp(0.0, max_scroll);
            let mut end_y = 0.0;
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                let top = body.top() + 8.0 - scroll;
                let mut y = top;
                ui.painter().text(Pos2::new(x0, y), Align2::LEFT_TOP, tr("THEME"), bold(11.0), theme.text_faint);
                y += 20.0;
                let cols = 4;
                let gap = 10.0;
                let tw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
                let th = 76.0;
                for (k, t) in themes.iter().enumerate() {
                    let r = Rect::from_min_size(Pos2::new(x0 + (k % cols) as f32 * (tw + gap), y + (k / cols) as f32 * (th + gap)), Vec2::new(tw, th));
                    if theme_swatch(ui, r, t, t.name == theme.name, self.time).clicked() {
                        new_theme = Some(t.name.to_string());
                    }
                }
                y += ((themes.len() + cols - 1) / cols) as f32 * (th + gap) + 12.0;

                // language
                let lang_row = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, 44.0));
                {
                    let p = ui.painter();
                    p.text(Pos2::new(x0, lang_row.top() + 12.0), Align2::LEFT_CENTER, tr("Language"), bold(13.5), theme.text);
                    p.text(Pos2::new(x0, lang_row.top() + 30.0), Align2::LEFT_CENTER, tr("Automatic follows your system language"), font(11.5), theme.text_dim);
                }
                let current = if s.language == "auto" {
                    trf("Automatic ({language})", &[("language", &crate::i18n::lang(crate::i18n::current()).native)])
                } else {
                    crate::i18n::lang(&s.language).native.to_string()
                };
                let lb = Rect::from_min_size(Pos2::new(x0 + w - 220.0, lang_row.top() + 6.0), Vec2::new(220.0, 32.0));
                lang_btn = lb;
                if widgets::select(ui, lb, Id::new("lang-btn"), &current, picker, &theme).clicked() {
                    picker = !picker;
                }
                y += 50.0;

                // chart style: sunburst or treemap
                {
                    let p = ui.painter();
                    p.text(Pos2::new(x0, y + 12.0), Align2::LEFT_CENTER, tr("Chart style"), bold(13.5), theme.text);
                    p.text(Pos2::new(x0, y + 30.0), Align2::LEFT_CENTER, tr("Rings (sunburst) or nested boxes (treemap)"), font(11.5), theme.text_dim);
                }
                for (k, (value, label)) in [("sunburst", tr("Sunburst")), ("treemap", tr("Treemap"))].into_iter().enumerate() {
                    let r = Rect::from_min_size(Pos2::new(x0 + w - 220.0 + k as f32 * 112.0, y + 6.0), Vec2::new(108.0, 32.0));
                    let style = if s.chart_style == value { BtnStyle::Primary } else { BtnStyle::Subtle };
                    if widgets::button(ui, r, Id::new(("chart-style", k)), label, None, style, &theme).clicked() {
                        s.chart_style = value.to_string();
                    }
                }
                y += 50.0;

                let rows: [(&str, &str, u8); 4] = [
                    (tr("Sound effects"), tr("Plops, crunches and a little fanfare"), 0),
                    (tr("Shader effects"), tr("GPU-rendered, anti-aliased segments (turn off on very old GPUs)"), 1),
                    (tr("Watch for changes"), tr("Update the chart when files change on disk"), 2),
                    (tr("Stripe what can be cleaned"), tr("Caches, logs and leftovers that apps make again"), 7),
                ];
                for (label, sub, k) in rows {
                    let r = Rect::from_min_size(Pos2::new(x0, y), Vec2::new(w, 44.0));
                    let p = ui.painter();
                    p.text(Pos2::new(r.left(), r.top() + 12.0), Align2::LEFT_CENTER, label, bold(13.5), theme.text);
                    p.text(Pos2::new(r.left(), r.top() + 30.0), Align2::LEFT_CENTER, sub, font(11.5), theme.text_dim);
                    let tgl = Rect::from_center_size(Pos2::new(r.right() - 22.0, r.center().y), Vec2::new(44.0, 26.0));
                    let v = match k {
                        0 => &mut s.sound,
                        1 => &mut s.shader_fx,
                        2 => &mut s.watch_fs,
_=>&mut s.cleanup_stripes,
                    };
                    widgets::toggle(ui, tgl, Id::new(("set-toggle", k)), v, &theme);
                    y += 46.0;
                }
                let p = ui.painter();
                p.text(Pos2::new(x0, y + 12.0), Align2::LEFT_CENTER, tr("Chart depth"), bold(13.5), theme.text);
                p.text(Pos2::new(x0, y + 30.0), Align2::LEFT_CENTER, trf("{rings} rings — fewer is faster on old machines", &[("rings", &s.rings)]), font(11.5), theme.text_dim);
                let sr = Rect::from_min_size(Pos2::new(x0 + w - 200.0, y + 8.0), Vec2::new(200.0, 28.0));
                widgets::stepper(ui, sr, Id::new("rings"), &mut s.rings, 3, 9, &theme);
                y += 50.0;

y+=wrapped(ui,Pos2::new(x0,y),w,"Scans and fingerprints stay in memory. Only display, sound and monitoring preferences are saved. Network volumes and cloud-only files are skipped.",font(12.0),theme.text_dim)+12.0;
y+=wrapped(ui,Pos2::new(x0,y),w,"Read-only by default. Each move to Trash needs your approval. Duplicate removal also requires an identical copy to keep.",font(12.0),theme.text_dim)+10.0;
                // the legal notice the AGPL asks every interactive interface to show
                y += 6.0;
                ui.painter().line_segment([Pos2::new(x0, y), Pos2::new(x0 + w, y)], Stroke::new(1.0, with_alpha(theme.stroke, 0.5)));
                y += 14.0;
                let notice = format!("SquirrelDisk © 2023–{} Adileo Barone. {}", current_year(), tr("Free software under the GNU AGPL 3.0, distributed without warranty. Back up important files before deleting them."));
                y += wrapped(ui, Pos2::new(x0, y), w, &notice, font(11.5), theme.text_faint) + 6.0;
y+=wrapped(ui,Pos2::new(x0,y),w,"The full license is included in Contents/Resources/LICENSE.",font(11.5),theme.text_dim);

                end_y = y - top + 16.0;
            });
            content_h = end_y;
            if max_scroll > 0.0 {
                // soft fades hint that there is more
                let p = ui.painter();
                let bg = lerp_color(theme.surface, theme.bg_top, 0.3);
                if scroll > 1.0 {
                    let r = Rect::from_min_size(body.left_top(), Vec2::new(body.width() - 14.0, 18.0));
                    widgets::vgradient(p, r, bg, with_alpha(bg, 0.0));
                }
                if scroll < max_scroll - 1.0 {
                    let r = Rect::from_min_max(Pos2::new(body.left(), body.bottom() - 18.0), Pos2::new(body.right() - 14.0, body.bottom()));
                    widgets::vgradient(p, r, with_alpha(bg, 0.0), bg);
                }
                // custom scrollbar
                let track = Rect::from_min_max(Pos2::new(card.right() - 11.0, body.top() + 4.0), Pos2::new(card.right() - 6.0, body.bottom() - 4.0));
                let thumb_h = (track.height() * body.height() / content_h).max(28.0);
                let t = scroll / max_scroll;
                let thumb =
                    Rect::from_min_size(Pos2::new(track.left(), track.top() + (track.height() - thumb_h) * t), Vec2::new(track.width(), thumb_h));
                let resp = ui.interact(thumb.expand2(Vec2::new(4.0, 0.0)), Id::new("settings-scroll"), Sense::drag());
                if resp.dragged() {
                    scroll = (scroll + resp.drag_delta().y * max_scroll / (track.height() - thumb_h).max(1.0)).clamp(0.0, max_scroll);
                }
                let h = ui.ctx().animate_bool_with_time(Id::new("settings-scroll-h"), resp.hovered() || resp.dragged(), 0.12);
                let p = ui.painter();
                p.rect_filled(track, widgets::cr(3.0), with_alpha(theme.stroke, 0.35));
                p.rect_filled(thumb, widgets::cr(3.0), lerp_color(with_alpha(theme.text_faint, 0.8), theme.text_dim, h));
            }
            let y = card.bottom() - 62.0;
            let p = ui.painter();
            p.line_segment([Pos2::new(x0, y), Pos2::new(x0 + w, y)], Stroke::new(1.0, with_alpha(theme.stroke, 0.7)));
            let mut line = format!("SquirrelDisk Offline  ·  v{}", env!("CARGO_PKG_VERSION"));
            if let Some(e) = &gl_error {
                line = format!("{line}  ·  {}", trf("CPU renderer ({reason})", &[("reason", e)]));
            }
            let line = widgets::truncate(p, &line, &font(12.0), w);
            p.text(Pos2::new(x0, y + 26.0), Align2::LEFT_CENTER, line, font(12.0), theme.text_dim);
            if picker {
                // grid of languages drawn over the settings card
                let cols = 3;
                let (cw, ch) = ((w - 16.0) / cols as f32, 30.0);
                let n = crate::i18n::LANGS.len() + 1;
                let rows_n = n.div_ceil(cols);
                let pr = Rect::from_min_size(Pos2::new(x0, card.top() + 90.0), Vec2::new(w, rows_n as f32 * ch + 56.0));
                // a click anywhere else closes the picker
                if ui.input(|i| i.pointer.any_pressed()) {
                    if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                        if !pr.contains(pos) && !lang_btn.contains(pos) {
                            picker = false;
                        }
                    }
                }
                let p = ui.painter();
                widgets::shadow(p, pr, 12.0, 1.2, &theme);
                p.rect_filled(pr, widgets::cr(12.0), theme.surface_hi);
                p.rect_stroke(pr, widgets::cr(12.0), Stroke::new(1.0, theme.stroke), egui::StrokeKind::Inside);
                p.text(pr.left_top() + Vec2::new(14.0, 20.0), Align2::LEFT_CENTER, tr("Language"), bold(13.0), theme.text);
                let codes: Vec<(&str, String)> = std::iter::once(("auto", tr("Automatic").to_string()))
                    .chain(crate::i18n::LANGS.iter().map(|l| (l.code, l.native.to_string())))
                    .collect();
                for (k, (code, name)) in codes.iter().enumerate() {
                    let cell = Rect::from_min_size(
                        Pos2::new(pr.left() + 8.0 + (k % cols) as f32 * cw, pr.top() + 40.0 + (k / cols) as f32 * ch),
                        Vec2::new(cw - 4.0, ch - 4.0),
                    );
                    let id = Id::new(("lang", *code));
                    let resp = ui.interact(cell, id, Sense::click());
                    let selected = s.language == *code;
                    let h = ui.ctx().animate_bool_with_time(id, resp.hovered(), 0.08);
                    let p = ui.painter();
                    let fill = if selected { with_alpha(theme.accent, 0.35) } else { with_alpha(theme.surface, h) };
                    p.rect_filled(cell, widgets::cr(6.0), fill);
                    p.text(Pos2::new(cell.left() + 10.0, cell.center().y), Align2::LEFT_CENTER, name, font(13.0), theme.text);
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        new_lang = Some(code.to_string());
                        picker = false;
                    }
                }
            }
        });
        if picker != self.lang_picker {
            // native names need every script's font while the picker is open
            crate::ui::app::install_fonts(ctx, crate::i18n::current(), picker);
        }
        self.lang_picker = picker;
        self.settings_scroll = scroll;
        self.settings_content_h = content_h;
        if let Some(code) = new_lang {
            s.language = code.clone();
            self.set_language(ctx, &code);
            self.sfx(Sfx::Blip);
        }
        if s.sound && !self.settings.sound {
            self.settings.sound = true;
            self.sfx(Sfx::Plop);
        }
        let rings_changed = s.rings != self.settings.rings;
        if rings_changed {
            self.sfx(Sfx::Blip);
        }
        if let Some(n) = new_theme {
            s.theme = n.clone();
            self.theme = super::theme::by_name(&n);
            self.sfx(Sfx::Blip);
        }
        if !s.sound {
            if let Some(snd) = self.sounds.as_mut() {
                snd.close();
            }
        }
        let changed = serde_json::to_string(&s).ok() != serde_json::to_string(&self.settings).ok();
        if s.watch_fs && !self.settings.watch_fs {
            for session in &mut self.sessions {
                if session.was_done
                    && !session.progress.cancelled()
                    && session.source().is_local()
                    && session.progress.error.lock().unwrap().is_none()
                {
                    let root = session.tree.read().unwrap().root_path.clone();
                    session.watch = crate::watch::FsWatch::new(root.as_ref());
                }
            }
        }
        self.settings = s;
        if changed {
            self.settings.save();
        }
        if close || bd {
            None
        } else {
            Some(Modal::Settings)
        }
    }

    pub(super) fn review(&mut self, session: Option<usize>, selection: Selection) {
        if self.modal.is_some() || crate::scan::demo::enabled() {
            return;
        }
        let (tx, pending) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Review::prepare(selection, &stop));
        });
        self.open_modal(Modal::Review(ReviewDialog { session, pending, review: None, cancel, enabled: false }));
    }
    fn review_modal(&mut self, ctx: &egui::Context, mut d: ReviewDialog) -> Option<Modal> {
        if d.review.is_none() {
            match d.pending.try_recv() {
                Ok(r) => d.review = Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(70)),
                Err(_) => return Some(Modal::Error { title: "Cleanup stopped".into(), message: "Could not review the selection.".into() }),
            }
        }
        let theme = &self.theme;
        let mut close = false;
        let mut confirm = false;
        let bd = modal_frame(ctx, self.modal_opened, Vec2::new(690.0, 540.0), theme, |ui, card| {
            let count = d.review.as_ref().map_or(0, Review::count);
            let subtitle = if d.session.is_none() {
                "Each file must match the retained copy byte for byte."
            } else {
                "Folders include all their contents. Trash retains files until emptied."
            };
            title(ui, card, &format!("Review before moving to Trash  ·  {count}"), Some(subtitle), theme);
            let body = card.shrink2(Vec2::new(28.0, 100.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                egui::ScrollArea::vertical().id_salt("review-items").max_height(body.height()).show(ui, |ui| {
                    if let Some(r) = &d.review {
                        if count == 0 {
                            ui.colored_label(theme.warn, "No eligible files. Nothing will be moved.");
                        }
                        for text in r.lines() {
                            ui.add(egui::Label::new(egui::RichText::new(text).color(theme.text)).wrap());
                            ui.separator();
                        }
                    } else {
                        ui.colored_label(theme.text, "Checking files and protected folders…");
                    }
                });
            });
            if count > 0 {
                let check = Rect::from_min_size(Pos2::new(body.left(), card.bottom() - 92.0), Vec2::new(body.width(), 24.0));
                widgets::checkbox(
                    ui,
                    check,
                    Id::new("allow-trash"),
                    &mut d.enabled,
                    "Allow this move to Trash after reviewing the paths above",
                    theme,
                );
            }
            let b = Rect::from_min_size(Pos2::new(body.right() - 170.0, card.bottom() - 56.0), Vec2::new(170.0, 36.0));
            close = widgets::button(ui, b.translate(Vec2::new(-184.0, 0.0)), Id::new("cancel-trash"), tr("Cancel"), None, BtnStyle::Subtle, theme)
                .clicked();
            confirm = widgets::button_ex(
                ui,
                b,
                Id::new("confirm-trash"),
                tr("Move to Trash"),
                Some(Icon::Trash),
                BtnStyle::Danger,
                theme,
                d.enabled && count > 0,
            )
            .clicked();
        });
        if close || bd || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return None;
        }
        if confirm {
            let approved = d.review.take()?.confirm(d.enabled, confirm)?;
            let session = d.session;
            let slot = match session {
                Some(si) => &mut self.sessions.get_mut(si)?.delete,
                None => &mut self.dupes.as_mut()?.removing,
            };
            if slot.is_some() {
                return None;
            }
            let job = approved.start();
            *slot = Some(job.clone());
            return Some(Modal::Deleting { session, job });
        }
        Some(Modal::Review(d))
    }
    fn progress_modal(&mut self, ctx: &egui::Context, session: Option<usize>, job: Arc<DeleteProgress>) -> Option<Modal> {
        let theme = &self.theme;
        let finished = job.finished.load(Ordering::Acquire);
        let mut close = false;
        modal_frame(ctx, self.modal_opened, Vec2::new(600.0, 390.0), theme, |ui, card| {
            let done = job.done.load(Ordering::Relaxed);
            let total = job.total.load(Ordering::Relaxed);
            let errors = job.errors.lock().unwrap();
            let moved = done.saturating_sub(errors.len() as u64);
            let sub = format!("{moved} of {total} moved  ·  {} in Trash", fmt_size(job.freed.load(Ordering::Relaxed)));
            title(ui, card, if finished { "Trash summary" } else { "Checking and moving files…" }, Some(&sub), theme);
            let body = card.shrink2(Vec2::new(28.0, 100.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                egui::ScrollArea::vertical().max_height(body.height()).show(ui, |ui| {
                    if job.cancel.load(Ordering::Relaxed) {
                        ui.colored_label(theme.warn, "Stopped. Previous moves remain in Trash.");
                    }
                    for e in errors.iter() {
                        ui.colored_label(theme.warn, e);
                    }
                    ui.colored_label(theme.text_dim, "Use Finder to restore items from Trash. Space stays in use until Trash is emptied.");
                });
            });
            let b = Rect::from_min_size(Pos2::new(body.right() - 140.0, card.bottom() - 64.0), Vec2::new(140.0, 36.0));
            if widgets::button(ui, b, Id::new("trash-finish"), if finished { tr("Close") } else { tr("Stop") }, None, BtnStyle::Primary, theme)
                .clicked()
            {
                if finished {
                    close = true;
                } else {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        if close {
            if let Some(si) = session {
                if let Some(c) = self.cleanup.as_mut() {
                    c.reset();
                }
                let s = self.sessions.get_mut(si)?;
                let mut t = s.tree.write().unwrap();
                for id in job.completed.lock().unwrap().drain(..) {
                    t.remove(id);
                }
                s.collector.retain(|&id| t.is_alive(id));
                s.delete = None;
            } else if let Some(d) = &mut self.dupes {
                d.poll();
                d.removing = None;
            }
            return None;
        }
        Some(Modal::Deleting { session, job })
    }
}

/// Mini preview of a theme: its background with a tiny sunburst.
fn theme_swatch(ui: &mut Ui, r: Rect, t: &Theme, selected: bool, time: f64) -> egui::Response {
    let id = Id::new(("swatch", t.name));
    let resp = ui.interact(r, id, Sense::click());
    let h = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered(), 0.12);
    let s = ui.ctx().animate_bool_with_time(id.with("s"), selected, 0.15);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let p = ui.painter();
    let rr = r.translate(Vec2::new(0.0, -2.0 * h));
    p.rect_filled(rr, cr(12.0), lerp_color(t.bg_top, t.bg_bottom, 0.5));
    let c = Pos2::new(rr.left() + 32.0, rr.top() + 30.0);
    let spin = if h > 0.0 { (time as f32 * 0.8) * h } else { 0.0 };
    let n = 10;
    for ring in 0..2 {
        let (r0, r1) = (7.0 + ring as f32 * 7.0, 13.0 + ring as f32 * 7.0);
        for i in 0..n {
            let a0 = spin + TAU * i as f32 / n as f32 + 0.03;
            let a1 = spin + TAU * (i + 1) as f32 / n as f32 - 0.03;
            let col = t.segment_color(i as f32 / n as f32, ring + 1, false);
            let mut pts = Vec::new();
            for k in 0..=6 {
                let a = a0 + (a1 - a0) * k as f32 / 6.0;
                pts.push(c + Vec2::angled(a) * r1);
            }
            for k in (0..=6).rev() {
                let a = a0 + (a1 - a0) * k as f32 / 6.0;
                pts.push(c + Vec2::angled(a) * r0);
            }
            // non-convex: draw as two triangles fan per step
            for k in 0..6 {
                let q = vec![pts[k], pts[k + 1], pts[13 - k - 1], pts[13 - k]];
                p.add(Shape::convex_polygon(q, col, Stroke::NONE));
            }
        }
    }
    p.circle_filled(c, 6.5, t.surface);
    // fake UI lines
    for k in 0..3 {
        let y = rr.top() + 18.0 + k as f32 * 10.0;
        p.rect_filled(
            Rect::from_min_size(Pos2::new(rr.left() + 62.0, y), Vec2::new(rr.width() - 76.0 - k as f32 * 8.0, 4.0)),
            cr(2.0),
            with_alpha(t.text_dim, 0.5),
        );
    }
    p.text(Pos2::new(rr.left() + 10.0, rr.bottom() - 13.0), Align2::LEFT_CENTER, t.name, bold(11.5), t.text);
    p.rect_stroke(
        rr,
        cr(12.0),
        Stroke::new(1.0 + 1.5 * s, lerp_color(with_alpha(t.stroke, 0.8), t.accent, s.max(h * 0.5))),
        egui::StrokeKind::Inside,
    );
    resp
}

/// This year, for the copyright line (from the clock, so it never goes stale).
fn current_year() -> i64 {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64 / 86_400).unwrap_or(0);
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + if m <= 2 { 1 } else { 0 }
}
