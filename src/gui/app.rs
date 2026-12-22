use std::sync::mpsc::{self, Sender};
use crate::gui::i18n::t;
use std::sync::{Arc, Mutex};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Margin, RichText, Stroke, Vec2};

use crate::config::Config;
use crate::hardware::audio::{get_audio_devices, AudioDevice};
use crate::hardware::gpu::{get_gpus, GpuDevice};
use crate::hardware::monitor::{get_monitors, MonitorDevice};
use crate::ipc;

use super::components::{render_nav_rail, title_bar, RAIL_COLLAPSED_WIDTH};
use super::components::motion::{ease_out, ToastKind, Toasts, MEDIUM};
use super::state::{GuiState, NavigationTab};
use super::theme::{apply_theme, M3Shapes, MonetPaletteKind, MonetTheme};
use super::views::about_view::render_about;
use super::views::home_view::render_home;
use super::views::hotkey_view::{bind_hotkey, handle_hotkey_binding};
use super::views::library_view::{render_library, ClipMetadata};
use super::views::player_view::{render_fullscreen, render_player, PlayerState};
use super::background_exports::Opened;
use super::views::settings_view::{render_settings, SettingsHardwareContext};

/// ~144 frames a second at most.
const MIN_FRAME_TIME: Duration = Duration::from_micros(6900);

/// One of the hardware lists, as the lookup threads deliver them.
enum Hardware {
    Audio(Vec<AudioDevice>, Vec<AudioDevice>),
    Monitors(Vec<MonitorDevice>),
    Gpus(Vec<GpuDevice>),
}

/// Looks up audio devices, monitors and graphics cards without holding up the window:
/// each runs another program, and listing the cards wakes one that is asleep, which
/// alone can take over a second.
fn find_hardware(ctx: &egui::Context) -> mpsc::Receiver<Hardware> {
    let (tx, rx) = mpsc::channel();
    let lookups: [fn() -> Hardware; 3] = [
        || {
            let (outputs, inputs) = get_audio_devices();
            Hardware::Audio(outputs, inputs)
        },
        || Hardware::Monitors(get_monitors()),
        || Hardware::Gpus(get_gpus()),
    ];
    for lookup in lookups {
        let (tx, ctx) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(lookup());
            // Dropped first, so the frame asked for here sees that the last one is done.
            drop(tx);
            ctx.request_repaint();
        });
    }
    // The clip editor asks for the cards too; have its answer ready before a clip is opened.
    std::thread::spawn(crate::gui::views::trimmer::warm_up);
    rx
}

pub struct LapseApp {
    pub config: Config,
    pub theme: MonetTheme,
    pub palette_kind: MonetPaletteKind,
    pub state: GuiState,

    pub available_outputs: Vec<AudioDevice>,
    pub available_inputs: Vec<AudioDevice>,
    pub available_monitors: Vec<MonitorDevice>,
    pub available_gpus: Vec<GpuDevice>,
    /// The lists above still being looked up; None once they are all in.
    hardware_rx: Option<mpsc::Receiver<Hardware>>,

    pub cached_clips: Vec<ClipMetadata>,
    pub last_clip_refresh: Instant,
    pub last_status: Option<ipc::StatusResponse>,
    pub last_status_poll: Instant,
    /// The shortcut waiting for a key press in Settings > Hotkeys.
    pub binding_hotkey: Option<crate::hotkeys::HotkeyEvent>,
    prev_binding_hotkey: Option<crate::hotkeys::HotkeyEvent>,
    capture_start_seq: u64,
    pub player_state: Option<PlayerState>,
    /// A clip that kept playing small after the editor was left.
    pub mini_player: Option<PlayerState>,
    /// Pages visited before and after the current one, for the mouse's back and forward buttons.
    nav_back: Vec<NavigationTab>,
    nav_forward: Vec<NavigationTab>,
    nav_seen: NavigationTab,
    last_open_request_check: Instant,
    last_frame: Instant,
    /// Whether we put the window in fullscreen for the player.
    window_fullscreen: bool,
    /// Set when another launch asked this window to come to the front.
    requests: Arc<crate::gui::single_instance::Requests>,
    pub shared_status: Arc<Mutex<Option<ipc::StatusResponse>>>,
    pub toasts: Toasts,
    /// Exports still running after their trimmer closed.
    background_exports: crate::gui::background_exports::BackgroundExports,
    pub daemon_seen: bool,
    pub config_error_dismissed: bool,
    konami_progress: usize,
    /// The last letters typed anywhere in the window, for the "hidden king" egg.
    typed_tail: String,
    palette_before_retro: Option<MonetPaletteKind>,
    /// Whether Lapse draws its own GNOME-style title bar instead of a system frame.
    own_title_bar: bool,
}

static IPC_SENDER: std::sync::OnceLock<Mutex<Sender<ipc::Command>>> = std::sync::OnceLock::new();

fn spawn_ipc_worker(
    shared: Arc<Mutex<Option<ipc::StatusResponse>>>,
    ctx: egui::Context,
) -> Sender<ipc::Command> {
    let (tx, rx) = mpsc::channel::<ipc::Command>();
    std::thread::spawn(move || loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(cmd) => {
                let _ = LapseApp::send_ipc_command(cmd);
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if let Some(ipc::Response::Status(s)) = LapseApp::send_ipc_command(ipc::Command::GetStatus)
        {
            let changed = {
                let mut guard = match shared.lock() {
                    Ok(g) => g,
                    Err(_) => continue,
                };
                let changed = guard
                    .as_ref()
                    .map(|o| o.recording != s.recording || o.mode != s.mode || o.captured_hotkey_seq != s.captured_hotkey_seq)
                    .unwrap_or(true);
                *guard = Some(s);
                changed
            };
            if changed {
                ctx.request_repaint();
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    });
    tx
}

pub fn dispatch_ipc(cmd: ipc::Command) {
    if let Some(sender) = IPC_SENDER.get() {
        if let Ok(s) = sender.lock() {
            let _ = s.send(cmd);
        }
    }
}

impl LapseApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config: Config, instance: crate::gui::single_instance::Instance) -> Self {
        #[cfg(not(windows))]
        {
            use raw_window_handle::HasDisplayHandle;
            if let Ok(dh) = cc.display_handle() {
                match dh.as_raw() {
                    raw_window_handle::RawDisplayHandle::Wayland(w) => {
                        crate::gui::views::trimmer::mpv::set_native_display(
                            crate::gui::views::trimmer::mpv::NativeDisplay::Wayland(w.display.as_ptr() as usize),
                        );
                    }
                    raw_window_handle::RawDisplayHandle::Xlib(x) => {
                        if let Some(p) = x.display {
                            crate::gui::views::trimmer::mpv::set_native_display(
                                crate::gui::views::trimmer::mpv::NativeDisplay::X11(p.as_ptr() as usize),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        egui_extras::install_image_loaders(&cc.egui_ctx);
        crate::gui::components::icon::install_material_fonts(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        if config.check_updates {
            crate::update::check_for_updates();
        }

        let palette_kind = MonetPaletteKind::from_config_name(&config.theme_palette);
        let theme = MonetTheme::with_custom(palette_kind, &config.theme_custom_color);
        apply_theme(&cc.egui_ctx, &theme);

        let hardware_rx = Some(find_hardware(&cc.egui_ctx));

        let shared_status = Arc::new(Mutex::new(None));
        let sender = spawn_ipc_worker(Arc::clone(&shared_status), cc.egui_ctx.clone());
        let _ = IPC_SENDER.set(Mutex::new(sender));

        let mut state = GuiState::default();
        state.mic_enabled = config.audio_input != "None" && !config.audio_input.is_empty();
        state.desktop_audio_enabled = config.audio_output != "None" && !config.audio_output.is_empty();

        Self {
            config,
            theme,
            palette_kind,
            state,
            available_outputs: Vec::new(),
            available_inputs: Vec::new(),
            available_monitors: Vec::new(),
            available_gpus: Vec::new(),
            hardware_rx,
            cached_clips: Vec::new(),
            last_clip_refresh: Instant::now().checked_sub(Duration::from_secs(10)).unwrap(),
            last_status: None,
            last_status_poll: Instant::now().checked_sub(Duration::from_secs(10)).unwrap(),
            binding_hotkey: None,
            prev_binding_hotkey: None,
            capture_start_seq: 0,
            player_state: None,
            mini_player: None,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            nav_seen: NavigationTab::Home,
            last_open_request_check: Instant::now(),
            last_frame: Instant::now(),
            window_fullscreen: false,
            requests: crate::gui::single_instance::listen(instance, cc.egui_ctx.clone()),
            shared_status,
            toasts: Toasts::default(),
            background_exports: Default::default(),
            daemon_seen: false,
            config_error_dismissed: false,
            konami_progress: 0,
            typed_tail: String::new(),
            palette_before_retro: None,
            own_title_bar: title_bar::wanted(),
        }
    }

    pub fn send_ipc_command(cmd: ipc::Command) -> Option<ipc::Response> {
        ipc::send(cmd)
    }

    fn check_binding_transition(&mut self) {
        if self.binding_hotkey != self.prev_binding_hotkey {
            if self.prev_binding_hotkey.is_none() && self.binding_hotkey.is_some() {
                let _ = LapseApp::send_ipc_command(ipc::Command::CaptureHotkeys(true));
                if let Some(ipc::Response::Status(s)) = LapseApp::send_ipc_command(ipc::Command::GetStatus) {
                    self.capture_start_seq = s.captured_hotkey_seq;
                    self.last_status = Some(s);
                } else {
                    self.capture_start_seq = self
                        .shared_status
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.captured_hotkey_seq))
                        .or_else(|| self.last_status.as_ref().map(|s| s.captured_hotkey_seq))
                        .unwrap_or(0);
                }
            } else if self.prev_binding_hotkey.is_some() && self.binding_hotkey.is_none() {
                let _ = LapseApp::send_ipc_command(ipc::Command::CaptureHotkeys(false));
            } else if self.binding_hotkey.is_some() {
                self.capture_start_seq = self
                    .shared_status
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.captured_hotkey_seq))
                    .or_else(|| self.last_status.as_ref().map(|s| s.captured_hotkey_seq))
                    .unwrap_or(0);
            }
            self.prev_binding_hotkey = self.binding_hotkey;
        }
    }
}

/// Narrowest the expanded sidebar can be dragged.
const SIDEBAR_MIN_WIDTH: f32 = 200.0;
/// Dragging the edge narrower than this collapses the sidebar to icons.
const SIDEBAR_SNAP_WIDTH: f32 = 140.0;
/// Room the pages need beside the sidebar.
const CONTENT_MIN_WIDTH: f32 = 640.0;

fn sidebar_max_width(window_width: f32) -> f32 {
    (window_width - CONTENT_MIN_WIDTH).clamp(SIDEBAR_MIN_WIDTH, 420.0)
}

impl LapseApp {
    /// "Trim" in a clip notification: open that clip in the trimmer.
    fn take_open_request(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if now.duration_since(self.last_open_request_check) < Duration::from_millis(700) {
            ctx.request_repaint_after(Duration::from_millis(1000));
            return;
        }
        self.last_open_request_check = now;
        let req = crate::utils::open_request_path();
        let Ok(text) = std::fs::read_to_string(&req) else { return };
        let _ = std::fs::remove_file(&req);
        let path = PathBuf::from(text.trim());
        if path.is_file() {
            if let Some(mut old) = self.player_state.take() {
                self.background_exports.adopt(&mut old);
                old.stop();
            }
            self.player_state = PlayerState::new(path);
            self.state.active_tab = NavigationTab::Library;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// Takes in the hardware lists as their lookups finish.
    fn take_hardware(&mut self) {
        let Some(rx) = &self.hardware_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(Hardware::Audio(outputs, inputs)) => (self.available_outputs, self.available_inputs) = (outputs, inputs),
                Ok(Hardware::Monitors(monitors)) => self.available_monitors = monitors,
                Ok(Hardware::Gpus(gpus)) => self.available_gpus = gpus,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        self.hardware_rx = None;
    }

    /// The mouse's side buttons: back (M4) goes to the page before, forward (M5) returns.
    /// In the clip editor, back leaves the editor instead (see the trimmer header).
    fn mouse_navigation(&mut self, ctx: &egui::Context) {
        if self.state.active_tab != self.nav_seen {
            self.nav_back.push(self.nav_seen);
            if self.nav_back.len() > 50 {
                self.nav_back.remove(0);
            }
            self.nav_forward.clear();
            self.nav_seen = self.state.active_tab;
        }
        if self.player_state.is_some() {
            return;
        }
        let (back, forward) = ctx.input(|i| {
            (i.pointer.button_pressed(egui::PointerButton::Extra1), i.pointer.button_pressed(egui::PointerButton::Extra2))
        });
        let (from, to) = if back {
            (&mut self.nav_back, &mut self.nav_forward)
        } else if forward {
            (&mut self.nav_forward, &mut self.nav_back)
        } else {
            return;
        };
        if let Some(tab) = from.pop() {
            to.push(self.state.active_tab);
            self.state.active_tab = tab;
            self.nav_seen = tab;
        }
    }

    /// Grip on the sidebar's right edge. Dragging it sets the width; dragging it almost
    /// shut collapses the sidebar, and dragging a collapsed one out expands it again.
    fn sidebar_resize_handle(&mut self, ctx: &egui::Context, sidebar: egui::Rect, max_width: f32, on_right: bool) {
        // The inner edge: the right one of a left sidebar, the left one of a right sidebar.
        let edge = if on_right { sidebar.left() } else { sidebar.right() };
        let grip = egui::Rect::from_x_y_ranges(edge - 4.0..=edge + 4.0, sidebar.y_range());
        let resp = egui::Area::new(egui::Id::new("sidebar_resize_grip"))
            .order(egui::Order::Foreground)
            .fixed_pos(grip.min)
            .show(ctx, |ui| ui.allocate_exact_size(grip.size(), egui::Sense::drag()).1)
            .inner;

        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let color = if resp.dragged() { self.theme.primary } else { self.theme.outline };
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("sidebar_resize_line")))
                .line_segment(
                    [egui::pos2(edge, sidebar.top()), egui::pos2(edge, sidebar.bottom())],
                    Stroke::new(2.0_f32, color),
                );
        }
        if resp.dragged() {
            if let Some(pointer) = ctx.pointer_latest_pos() {
                let width = if on_right { sidebar.right() - pointer.x } else { pointer.x - sidebar.left() };
                if self.config.sidebar_collapsed {
                    if width > SIDEBAR_SNAP_WIDTH {
                        self.config.sidebar_collapsed = false;
                        self.config.sidebar_width = width.clamp(SIDEBAR_MIN_WIDTH, max_width);
                    }
                } else if width < SIDEBAR_SNAP_WIDTH {
                    self.config.sidebar_collapsed = true;
                } else {
                    self.config.sidebar_width = width.clamp(SIDEBAR_MIN_WIDTH, max_width);
                }
            }
        }
        if resp.drag_released() {
            let _ = self.config.save();
        }
    }
}

impl eframe::App for LapseApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::gui::single_instance::cleanup();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.take_hardware();
        self.mouse_navigation(ctx);
        crate::gui::zoom::handle(ctx, &mut self.config);
        crate::gui::components::motion::set_wobbly(self.config.wobbly_motion);
        crate::gui::components::motion::set_wobble_amount(self.config.wobble_amount);
        // vsync is off, so every input event repaints at once: a 1000 Hz mouse while
        // scrolling or resizing meant ~1000 frames a second. Cap the frame rate instead.
        let since = self.last_frame.elapsed();
        if since < MIN_FRAME_TIME {
            std::thread::sleep(MIN_FRAME_TIME - since);
        }
        self.last_frame = Instant::now();

        #[cfg(not(windows))]
        if matches!(crate::gui::views::trimmer::mpv::get_native_display(), crate::gui::views::trimmer::mpv::NativeDisplay::None) {
            use raw_window_handle::HasDisplayHandle;
            if let Ok(dh) = _frame.display_handle() {
                match dh.as_raw() {
                    raw_window_handle::RawDisplayHandle::Wayland(w) => {
                        crate::gui::views::trimmer::mpv::set_native_display(
                            crate::gui::views::trimmer::mpv::NativeDisplay::Wayland(w.display.as_ptr() as usize),
                        );
                    }
                    raw_window_handle::RawDisplayHandle::Xlib(x) => {
                        if let Some(p) = x.display {
                            crate::gui::views::trimmer::mpv::set_native_display(
                                crate::gui::views::trimmer::mpv::NativeDisplay::X11(p.as_ptr() as usize),
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        crate::gui::i18n::set_language(&self.config.language);
        self.check_konami(ctx);
        self.own_window_shortcuts(ctx);
        self.check_hidden_king(ctx);
        if self.palette_kind == MonetPaletteKind::Wallpaper {
            crate::gui::theme::system_color::set_picked(&self.config.theme_wallpaper);
        }
        if matches!(self.palette_kind, MonetPaletteKind::Wallpaper | MonetPaletteKind::System) {
            // Pick up a new wallpaper or accent even while the window sits idle.
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
        let target_theme = MonetTheme::with_custom(self.palette_kind, &self.config.theme_custom_color);
        if self.theme != target_theme {
            self.theme = target_theme;
            apply_theme(ctx, &self.theme);
        }

        if self.requests.quit.load(std::sync::atomic::Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.requests.raise.swap(false, std::sync::atomic::Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            // Wayland may refuse to move focus; then at least flag the window.
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        if let Some(cleared) = handle_hotkey_binding(&mut self.binding_hotkey, &mut self.config, ctx) {
            for event in cleared {
                self.toasts.push(
                    ToastKind::Info,
                    format!("{} {}", t(event.portal_info().1), t("no longer has a key: that key is now used here.")),
                );
            }
            let _ = self.config.save();
            Config::sync_autostart(self.config.autostart);
            dispatch_ipc(ipc::Command::ReloadConfig);
        }
        self.check_binding_transition();
        self.take_open_request(ctx);
        // Keep the clip list (and the nav counters) current on every page.
        crate::gui::views::library_view::refresh_clips(&mut self.cached_clips, &mut self.last_clip_refresh, &self.config.save_path);

        if self.last_status_poll.elapsed().as_millis() > 100 || self.binding_hotkey.is_some() {
            self.last_status_poll = Instant::now();
            let latest = self
                .shared_status
                .try_lock()
                .ok()
                .and_then(|g| g.as_ref().cloned());
            if let Some(s) = latest {
                self.announce_status_change(&s);
                if let Some(target) = self.binding_hotkey {
                    if s.captured_hotkey_seq > self.capture_start_seq {
                        if let Some(ev) = s.captured_hotkey {
                            if ev == target {
                                self.binding_hotkey = None;
                            } else {
                                let (code, mods) = {
                                    let (k, m) = self.config.hotkey_mut(ev);
                                    (*k, *m)
                                };
                                let mods = crate::gui::views::hotkey_view::keep_double(&mut self.config, target, mods);
                                let cleared = bind_hotkey(&mut self.config, target, code, mods);
                                for event in cleared {
                                    self.toasts.push(
                                        ToastKind::Info,
                                        format!(
                                            "{} {}",
                                            t(event.portal_info().1),
                                            t("no longer has a key: that key is now used here.")
                                        ),
                                    );
                                }
                                let _ = self.config.save();
                                Config::sync_autostart(self.config.autostart);
                                dispatch_ipc(ipc::Command::ReloadConfig);
                                self.binding_hotkey = None;
                            }
                        }
                    }
                }
                self.last_status = Some(s);
            }
        }
        self.check_binding_transition();
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.binding_hotkey.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        if let Ok(st) = crate::share::GLOBAL_SHARE_STATE.lock() {
            if st.is_sharing && st.public_url.is_none() {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        let mut game_counts: Vec<(String, usize)> = Vec::new();
        for clip in &self.cached_clips {
            if let Some(entry) = game_counts.iter_mut().find(|(g, _)| *g == clip.game_tag) {
                entry.1 += 1;
            } else {
                game_counts.push((clip.game_tag.clone(), 1));
            }
        }
        crate::gui::playlist_order::apply(&mut game_counts, |(g, _)| g);

        let save_path = &self.config.save_path;
        let favorite_count = self.cached_clips.iter().filter(|c| crate::favorites::is_favorite(save_path, &c.path)).count();

        let previous_tab = self.state.active_tab;

        let replay_hk_str = crate::gui::views::hotkey_view::format_hotkey(
            self.config.hotkey_replay,
            self.config.hotkey_replay_mod,
        );
        let record_hk_str = crate::gui::views::hotkey_view::format_hotkey(
            self.config.hotkey_record,
            self.config.hotkey_record_mod,
        );

        // Fullscreen viewing: only the video, and the window follows the player's state.
        let fullscreen = self.player_state.as_ref().is_some_and(|p| p.fullscreen);
        if fullscreen != self.window_fullscreen {
            self.window_fullscreen = fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
        }
        if fullscreen {
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(egui::Color32::BLACK))
                .show(ctx, |ui| render_fullscreen(&mut self.player_state, &self.theme, ui, ctx));
            return;
        }

        if self.own_title_bar {
            title_bar::show(ctx, &self.theme, "Lapse - Replay Studio");
        }

        // Sidebar: dragged wider or narrower by its edge, or collapsed to icons.
        let max_sidebar = sidebar_max_width(ctx.screen_rect().width());
        let expanded_w = self.config.sidebar_width.clamp(SIDEBAR_MIN_WIDTH, max_sidebar);
        let collapse = ease_out(ctx.animate_bool_with_time(
            egui::Id::new("sidebar_collapse"),
            self.config.sidebar_collapsed,
            MEDIUM,
        ));
        let sidebar_w = expanded_w + (RAIL_COLLAPSED_WIDTH - expanded_w) * collapse;
        let mut sidebar_toggled = false;
        let side = if self.config.beta_ui { self.config.sidebar_side } else { crate::config::SidebarSide::Left };
        let is_recording = self.last_status.as_ref().map(|s| s.recording).unwrap_or(false);
        let is_continuous = self.last_status.as_ref().is_some_and(|s| s.mode == "Continuous");
        let is_installed = if cfg!(windows) { true } else { self.last_status.as_ref().map(|s| s.is_installed).unwrap_or(true) };
        let waiting_for_game = self.last_status.as_ref().map(|s| s.waiting_for_game).unwrap_or(false);
        // The floating menu sits on the page background with room around it.
        let bar_frame = egui::Frame::none().fill(self.theme.background).inner_margin(Margin::symmetric(8.0, 10.0));
        let menu_rect = if matches!(side, crate::config::SidebarSide::Top | crate::config::SidebarSide::Bottom) {
            let panel = if side == crate::config::SidebarSide::Top {
                egui::TopBottomPanel::top("m3_nav_bar")
            } else {
                egui::TopBottomPanel::bottom("m3_nav_bar")
            };
            let theme = self.theme;
            let player_state = &mut self.player_state;
            let background_exports = &mut self.background_exports;
            let mini_player = &mut self.mini_player;
            let mini_mode = self.config.mini_player;
            panel
                .exact_height(70.0)
                .frame(bar_frame)
                .show(ctx, |ui| {
                    crate::gui::components::nav_rail::render_nav_bar(
                        ui,
                        &theme,
                        &mut self.state.active_tab,
                        &replay_hk_str,
                        is_recording,
                        is_continuous,
                        is_installed,
                        waiting_for_game,
                        self.cached_clips.len(),
                        |cmd| dispatch_ipc(cmd),
                        |_new_tab| {
                            crate::gui::views::trimmer::mini::leave(player_state, background_exports, mini_player, mini_mode);
                        },
                    );
                })
                .response
                .rect
        } else {
            let on_right = side == crate::config::SidebarSide::Right;
            let panel = if on_right { egui::SidePanel::right("m3_nav_rail") } else { egui::SidePanel::left("m3_nav_rail") };
            let sidebar = panel
                .resizable(false)
                .exact_width(sidebar_w)
                .frame(
                    egui::Frame::default()
                        .fill(self.theme.surface_container_low)
                        .stroke(Stroke::new(1.0_f32, self.theme.outline_variant))
                        .inner_margin(Margin::symmetric(0.0, 12.0)),
                )
                .show(ctx, |ui| {
                    // While it animates, nothing may spill past the edge.
                    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                    let theme = self.theme;
                    let status = self.last_status.as_ref();
                    let is_recording = status.map(|s| s.recording).unwrap_or(false);
                    let is_continuous = status.is_some_and(|s| s.mode == "Continuous");
                    let is_installed = if cfg!(windows) { true } else { status.map(|s| s.is_installed).unwrap_or(true) };
                    let waiting_for_game = status.map(|s| s.waiting_for_game).unwrap_or(false);
                    sidebar_toggled = render_nav_rail(
                        ui,
                        &theme,
                        &mut self.state.active_tab,
                        &replay_hk_str,
                        is_recording,
                        is_continuous,
                        is_installed,
                        waiting_for_game,
                        self.cached_clips.len(),
                        favorite_count,
                        &game_counts,
                        &mut self.state.selected_game_filter,
                        self.config.sidebar_collapsed,
                        |cmd| {
                            dispatch_ipc(cmd);
                        },
                        |_new_tab| {
                            crate::gui::views::trimmer::mini::leave(&mut self.player_state, &mut self.background_exports, &mut self.mini_player, self.config.mini_player);
                        },
                    );
                });
            if sidebar_toggled {
                self.config.sidebar_collapsed = !self.config.sidebar_collapsed;
                let _ = self.config.save();
            }
            self.sidebar_resize_handle(ctx, sidebar.response.rect, max_sidebar, on_right);
            sidebar.response.rect
        };

        if self.state.active_tab != previous_tab {
            if previous_tab == NavigationTab::Settings {
                let running = self.last_status.as_ref().is_some_and(|s| s.recording);
                crate::gui::views::settings_view::apply_settings(ctx, &self.config, running, &dispatch_ipc);
            }
            crate::gui::views::trimmer::mini::leave(&mut self.player_state, &mut self.background_exports, &mut self.mini_player, self.config.mini_player);
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::default()
                    .fill(self.theme.background)
                    .inner_margin(Margin::same(20.0)),
            )
            .show(ctx, |ui| {
                if !self.config_error_dismissed {
                    if let Some(ref err) = crate::config::load_error() {
                        crate::gui::components::notice::render_config_error_notice(
                            ui,
                            &self.theme,
                            err,
                            &mut self.config_error_dismissed,
                        );
                        ui.add_space(12.0);
                    }
                }

                let share_snapshot = crate::share::GLOBAL_SHARE_STATE
                    .lock()
                    .ok()
                    .map(|st| st.clone());

                // A share that stopped with a message failed; show it once as a toast.
                if let Some(ref st) = share_snapshot {
                    if !st.is_sharing {
                        if let Some(msg) = &st.status_message {
                            self.toasts.push(ToastKind::Error, msg.clone());
                            if let Ok(mut g) = crate::share::GLOBAL_SHARE_STATE.lock() {
                                g.status_message = None;
                            }
                        }
                    }
                }

                if let Some(ref share_state) = share_snapshot {
                    if share_state.is_sharing {
                        egui::Frame::none()
                            .fill(self.theme.surface_container_highest)
                            .stroke(Stroke::new(1.5_f32, self.theme.primary))
                            .rounding(M3Shapes::LARGE)
                            .inner_margin(Margin::same(12.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (dot_rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(12.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        5.0,
                                        self.theme.success,
                                    );
                                    ui.add_space(6.0);

                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(t("LIVE STREAM PROXY ACTIVE"))
                                                    .size(12.0)
                                                    .strong()
                                                    .color(self.theme.success),
                                            );
                                            if !share_state.filename.is_empty() {
                                                let meta_label =
                                                    if share_state.file_size_str.is_empty() {
                                                        format!("({})", share_state.filename)
                                                    } else {
                                                        format!(
                                                            "({} • {})",
                                                            share_state.filename,
                                                            share_state.file_size_str
                                                        )
                                                    };
                                                ui.label(
                                                    RichText::new(meta_label)
                                                        .size(12.0)
                                                        .color(self.theme.on_surface_variant),
                                                );
                                            }
                                        });

                                        if let Some(ref url) = share_state.public_url {
                                            ui.horizontal(|ui| {
                                                ui.hyperlink_to(
                                                    RichText::new(url)
                                                        .size(13.5)
                                                        .strong()
                                                        .color(self.theme.primary)
                                                        .underline(),
                                                    url,
                                                );
                                                ui.add_space(10.0);
                                                if ui
                                                    .button(RichText::new(t("Copy Link")).size(12.0))
                                                    .clicked()
                                                {
                                                    ui.output_mut(|o| {
                                                        o.copied_text = url.to_string()
                                                    });
                                                }
                                                if ui
                                                    .button(
                                                        RichText::new(t("Open in Browser")).size(12.0),
                                                    )
                                                    .clicked()
                                                {
                                                    let _ = open::that(url);
                                                }
                                            });
                                        } else {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(
                                                    RichText::new(
                                                        t("Connecting secure public live tunnel..."),
                                                    )
                                                    .size(12.0)
                                                    .color(self.theme.outline),
                                                );
                                            });
                                        }
                                    });

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .button(
                                                    RichText::new(t("Stop Sharing"))
                                                        .size(12.0)
                                                        .color(self.theme.error),
                                                )
                                                .clicked()
                                            {
                                                crate::share::stop_live_share();
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(12.0);
                    }
                }

                if self.player_state.is_some() {
                    let (exports, mini, mode) = (&mut self.background_exports, &mut self.mini_player, self.config.mini_player);
                    render_player(&mut self.player_state, &self.theme, &self.config.save_path, self.config.beta_ui, ui, ctx, &mut |p| {
                        crate::gui::views::trimmer::mini::leave(p, exports, mini, mode);
                    });
                } else {
                    match self.state.active_tab {
                        NavigationTab::Home => {
                            let status = self.last_status.as_ref();
                            render_home(
                                &mut self.config,
                                &mut self.cached_clips,
                                &mut self.last_clip_refresh,
                                &mut self.state.active_tab,
                                &mut self.state.selected_game_filter,
                                &mut self.state.mic_enabled,
                                &mut self.state.desktop_audio_enabled,
                                &mut self.player_state,
                                status,
                                &self.available_gpus,
                                &self.theme,
                                ui,
                                |cmd| {
                                    dispatch_ipc(cmd);
                                },
                            );
                        }
                        NavigationTab::Library => {
                            render_library(
                                &mut self.cached_clips,
                                &mut self.last_clip_refresh,
                                &self.config.save_path,
                                &mut self.state.search_query,
                                &mut self.state.selected_game_filter,
                                &mut self.player_state,
                                &replay_hk_str,
                                &self.theme,
                                ui,
                            );
                        }
                        NavigationTab::Settings => {
                            if self.available_monitors.is_empty() && self.hardware_rx.is_none() {
                                self.available_monitors = get_monitors();
                            }
                            let hardware = SettingsHardwareContext {
                                available_outputs: &self.available_outputs,
                                available_inputs: &self.available_inputs,
                                available_monitors: &self.available_monitors,
                                available_gpus: &self.available_gpus,
                                status: self.last_status.as_ref(),
                            };

                            let theme = self.theme;
                            render_settings(
                                &mut self.config,
                                hardware,
                                &mut self.binding_hotkey,
                                &mut self.palette_kind,
                                &theme,
                                &mut self.state.status_banner,
                                ui,
                                |cmd| {
                                    dispatch_ipc(cmd);
                                },
                            );
                            // A floating toast, so the page doesn't jump as a banner comes and goes.
                            if let Some((msg, _)) = self.state.status_banner.take() {
                                self.toasts.push(ToastKind::Success, msg);
                            }
                        }
                        NavigationTab::About => {
                            render_about(&self.theme, &replay_hk_str, &record_hk_str, ui);
                        }
                    }
                }

            });

        use crate::gui::components::confirm::{render_delete_dialog, DeleteOutcome};
        match render_delete_dialog(ctx, &self.theme, &self.config.save_path) {
            Some(DeleteOutcome::Removed(name)) => {
                self.toasts.push(ToastKind::Info, format!("{} {}", t("Deleted"), name));
            }
            Some(DeleteOutcome::Failed(name)) => {
                self.toasts.push(ToastKind::Error, format!("{} {}", t("Could not delete"), name));
            }
            None => {}
        }

        if let Some(tab) = crate::gui::components::notice::render_setup_dialog(ctx, &self.theme) {
            if let Some(mut player) = self.player_state.take() {
                self.background_exports.adopt(&mut player);
                player.stop();
            }
            self.state.active_tab = NavigationTab::Settings;
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("m3_settings_tab_idx"), tab));
        }

        crate::gui::views::settings_view::render_restart_prompt(ctx, &self.theme, &mut self.config, &dispatch_ipc);
        // The mini player: gone once another clip is open in the editor, back in the
        // editor when asked, otherwise drawn on top.
        if self.player_state.is_some() {
            if let Some(mut m) = self.mini_player.take() {
                m.stop();
            }
        }
        if self.config.mini_player == crate::config::MiniPlayer::Off {
            if let Some(mut m) = self.mini_player.take() {
                m.stop();
            }
        }
        crate::gui::views::trimmer::mini::show(ctx, &self.theme, &mut self.mini_player, self.config.mini_player);
        crate::gui::zoom::show_level(ctx, &self.theme, &mut self.config);
        if crate::gui::views::trimmer::mini::take_open(ctx) && self.player_state.is_none() {
            self.player_state = self.mini_player.take();
        }
        self.toasts.show(ctx, &self.theme);
        let content = {
            let mut r = ctx.screen_rect();
            match side {
                crate::config::SidebarSide::Left => r.min.x = menu_rect.right(),
                crate::config::SidebarSide::Right => r.max.x = menu_rect.left(),
                crate::config::SidebarSide::Top => r.min.y = menu_rect.bottom(),
                crate::config::SidebarSide::Bottom => r.max.y = menu_rect.top(),
            }
            r
        };
        if let Some(opened) = self.background_exports.show(ctx, &self.theme, content) {
            if let Some(mut old) = self.player_state.take() {
                self.background_exports.adopt(&mut old);
                old.stop();
            }
            self.player_state = match opened {
                Opened::Clip(clip) => PlayerState::new(clip),
                Opened::Running(resumed) => match resumed.into_player() {
                    Ok(player) => Some(player),
                    Err(resumed) => {
                        self.background_exports.restore(resumed);
                        None
                    }
                },
            };
            if self.player_state.is_some() {
                self.state.active_tab = NavigationTab::Library;
            }
        }

        if crate::gui::views::welcome_view::render_welcome(ctx, &self.theme, &mut self.config, &self.available_gpus) {
            let _ = self.config.save();
            dispatch_ipc(ipc::Command::ReloadConfig);
        }

        self.check_binding_transition();

        if self.own_title_bar && !fullscreen {
            title_bar::resize_edges(ctx);
        }
    }
}

impl LapseApp {
    /// Typing "hidden king" anywhere opens the song in the browser (it isn't shipped
    /// with Lapse; it belongs to its artist).
    fn check_hidden_king(&mut self, ctx: &egui::Context) {
        const PHRASE: &str = "hidden king";
        const SONG: &str = "https://www.youtube.com/watch?v=JvGSJiMap-k";
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(text) => Some(text.to_lowercase()),
                    _ => None,
                })
                .collect()
        });
        if typed.is_empty() {
            return;
        }
        self.typed_tail.push_str(&typed);
        let keep = self.typed_tail.char_indices().rev().nth(PHRASE.len() - 1).map_or(0, |(i, _)| i);
        self.typed_tail.drain(..keep);
        if self.typed_tail.ends_with(PHRASE) {
            self.typed_tail.clear();
            let _ = open::that(SONG);
            self.toasts.push(ToastKind::Info, t("All hail the Hidden King"));
        }
    }

    /// Lapse's shortcuts while its own window has the keyboard. Desktops that only pass
    /// global shortcuts on after approval (KDE's portal) or only from X11 windows don't
    /// deliver them here, so F10 in Lapse itself did nothing.
    fn own_window_shortcuts(&mut self, ctx: &egui::Context) {
        if self.binding_hotkey.is_some() {
            return;
        }
        let typing = ctx.memory(|m| m.focus()).is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some());
        if typing {
            return;
        }
        for (event, code, mods) in self.config.press_bindings() {
            let Some(key) = egui_key(code) else { continue };
            let want = egui::Modifiers { alt: mods & 1 != 0, ctrl: mods & 2 != 0, shift: mods & 4 != 0, command: mods & 2 != 0, mac_cmd: false };
            let hit = ctx.input(|i| {
                i.events.iter().any(|e| matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, modifiers, .. }
                    if *k == key && modifiers.alt == want.alt && modifiers.ctrl == want.ctrl && modifiers.shift == want.shift))
            });
            // The logo key isn't reported by egui; such shortcuts are left to the desktop.
            if hit && mods & 8 == 0 {
                dispatch_ipc(ipc::Command::Hotkey(event));
            }
        }
    }

    /// Konami code toggles the hidden Retro Terminal palette.
    fn check_konami(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.binding_hotkey.is_some() {
            return;
        }
        const SEQ: [egui::Key; 10] = [
            egui::Key::ArrowUp,
            egui::Key::ArrowUp,
            egui::Key::ArrowDown,
            egui::Key::ArrowDown,
            egui::Key::ArrowLeft,
            egui::Key::ArrowRight,
            egui::Key::ArrowLeft,
            egui::Key::ArrowRight,
            egui::Key::B,
            egui::Key::A,
        ];
        let mut triggered = false;
        ctx.input(|i| {
            for event in &i.events {
                if let egui::Event::Key { key, pressed: true, .. } = event {
                    let key = *key;
                    if key == SEQ[self.konami_progress] {
                        self.konami_progress += 1;
                        if self.konami_progress == SEQ.len() {
                            self.konami_progress = 0;
                            triggered = true;
                        }
                    } else if key == egui::Key::ArrowUp {
                        self.konami_progress = 1;
                    } else {
                        self.konami_progress = 0;
                    }
                }
            }
        });
        if triggered {
            if self.palette_kind != MonetPaletteKind::Retro {
                self.palette_before_retro = Some(self.palette_kind);
                self.palette_kind = MonetPaletteKind::Retro;
                self.toasts.push(ToastKind::Info, t("Retro Terminal unlocked"));
            } else {
                self.palette_kind = self.palette_before_retro.take().unwrap_or(MonetPaletteKind::Midnight);
                self.toasts.push(ToastKind::Info, self.palette_kind.display_name());
            }
            self.config.theme_palette = format!("{:?}", self.palette_kind);
            let _ = self.config.save();
        }
    }

    /// Turns daemon status transitions into short toast notifications.
    fn announce_status_change(&mut self, new: &ipc::StatusResponse) {
        let Some(old) = self.last_status.as_ref() else {
            self.daemon_seen = true;
            if let Some(err) = &new.last_error {
                self.toasts.push(ToastKind::Error, format!("{}: {}", t("Recorder error"), err));
            }
            return;
        };

        if new.save_counter > old.save_counter {
            let name = new
                .last_saved
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| "clip".into());
            self.toasts.push(ToastKind::Success, format!("{} {}", t("Saved"), name));
            // Show the new clip right away.
            self.last_clip_refresh = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
        }
        if new.last_error.is_some() && new.last_error != old.last_error {
            self.toasts.push(
                ToastKind::Error,
                format!("{}: {}", t("Recorder error"), new.last_error.as_deref().unwrap_or_default()),
            );
        }
        if new.restarts > old.restarts && new.recording {
            self.toasts.push(ToastKind::Info, t("Recorder recovered automatically"));
        }
        if new.mode != old.mode {
            match new.mode.as_str() {
                "Replay" if old.mode == "None" => self.toasts.push(ToastKind::Info, t("Replay buffer started")),
                "Continuous" => self.toasts.push(ToastKind::Info, t("Recording started")),
                "None" if new.last_error.is_none() => self.toasts.push(ToastKind::Info, t("Recorder stopped")),
                _ => {}
            }
        }
    }
}

/// The egui key for a shortcut's key code (F10, KeyA, Digit1, ...).
fn egui_key(code: global_hotkey::hotkey::Code) -> Option<egui::Key> {
    let name = format!("{:?}", code);
    let name = name.strip_prefix("Key").or_else(|| name.strip_prefix("Digit")).unwrap_or(&name);
    egui::Key::from_name(name)
}

#[cfg(test)]
mod shortcut_tests {
    use global_hotkey::hotkey::Code;

    #[test]
    fn shortcut_keys_map_to_egui_keys() {
        assert_eq!(super::egui_key(Code::F10), Some(eframe::egui::Key::F10));
        assert_eq!(super::egui_key(Code::KeyK), Some(eframe::egui::Key::K));
        assert_eq!(super::egui_key(Code::Digit5), Some(eframe::egui::Key::Num5));
    }
}
