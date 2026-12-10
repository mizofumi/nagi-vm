use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{
        Seat, SeatState,
        keyboard::XkbConfig,
        pointer::{CursorImageStatus, PointerHandle},
    },
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER, Size},
    wayland::{
        compositor::{CompositorClientState, CompositorState, with_states},
        dmabuf::DmabufState,
        fractional_scale::FractionalScaleManagerState,
        output::OutputManagerState,
        selection::{data_device::DataDeviceState, primary_selection::PrimarySelectionState},
        session_lock::{LockSurface, SessionLockManagerState, SessionLocker},
        shell::xdg::{XdgShellState, XdgToplevelSurfaceData, decoration::XdgDecorationState},
        shm::ShmState,
        socket::ListeningSocketSource,
        viewporter::ViewporterState,
        xwayland_shell::XWaylandShellState,
    },
    xwayland::{X11Wm, XWayland, XWaylandEvent},
};
use tiny_skia::Pixmap;

use nagi_core::{
    AppEntry, DesktopScanner, IpcRequest, IpcResponse, NagiConfig, RectI32, RuntimeStatusSnapshot,
    SnapZone, Theme, WallpaperMode, WindowSummary,
    layout::cascade_window_position,
    paths,
};
use nagi_shell::{
    BackgroundWindowEntry, ConfirmationLayout, ContextMenuState, IndicatorAction,
    IndicatorBarModel, IndicatorLayout, IndicatorPopover, MenuAction, PopoverLayout, RgbaBuffer,
    SessionAction, SessionConfirmation, ShellPainter, WallpaperCache,
    indicator::{render_indicator_pill, render_indicator_popover},
    render_confirmation, render_titlebar,
};
use nagi_system::{SystemMonitor, audio, backlight, bluetooth, clock, network};

use crate::cursor::SystemCursor;
use crate::render::to_memory_buffer;

pub struct ManagedWindow {
    pub id: u64,
    pub window: Window,
    pub minimized: bool,
    pub snapped: Option<SnapZone>,
    pub saved_floating: Option<RectI32>,
}

pub struct CachedTitlebar {
    pub rect: RectI32,
    pub width: i32,
    pub title: String,
    pub focused: bool,
    pub maximized: bool,
    pub theme_slug: String,
    pub buffer: MemoryRenderBuffer,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

pub struct NagiState {
    pub drm_vblanks: Vec<(
        smithay::backend::drm::DrmNode,
        smithay::reexports::drm::control::crtc::Handle,
    )>,
    pub session_lock_state: SessionLockManagerState,
    pub locked: bool,
    pub lock_client: Option<ClientId>,
    pub pending_lock: Option<SessionLocker>,
    pub lock_outputs_pending: Vec<smithay::output::Output>,
    pub lock_surfaces: Vec<(smithay::output::Output, LockSurface)>,
    pub confirmation: Option<SessionConfirmation>,
    pub gpu_confirmation: Option<(RectI32, MemoryRenderBuffer)>,
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, Self>,
    pub loop_signal: LoopSignal,

    // Wayland protocol states
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub _xdg_decoration_state: XdgDecorationState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    pub _output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Self>,
    pub data_device_state: DataDeviceState,
    pub primary_selection_state: PrimarySelectionState,
    pub _viewporter_state: ViewporterState,
    pub _fractional_scale_state: FractionalScaleManagerState,
    pub xwayland_shell_state: XWaylandShellState,
    pub popups: PopupManager,

    pub seat: Seat<Self>,
    pub pointer: PointerHandle<Self>,
    pub cursor_status: CursorImageStatus,

    // XWayland state
    pub xwm: Option<X11Wm>,
    pub x11_display: Option<u32>,

    // Window & desktop management
    pub space: Space<Window>,
    pub windows: Vec<ManagedWindow>,
    pub next_window_id: u64,
    pub focused_window_id: Option<u64>,
    pub active_snap_preview: Option<SnapZone>,

    // Nagi configuration, theme, apps, system status, and UI shell
    pub config: NagiConfig,
    pub theme: Theme,
    pub scanner: DesktopScanner,
    pub apps: Vec<AppEntry>,
    pub sys_monitor: SystemMonitor,

    pub painter: ShellPainter,
    pub wallpaper_cache: WallpaperCache,
    pub menu: ContextMenuState,
    pub active_popover: Option<IndicatorPopover>,
    pub hovered_indicator: Option<nagi_shell::IndicatorSegmentKind>,

    // Cached GPU MemoryRenderBuffers (only re-uploaded when content changes!)
    pub gpu_wallpaper: Option<(RectI32, MemoryRenderBuffer)>,
    pub wallpaper_dirty: bool,

    pub indicator_layout: Option<IndicatorLayout>,
    pub gpu_indicator: Option<(RectI32, MemoryRenderBuffer)>,
    pub indicator_dirty: bool,

    pub popover_layout: Option<PopoverLayout>,
    pub gpu_popover: Option<(RectI32, MemoryRenderBuffer)>,
    pub popover_dirty: bool,

    pub gpu_menu_root: Option<(RectI32, MemoryRenderBuffer)>,
    pub gpu_menu_sub: Option<(RectI32, MemoryRenderBuffer)>,

    pub gpu_snap_preview: Option<(RectI32, MemoryRenderBuffer)>,
    pub last_snap_zone: Option<(SnapZone, RectI32)>,

    pub gpu_titlebars: HashMap<u64, CachedTitlebar>,

    /// Event-driven battery-saving flag: compositor sleeps at 0% CPU when `false`.
    pub needs_redraw: bool,
    pub running: bool,
    pub pending_screenshot: Option<PathBuf>,
    pub vt_switch_request: Option<i32>,
    pub last_input_instant: Instant,
}

impl NagiState {
    pub fn new(
        event_loop: &mut EventLoop<'static, Self>,
        display: Display<Self>,
        seat_name: &str,
    ) -> Self {
        let start_time = Instant::now();
        let dh = display.handle();
        let loop_handle = event_loop.handle();
        let loop_signal = event_loop.get_signal();

        let config = NagiConfig::load_or_default();
        let theme = Theme::resolve(&config.theme);

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let dmabuf_state = DmabufState::new();
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let fractional_scale_state = FractionalScaleManagerState::new::<Self>(&dh);
        let xwayland_shell_state = XWaylandShellState::new::<Self>(&dh);
        let popups = PopupManager::default();

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, seat_name.to_string());

        let xkb = XkbConfig {
            layout: &config.input.kb_layout,
            variant: &config.input.kb_variant,
            options: if config.input.kb_options.is_empty() {
                None
            } else {
                Some(config.input.kb_options.clone())
            },
            ..Default::default()
        };
        if seat
            .add_keyboard(
                xkb,
                config.input.repeat_delay_ms,
                config.input.repeat_rate,
            )
            .is_err()
        {
            seat.add_keyboard(XkbConfig::default(), 220, 30)
                .expect("failed to init default XKB keyboard");
        }
        let pointer = seat.add_pointer();

        let socket_name = Self::init_wayland_listener(display, &loop_handle);
        unsafe {
            std::env::set_var("WAYLAND_DISPLAY", &socket_name);
            std::env::set_var("XDG_SESSION_TYPE", "wayland");
            std::env::set_var("XDG_CURRENT_DESKTOP", "NagiWM");
        }
        tracing::info!("Nagi WM Wayland socket ready: {:?}", socket_name);

        let mut scanner = DesktopScanner::new();
        let apps = scanner.scan_applications();
        let mut sys_monitor = SystemMonitor::new();
        sys_monitor.refresh_all(&config.indicator.clock_format);

        let session_lock_state = SessionLockManagerState::new::<Self, _>(&dh, |_| true);
        let mut state = Self {
            drm_vblanks: Vec::new(),
            session_lock_state,
            locked: false,
            lock_client: None,
            pending_lock: None,
            lock_outputs_pending: Vec::new(),
            lock_surfaces: Vec::new(),
            confirmation: None,
            gpu_confirmation: None,
            start_time,
            socket_name,
            display_handle: dh,
            loop_handle: loop_handle.clone(),
            loop_signal,
            compositor_state,
            xdg_shell_state,
            _xdg_decoration_state: xdg_decoration_state,
            shm_state,
            dmabuf_state,
            _output_manager_state: output_manager_state,
            seat_state,
            data_device_state,
            primary_selection_state,
            _viewporter_state: viewporter_state,
            _fractional_scale_state: fractional_scale_state,
            xwayland_shell_state,
            popups,
            seat,
            pointer,
            cursor_status: CursorImageStatus::default_named(),
            xwm: None,
            x11_display: None,
            space: Space::default(),
            windows: Vec::new(),
            next_window_id: 1,
            focused_window_id: None,
            active_snap_preview: None,
            config,
            theme,
            scanner,
            apps,
            sys_monitor,
            painter: ShellPainter::new(),
            wallpaper_cache: WallpaperCache::default(),
            menu: ContextMenuState::new(),
            active_popover: None,
            hovered_indicator: None,
            gpu_wallpaper: None,
            wallpaper_dirty: true,
            indicator_layout: None,
            gpu_indicator: None,
            indicator_dirty: true,
            popover_layout: None,
            gpu_popover: None,
            popover_dirty: true,
            gpu_menu_root: None,
            gpu_menu_sub: None,
            gpu_snap_preview: None,
            last_snap_zone: None,
            gpu_titlebars: HashMap::new(),
            needs_redraw: true,
            running: true,
            pending_screenshot: None,
            vt_switch_request: None,
            last_input_instant: Instant::now(),
        };

        state.init_ipc_listener();
        state.schedule_clock_timer();
        state.schedule_hardware_poll_timer();

        state
    }

    fn init_wayland_listener(
        display: Display<Self>,
        loop_handle: &LoopHandle<'static, Self>,
    ) -> OsString {
        let listening_socket =
            ListeningSocketSource::new_auto().expect("failed to bind Wayland socket");
        let socket_name = listening_socket.socket_name().to_os_string();

        loop_handle
            .insert_source(listening_socket, move |client_stream, _, state| {
                if let Err(err) = state
                    .display_handle
                    .insert_client(client_stream, Arc::new(ClientState::default()))
                {
                    tracing::warn!("Failed to insert Wayland client: {err}");
                }
            })
            .expect("failed to insert Wayland socket source");

        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    unsafe {
                        let _ = display.get_mut().dispatch_clients(state);
                    }
                    Ok(PostAction::Continue)
                },
            )
            .expect("failed to insert Wayland display event source");

        socket_name
    }

    pub fn start_xwayland(&mut self) {
        use smithay::wayland::compositor::CompositorHandler;

        let Ok((xwayland, client)) = XWayland::spawn(
            &self.display_handle,
            None,
            std::iter::empty::<(String, String)>(),
            std::iter::empty::<String>(),
            true,
            Stdio::null(),
            Stdio::null(),
            |_| (),
        ) else {
            tracing::warn!("XWayland binary not available; running pure Wayland mode");
            return;
        };

        let dh = self.display_handle.clone();
        let _ = self
            .loop_handle
            .insert_source(xwayland, move |event, _, state| match event {
                XWaylandEvent::Ready {
                    x11_socket,
                    display_number,
                } => {
                    state
                        .client_compositor_state(&client)
                        .set_client_scale(1.0);
                    match X11Wm::start_wm(
                        state.loop_handle.clone(),
                        &dh,
                        x11_socket,
                        client.clone(),
                    ) {
                        Ok(mut wm) => {
                            let cursor = SystemCursor::load();
                            let img = cursor.get_image(1, Duration::ZERO);
                            let _ = wm.set_cursor(
                                &img.pixels_rgba,
                                Size::from((img.width as u16, img.height as u16)),
                                Point::from((img.xhot as u16, img.yhot as u16)),
                            );
                            unsafe {
                                std::env::set_var("DISPLAY", format!(":{display_number}"));
                            }
                            tracing::info!("XWayland ready on DISPLAY=:{display_number}");
                            state.xwm = Some(wm);
                            state.x11_display = Some(display_number);
                        }
                        Err(err) => {
                            tracing::warn!("Failed to start X11 WM over XWayland: {err}");
                        }
                    }
                }
                XWaylandEvent::Error => {
                    tracing::warn!("XWayland exited or failed during startup");
                }
            });
    }

    /// Non-blocking Calloop Unix domain socket IPC server (`$XDG_RUNTIME_DIR/nagi-wm.sock`).
    fn init_ipc_listener(&mut self) {
        let sock_path = paths::ipc_socket_path();
        let _ = fs::remove_file(&sock_path);
        let listener = match UnixListener::bind(&sock_path) {
            Ok(l) => l,
            Err(err) => {
                tracing::warn!("Failed to bind IPC socket {}: {err}", sock_path.display());
                return;
            }
        };
        let _ = listener.set_nonblocking(true);

        let _ = self.loop_handle.insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, listener, state| {
                loop {
                    match listener.accept() {
                        Ok((mut stream, _addr)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                            let mut reader = BufReader::new(match stream.try_clone() {
                                Ok(s) => s,
                                Err(_) => continue,
                            });
                            let mut line = String::new();
                            if reader.read_line(&mut line).is_ok() && !line.trim().is_empty() {
                                let resp = match serde_json::from_str::<IpcRequest>(line.trim()) {
                                    Ok(req) => state.handle_ipc_request(req),
                                    Err(err) => IpcResponse::Error {
                                        message: format!("invalid JSON: {err}"),
                                    },
                                };
                                if let Ok(mut out) = serde_json::to_string(&resp) {
                                    out.push('\n');
                                    let _ = stream.write_all(out.as_bytes());
                                    let _ = stream.flush();
                                }
                            }
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(_) => break,
                    }
                }
                Ok(PostAction::Continue)
            },
        );
    }

    /// Minute-aligned clock wakeup timer: wakes CPU only once per minute unless `show_seconds = true`.
    fn schedule_clock_timer(&self) {
        let delay = clock::duration_until_next_clock_tick(self.config.indicator.show_seconds);
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(delay), |_, _, state| {
                if state
                    .sys_monitor
                    .refresh_clock(&state.config.indicator.clock_format)
                {
                    state.indicator_dirty = true;
                    state.popover_dirty = true;
                    state.mark_redraw();
                }
                let next =
                    clock::duration_until_next_clock_tick(state.config.indicator.show_seconds);
                TimeoutAction::ToDuration(next)
            });
    }

    /// Adaptive low-frequency hardware status timer (longer sleep on battery, faster on AC).
    fn schedule_hardware_poll_timer(&self) {
        let secs = self.current_poll_interval_secs();
        let _ = self.loop_handle.insert_source(
            Timer::from_duration(Duration::from_secs(secs)),
            |_, _, state| {
                if state
                    .sys_monitor
                    .refresh_all(&state.config.indicator.clock_format)
                {
                    state.indicator_dirty = true;
                    state.popover_dirty = true;
                    state.mark_redraw();
                }
                let next_secs = state.current_poll_interval_secs();
                TimeoutAction::ToDuration(Duration::from_secs(next_secs))
            },
        );
    }

    fn current_poll_interval_secs(&self) -> u64 {
        if self.sys_monitor.on_ac_power() {
            self.config.power.poll_interval_ac_secs.max(3)
        } else {
            self.config.power.poll_interval_battery_secs.max(5)
        }
    }

    pub fn mark_redraw(&mut self) {
        self.needs_redraw = true;
    }

    pub fn request_quit(&mut self) {
        self.running = false;
        self.loop_signal.stop();
    }

    pub fn pointer_location(&self) -> Point<f64, Logical> {
        self.pointer.current_location()
    }

    pub fn primary_output_rect(&self) -> RectI32 {
        self.space
            .outputs()
            .next()
            .and_then(|o| self.space.output_geometry(o))
            .map(|r| RectI32::new(r.loc.x, r.loc.y, r.size.w, r.size.h))
            .unwrap_or_else(|| RectI32::new(0, 0, 1280, 800))
    }

    pub fn titlebar_height(&self) -> i32 {
        if self.config.window.show_titlebar {
            self.theme.titlebar_height as i32
        } else {
            0
        }
    }

    pub fn window_title(win: &Window) -> String {
        if let Some(toplevel) = win.toplevel() {
            let title = with_states(toplevel.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|d| d.lock().ok().and_then(|g| g.title.clone()))
            });
            if let Some(t) = title.filter(|s| !s.is_empty()) {
                return t;
            }
            let app_id = with_states(toplevel.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|d| d.lock().ok().and_then(|g| g.app_id.clone()))
            });
            if let Some(a) = app_id.filter(|s| !s.is_empty()) {
                return a;
            }
        } else if let Some(x11) = win.x11_surface() {
            let t = x11.title();
            if !t.is_empty() {
                return t;
            }
            let c = x11.class();
            if !c.is_empty() {
                return c;
            }
        }
        "Window".into()
    }

    pub fn window_app_id(win: &Window) -> String {
        if let Some(toplevel) = win.toplevel() {
            with_states(toplevel.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|d| d.lock().ok().and_then(|g| g.app_id.clone()))
            })
            .unwrap_or_default()
        } else if let Some(x11) = win.x11_surface() {
            x11.class()
        } else {
            String::new()
        }
    }

    pub fn register_and_map_window(&mut self, window: Window) -> u64 {
        let id = self.next_window_id;
        self.next_window_id += 1;

        let screen = self.primary_output_rect();
        let geo = window.geometry();
        let win_w = if geo.size.w > 20 { geo.size.w } else { 820 };
        let win_h = if geo.size.h > 20 { geo.size.h } else { 540 };
        let (x, y) = cascade_window_position(
            self.windows.len(),
            win_w,
            win_h,
            screen,
            self.titlebar_height(),
        );

        self.space.map_element(window.clone(), (x, y), true);
        self.windows.push(ManagedWindow {
            id,
            window: window.clone(),
            minimized: false,
            snapped: None,
            saved_floating: None,
        });
        self.focus_window(&window);
        self.indicator_dirty = true;
        self.popover_dirty = true;
        self.mark_redraw();
        id
    }

    pub fn remove_dead_windows(&mut self) {
        let before = self.windows.len();
        self.windows.retain(|mw| {
            let alive = if let Some(tl) = mw.window.toplevel() {
                tl.alive()
            } else if let Some(x11) = mw.window.x11_surface() {
                x11.alive()
            } else {
                false
            };
            if !alive {
                self.gpu_titlebars.remove(&mw.id);
            }
            alive
        });
        if self.windows.len() != before {
            self.indicator_dirty = true;
            self.popover_dirty = true;
            self.mark_redraw();
        }
    }

    pub fn window_id_for(&self, win: &Window) -> Option<u64> {
        self.windows
            .iter()
            .find(|mw| &mw.window == win)
            .map(|mw| mw.id)
    }

    pub fn focus_window(&mut self, window: &Window) {
        if self.locked || self.confirmation.is_some() {
            return;
        }
        let id = self.window_id_for(window);
        self.focused_window_id = id;
        self.space.raise_element(window, true);

        for elem in self.space.elements() {
            let active = elem == window;
            if let Some(tl) = elem.toplevel() {
                tl.with_pending_state(|st| {
                    if active {
                        st.states.set(xdg_toplevel::State::Activated);
                    } else {
                        st.states.unset(xdg_toplevel::State::Activated);
                    }
                });
                tl.send_pending_configure();
            } else if let Some(x11) = elem.x11_surface() {
                let _ = x11.set_activated(active);
            }
        }

        let serial = SERIAL_COUNTER.next_serial();
        let target_surf = window
            .toplevel()
            .map(|t| t.wl_surface().clone())
            .or_else(|| window.x11_surface().and_then(|x| x.wl_surface()));
        if let Some(kb) = self.seat.get_keyboard() {
            kb.set_focus(self, target_surf, serial);
        }
        self.mark_redraw();
    }

    pub fn minimize_window(&mut self, id: u64) {
        let Some(idx) = self.windows.iter().position(|w| w.id == id) else {
            return;
        };
        let win = self.windows[idx].window.clone();
        self.windows[idx].minimized = true;
        self.space.unmap_elem(&win);
        if self.focused_window_id == Some(id) {
            self.focused_window_id = None;
            let next_top = self.space.elements().last().cloned();
            if let Some(next) = next_top {
                self.focus_window(&next);
            } else if let Some(kb) = self.seat.get_keyboard() {
                kb.set_focus(self, Option::<WlSurface>::None, SERIAL_COUNTER.next_serial());
            }
        }
        self.indicator_dirty = true;
        self.popover_dirty = true;
        self.mark_redraw();
    }

    pub fn restore_window(&mut self, id: u64) {
        let Some(idx) = self.windows.iter().position(|w| w.id == id) else {
            return;
        };
        let win = self.windows[idx].window.clone();
        if self.windows[idx].minimized {
            self.windows[idx].minimized = false;
            let screen = self.primary_output_rect();
            let loc = self
                .windows[idx]
                .saved_floating
                .map(|r| (r.x, r.y))
                .unwrap_or_else(|| {
                    cascade_window_position(idx, 800, 520, screen, self.titlebar_height())
                });
            self.space.map_element(win.clone(), loc, true);
        }
        self.focus_window(&win);
        self.indicator_dirty = true;
        self.popover_dirty = true;
        self.mark_redraw();
    }

    pub fn close_window(&mut self, id: u64) {
        if let Some(mw) = self.windows.iter().find(|w| w.id == id) {
            if let Some(tl) = mw.window.toplevel() {
                tl.send_close();
            } else if let Some(x11) = mw.window.x11_surface() {
                let _ = x11.close();
            }
        }
    }

    pub fn toggle_maximize_window(&mut self, id: u64) {
        let Some(idx) = self.windows.iter().position(|w| w.id == id) else {
            return;
        };
        if self.windows[idx].snapped == Some(SnapZone::Maximize) {
            if let Some(prev) = self.windows[idx].saved_floating.take() {
                self.windows[idx].snapped = None;
                let win = self.windows[idx].window.clone();
                self.apply_window_rect(&win, prev, false);
            }
        } else {
            self.snap_window_to_zone(id, SnapZone::Maximize);
        }
    }

    pub fn snap_window_to_zone(&mut self, id: u64, zone: SnapZone) {
        let screen = self.primary_output_rect();
        let gap = self.config.window.gap_px;
        let tb_h = self.titlebar_height();
        let top_reserved = (self.config.indicator.margin_top
            + self.theme.indicator_height as i32
            + 4)
            .max(36);
        let Some(idx) = self.windows.iter().position(|w| w.id == id) else {
            return;
        };
        let win = self.windows[idx].window.clone();
        if self.windows[idx].saved_floating.is_none()
            && let Some(loc) = self.space.element_location(&win)
        {
            let sz = win.geometry().size;
            self.windows[idx].saved_floating = Some(RectI32::new(loc.x, loc.y, sz.w, sz.h));
        }
        self.windows[idx].snapped = Some(zone);
        let target = zone.target_geometry(screen, gap, tb_h, top_reserved);
        self.apply_window_rect(&win, target, zone == SnapZone::Maximize);
    }

    pub fn apply_window_rect(&mut self, win: &Window, rect: RectI32, maximized: bool) {
        self.space.map_element(win.clone(), (rect.x, rect.y), true);
        if let Some(tl) = win.toplevel() {
            tl.with_pending_state(|st| {
                st.size = Some((rect.w.max(120), rect.h.max(80)).into());
                if maximized {
                    st.states.set(xdg_toplevel::State::Maximized);
                } else {
                    st.states.unset(xdg_toplevel::State::Maximized);
                }
            });
            tl.send_pending_configure();
        } else if let Some(x11) = win.x11_surface() {
            let _ = x11.configure(smithay::utils::Rectangle::new(
                (rect.x, rect.y).into(),
                (rect.w.max(120), rect.h.max(80)).into(),
            ));
        }
        self.mark_redraw();
    }

    pub fn cycle_focus(&mut self) {
        if self.windows.is_empty() {
            return;
        }
        let cur_pos = self
            .focused_window_id
            .and_then(|id| self.windows.iter().position(|w| w.id == id))
            .unwrap_or(0);
        let next_idx = (cur_pos + 1) % self.windows.len();
        let next_id = self.windows[next_idx].id;
        self.restore_window(next_id);
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.locked {
            return self.lock_surfaces.iter().find_map(|(output, surface)| {
                let geo = self.space.output_geometry(output)?;
                (surface.alive() && geo.contains(pos.to_i32_round()))
                    .then(|| (surface.wl_surface().clone(), geo.loc.to_f64()))
            });
        }
        if self.confirmation.is_some() {
            return None;
        }
        self.space
            .element_under(pos)
            .and_then(|(window, location)| {
                window
                    .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                    .map(|(s, p)| (s, (p + location).to_f64()))
            })
    }

    /// Synchronizes all dirty `nagi-shell` software canvases into `MemoryRenderBuffer`s.
    pub fn sync_shell_textures(&mut self, screen_w: i32, screen_h: i32) {
        self.remove_dead_windows();

        // 1. Wallpaper
        if self.wallpaper_dirty
            || self
                .gpu_wallpaper
                .as_ref()
                .map(|(r, _)| r.w != screen_w || r.h != screen_h)
                .unwrap_or(true)
        {
            let buf = self
                .wallpaper_cache
                .get_or_render(screen_w, screen_h, &self.config.wallpaper, &self.theme);
            let mem = to_memory_buffer(buf, true);
            self.gpu_wallpaper = Some((RectI32::new(0, 0, screen_w, screen_h), mem));
            self.wallpaper_dirty = false;
        }

        // 2. Top-right floating indicator pill & optional mini-popover
        let bg_windows: Vec<BackgroundWindowEntry> = self
            .windows
            .iter()
            .map(|mw| BackgroundWindowEntry {
                id: mw.id,
                title: Self::window_title(&mw.window),
                minimized: mw.minimized,
            })
            .collect();

        let model = IndicatorBarModel {
            sys: self.sys_monitor.snapshot().clone(),
            bg_windows,
            hovered: self.hovered_indicator,
            active_popover: self.active_popover,
        };

        if self.indicator_dirty || self.gpu_indicator.is_none() {
            let layout = render_indicator_pill(
                &mut self.painter,
                screen_w,
                &model,
                &self.config.indicator,
                &self.config.power,
                &self.theme,
            );
            let mem = to_memory_buffer(&layout.buffer, false);
            self.gpu_indicator = Some((layout.screen_rect, mem));
            self.indicator_layout = Some(layout);
            self.indicator_dirty = false;
            self.popover_dirty = true;
        }

        if let Some(pop) = self.active_popover {
            if (self.popover_dirty || self.gpu_popover.is_none())
                && let Some(ref pill_layout) = self.indicator_layout
            {
                let pop_layout = render_indicator_popover(
                    &mut self.painter,
                    pop,
                    pill_layout,
                    screen_w,
                    &model,
                    &self.theme,
                );
                let mem = to_memory_buffer(&pop_layout.buffer, false);
                self.gpu_popover = Some((pop_layout.screen_rect, mem));
                self.popover_layout = Some(pop_layout);
                self.popover_dirty = false;
            }
        } else {
            self.gpu_popover = None;
            self.popover_layout = None;
        }

        // 3. Right-click context menu
        if self.menu.open {
            let (root_res, sub_res) =
                self.menu
                    .render_if_needed(&mut self.painter, screen_w, screen_h, &self.theme);
            self.gpu_menu_root = root_res.map(|(r, b)| (r, to_memory_buffer(b, false)));
            self.gpu_menu_sub = sub_res.map(|(r, b)| (r, to_memory_buffer(b, false)));
        } else {
            self.gpu_menu_root = None;
            self.gpu_menu_sub = None;
        }

        let layout = ConfirmationLayout::new(self.primary_output_rect());
        self.gpu_confirmation = self.confirmation.as_ref().map(|dialog| {
            let buf = render_confirmation(&mut self.painter, dialog, &layout, &self.theme);
            (layout.panel, to_memory_buffer(&buf, false))
        });

        // 4. Edge-snap preview overlay
        if let Some(zone) = self.active_snap_preview {
            let screen = RectI32::new(0, 0, screen_w, screen_h);
            let tb_h = self.titlebar_height();
            let top_res = (self.config.indicator.margin_top
                + self.theme.indicator_height as i32
                + 4)
                .max(36);
            let client_rect = zone.target_geometry(screen, self.config.window.gap_px, tb_h, top_res);
            let full_rect = RectI32::new(
                client_rect.x,
                client_rect.y - tb_h,
                client_rect.w,
                client_rect.h + tb_h,
            );
            if self.last_snap_zone != Some((zone, full_rect)) {
                let mut pm =
                    Pixmap::new(full_rect.w.max(10) as u32, full_rect.h.max(10) as u32).unwrap();
                nagi_shell::canvas::fill_rounded_rect(
                    &mut pm,
                    0.0,
                    0.0,
                    full_rect.w as f32,
                    full_rect.h as f32,
                    self.theme.corner_radius,
                    self.theme.accent.with_alpha(52),
                );
                nagi_shell::canvas::stroke_rounded_rect(
                    &mut pm,
                    1.0,
                    1.0,
                    (full_rect.w - 2) as f32,
                    (full_rect.h - 2) as f32,
                    self.theme.corner_radius,
                    2.0,
                    self.theme.accent.with_alpha(190),
                );
                let rgba = RgbaBuffer::from_pixmap(pm);
                self.gpu_snap_preview = Some((full_rect, to_memory_buffer(&rgba, false)));
                self.last_snap_zone = Some((zone, full_rect));
            }
        } else {
            self.gpu_snap_preview = None;
            self.last_snap_zone = None;
        }

        // 5. Window server-side minimal titlebars
        let tb_h = self.titlebar_height();
        if tb_h > 0 {
            for mw in &self.windows {
                if mw.minimized {
                    continue;
                }
                let Some(loc) = self.space.element_location(&mw.window) else {
                    continue;
                };
                let geo = mw.window.geometry();
                let w = geo.size.w.max(120);
                let title = Self::window_title(&mw.window);
                let focused = self.focused_window_id == Some(mw.id);
                let maximized = mw.snapped == Some(SnapZone::Maximize);
                let rect = RectI32::new(loc.x, loc.y - tb_h, w, tb_h);

                let needs_regen = self
                    .gpu_titlebars
                    .get(&mw.id)
                    .map(|c| {
                        c.width != w
                            || c.title != title
                            || c.focused != focused
                            || c.maximized != maximized
                            || c.theme_slug != self.theme.slug
                            || c.rect.h != tb_h
                    })
                    .unwrap_or(true);

                if needs_regen {
                    let buf = render_titlebar(
                        &mut self.painter,
                        w,
                        tb_h,
                        &title,
                        focused,
                        maximized,
                        &self.theme,
                    );
                    let mem = to_memory_buffer(&buf, false);
                    self.gpu_titlebars.insert(
                        mw.id,
                        CachedTitlebar {
                            rect,
                            width: w,
                            title,
                            focused,
                            maximized,
                            theme_slug: self.theme.slug.clone(),
                            buffer: mem,
                        },
                    );
                } else if let Some(cached) = self.gpu_titlebars.get_mut(&mw.id) {
                    cached.rect = rect;
                }
            }
        }
    }

    pub fn execute_menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::LaunchCommand(cmd) => self.spawn_command(&cmd),
            MenuAction::ToggleWifi(on) => {
                let _ = network::set_wifi_enabled(on);
                self.sys_monitor
                    .refresh_all(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
            }
            MenuAction::ConnectWifi(ssid) => {
                if network::connect_wifi(&ssid, None).is_err() {
                    self.open_settings_tab("wifi");
                }
                self.sys_monitor
                    .refresh_all(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
            }
            MenuAction::ToggleBluetooth(on) => {
                let _ = bluetooth::set_bluetooth_enabled(on);
                self.sys_monitor
                    .refresh_all(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
            }
            MenuAction::ConnectBluetooth(mac) => {
                let _ = bluetooth::connect_bluetooth_device(&mac);
                self.sys_monitor
                    .refresh_all(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
            }
            MenuAction::SetWallpaperPath(path) => {
                self.config.wallpaper.path = Some(path);
                if matches!(
                    self.config.wallpaper.mode,
                    WallpaperMode::Gradient | WallpaperMode::Solid
                ) {
                    self.config.wallpaper.mode = WallpaperMode::Cover;
                }
                let _ = self.config.save();
                self.wallpaper_cache.invalidate();
                self.wallpaper_dirty = true;
            }
            MenuAction::SetWallpaperMode(mode) => {
                self.config.wallpaper.mode = mode;
                let _ = self.config.save();
                self.wallpaper_cache.invalidate();
                self.wallpaper_dirty = true;
            }
            MenuAction::SetThemeSlug(slug) => {
                self.theme = Theme::resolve(&slug);
                self.config.theme = self.theme.slug.clone();
                let _ = self.config.save();
                self.invalidate_all_theme_surfaces();
            }
            MenuAction::OpenSettingsTab(tab) => self.open_settings_tab(tab),
            MenuAction::ReloadConfig => self.reload_config_and_apps(),
            MenuAction::Session(action) => {
                if action.needs_confirmation() {
                    self.active_popover = None;
                    self.confirmation = Some(SessionConfirmation {
                        action,
                        confirm_selected: false,
                    });
                    if let Some(kb) = self.seat.get_keyboard() {
                        kb.set_focus(self, None, SERIAL_COUNTER.next_serial());
                    }
                } else {
                    self.perform_session_action(action);
                }
            }
        }
        self.mark_redraw();
    }

    pub fn finish_session_confirmation(&mut self, confirm: bool) {
        if let Some(dialog) = self.confirmation.take() {
            self.gpu_confirmation = None;
            if confirm {
                self.perform_session_action(dialog.action);
            }
            if let Some(win) = self
                .focused_window_id
                .and_then(|id| self.windows.iter().find(|w| w.id == id))
                .map(|w| w.window.clone())
            {
                self.focus_window(&win);
            }
            self.mark_redraw();
        }
    }

    fn perform_session_action(&mut self, action: SessionAction) {
        match action {
            SessionAction::Logout => self.request_quit(),
            SessionAction::Lock => self.spawn_session_command("swaylock", &["--color", "000000"]),
            SessionAction::Reboot => self.spawn_session_command("systemctl", &["reboot"]),
            SessionAction::Shutdown => self.spawn_session_command("systemctl", &["poweroff"]),
        }
    }

    fn spawn_session_command(&self, program: &'static str, args: &[&str]) {
        match Command::new(program)
            .args(args)
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
        {
            Ok(mut child) => {
                std::thread::spawn(move || match child.wait() {
                    Ok(status) if status.success() => {}
                    result => tracing::warn!("Session command {program} failed: {result:?}"),
                });
            }
            Err(err) => tracing::warn!("Could not start session command {program}: {err}"),
        }
    }

    /// Confirm locking only after the old desktop has left every scanout.
    pub fn lock_frame_presented(&mut self, output: &smithay::output::Output) {
        self.lock_outputs_pending.retain(|o| o != output);
        if self.lock_outputs_pending.is_empty() {
            if let Some(locker) = self.pending_lock.take() {
                locker.lock();
            }
        }
    }

    pub fn execute_indicator_action(&mut self, action: IndicatorAction) {
        match action {
            IndicatorAction::TogglePopover(pop) => {
                if self.active_popover == Some(pop) {
                    self.active_popover = None;
                } else {
                    self.active_popover = Some(pop);
                }
                self.indicator_dirty = true;
                self.popover_dirty = true;
            }
            IndicatorAction::SetVolume(pct) => {
                audio::set_volume_percent(pct);
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
            }
            IndicatorAction::ToggleMute => {
                audio::toggle_mute();
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
            }
            IndicatorAction::SetBrightness(pct) => {
                backlight::set_backlight_percent(pct);
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
            }
            IndicatorAction::ToggleWifi(on) => {
                network::set_wifi_enabled(on);
                self.sys_monitor
                    .refresh_all(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
            }
            IndicatorAction::ToggleBluetooth(on) => {
                bluetooth::set_bluetooth_enabled(on);
                self.sys_monitor
                    .refresh_all(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
            }
            IndicatorAction::RestoreWindow(id) => {
                self.active_popover = None;
                self.restore_window(id);
            }
            IndicatorAction::ActivateTrayItem(item) => {
                let loc = self.pointer_location();
                self.sys_monitor
                    .tray_host()
                    .activate_item(&item, loc.x as i32, loc.y as i32);
                self.active_popover = None;
                self.indicator_dirty = true;
            }
            IndicatorAction::OpenSettingsTab(tab) => {
                self.active_popover = None;
                self.indicator_dirty = true;
                self.open_settings_tab(tab);
            }
        }
        self.mark_redraw();
    }

    pub fn open_settings_tab(&self, tab: &str) {
        // Resolve sibling binary first (supports running straight from `target/release/` or `/usr/bin/`)
        let settings_bin = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| p.join("nagi-settings")))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("nagi-settings"));

        let mut cmd = Command::new(settings_bin);
        cmd.args(["--tab", tab])
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(d) = self.x11_display {
            cmd.env("DISPLAY", format!(":{d}"));
        }
        if let Err(err) = cmd.spawn() {
            tracing::warn!("Failed to launch nagi-settings: {err}");
        }
    }

    pub fn spawn_command(&self, raw_cmd: &str) {
        let trimmed = raw_cmd.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut cmd = Command::new("sh");
        cmd.args(["-c", trimmed])
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(d) = self.x11_display {
            cmd.env("DISPLAY", format!(":{d}"));
        }
        if let Err(err) = cmd.spawn() {
            tracing::warn!("Failed to spawn '{trimmed}': {err}");
        }
    }

    pub fn reload_config_and_apps(&mut self) {
        self.config = NagiConfig::load_or_default();
        self.theme = Theme::resolve(&self.config.theme);
        self.apps = self.scanner.scan_applications();
        self.sys_monitor
            .refresh_all(&self.config.indicator.clock_format);
        self.invalidate_all_theme_surfaces();
        self.mark_redraw();
    }

    pub fn invalidate_all_theme_surfaces(&mut self) {
        self.wallpaper_cache.invalidate();
        self.wallpaper_dirty = true;
        self.indicator_dirty = true;
        self.popover_dirty = true;
        self.gpu_titlebars.clear();
        self.last_snap_zone = None;
        if self.menu.open {
            let (ax, ay) = (self.menu.anchor_x, self.menu.anchor_y);
            self.menu.open_at(
                ax,
                ay,
                &self.config,
                &mut self.scanner,
                self.sys_monitor.snapshot(),
            );
        }
    }

    fn handle_ipc_request(&mut self, req: IpcRequest) -> IpcResponse {
        if self.locked && !matches!(req, IpcRequest::Ping | IpcRequest::GetStatus) {
            return IpcResponse::Error {
                message: "Session is locked".into(),
            };
        }
        match req {
            IpcRequest::Ping => IpcResponse::Ok {
                message: "pong".into(),
            },
            IpcRequest::GetStatus => {
                let sys = self.sys_monitor.snapshot();
                let snapshot = RuntimeStatusSnapshot {
                    theme_slug: self.theme.slug.clone(),
                    theme_name: self.theme.name.clone(),
                    wayland_socket: self.socket_name.to_string_lossy().into_owned(),
                    x11_display: self.x11_display.map(|d| format!(":{d}")),
                    windows: self
                        .windows
                        .iter()
                        .map(|mw| WindowSummary {
                            id: mw.id,
                            title: Self::window_title(&mw.window),
                            app_id: Self::window_app_id(&mw.window),
                            minimized: mw.minimized,
                            focused: self.focused_window_id == Some(mw.id),
                        })
                        .collect(),
                    battery_percent: sys.battery.present.then_some(sys.battery.percent),
                    battery_charging: sys.battery.charging,
                    battery_watts: sys.battery.watts(),
                    volume_percent: sys.audio.percent,
                    volume_muted: sys.audio.muted,
                    brightness_percent: sys.backlight.percent,
                    wifi_enabled: sys.wifi.enabled,
                    wifi_ssid: sys.wifi.ssid.clone(),
                    bluetooth_enabled: sys.bluetooth.enabled,
                    bluetooth_connected: sys.bluetooth.connected_devices.clone(),
                };
                IpcResponse::Status {
                    snapshot: Box::new(snapshot),
                }
            }
            IpcRequest::ReloadConfig => {
                self.reload_config_and_apps();
                IpcResponse::Ok {
                    message: "reloaded".into(),
                }
            }
            IpcRequest::ApplyTheme(theme) => {
                self.theme = *theme;
                self.invalidate_all_theme_surfaces();
                self.mark_redraw();
                IpcResponse::Ok {
                    message: "theme applied live".into(),
                }
            }
            IpcRequest::SetThemeSlug(slug) => {
                self.execute_menu_action(MenuAction::SetThemeSlug(slug));
                IpcResponse::Ok {
                    message: "theme switched".into(),
                }
            }
            IpcRequest::SetWallpaper { path, mode } => {
                self.config.wallpaper.path = path.map(PathBuf::from);
                self.config.wallpaper.mode = mode;
                let _ = self.config.save();
                self.wallpaper_cache.invalidate();
                self.wallpaper_dirty = true;
                self.mark_redraw();
                IpcResponse::Ok {
                    message: "wallpaper updated".into(),
                }
            }
            IpcRequest::SetVolume(v) => {
                self.execute_indicator_action(IndicatorAction::SetVolume(v));
                IpcResponse::Ok {
                    message: "volume updated".into(),
                }
            }
            IpcRequest::AdjustVolume(delta) => {
                audio::adjust_volume_percent(delta);
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
                self.mark_redraw();
                IpcResponse::Ok {
                    message: "volume adjusted".into(),
                }
            }
            IpcRequest::ToggleMute => {
                self.execute_indicator_action(IndicatorAction::ToggleMute);
                IpcResponse::Ok {
                    message: "mute toggled".into(),
                }
            }
            IpcRequest::SetBrightness(b) => {
                self.execute_indicator_action(IndicatorAction::SetBrightness(b));
                IpcResponse::Ok {
                    message: "brightness updated".into(),
                }
            }
            IpcRequest::AdjustBrightness(delta) => {
                backlight::adjust_backlight_percent(delta);
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
                self.mark_redraw();
                IpcResponse::Ok {
                    message: "brightness adjusted".into(),
                }
            }
            IpcRequest::SetWifiEnabled(on) => {
                self.execute_indicator_action(IndicatorAction::ToggleWifi(on));
                IpcResponse::Ok {
                    message: "wifi updated".into(),
                }
            }
            IpcRequest::SetBluetoothEnabled(on) => {
                self.execute_indicator_action(IndicatorAction::ToggleBluetooth(on));
                IpcResponse::Ok {
                    message: "bluetooth updated".into(),
                }
            }
            IpcRequest::LaunchCommand(cmd) => {
                self.spawn_command(&cmd);
                IpcResponse::Ok {
                    message: "spawned".into(),
                }
            }
            IpcRequest::RestoreWindow(id) => {
                self.restore_window(id);
                IpcResponse::Ok {
                    message: "restored".into(),
                }
            }
            IpcRequest::MinimizeWindow(id) => {
                self.minimize_window(id);
                IpcResponse::Ok {
                    message: "minimized".into(),
                }
            }
            IpcRequest::CloseWindow(id) => {
                self.close_window(id);
                IpcResponse::Ok {
                    message: "close requested".into(),
                }
            }
            IpcRequest::SaveScreenshot(path) => {
                self.pending_screenshot = Some(PathBuf::from(path));
                self.mark_redraw();
                IpcResponse::Ok {
                    message: "screenshot scheduled".into(),
                }
            }
            IpcRequest::Quit => {
                self.request_quit();
                IpcResponse::Ok {
                    message: "quitting".into(),
                }
            }
        }
    }
}
