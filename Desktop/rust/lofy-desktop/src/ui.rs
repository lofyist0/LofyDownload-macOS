use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Key, Layout, Margin, Mesh, Pos2, Rect, Response,
    RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2, ViewportCommand,
};
use lofy_bridge_core::Order;
use lofy_core::{channel, home_dir, valid_url, CancelToken, Job, ReleaseNote};

use crate::effects::HashiraEffects;
use crate::runtime::{
    handle_after_update, load_auto_update, load_destination, save_destination, save_updates,
    spawn_update_check, spawn_update_install, DownloadEvent, DownloadManager, UpdateEvent,
};
use crate::themes::{
    colorhunt_swatches, compute_palette, crop_banner, crop_portrait, load_appearance,
    save_appearance, theme_panel_color, theme_swatch_color, waveform_bars, ThemePalette,
    ANIME_THEME_COUNT, CLASSIC_THEME_INDEX, COLORHUNT_START_INDEX, THEME_COUNT, THEME_ELEMENTS,
    THEME_NAMES,
};

const MODE_NAMES: [&str; 3] = ["Video", "Audio", "Image"];
const URL_HINTS: [&str; 3] = [
    "Paste a video link here",
    "Paste a music or video link",
    "Paste an image or public post link",
];
const VIDEO_OPTIONS: [&str; 6] = ["Best", "2160", "1440", "1080", "720", "480"];
const AUDIO_OPTIONS: [&str; 5] = ["MP3", "WAV", "M4A", "FLAC", "Opus"];
const IMAGE_OPTIONS: [&str; 1] = ["Original"];

const TITLE_TEXT_COLOR: Color32 = Color32::from_rgb(0xFF, 0xFB, 0xFF);
const SUBTITLE_TEXT_COLOR: Color32 = Color32::from_rgb(0xD5, 0xD5, 0xE1);
const BODY_TEXT_COLOR: Color32 = Color32::from_rgb(0xF7, 0xF6, 0xFF);
const BUTTON_TEXT_COLOR: Color32 = Color32::from_rgb(0xE0, 0xDD, 0xEB);
const ERROR_TEXT_COLOR: Color32 = Color32::from_rgb(0xFF, 0xAD, 0xBF);

struct DownloadRow {
    id: String,
    url: String,
    folder: PathBuf,
    tag: String,
    title: String,
    tooltip: Option<String>,
    status: String,
    progress: f32,
    indeterminate: bool,
    done: bool,
    ok: bool,
    cancelling: bool,
    cancel_token: CancelToken,
}

/// Pure Rust `egui`/`eframe` desktop application matching `App.cs`, `View.xaml`, and `Updates.cs`.
pub struct LofyApp {
    args: Vec<String>,
    home: PathBuf,
    appearance_path: PathBuf,
    pref_path: PathBuf,
    updates_path: PathBuf,

    theme: usize,
    accent: i32,
    palette: ThemePalette,
    effects: HashiraEffects,
    last_effect_frame: Instant,
    banner_textures: [Option<TextureHandle>; 9],
    portrait_textures: [Option<TextureHandle>; 9],
    waveform: Vec<(f32, f32, f32, f32)>,

    mode_idx: usize,
    choices: [String; 3],
    url_text: String,
    focus_url: bool,
    select_all_url: bool,
    folder: PathBuf,

    downloads: DownloadManager,
    download_rx: mpsc::Receiver<DownloadEvent>,
    rows: Vec<DownloadRow>,

    show_settings: bool,
    repo: String,
    automatic: bool,
    auto_flag: Arc<AtomicBool>,
    idle_for_auto: Arc<AtomicBool>,
    checking_updates: bool,
    update_status: String,
    changes_text: String,
    update_rx: mpsc::Receiver<UpdateEvent>,
    update_tx: mpsc::Sender<UpdateEvent>,

    pending_update: Option<(ReleaseNote, String)>,
    show_whats_new: bool,
    confirm_exit: bool,
    info_modal: Option<(String, String)>,
    exiting: bool,

    did_first_frame: bool,
    last_inbox_poll: Instant,
}

impl LofyApp {
    /// Creates and initializes `LofyApp` from saved preferences and CLI arguments.
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<String>) -> Self {
        configure_fonts(&cc.egui_ctx);

        #[cfg(target_os = "macos")]
        {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(parent) = exe.parent() {
                    if parent.join("LofyBridge").exists() {
                        let _ = lofy_bridge_core::install_host(
                            parent,
                            &lofy_bridge_core::DEFAULT_REG_KEYS,
                        );
                    }
                }
            }
        }

        let home = home_dir();
        let appearance_path = home.join("appearance.txt");
        let pref_path = home.join("destination.txt");
        let updates_path = home.join("updates.txt");

        let (theme, accent) = load_appearance(&appearance_path);
        let palette = compute_palette(theme, accent);
        let folder = load_destination(&pref_path);
        let automatic = load_auto_update(&updates_path);
        #[cfg(windows)]
        let repo = channel::REPOSITORY.to_owned();
        #[cfg(not(windows))]
        let repo = channel::MACOS_REPOSITORY.to_owned();
        let changes_text = format!("Version {}\n\n{}", channel::VERSION, channel::NOTES);
        let update_status = if repo.is_empty() {
            "Enter the publisher's GitHub repository to enable updates.".to_owned()
        } else {
            "Checks on launch when automatic updates are enabled.".to_owned()
        };

        let (downloads, download_rx) = DownloadManager::new();
        let (update_tx, update_rx) = mpsc::channel();

        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(BODY_TEXT_COLOR);
        visuals.panel_fill = palette.base;
        cc.egui_ctx.set_visuals(visuals);

        Self {
            args,
            home,
            appearance_path,
            pref_path,
            updates_path,
            theme,
            accent,
            palette,
            effects: HashiraEffects::new(theme),
            last_effect_frame: Instant::now(),
            banner_textures: std::array::from_fn(|_| None),
            portrait_textures: std::array::from_fn(|_| None),
            waveform: waveform_bars(),
            mode_idx: 0,
            choices: ["Best".to_owned(), "MP3".to_owned(), "Original".to_owned()],
            url_text: String::new(),
            focus_url: false,
            select_all_url: false,
            folder,
            downloads,
            download_rx,
            rows: Vec::new(),
            show_settings: false,
            repo,
            automatic,
            auto_flag: Arc::new(AtomicBool::new(automatic)),
            idle_for_auto: Arc::new(AtomicBool::new(true)),
            checking_updates: false,
            update_status,
            changes_text,
            update_rx,
            update_tx,
            pending_update: None,
            show_whats_new: false,
            confirm_exit: false,
            info_modal: None,
            exiting: false,
            did_first_frame: false,
            last_inbox_poll: Instant::now()
                .checked_sub(Duration::from_millis(300))
                .unwrap_or_else(Instant::now),
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context, pick: usize, custom: i32, save: bool) {
        self.theme = pick.min(THEME_COUNT - 1);
        self.accent = custom.clamp(-1, (THEME_COUNT - 1) as i32);
        self.palette = compute_palette(self.theme, self.accent);
        self.effects.set_theme(self.theme);

        let mut visuals = ctx.style().visuals.clone();
        visuals.override_text_color = Some(BODY_TEXT_COLOR);
        visuals.panel_fill = self.palette.base;
        visuals.selection.bg_fill = self.palette.accent;
        ctx.set_visuals(visuals);

        if save && save_appearance(&self.appearance_path, self.theme, self.accent).is_err() {
            self.info_modal = Some((
                "LofyDownloader".to_owned(),
                "Applied for this session. Could not save appearance.".to_owned(),
            ));
        }
    }

    fn banner_texture(&mut self, ctx: &egui::Context, theme_idx: usize) -> Option<TextureHandle> {
        if theme_idx >= 9 {
            return None;
        }
        if self.banner_textures[theme_idx].is_none() {
            if let Some(img) = crop_banner(theme_idx) {
                let handle = ctx.load_texture(
                    format!("hashira_banner_{theme_idx}"),
                    img,
                    TextureOptions::LINEAR,
                );
                self.banner_textures[theme_idx] = Some(handle);
            }
        }
        self.banner_textures[theme_idx].clone()
    }

    fn portrait_texture(&mut self, ctx: &egui::Context, theme_idx: usize) -> Option<TextureHandle> {
        if theme_idx >= 9 {
            return None;
        }
        if self.portrait_textures[theme_idx].is_none() {
            if let Some(img) = crop_portrait(theme_idx) {
                let handle = ctx.load_texture(
                    format!("hashira_portrait_{theme_idx}"),
                    img,
                    TextureOptions::LINEAR,
                );
                self.portrait_textures[theme_idx] = Some(handle);
            }
        }
        self.portrait_textures[theme_idx].clone()
    }

    fn trigger_update_check(&mut self, manual: bool) {
        if self.checking_updates
            || self.exiting
            || !ReleaseNote::valid_repo(&self.repo)
            || (!manual && !self.automatic)
        {
            return;
        }
        self.checking_updates = true;
        self.update_status = "Checking GitHub Releases…".to_owned();
        spawn_update_check(
            manual,
            self.repo.clone(),
            self.home.clone(),
            Arc::clone(&self.auto_flag),
            Arc::clone(&self.idle_for_auto),
            self.downloads.active_count_handle(),
            self.update_tx.clone(),
        );
    }

    fn add_download(&mut self, raw_link: &str) {
        self.add_download_order(raw_link, None, None, BTreeMap::new());
    }

    fn add_download_order(
        &mut self,
        raw_link: &str,
        referrer: Option<String>,
        title: Option<String>,
        headers: BTreeMap<String, String>,
    ) {
        let link = raw_link.trim();
        if !valid_url(link) || link.chars().any(char::is_whitespace) {
            self.info_modal = Some((
                "LofyDownloader".to_owned(),
                "Paste one complete HTTP or HTTPS link.".to_owned(),
            ));
            return;
        }

        let mode_name = MODE_NAMES[self.mode_idx];
        let job_mode = if self.mode_idx == 1 {
            self.choices[1].clone()
        } else {
            mode_name.to_owned()
        };
        let tag = make_tag(self.mode_idx, &self.choices[0], &job_mode);
        let host = extract_host(link);
        let display_label = match title.as_deref().map(str::trim) {
            Some(t) if !t.is_empty() => t.to_owned(),
            _ => host,
        };
        let mut job = Job::new(link, job_mode, &self.folder, &self.choices[0]);
        job.referrer = referrer.filter(|r| valid_url(r));
        job.title = title;
        job.headers = headers;
        let job_id = job.id.clone();

        self.url_text.clear();
        let cancel_token = self.downloads.enqueue(job);

        self.rows.insert(
            0,
            DownloadRow {
                id: job_id,
                url: link.to_owned(),
                folder: self.folder.clone(),
                tag: tag.clone(),
                title: format!("{display_label}   /   {tag}"),
                tooltip: None,
                status: "Queued".to_owned(),
                progress: 0.0,
                indeterminate: false,
                done: false,
                ok: false,
                cancelling: false,
                cancel_token,
            },
        );
    }

    fn poll_download_events(&mut self) {
        while let Ok(event) = self.download_rx.try_recv() {
            match event {
                DownloadEvent::Started { job_id } => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == job_id) {
                        if !row.done {
                            row.status = "Connecting…".to_owned();
                            row.indeterminate = true;
                        }
                    }
                }
                DownloadEvent::Progress {
                    job_id,
                    percent,
                    detail,
                } => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == job_id) {
                        if !row.done {
                            row.indeterminate = percent < 0;
                            row.progress = (percent.clamp(0, 100) as f32) / 100.0;
                            let prefix = if percent >= 99 {
                                "Processing…".to_owned()
                            } else if percent < 0 {
                                "Downloading…".to_owned()
                            } else {
                                format!("{percent}%")
                            };
                            row.status = format!("{prefix}    {detail}");
                        }
                    }
                }
                DownloadEvent::Finished { job_id, file_path } => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == job_id) {
                        let name = file_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| file_path.display().to_string());
                        let bytes = fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);
                        let mb = format_mb(bytes);
                        row.title = name;
                        row.tooltip = Some(file_path.display().to_string());
                        row.status = format!("Saved   ·   {}   ·   {mb} MB", row.tag);
                        row.progress = 1.0;
                        row.indeterminate = false;
                        row.ok = true;
                        row.done = true;
                        row.cancelling = false;
                    }
                }
                DownloadEvent::Failed {
                    job_id,
                    error,
                    cancelled,
                } => {
                    if let Some(row) = self.rows.iter_mut().find(|r| r.id == job_id) {
                        row.status = if cancelled {
                            "Cancelled".to_owned()
                        } else {
                            error
                        };
                        row.indeterminate = false;
                        row.ok = false;
                        row.done = true;
                        row.cancelling = false;
                    }
                }
            }
        }
    }

    fn poll_update_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.update_rx.try_recv() {
            match event {
                UpdateEvent::Status(msg) => {
                    let finished = msg.starts_with("You're up to date")
                        || msg.starts_with("Update skipped.")
                        || msg.starts_with("Previous update rolled back.");
                    if finished {
                        self.checking_updates = false;
                    }
                    self.update_status = msg;
                }
                UpdateEvent::AvailablePrompt { note, changes } => {
                    self.changes_text = changes.clone();
                    self.pending_update = Some((note, changes));
                }
                UpdateEvent::LaunchUpgradeAndExit => {
                    self.exiting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                UpdateEvent::Finished => {
                    self.checking_updates = false;
                }
            }
        }
        if !self.automatic && self.update_status.starts_with("Ready.") {
            self.checking_updates = false;
        }
    }

    fn poll_inbox(&mut self, ctx: &egui::Context) {
        if self.exiting
            || self.downloads.active_count() >= 40
            || self.last_inbox_poll.elapsed() < Duration::from_millis(300)
        {
            return;
        }
        self.last_inbox_poll = Instant::now();
        let Ok(inbox) = Order::inbox() else {
            return;
        };

        let mut accepted = false;
        Order::poll(&inbox, |o| {
            if self.exiting || self.downloads.active_count() >= 40 {
                return false;
            }
            let idx = match o.kind.as_str() {
                "Video" => 0,
                "Audio" => 1,
                _ => 2,
            };
            let prior = self.mode_idx;
            let old_choice = self.choices[idx].clone();
            let draft = self.url_text.clone();

            self.choices[idx] = o.option;
            self.mode_idx = idx;
            self.add_download_order(&o.url, o.referrer, o.title, o.headers);
            self.choices[idx] = old_choice;
            self.mode_idx = prior;
            self.url_text = draft;
            accepted = true;
            true
        });

        if accepted {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    fn handle_keyboard_and_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.exiting {
            if self.downloads.active_count() > 0 {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.confirm_exit = true;
            } else {
                self.exiting = true;
            }
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.confirm_exit {
                self.confirm_exit = false;
            } else if self.pending_update.is_some() {
                if let Some((note, _)) = self.pending_update.take() {
                    self.update_status = format!("Available: {}", note.version);
                    self.checking_updates = false;
                }
            } else if self.show_whats_new {
                self.show_whats_new = false;
            } else if self.info_modal.is_some() {
                self.info_modal = None;
            } else if self.show_settings {
                self.show_settings = false;
            }
        }
    }

    fn open_folder_explorer(&mut self, path: &Path) {
        if let Err(err) = fs::create_dir_all(path) {
            self.info_modal = Some(("LofyDownloader".to_owned(), err.to_string()));
            return;
        }
        let opener = if cfg!(windows) {
            "explorer.exe"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(err) = Command::new(opener).arg(path).spawn() {
            self.info_modal = Some(("LofyDownloader".to_owned(), err.to_string()));
        }
    }

    fn pick_destination_folder(&mut self) {
        if let Some(picked) = rfd::FileDialog::new()
            .set_directory(&self.folder)
            .set_title("Choose download folder")
            .pick_folder()
        {
            self.folder = picked;
            if save_destination(&self.pref_path, &self.folder).is_err() {
                self.info_modal = Some((
                    "LofyDownloader".to_owned(),
                    "Folder selected for this session only.".to_owned(),
                ));
            }
        }
    }

    fn render_main(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let palette = self.palette;
        let container_rect = ui.available_rect_before_wrap();

        // Background banner spanning header + top edge of card (anime themes 0..9).
        if self.theme < ANIME_THEME_COUNT {
            if let Some(tex) = self.banner_texture(ctx, self.theme) {
                let hero_rect = Rect::from_min_size(
                    Pos2::new(container_rect.left(), container_rect.top() - 28.0),
                    Vec2::new(container_rect.width() + 35.0, 205.0),
                );
                let tex_size = tex.size_vec2();
                let aspect = if tex_size.y > 0.0 {
                    tex_size.x / tex_size.y
                } else {
                    4.0
                };
                let draw_h = hero_rect.height();
                let draw_w = (draw_h * aspect).max(hero_rect.width());
                let draw_rect = Rect::from_min_size(
                    Pos2::new(hero_rect.right() - draw_w, hero_rect.top()),
                    Vec2::new(draw_w, draw_h),
                );
                let clipped = ui.painter().with_clip_rect(Rect::from_min_size(
                    container_rect.min,
                    Vec2::new(container_rect.width(), 205.0),
                ));
                clipped.image(
                    tex.id(),
                    draw_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                // Left-side base fade so title stays crisp over bright banners.
                let mask_rect = Rect::from_min_size(
                    container_rect.min,
                    Vec2::new((container_rect.width() * 0.56).max(260.0), 140.0),
                );
                paint_horizontal_fade(&clipped, mask_rect, palette.base);
            }
        }

        // Header (108px)
        let (header_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 108.0), Sense::hover());
        self.render_header(ui, header_rect);

        // Main Card
        egui::Frame::new()
            .fill(palette.panel)
            .stroke(Stroke::new(1.0_f32, palette.edge))
            .corner_radius(CornerRadius::same(19))
            .inner_margin(Margin::same(22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.render_main_card(ui);
            });

        // Downloads header (64px)
        ui.add_space(4.0);
        let (dl_header_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
        let mut dl_header_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(dl_header_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        dl_header_ui.label(
            RichText::new("Downloads")
                .font(font_semibold(18.0))
                .color(BODY_TEXT_COLOR),
        );
        dl_header_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let open_resp = styled_button(
                ui,
                "Open folder",
                palette.raised,
                BUTTON_TEXT_COLOR,
                13.0,
                Vec2::new(13.0, 7.0),
                None,
            );
            if open_resp.clicked() {
                let target = self.folder.clone();
                self.open_folder_explorer(&target);
            }
        });

        // Scrollable queue
        let bottom_pad = 18.0;
        let scroll_h = (ui.available_height() - bottom_pad).max(110.0);
        egui::ScrollArea::vertical()
            .max_height(scroll_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.rows.is_empty() {
                    self.render_empty_queue(ui);
                } else {
                    self.render_queue_rows(ui, ctx);
                }
            });
    }

    fn render_header(&mut self, ui: &mut egui::Ui, header_rect: Rect) {
        let palette = self.palette;

        // Waveform header art for non-anime themes (Classic + ColorHunt).
        if self.theme >= ANIME_THEME_COUNT {
            let art_origin = Pos2::new(
                header_rect.right() - 64.0 - 236.0,
                header_rect.center().y - 85.0 * 0.5,
            );
            let painter = ui.painter().with_clip_rect(header_rect);
            for &(left, top, height, opacity) in &self.waveform {
                let bar_rect = Rect::from_min_size(
                    Pos2::new(art_origin.x + left, art_origin.y + top),
                    Vec2::new(2.5, height),
                );
                let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                let color = Color32::from_rgba_unmultiplied(
                    palette.accent.r(),
                    palette.accent.g(),
                    palette.accent.b(),
                    alpha,
                );
                painter.rect_filled(bar_rect, CornerRadius::same(2), color);
            }
        }

        // Title & subtitle on the left
        let title_pos = Pos2::new(header_rect.left() + 3.0, header_rect.center().y - 24.0);
        let painter = ui.painter();
        let font_title = font_bold(27.0);
        let shadow_color = Color32::from_rgba_unmultiplied(0, 0, 0, 199);

        let lofy_galley =
            painter.layout_no_wrap("Lofy".to_owned(), font_title.clone(), TITLE_TEXT_COLOR);
        let dl_galley =
            painter.layout_no_wrap("Downloader".to_owned(), font_title.clone(), palette.accent);
        let shadow_lofy =
            painter.layout_no_wrap("Lofy".to_owned(), font_title.clone(), shadow_color);
        let shadow_dl = painter.layout_no_wrap("Downloader".to_owned(), font_title, shadow_color);

        let lofy_w = lofy_galley.size().x;
        let dl_pos = Pos2::new(title_pos.x + lofy_w, title_pos.y);

        painter.galley(title_pos + Vec2::new(1.5, 2.5), shadow_lofy, shadow_color);
        painter.galley(dl_pos + Vec2::new(1.5, 2.5), shadow_dl, shadow_color);
        painter.galley(title_pos, lofy_galley, TITLE_TEXT_COLOR);
        painter.galley(dl_pos, dl_galley, palette.accent);

        painter.text(
            Pos2::new(title_pos.x + 1.0, title_pos.y + 33.0),
            egui::Align2::LEFT_TOP,
            "Download anything",
            FontId::proportional(13.0),
            SUBTITLE_TEXT_COLOR,
        );

        // Settings gear button (38x38) on the right
        let gear_rect = Rect::from_center_size(
            Pos2::new(header_rect.right() - 19.0, header_rect.center().y),
            Vec2::splat(38.0),
        );
        let mut gear_ui = ui.new_child(egui::UiBuilder::new().max_rect(gear_rect));
        let resp = gear_ui.allocate_rect(gear_rect, Sense::click());
        let alpha = hover_press_alpha(&resp);
        gear_ui.painter().rect_filled(
            gear_rect,
            CornerRadius::same(9),
            apply_alpha(palette.raised, alpha),
        );
        draw_gear_icon(
            gear_ui.painter(),
            gear_rect.center(),
            9.0,
            apply_alpha(palette.accent, alpha),
        );
        if resp.on_hover_text("Settings").clicked() {
            self.show_settings = true;
        }
    }

    fn render_main_card(&mut self, ui: &mut egui::Ui) {
        let palette = self.palette;

        // 3 Mode tabs
        let total_w = ui.available_width();
        let tab_gap = 8.0;
        let tab_w = (total_w - tab_gap * 2.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tab_gap;
            for (idx, name) in MODE_NAMES.iter().enumerate() {
                let active = self.mode_idx == idx;
                let bg = if active {
                    palette.tab_on
                } else {
                    palette.tab_off
                };
                let fg = if active {
                    palette.selected
                } else {
                    palette.tab_label
                };
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(tab_w, 43.0), Sense::click());
                let alpha = hover_press_alpha(&resp);
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(9), apply_alpha(bg, alpha));
                draw_tab_content(ui.painter(), rect, idx, name, apply_alpha(fg, alpha));
                if resp.clicked() {
                    self.mode_idx = idx;
                }
            }
        });

        ui.add_space(20.0);

        // URL input bar
        let mut submitted_via_enter = false;
        egui::Frame::new()
            .fill(palette.field)
            .stroke(Stroke::new(1.0_f32, palette.edge))
            .corner_radius(CornerRadius::same(11))
            .inner_margin(Margin {
                left: 14,
                right: 6,
                top: 6,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(Vec2::new(20.0, 26.0), Sense::hover());
                    draw_link_icon(ui.painter(), icon_rect.center(), palette.accent);

                    let paste_w = 64.0;
                    let edit_w = (ui.available_width() - paste_w - 10.0).max(120.0);
                    let edit = egui::TextEdit::singleline(&mut self.url_text)
                        .hint_text(
                            RichText::new(URL_HINTS[self.mode_idx])
                                .color(palette.muted)
                                .size(14.0),
                        )
                        .text_color(Color32::WHITE)
                        .frame(false)
                        .desired_width(edit_w);
                    let edit_resp = ui.add_sized(Vec2::new(edit_w, 28.0), edit);

                    if self.focus_url {
                        edit_resp.request_focus();
                        self.focus_url = false;
                    }
                    if self.select_all_url {
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_resp.id)
                        {
                            let ccursor = egui::text::CCursor::new(self.url_text.chars().count());
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    ccursor,
                                )));
                            state.store(ui.ctx(), edit_resp.id);
                        }
                        self.select_all_url = false;
                    }
                    if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submitted_via_enter = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let paste_resp = styled_button(
                            ui,
                            "Paste",
                            palette.tint,
                            palette.accent,
                            14.0,
                            Vec2::new(15.0, 8.0),
                            None,
                        );
                        if paste_resp.clicked() {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                if let Ok(text) = cb.get_text() {
                                    self.url_text = text.trim().to_owned();
                                }
                            }
                            self.focus_url = true;
                        }
                    });
                });
            });

        if submitted_via_enter && !self.has_modal_open() {
            let link = self.url_text.clone();
            self.add_download(&link);
        }

        ui.add_space(17.0);

        // Quality / Format chip row
        ui.horizontal(|ui| {
            let label_text = if self.mode_idx == 0 {
                "Quality"
            } else {
                "Format"
            };
            ui.add_sized(
                Vec2::new(82.0, 28.0),
                egui::Label::new(RichText::new(label_text).size(14.0).color(palette.muted)),
            );
            ui.spacing_mut().item_spacing.x = 6.0;

            let options: &[&str] = match self.mode_idx {
                0 => &VIDEO_OPTIONS,
                1 => &AUDIO_OPTIONS,
                _ => &IMAGE_OPTIONS,
            };

            for &opt in options {
                let display = if self.mode_idx == 0 && opt != "Best" {
                    format!("{opt}p")
                } else {
                    opt.to_owned()
                };
                let active = self.choices[self.mode_idx] == opt;
                let bg = if active { palette.tint } else { palette.raised };
                let fg = if active {
                    palette.selected
                } else {
                    palette.muted
                };
                if styled_button(ui, &display, bg, fg, 13.0, Vec2::new(13.0, 7.0), None).clicked() {
                    self.choices[self.mode_idx] = opt.to_owned();
                }
            }

            if self.mode_idx == 2 {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Direct image or post preview")
                        .size(14.0)
                        .color(palette.muted),
                );
            }
        });

        ui.add_space(17.0);

        // Gradient Download button (48px high)
        let action_label = format!("Download {}", MODE_NAMES[self.mode_idx].to_lowercase());
        let dl_resp = gradient_button(
            ui,
            &action_label,
            Vec2::new(ui.available_width(), 48.0),
            16.0,
            palette.gradient_from,
            palette.gradient_to,
            true,
        );
        if dl_resp.clicked() {
            let link = self.url_text.clone();
            self.add_download(&link);
        }

        ui.add_space(12.0);

        // Destination folder row
        ui.horizontal(|ui| {
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(18.0, 20.0), Sense::hover());
            draw_folder_icon(ui.painter(), icon_rect.center(), palette.muted);

            let change_reserve = 66.0;
            let dest_w = (ui.available_width() - change_reserve).max(80.0);
            let dest_str = self.folder.display().to_string();
            ui.add_sized(
                Vec2::new(dest_w, 22.0),
                egui::Label::new(RichText::new(&dest_str).size(13.0).color(palette.muted))
                    .truncate(),
            )
            .on_hover_text(dest_str);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if styled_button(
                    ui,
                    "Change",
                    Color32::TRANSPARENT,
                    palette.accent,
                    13.0,
                    Vec2::new(9.0, 5.0),
                    None,
                )
                .clicked()
                {
                    self.pick_destination_folder();
                }
            });
        });
    }

    fn render_empty_queue(&self, ui: &mut egui::Ui) {
        let palette = self.palette;
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 92.0), Sense::hover());
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(13),
            Stroke::new(1.0_f32, palette.edge),
            egui::StrokeKind::Inside,
        );
        draw_download_icon(
            ui.painter(),
            Pos2::new(rect.center().x, rect.center().y - 14.0),
            palette.accent,
            1.25,
        );
        ui.painter().text(
            Pos2::new(rect.center().x, rect.center().y + 14.0),
            egui::Align2::CENTER_CENTER,
            "Your downloads will appear here",
            FontId::proportional(14.0),
            palette.muted,
        );
    }

    fn render_queue_rows(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let palette = self.palette;
        let mut open_target: Option<PathBuf> = None;
        let mut edit_link: Option<String> = None;

        for row in &mut self.rows {
            egui::Frame::new()
                .fill(palette.panel)
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin {
                    left: 16,
                    right: 14,
                    top: 11,
                    bottom: 11,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let btn_w = 88.0;
                        let body_w = (ui.available_width() - btn_w - 12.0).max(120.0);

                        ui.vertical(|ui| {
                            ui.set_width(body_w);

                            let title_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(&row.title)
                                        .font(font_semibold(14.0))
                                        .color(BODY_TEXT_COLOR),
                                )
                                .truncate(),
                            );
                            if let Some(tip) = &row.tooltip {
                                title_resp.on_hover_text(tip);
                            }

                            ui.add_space(3.0);

                            let status_color = if row.done && !row.ok {
                                ERROR_TEXT_COLOR
                            } else {
                                palette.muted
                            };
                            let status_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(&row.status).size(13.0).color(status_color),
                                )
                                .truncate(),
                            );
                            if row.done && !row.ok {
                                status_resp.on_hover_text(&row.status);
                            }

                            if !row.done {
                                ui.add_space(7.0);
                                let (bar_rect, _) =
                                    ui.allocate_exact_size(Vec2::new(body_w, 3.0), Sense::hover());
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(2),
                                    palette.track,
                                );
                                if row.indeterminate {
                                    let t = (ctx.input(|i| i.time) * 0.9) % 1.0;
                                    let seg_w = (bar_rect.width() * 0.28).max(32.0);
                                    let start = bar_rect.left()
                                        + (bar_rect.width() + seg_w) * (t as f32)
                                        - seg_w;
                                    let fill = Rect::from_min_max(
                                        Pos2::new(start.max(bar_rect.left()), bar_rect.top()),
                                        Pos2::new(
                                            (start + seg_w).min(bar_rect.right()),
                                            bar_rect.bottom(),
                                        ),
                                    );
                                    if fill.width() > 0.0 {
                                        ui.painter().rect_filled(
                                            fill,
                                            CornerRadius::same(2),
                                            palette.accent,
                                        );
                                    }
                                    ctx.request_repaint_after(Duration::from_millis(33));
                                } else if row.progress > 0.0 {
                                    let fill = Rect::from_min_size(
                                        bar_rect.min,
                                        Vec2::new(
                                            bar_rect.width() * row.progress.clamp(0.0, 1.0),
                                            bar_rect.height(),
                                        ),
                                    );
                                    ui.painter().rect_filled(
                                        fill,
                                        CornerRadius::same(2),
                                        palette.accent,
                                    );
                                }
                            }
                        });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if !row.done {
                                ui.add_enabled_ui(!row.cancelling, |ui| {
                                    if styled_button(
                                        ui,
                                        "Cancel",
                                        palette.raised,
                                        BUTTON_TEXT_COLOR,
                                        14.0,
                                        Vec2::new(15.0, 9.0),
                                        None,
                                    )
                                    .clicked()
                                    {
                                        row.cancelling = true;
                                        row.cancel_token.cancel();
                                    }
                                });
                            } else if row.ok {
                                if styled_button(
                                    ui,
                                    "Folder",
                                    palette.raised,
                                    BUTTON_TEXT_COLOR,
                                    14.0,
                                    Vec2::new(15.0, 9.0),
                                    None,
                                )
                                .clicked()
                                {
                                    open_target = Some(row.folder.clone());
                                }
                            } else if styled_button(
                                ui,
                                "Edit link",
                                palette.raised,
                                BUTTON_TEXT_COLOR,
                                14.0,
                                Vec2::new(15.0, 9.0),
                                None,
                            )
                            .clicked()
                            {
                                edit_link = Some(row.url.clone());
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }

        if let Some(target) = open_target {
            self.open_folder_explorer(&target);
        }
        if let Some(link) = edit_link {
            self.url_text = link;
            self.focus_url = true;
            self.select_all_url = true;
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let palette = self.palette;

        ui.add_space(14.0);

        // Top bar: Settings title | Classic purple | Done
        let (top_bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::hover());
        let mut top_bar_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(top_bar_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        top_bar_ui.label(
            RichText::new("Settings")
                .font(font_bold(25.0))
                .color(BODY_TEXT_COLOR),
        );
        top_bar_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let done = gradient_button(
                ui,
                "Done",
                Vec2::new(82.0, 38.0),
                14.0,
                palette.gradient_from,
                palette.gradient_to,
                false,
            );
            if done.clicked() {
                self.show_settings = false;
            }
            ui.add_space(10.0);
            if styled_button(
                ui,
                "Classic purple",
                palette.raised,
                BUTTON_TEXT_COLOR,
                14.0,
                Vec2::new(15.0, 9.0),
                None,
            )
            .clicked()
            {
                self.apply_theme(ctx, CLASSIC_THEME_INDEX, -1, true);
            }
        });

        ui.add_space(14.0);

        let scroll_h = (ui.available_height() - 12.0).max(200.0);
        egui::ScrollArea::vertical()
            .id_salt("settings_scroll")
            .max_height(scroll_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Updates section
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Updates    v{}", channel::VERSION))
                            .font(font_semibold(15.0))
                            .color(palette.accent),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let check_enabled = !self.checking_updates;
                        ui.add_enabled_ui(check_enabled, |ui| {
                            if styled_button(
                                ui,
                                "Check for updates",
                                palette.raised,
                                BUTTON_TEXT_COLOR,
                                13.5,
                                Vec2::new(12.0, 6.0),
                                Some(32.0),
                            )
                            .clicked()
                            {
                                self.trigger_update_check(true);
                            }
                        });
                        ui.add_space(7.0);
                        if styled_button(
                            ui,
                            "What's new",
                            palette.raised,
                            BUTTON_TEXT_COLOR,
                            13.5,
                            Vec2::new(12.0, 6.0),
                            Some(32.0),
                        )
                        .clicked()
                        {
                            self.show_whats_new = true;
                        }
                    });
                });

                ui.add_space(4.0);
                let mut auto = self.automatic;
                if ui
                    .checkbox(
                        &mut auto,
                        RichText::new(
                            "Automatically install updates and restart after downloads finish",
                        )
                        .size(14.0)
                        .color(BODY_TEXT_COLOR),
                    )
                    .changed()
                {
                    self.automatic = auto;
                    self.auto_flag.store(auto, Ordering::SeqCst);
                    if save_updates(&self.updates_path, &self.repo, auto).is_err() {
                        self.update_status = "Preferences could not be saved.".to_owned();
                    }
                }

                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&self.update_status)
                            .size(12.0)
                            .color(palette.muted),
                    )
                    .wrap(),
                );
                ui.add_space(16.0);

                let avail_w = ui.available_width();
                let gap = 8.0;
                let mut picked_theme: Option<usize> = None;

                // Non-anime ColorHunt palettes (4 in row 1, 3 in row 2)
                ui.label(
                    RichText::new("Color Palettes · ColorHunt")
                        .font(font_semibold(15.0))
                        .color(palette.accent),
                );
                ui.add_space(8.0);

                let colorhunt_rows: [&[usize]; 2] = [&[10, 11, 12, 13], &[14, 15, 16]];
                for row_indices in colorhunt_rows {
                    let cols = row_indices.len() as f32;
                    let ch_card_w = ((avail_w - gap * (cols - 1.0)) / cols).max(120.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &idx in row_indices {
                            debug_assert!((COLORHUNT_START_INDEX..THEME_COUNT).contains(&idx));
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(ch_card_w, 96.0), Sense::click());
                            let alpha = hover_press_alpha(&resp);
                            let is_selected = idx == self.theme;
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(11),
                                apply_alpha(theme_panel_color(idx), alpha),
                            );
                            let border_stroke = if is_selected {
                                Stroke::new(1.6_f32, palette.accent)
                            } else {
                                Stroke::new(1.0_f32, palette.edge)
                            };
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(11),
                                border_stroke,
                                egui::StrokeKind::Inside,
                            );

                            if let Some(swatches) = colorhunt_swatches(idx) {
                                let strip = Rect::from_min_max(
                                    Pos2::new(rect.left() + 8.0, rect.top() + 8.0),
                                    Pos2::new(rect.right() - 8.0, rect.top() + 46.0),
                                );
                                let seg_w = strip.width() / 4.0;
                                for (s_idx, color) in swatches.into_iter().enumerate() {
                                    let seg = Rect::from_min_max(
                                        Pos2::new(strip.left() + seg_w * s_idx as f32, strip.top()),
                                        Pos2::new(
                                            strip.left() + seg_w * (s_idx + 1) as f32,
                                            strip.bottom(),
                                        ),
                                    );
                                    let cr = match s_idx {
                                        0 => CornerRadius {
                                            nw: 7,
                                            sw: 7,
                                            ne: 0,
                                            se: 0,
                                        },
                                        3 => CornerRadius {
                                            nw: 0,
                                            sw: 0,
                                            ne: 7,
                                            se: 7,
                                        },
                                        _ => CornerRadius::ZERO,
                                    };
                                    ui.painter().rect_filled(seg, cr, apply_alpha(color, alpha));
                                }
                                ui.painter().rect_stroke(
                                    strip,
                                    CornerRadius::same(7),
                                    Stroke::new(0.8_f32, Color32::from_white_alpha(28)),
                                    egui::StrokeKind::Inside,
                                );
                            }

                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 28.0),
                                egui::Align2::CENTER_CENTER,
                                THEME_NAMES[idx],
                                font_semibold(13.0),
                                apply_alpha(BODY_TEXT_COLOR, alpha),
                            );
                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 12.0),
                                egui::Align2::CENTER_CENTER,
                                THEME_ELEMENTS[idx],
                                FontId::proportional(11.5),
                                apply_alpha(theme_swatch_color(idx), alpha),
                            );

                            if is_selected {
                                let badge_center =
                                    Pos2::new(rect.right() - 17.0, rect.top() + 17.0);
                                ui.painter().circle_filled(
                                    badge_center,
                                    9.5,
                                    Color32::from_rgba_unmultiplied(10, 10, 16, 200),
                                );
                                draw_checkmark(ui.painter(), badge_center, 11.0, palette.accent);
                            }

                            let tip = format!(
                                "{} • {} (colorhunt.co)",
                                THEME_NAMES[idx], THEME_ELEMENTS[idx]
                            );
                            if resp.on_hover_text(tip).clicked() {
                                picked_theme = Some(idx);
                            }
                        }
                    });
                    ui.add_space(gap);
                }

                ui.add_space(8.0);

                // Anime Themes section (3x3 Hashira portrait grid)
                ui.label(
                    RichText::new("Anime Themes")
                        .font(font_semibold(15.0))
                        .color(palette.accent),
                );
                ui.add_space(8.0);

                let card_w = ((avail_w - gap * 2.0) / 3.0).max(160.0);

                for row in 0..3 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for col in 0..3 {
                            let idx = row * 3 + col;
                            let tex = self.portrait_texture(ctx, idx);
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(card_w, 128.0), Sense::click());
                            let alpha = hover_press_alpha(&resp);
                            let is_selected = idx == self.theme;
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(11),
                                apply_alpha(theme_panel_color(idx), alpha),
                            );
                            let border_stroke = if is_selected {
                                Stroke::new(1.6_f32, palette.accent)
                            } else {
                                Stroke::new(1.0_f32, palette.edge)
                            };
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(11),
                                border_stroke,
                                egui::StrokeKind::Inside,
                            );

                            if let Some(tex) = tex {
                                let port_rect = Rect::from_center_size(
                                    Pos2::new(rect.center().x, rect.top() + 8.0 + 41.0),
                                    Vec2::splat(82.0),
                                );
                                egui::Image::new((tex.id(), Vec2::splat(82.0)))
                                    .corner_radius(CornerRadius::same(9))
                                    .tint(Color32::from_white_alpha(alpha))
                                    .paint_at(ui, port_rect);
                            }

                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 26.0),
                                egui::Align2::CENTER_CENTER,
                                THEME_NAMES[idx],
                                font_semibold(13.0),
                                apply_alpha(BODY_TEXT_COLOR, alpha),
                            );
                            ui.painter().text(
                                Pos2::new(rect.center().x, rect.bottom() - 11.0),
                                egui::Align2::CENTER_CENTER,
                                THEME_ELEMENTS[idx],
                                FontId::proportional(11.5),
                                apply_alpha(theme_swatch_color(idx), alpha),
                            );

                            if is_selected {
                                draw_checkmark(
                                    ui.painter(),
                                    Pos2::new(rect.right() - 18.0, rect.top() + 18.0),
                                    13.0,
                                    palette.accent,
                                );
                            }

                            let tip = format!("{} • {}", THEME_NAMES[idx], THEME_ELEMENTS[idx]);
                            if resp.on_hover_text(tip).clicked() {
                                picked_theme = Some(idx);
                            }
                        }
                    });
                    ui.add_space(gap);
                }

                if let Some(idx) = picked_theme {
                    self.apply_theme(ctx, idx, -1, true);
                }

                // Accent color swatches
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Accent color")
                            .font(font_semibold(15.0))
                            .color(BODY_TEXT_COLOR),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.accent < 0 {
                            "Match theme"
                        } else {
                            THEME_ELEMENTS[(self.accent as usize).min(THEME_COUNT - 1)]
                        };
                        ui.label(RichText::new(label).size(14.0).color(palette.accent));
                    });
                });
                ui.add_space(6.0);

                let mut picked_accent: Option<i32> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(7.0, 7.0);
                    let (auto_rect, auto_resp) =
                        ui.allocate_exact_size(Vec2::new(72.0, 34.0), Sense::click());
                    let auto_alpha = hover_press_alpha(&auto_resp);
                    ui.painter().rect_filled(
                        auto_rect,
                        CornerRadius::same(9),
                        apply_alpha(palette.tint, auto_alpha),
                    );
                    if self.accent < 0 {
                        ui.painter().rect_stroke(
                            auto_rect,
                            CornerRadius::same(9),
                            Stroke::new(1.5_f32, palette.accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().text(
                        auto_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Auto",
                        font_semibold(13.5),
                        apply_alpha(Color32::WHITE, auto_alpha),
                    );
                    if auto_resp.on_hover_text("Match theme").clicked() {
                        picked_accent = Some(-1);
                    }

                    for (idx, &element) in THEME_ELEMENTS.iter().enumerate() {
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(35.0, 34.0), Sense::click());
                        let alpha = hover_press_alpha(&resp);
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(9),
                            apply_alpha(theme_swatch_color(idx), alpha),
                        );
                        if idx as i32 == self.accent {
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(9),
                                Stroke::new(1.5_f32, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                            draw_checkmark(ui.painter(), rect.center(), 12.0, Color32::BLACK);
                        }
                        if resp.on_hover_text(element).clicked() {
                            picked_accent = Some(idx as i32);
                        }
                    }
                });

                ui.add_space(10.0);

                if let Some(a) = picked_accent {
                    self.apply_theme(ctx, self.theme, a, true);
                }
            });
    }

    fn has_modal_open(&self) -> bool {
        self.confirm_exit
            || self.pending_update.is_some()
            || self.show_whats_new
            || self.info_modal.is_some()
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
        let palette = self.palette;

        if self.has_modal_open() {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("modal_backdrop"))
                .fixed_pos(screen.min)
                .order(egui::Order::Middle)
                .show(ctx, |ui| {
                    let (_, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                    ui.painter().rect_filled(
                        screen,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                    );
                });
        }

        if self.confirm_exit {
            egui::Window::new("LofyDownloader")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .order(egui::Order::Foreground)
                .frame(modal_frame(palette))
                .show(ctx, |ui| {
                    ui.set_min_width(300.0);
                    ui.label(
                        RichText::new("Cancel active downloads and exit?")
                            .size(14.0)
                            .color(BODY_TEXT_COLOR),
                    );
                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if styled_button(
                            ui,
                            "No",
                            palette.raised,
                            BUTTON_TEXT_COLOR,
                            14.0,
                            Vec2::new(16.0, 7.0),
                            None,
                        )
                        .clicked()
                        {
                            self.confirm_exit = false;
                        }
                        ui.add_space(8.0);
                        if gradient_button(
                            ui,
                            "Yes",
                            Vec2::new(68.0, 32.0),
                            14.0,
                            palette.gradient_from,
                            palette.gradient_to,
                            false,
                        )
                        .clicked()
                        {
                            self.confirm_exit = false;
                            self.exiting = true;
                            self.downloads.cancel_all();
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    });
                });
        } else if let Some((note, changes)) = self.pending_update.clone() {
            egui::Window::new("Update available")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .order(egui::Order::Foreground)
                .frame(modal_frame(palette))
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    let prompt_q = if cfg!(windows) {
                        "Install and restart when downloads finish?"
                    } else {
                        "Open GitHub Releases in your browser to download the macOS update?"
                    };
                    ui.label(
                        RichText::new(format!("{changes}\n\n{prompt_q}"))
                            .size(14.0)
                            .color(BODY_TEXT_COLOR),
                    );
                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if styled_button(
                            ui,
                            "No",
                            palette.raised,
                            BUTTON_TEXT_COLOR,
                            14.0,
                            Vec2::new(16.0, 7.0),
                            None,
                        )
                        .clicked()
                        {
                            self.update_status = format!("Available: {}", note.version);
                            self.checking_updates = false;
                            self.pending_update = None;
                        }
                        ui.add_space(8.0);
                        if gradient_button(
                            ui,
                            "Yes",
                            Vec2::new(68.0, 32.0),
                            14.0,
                            palette.gradient_from,
                            palette.gradient_to,
                            false,
                        )
                        .clicked()
                        {
                            self.pending_update = None;
                            spawn_update_install(
                                true,
                                self.repo.clone(),
                                self.home.clone(),
                                note,
                                Arc::clone(&self.auto_flag),
                                Arc::clone(&self.idle_for_auto),
                                self.downloads.active_count_handle(),
                                self.update_tx.clone(),
                            );
                        }
                    });
                });
        } else if self.show_whats_new {
            egui::Window::new("What's new")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .order(egui::Order::Foreground)
                .frame(modal_frame(palette))
                .show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(
                        RichText::new(&self.changes_text)
                            .size(14.0)
                            .color(BODY_TEXT_COLOR),
                    );
                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if gradient_button(
                            ui,
                            "OK",
                            Vec2::new(68.0, 32.0),
                            14.0,
                            palette.gradient_from,
                            palette.gradient_to,
                            false,
                        )
                        .clicked()
                        {
                            self.show_whats_new = false;
                        }
                    });
                });
        } else if let Some((title, body)) = self.info_modal.clone() {
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .order(egui::Order::Foreground)
                .frame(modal_frame(palette))
                .show(ctx, |ui| {
                    ui.set_min_width(280.0);
                    ui.set_max_width(420.0);
                    ui.label(RichText::new(body).size(14.0).color(BODY_TEXT_COLOR));
                    ui.add_space(16.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if gradient_button(
                            ui,
                            "OK",
                            Vec2::new(68.0, 32.0),
                            14.0,
                            palette.gradient_from,
                            palette.gradient_to,
                            false,
                        )
                        .clicked()
                        {
                            self.info_modal = None;
                        }
                    });
                });
        }
    }
}

impl eframe::App for LofyApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.did_first_frame {
            self.did_first_frame = true;
            if !handle_after_update(&self.args, &self.home)
                && self.automatic
                && ReleaseNote::valid_repo(&self.repo)
            {
                self.trigger_update_check(false);
            }
        }

        self.idle_for_auto.store(
            self.url_text.is_empty() && !self.show_settings,
            Ordering::SeqCst,
        );

        self.poll_download_events();
        self.poll_update_events(ctx);
        self.poll_inbox(ctx);
        self.handle_keyboard_and_close(ctx);

        let now = Instant::now();
        let dt = now
            .duration_since(self.last_effect_frame)
            .as_secs_f32()
            .clamp(0.0, 0.05);
        self.last_effect_frame = now;
        let screen_rect = ctx.screen_rect();
        if self.effects.is_active() {
            self.effects.step(dt, screen_rect);
        }

        let palette = self.palette;
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(palette.base).inner_margin(Margin {
                left: 32,
                right: 32,
                top: 0,
                bottom: 0,
            }))
            .show(ctx, |ui| {
                if self.effects.is_active() {
                    let fx_painter = ui.painter().with_clip_rect(screen_rect);
                    self.effects.paint_background(&fx_painter, screen_rect);
                }

                let avail_rect = ui.available_rect_before_wrap();
                let max_w = avail_rect.width().min(810.0);
                let side = ((avail_rect.width() - max_w) * 0.5).max(0.0);
                let content_rect = Rect::from_min_size(
                    Pos2::new(avail_rect.left() + side, avail_rect.top()),
                    Vec2::new(max_w, avail_rect.height()),
                );
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(content_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                    |ui| {
                        ui.set_width(max_w);
                        if self.show_settings {
                            self.render_settings(ui, ctx);
                        } else {
                            self.render_main(ui, ctx);
                        }
                    },
                );

                if self.effects.is_active() {
                    let fx_painter = ui.painter().with_clip_rect(screen_rect);
                    self.effects.paint_foreground(&fx_painter, screen_rect);
                }
            });

        self.render_modals(ctx);

        let repaint_ms = if self.effects.is_active() && !self.exiting {
            16
        } else if self.downloads.active_count() > 0 || self.checking_updates {
            50
        } else {
            300
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));
    }
}

fn font_semibold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

fn font_bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("bold".into()))
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let mut load_first = |name: &str, candidates: &[PathBuf]| -> bool {
        for path in candidates {
            if let Ok(bytes) = fs::read(path) {
                fonts
                    .font_data
                    .insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };

    #[cfg(windows)]
    let (has_regular, has_semibold, has_bold) = {
        let fonts_dir = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join("Fonts"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));
        (
            load_first("ui_regular", &[fonts_dir.join("segoeui.ttf")]),
            load_first("ui_semibold", &[fonts_dir.join("seguisb.ttf")]),
            load_first("ui_bold", &[fonts_dir.join("segoeuib.ttf")]),
        )
    };

    #[cfg(target_os = "macos")]
    let (has_regular, has_semibold, has_bold) = {
        let reg = vec![
            PathBuf::from("/Library/Fonts/SF-Pro-Text-Regular.otf"),
            PathBuf::from("/Library/Fonts/SF-Pro-Display-Regular.otf"),
            PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf"),
        ];
        let semi = vec![
            PathBuf::from("/Library/Fonts/SF-Pro-Text-Semibold.otf"),
            PathBuf::from("/Library/Fonts/SF-Pro-Display-Semibold.otf"),
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
            PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
        ];
        let bold = vec![
            PathBuf::from("/Library/Fonts/SF-Pro-Display-Bold.otf"),
            PathBuf::from("/Library/Fonts/SF-Pro-Text-Bold.otf"),
            PathBuf::from("/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
            PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
        ];
        (
            load_first("ui_regular", &reg),
            load_first("ui_semibold", &semi),
            load_first("ui_bold", &bold),
        )
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let (has_regular, has_semibold, has_bold) = {
        let _ = &mut load_first;
        (false, false, false)
    };

    let base_prop = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    if has_regular {
        let mut prop = vec!["ui_regular".to_owned()];
        prop.extend(base_prop.iter().cloned());
        fonts.families.insert(egui::FontFamily::Proportional, prop);
    }

    let mut semi = Vec::new();
    if has_semibold {
        semi.push("ui_semibold".to_owned());
    }
    if has_regular {
        semi.push("ui_regular".to_owned());
    }
    semi.extend(base_prop.iter().cloned());
    fonts
        .families
        .insert(egui::FontFamily::Name("semibold".into()), semi);

    let mut bold = Vec::new();
    if has_bold {
        bold.push("ui_bold".to_owned());
    }
    if has_semibold {
        bold.push("ui_semibold".to_owned());
    }
    if has_regular {
        bold.push("ui_regular".to_owned());
    }
    bold.extend(base_prop);
    fonts
        .families
        .insert(egui::FontFamily::Name("bold".into()), bold);

    ctx.set_fonts(fonts);
}

fn modal_frame(palette: ThemePalette) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.panel)
        .stroke(Stroke::new(1.0_f32, palette.edge))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
}

fn hover_press_alpha(resp: &Response) -> u8 {
    if resp.is_pointer_button_down_on() {
        158
    } else if resp.hovered() {
        207
    } else {
        255
    }
}

fn apply_alpha(color: Color32, alpha_scale: u8) -> Color32 {
    if alpha_scale == 255 {
        return color;
    }
    let a = ((color.a() as u16 * alpha_scale as u16) / 255) as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

fn styled_button(
    ui: &mut egui::Ui,
    text: &str,
    bg: Color32,
    fg: Color32,
    font_size: f32,
    padding: Vec2,
    fixed_height: Option<f32>,
) -> Response {
    let font = font_semibold(font_size);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, fg);
    let size = Vec2::new(
        galley.size().x + padding.x * 2.0,
        fixed_height.unwrap_or(galley.size().y + padding.y * 2.0),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let alpha = hover_press_alpha(&resp);
    if bg != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(9), apply_alpha(bg, alpha));
    }
    let text_pos = rect.center() - galley.size() * 0.5;
    ui.painter()
        .galley(text_pos, galley, apply_alpha(fg, alpha));
    resp
}

fn gradient_button(
    ui: &mut egui::Ui,
    text: &str,
    size: Vec2,
    font_size: f32,
    from: Color32,
    to: Color32,
    with_download_icon: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let alpha = hover_press_alpha(&resp);
    paint_gradient_rect(
        ui.painter(),
        rect,
        CornerRadius::same(9),
        apply_alpha(from, alpha),
        apply_alpha(to, alpha),
    );

    let fg = apply_alpha(Color32::WHITE, alpha);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font_semibold(font_size), fg);

    if with_download_icon {
        let icon_w = 16.0;
        let gap = 10.0;
        let total_w = icon_w + gap + galley.size().x;
        let left = rect.center().x - total_w * 0.5;
        draw_download_icon(
            ui.painter(),
            Pos2::new(left + icon_w * 0.5, rect.center().y),
            fg,
            1.0,
        );
        ui.painter().galley(
            Pos2::new(left + icon_w + gap, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    } else {
        ui.painter()
            .galley(rect.center() - galley.size() * 0.5, galley, fg);
    }

    resp
}

fn paint_gradient_rect(
    painter: &egui::Painter,
    rect: Rect,
    corner: CornerRadius,
    from: Color32,
    to: Color32,
) {
    // Paint rounded base then overlay horizontal gradient mesh clipped to rect.
    let steps = 16usize;
    let mut mesh = Mesh::default();
    let r = (corner.nw as f32)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    if r <= 0.5 {
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = egui::lerp(rect.left()..=rect.right(), t);
            let c = lerp_color(from, to, t);
            mesh.colored_vertex(Pos2::new(x, rect.top()), c);
            mesh.colored_vertex(Pos2::new(x, rect.bottom()), c);
        }
        for i in 0..steps {
            let base = (i * 2) as u32;
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base + 1, base + 3, base + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
        return;
    }

    let mid = lerp_color(from, to, 0.5);
    painter.rect_filled(rect, corner, mid);

    // Sub-rects clipped smoothly by rounded corners using vertical strips inside rounded silhouette.
    let inner = rect.shrink(1.0);
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        let x0 = egui::lerp(inner.left()..=inner.right(), t0);
        let x1 = egui::lerp(inner.left()..=inner.right(), t1);
        let c0 = lerp_color(from, to, t0);
        let c1 = lerp_color(from, to, t1);
        let idx = mesh.vertices.len() as u32;

        let dx0 = (x0 - rect.left()).min(rect.right() - x0);
        let dx1 = (x1 - rect.left()).min(rect.right() - x1);
        let y_inset0 = if dx0 < r {
            r - (r * r - (r - dx0) * (r - dx0)).max(0.0).sqrt()
        } else {
            0.0
        };
        let y_inset1 = if dx1 < r {
            r - (r * r - (r - dx1) * (r - dx1)).max(0.0).sqrt()
        } else {
            0.0
        };

        mesh.colored_vertex(Pos2::new(x0, rect.top() + y_inset0), c0);
        mesh.colored_vertex(Pos2::new(x0, rect.bottom() - y_inset0), c0);
        mesh.colored_vertex(Pos2::new(x1, rect.top() + y_inset1), c1);
        mesh.colored_vertex(Pos2::new(x1, rect.bottom() - y_inset1), c1);
        mesh.add_triangle(idx, idx + 1, idx + 2);
        mesh.add_triangle(idx + 1, idx + 3, idx + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_horizontal_fade(painter: &egui::Painter, rect: Rect, color: Color32) {
    let mut mesh = Mesh::default();
    let solid = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 230);
    let mid = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 140);
    let clear = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    let mid_x = egui::lerp(rect.left()..=rect.right(), 0.42);

    mesh.colored_vertex(Pos2::new(rect.left(), rect.top()), solid);
    mesh.colored_vertex(Pos2::new(rect.left(), rect.bottom()), solid);
    mesh.colored_vertex(Pos2::new(mid_x, rect.top()), mid);
    mesh.colored_vertex(Pos2::new(mid_x, rect.bottom()), mid);
    mesh.colored_vertex(Pos2::new(rect.right(), rect.top()), clear);
    mesh.colored_vertex(Pos2::new(rect.right(), rect.bottom()), clear);

    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    mesh.add_triangle(2, 3, 4);
    mesh.add_triangle(3, 5, 4);
    painter.add(egui::Shape::mesh(mesh));
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 {
        ((x as f32) * (1.0 - t) + (y as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn draw_tab_content(painter: &egui::Painter, rect: Rect, idx: usize, label: &str, color: Color32) {
    let galley = painter.layout_no_wrap(label.to_owned(), font_semibold(14.0), color);
    let icon_w = 14.0;
    let gap = 9.0;
    let total_w = icon_w + gap + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;
    let icon_center = Pos2::new(start_x + icon_w * 0.5, rect.center().y);

    match idx {
        0 => {
            let box_rect = Rect::from_center_size(icon_center, Vec2::new(13.0, 10.0));
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(2),
                Stroke::new(1.4_f32, color),
                egui::StrokeKind::Inside,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(icon_center.x - 2.0, icon_center.y - 2.5),
                    Pos2::new(icon_center.x + 3.0, icon_center.y),
                    Pos2::new(icon_center.x - 2.0, icon_center.y + 2.5),
                ],
                color,
                Stroke::NONE,
            ));
        }
        1 => {
            let stroke = Stroke::new(1.6_f32, color);
            painter.circle_filled(
                Pos2::new(icon_center.x - 3.5, icon_center.y + 3.5),
                2.3,
                color,
            );
            painter.circle_filled(
                Pos2::new(icon_center.x + 3.5, icon_center.y + 2.5),
                2.3,
                color,
            );
            painter.line_segment(
                [
                    Pos2::new(icon_center.x - 1.5, icon_center.y + 3.5),
                    Pos2::new(icon_center.x - 1.5, icon_center.y - 4.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(icon_center.x + 5.5, icon_center.y + 2.5),
                    Pos2::new(icon_center.x + 5.5, icon_center.y - 5.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(icon_center.x - 1.5, icon_center.y - 4.5),
                    Pos2::new(icon_center.x + 5.5, icon_center.y - 5.5),
                ],
                stroke,
            );
        }
        _ => {
            let box_rect = Rect::from_center_size(icon_center, Vec2::new(13.0, 11.0));
            painter.rect_stroke(
                box_rect,
                CornerRadius::same(2),
                Stroke::new(1.4_f32, color),
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(
                Pos2::new(icon_center.x - 3.0, icon_center.y - 2.0),
                1.3,
                color,
            );
            painter.line_segment(
                [
                    Pos2::new(box_rect.left() + 2.0, box_rect.bottom() - 2.0),
                    Pos2::new(icon_center.x + 0.5, icon_center.y + 0.5),
                ],
                Stroke::new(1.4_f32, color),
            );
            painter.line_segment(
                [
                    Pos2::new(icon_center.x + 0.5, icon_center.y + 0.5),
                    Pos2::new(box_rect.right() - 2.0, box_rect.bottom() - 2.0),
                ],
                Stroke::new(1.4_f32, color),
            );
        }
    }

    painter.galley(
        Pos2::new(
            start_x + icon_w + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
}

fn draw_gear_icon(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(1.7_f32, color);
    painter.circle_stroke(center, radius * 0.56, stroke);
    painter.circle_stroke(center, radius * 0.22, Stroke::new(1.2_f32, color));
    for i in 0..8 {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
        let p0 = center + Vec2::angled(angle) * (radius * 0.62);
        let p1 = center + Vec2::angled(angle) * (radius * 0.94);
        painter.line_segment([p0, p1], Stroke::new(2.0_f32, color));
    }
}

fn draw_link_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.6_f32, color);
    let left = Rect::from_center_size(Pos2::new(center.x - 3.0, center.y), Vec2::new(8.0, 5.5));
    let right = Rect::from_center_size(Pos2::new(center.x + 3.0, center.y), Vec2::new(8.0, 5.5));
    painter.rect_stroke(
        left,
        CornerRadius::same(3),
        stroke,
        egui::StrokeKind::Middle,
    );
    painter.rect_stroke(
        right,
        CornerRadius::same(3),
        stroke,
        egui::StrokeKind::Middle,
    );
}

fn draw_download_icon(painter: &egui::Painter, center: Pos2, color: Color32, scale: f32) {
    let stroke = Stroke::new(1.7 * scale, color);
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - 5.5 * scale),
            Pos2::new(center.x, center.y + 3.0 * scale),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - 4.0 * scale, center.y - 0.5 * scale),
            Pos2::new(center.x, center.y + 3.5 * scale),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x + 4.0 * scale, center.y - 0.5 * scale),
            Pos2::new(center.x, center.y + 3.5 * scale),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - 5.5 * scale, center.y + 6.0 * scale),
            Pos2::new(center.x + 5.5 * scale, center.y + 6.0 * scale),
        ],
        stroke,
    );
}

fn draw_folder_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.3_f32, color);
    let x = center.x - 7.5;
    let y = center.y - 6.0;
    let pts = [
        Pos2::new(x, y),
        Pos2::new(x + 6.0, y),
        Pos2::new(x + 8.0, y + 2.0),
        Pos2::new(x + 15.0, y + 2.0),
        Pos2::new(x + 15.0, y + 12.0),
        Pos2::new(x, y + 12.0),
        Pos2::new(x, y),
    ];
    for win in pts.windows(2) {
        painter.line_segment([win[0], win[1]], stroke);
    }
}

fn draw_checkmark(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(2.2_f32, color);
    let p0 = Pos2::new(center.x - size * 0.42, center.y + size * 0.04);
    let p1 = Pos2::new(center.x - size * 0.08, center.y + size * 0.36);
    let p2 = Pos2::new(center.x + size * 0.46, center.y - size * 0.34);
    painter.line_segment([p0, p1], stroke);
    painter.line_segment([p1, p2], stroke);
}

fn make_tag(mode_idx: usize, video_choice: &str, job_mode: &str) -> String {
    if mode_idx == 0 {
        if video_choice == "Best" {
            "MP4  ·  Best".to_owned()
        } else {
            format!("MP4  ·  {video_choice}p")
        }
    } else {
        job_mode.to_owned()
    }
}

fn extract_host(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    if host_port.starts_with('[') {
        if let Some(end) = host_port.find(']') {
            return host_port[..=end].to_owned();
        }
    }
    host_port
        .split_once(':')
        .map(|(h, _)| h)
        .unwrap_or(host_port)
        .to_owned()
}

fn format_mb(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    let rounded = format!("{mb:.2}");
    rounded
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_hosts_like_dotnet_uri() {
        assert_eq!(
            extract_host("https://www.youtube.com/watch?v=123"),
            "www.youtube.com"
        );
        assert_eq!(extract_host("http://example.com:8080/path"), "example.com");
        assert_eq!(extract_host("https://[::1]:8443/media"), "[::1]");
    }

    #[test]
    fn formats_megabytes_matching_csharp_0_hash_hash() {
        assert_eq!(format_mb(0), "0");
        assert_eq!(format_mb(1_048_576), "1");
        assert_eq!(format_mb(1_572_864), "1.5");
        assert_eq!(format_mb(1_289_748), "1.23");
    }

    #[test]
    fn builds_queue_row_tags_matching_app_cs() {
        assert_eq!(make_tag(0, "Best", "Video"), "MP4  ·  Best");
        assert_eq!(make_tag(0, "1080", "Video"), "MP4  ·  1080p");
        assert_eq!(make_tag(1, "Best", "MP3"), "MP3");
        assert_eq!(make_tag(2, "Best", "Image"), "Image");
    }
}
