use std::os::unix::io::OwnedFd;

use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        renderer::utils::on_commit_buffer_handler,
    },
    desktop::{PopupKind, Window, find_popup_root_surface, get_popup_toplevel_coords},
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DnDGrab, DndGrabHandler, GrabType, Source},
        pointer::{CursorImageStatus, Focus, GrabStartData as PointerGrabStartData},
    },
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel,
        },
        wayland_server::{
            Client, Resource,
            protocol::{wl_buffer, wl_output, wl_seat, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Rectangle, Serial},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface, with_states,
        },
        dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
        fractional_scale::{FractionalScaleHandler, with_fractional_scale},
        output::OutputHandler,
        selection::{
            SelectionHandler, SelectionSource, SelectionTarget,
            data_device::{
                DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler,
                clear_data_device_selection, current_data_device_selection_userdata,
                request_data_device_client_selection, set_data_device_focus,
                set_data_device_selection,
            },
            primary_selection::{
                PrimarySelectionHandler, PrimarySelectionState, clear_primary_selection,
                current_primary_selection_userdata, request_primary_client_selection,
                set_primary_focus, set_primary_selection,
            },
        },
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
            decoration::XdgDecorationHandler,
        },
        shm::{ShmHandler, ShmState},
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{
        X11Surface, X11Wm, XwmHandler,
        xwm::{Reorder, ResizeEdge as X11ResizeEdge, XwmId},
    },
};

use nagi_core::{RectI32, ResizeEdgeMask, SnapZone};

use crate::input::{MoveWindowGrab, ResizeWindowGrab};
use crate::state::{ClientState, NagiState};

impl SessionLockHandler for NagiState {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock_state
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        if self.locked {
            return;
        }
        self.lock_client = confirmation
            .ext_session_lock()
            .client()
            .map(|client| client.id());
        self.locked = true;
        self.menu.close();
        self.confirmation = None;
        self.active_popover = None;
        self.active_snap_preview = None;
        self.pending_screenshot = None;
        self.lock_outputs_pending = self.space.outputs().cloned().collect();
        self.pending_lock = Some(confirmation);
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        if let Some(kb) = self.seat.get_keyboard() {
            kb.set_focus(self, None, serial);
        }
        let pointer = self.pointer.clone();
        pointer.unset_grab(self, serial, 0);
        pointer.motion(
            self,
            None,
            &smithay::input::pointer::MotionEvent {
                location: pointer.current_location(),
                serial,
                time: 0,
            },
        );
        pointer.frame(self);
        self.mark_redraw();
    }

    fn unlock(&mut self) {
        self.locked = false;
        self.lock_client = None;
        self.pending_lock = None;
        self.lock_outputs_pending.clear();
        self.lock_surfaces.clear();
        if let Some(kb) = self.seat.get_keyboard() {
            kb.set_focus(self, None, smithay::utils::SERIAL_COUNTER.next_serial());
        }
        self.mark_redraw();
    }

    fn new_surface(&mut self, surface: LockSurface, output: wl_output::WlOutput) {
        if !self.locked
            || surface.wl_surface().client().map(|client| client.id()) != self.lock_client
        {
            return;
        }
        let Some(output) = smithay::output::Output::from_resource(&output) else {
            return;
        };
        let Some(geo) = self.space.output_geometry(&output) else {
            return;
        };
        surface.with_pending_state(|state| {
            state.size = Some((geo.size.w as u32, geo.size.h as u32).into())
        });
        surface.send_configure();
        if let Some(kb) = self.seat.get_keyboard() {
            kb.set_focus(
                self,
                Some(surface.wl_surface().clone()),
                smithay::utils::SERIAL_COUNTER.next_serial(),
            );
        }
        self.lock_surfaces.push((output, surface));
        self.mark_redraw();
    }
}

// --- Compositor / Buffer / SHM / DMA-BUF ---

impl CompositorHandler for NagiState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        if let Some(cs) = client.get_data::<ClientState>() {
            &cs.compositor_state
        } else if let Some(xcs) = client.get_data::<smithay::xwayland::XWaylandClientData>() {
            &xcs.compositor_state
        } else {
            panic!("unknown client data type")
        }
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);

        if !is_sync_subsurface(surface) {
            let mut root = surface.clone();
            while let Some(parent) = get_parent(&root) {
                root = parent;
            }
            if let Some(win) = self
                .space
                .elements()
                .find(|w| {
                    w.toplevel().map(|t| t.wl_surface() == &root).unwrap_or(false)
                        || w.x11_surface()
                            .and_then(|x| x.wl_surface())
                            .map(|s| s == root)
                            .unwrap_or(false)
                })
                .cloned()
            {
                win.on_commit();
            }
        }

        // Send initial configure on first toplevel commit if needed
        if let Some(mw) = self
            .windows
            .iter()
            .find(|mw| {
                mw.window
                    .toplevel()
                    .map(|t| t.wl_surface() == surface)
                    .unwrap_or(false)
            })
        {
            if let Some(tl) = mw.window.toplevel() {
                let initial_sent = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|d| d.lock().ok().map(|g| g.initial_configure_sent))
                        .unwrap_or(false)
                });
                if !initial_sent {
                    let mode = if self.config.window.show_titlebar {
                        DecorationMode::ServerSide
                    } else {
                        DecorationMode::ClientSide
                    };
                    tl.with_pending_state(|st| {
                        st.decoration_mode = Some(mode);
                    });
                    tl.send_configure();
                }
            }
        }

        // Handle popup commits
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(ref xdg)) = self.popups.find_popup(surface)
            && !xdg.is_initial_configure_sent()
        {
            let _ = xdg.send_configure();
        }

        self.mark_redraw();
    }
}

impl BufferHandler for NagiState {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for NagiState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl DmabufHandler for NagiState {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        _dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        let _ = notifier.successful::<Self>();
    }
}

impl FractionalScaleHandler for NagiState {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self
            .space
            .outputs()
            .next()
            .map(|o| o.current_scale().fractional_scale())
            .unwrap_or(1.0);
        with_states(&surface, |states| {
            with_fractional_scale(states, |fs| {
                fs.set_preferred_scale(scale);
            });
        });
    }
}

// --- XDG Shell & Server-Side Decorations ---

impl XdgShellHandler for NagiState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let mode = if self.config.window.show_titlebar {
            DecorationMode::ServerSide
        } else {
            DecorationMode::ClientSide
        };
        surface.with_pending_state(|st| {
            st.decoration_mode = Some(mode);
        });
        let window = Window::new_wayland_window(surface);
        self.register_and_map_window(window);
    }

    fn toplevel_destroyed(&mut self, _surface: ToplevelSurface) {
        self.remove_dead_windows();
        self.mark_redraw();
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
        self.mark_redraw();
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
        self.mark_redraw();
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let Some(seat) = Seat::<Self>::from_resource(&seat) else {
            return;
        };
        let wl_surface = surface.wl_surface();
        if self.locked || self.confirmation.is_some() {
            return;
        }
        let Some(start_data) = check_pointer_grab(&seat, wl_surface, serial) else {
            return;
        };
        let Some(mw) = self
            .windows
            .iter()
            .find(|mw| {
                mw.window
                    .toplevel()
                    .map(|t| t.wl_surface() == wl_surface)
                    .unwrap_or(false)
            })
        else {
            return;
        };
        let win = mw.window.clone();
        let win_id = mw.id;
        let Some(initial_window_location) = self.space.element_location(&win) else {
            return;
        };
        if let Some(ptr) = seat.get_pointer() {
            ptr.set_grab(
                self,
                MoveWindowGrab {
                    start_data,
                    window_id: win_id,
                    window: win,
                    initial_window_location,
                },
                serial,
                Focus::Clear,
            );
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        let Some(seat) = Seat::<Self>::from_resource(&seat) else {
            return;
        };
        let wl_surface = surface.wl_surface();
        if self.locked || self.confirmation.is_some() {
            return;
        }
        let Some(start_data) = check_pointer_grab(&seat, wl_surface, serial) else {
            return;
        };
        let Some(mw) = self
            .windows
            .iter()
            .find(|mw| {
                mw.window
                    .toplevel()
                    .map(|t| t.wl_surface() == wl_surface)
                    .unwrap_or(false)
            })
        else {
            return;
        };
        let win = mw.window.clone();
        let win_id = mw.id;
        let Some(loc) = self.space.element_location(&win) else {
            return;
        };
        let sz = win.geometry().size;
        let mask = xdg_edges_to_mask(edges);
        surface.with_pending_state(|st| {
            st.states.set(xdg_toplevel::State::Resizing);
        });
        surface.send_pending_configure();

        if let Some(ptr) = seat.get_pointer() {
            ptr.set_grab(
                self,
                ResizeWindowGrab {
                    start_data,
                    window_id: win_id,
                    window: win,
                    edges: mask,
                    initial_rect: RectI32::new(loc.x, loc.y, sz.w, sz.h),
                },
                serial,
                Focus::Clear,
            );
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.find_toplevel_id(&surface) {
            self.snap_window_to_zone(id, SnapZone::Maximize);
        } else {
            surface.send_configure();
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.find_toplevel_id(&surface) {
            self.toggle_maximize_window(id);
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.find_toplevel_id(&surface) {
            self.minimize_window(id);
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<wl_output::WlOutput>,
    ) {
        if let Some(id) = self.find_toplevel_id(&surface) {
            self.snap_window_to_zone(id, SnapZone::Maximize);
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.find_toplevel_id(&surface) {
            self.toggle_maximize_window(id);
        }
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}
}

impl XdgDecorationHandler for NagiState {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        let mode = if self.config.window.show_titlebar {
            DecorationMode::ServerSide
        } else {
            DecorationMode::ClientSide
        };
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(mode);
        });
        toplevel.send_pending_configure();
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: DecorationMode) {
        let chosen = if self.config.window.show_titlebar {
            DecorationMode::ServerSide
        } else {
            mode
        };
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(chosen);
        });
        toplevel.send_pending_configure();
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        let mode = if self.config.window.show_titlebar {
            DecorationMode::ServerSide
        } else {
            DecorationMode::ClientSide
        };
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(mode);
        });
        toplevel.send_pending_configure();
    }
}

// --- Seat, Clipboard & Drag-and-Drop ---

impl SeatHandler for NagiState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor_status = image;
        self.mark_redraw();
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client.clone());
        set_primary_focus(dh, seat, client);
    }
}

impl SelectionHandler for NagiState {
    type SelectionUserData = ();

    fn new_selection(
        &mut self,
        ty: SelectionTarget,
        source: Option<SelectionSource>,
        _seat: Seat<Self>,
    ) {
        if let Some(xwm) = self.xwm.as_mut() {
            let _ = xwm.new_selection(ty, source.map(|s| s.mime_types()));
        }
    }

    fn send_selection(
        &mut self,
        ty: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _seat: Seat<Self>,
        _user_data: &(),
    ) {
        if let Some(xwm) = self.xwm.as_mut() {
            let _ = xwm.send_selection(ty, mime_type, fd);
        }
    }
}

impl DataDeviceHandler for NagiState {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
    }
}

impl PrimarySelectionHandler for NagiState {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.primary_selection_state
    }
}

impl DndGrabHandler for NagiState {}

impl WaylandDndGrabHandler for NagiState {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        _icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        type_: GrabType,
    ) {
        if self.locked || self.confirmation.is_some() {
            source.cancel();
            return;
        }
        match type_ {
            GrabType::Pointer => {
                if let Some(ptr) = seat.get_pointer()
                    && let Some(start_data) = ptr.grab_start_data()
                {
                    let grab = DnDGrab::new_pointer(&self.display_handle, start_data, source, seat);
                    ptr.set_grab(self, grab, serial, Focus::Keep);
                }
            }
            GrabType::Touch => {
                source.cancel();
            }
        }
    }
}

impl OutputHandler for NagiState {}

// --- XWayland Integration ---

impl XWaylandShellHandler for NagiState {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland_shell_state
    }
}

impl XwmHandler for NagiState {
    fn xwm_state(&mut self, _xwm: XwmId) -> &mut X11Wm {
        self.xwm.as_mut().expect("X11Wm initialized")
    }

    fn new_window(&mut self, _xwm: XwmId, _window: X11Surface) {}
    fn new_override_redirect_window(&mut self, _xwm: XwmId, _window: X11Surface) {}

    fn map_window_request(&mut self, _xwm: XwmId, window: X11Surface) {
        let _ = window.set_mapped(true);
        let win = Window::new_x11_window(window.clone());
        self.register_and_map_window(win.clone());
        if let Some(bbox) = self.space.element_bbox(&win) {
            let _ = window.configure(Some(bbox));
        }
    }

    fn mapped_override_redirect_window(&mut self, _xwm: XwmId, window: X11Surface) {
        let loc = window.geometry().loc;
        let win = Window::new_x11_window(window);
        self.space.map_element(win.clone(), loc, true);
        self.mark_redraw();
    }

    fn unmapped_window(&mut self, _xwm: XwmId, window: X11Surface) {
        let found = self
            .space
            .elements()
            .find(|e| e.x11_surface() == Some(&window))
            .cloned();
        if let Some(elem) = found {
            self.space.unmap_elem(&elem);
        }
        if !window.is_override_redirect() {
            let _ = window.set_mapped(false);
        }
        self.remove_dead_windows();
        self.mark_redraw();
    }

    fn destroyed_window(&mut self, _xwm: XwmId, _window: X11Surface) {
        self.remove_dead_windows();
        self.mark_redraw();
    }

    fn configure_request(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        _x: Option<i32>,
        _y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _reorder: Option<Reorder>,
    ) {
        let mut geo = window.geometry();
        if let Some(w) = w {
            geo.size.w = w as i32;
        }
        if let Some(h) = h {
            geo.size.h = h as i32;
        }
        let _ = window.configure(geo);
    }

    fn configure_notify(
        &mut self,
        _xwm: XwmId,
        window: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _above: Option<u32>,
    ) {
        let maybe_elem = self
            .space
            .elements()
            .find(|e| e.x11_surface() == Some(&window))
            .cloned();
        if let Some(elem) = maybe_elem
            && window.is_override_redirect()
        {
            self.space.map_element(elem, geometry.loc, false);
        }
        self.mark_redraw();
    }

    fn resize_request(
        &mut self,
        _xwm: XwmId,
        _window: X11Surface,
        _button: u32,
        _resize_edge: X11ResizeEdge,
    ) {
    }

    fn move_request(&mut self, _xwm: XwmId, _window: X11Surface, _button: u32) {}

    fn allow_selection_access(&mut self, xwm: XwmId, _selection: SelectionTarget) -> bool {
        self.seat
            .get_keyboard()
            .and_then(|kb| kb.current_focus())
            .and_then(|s| self.display_handle.get_client(s.id()).ok())
            .and_then(|c| {
                c.get_data::<smithay::xwayland::XWaylandClientData>()
                    .map(|d| d.user_data().get::<XwmId>() == Some(&xwm))
            })
            .unwrap_or(false)
    }

    fn send_selection(
        &mut self,
        _xwm: XwmId,
        selection: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
    ) {
        match selection {
            SelectionTarget::Clipboard => {
                let _ = request_data_device_client_selection(&self.seat, mime_type, fd);
            }
            SelectionTarget::Primary => {
                let _ = request_primary_client_selection(&self.seat, mime_type, fd);
            }
        }
    }

    fn new_selection(&mut self, _xwm: XwmId, selection: SelectionTarget, mime_types: Vec<String>) {
        match selection {
            SelectionTarget::Clipboard => {
                set_data_device_selection(&self.display_handle, &self.seat, mime_types, ());
            }
            SelectionTarget::Primary => {
                set_primary_selection(&self.display_handle, &self.seat, mime_types, ());
            }
        }
    }

    fn cleared_selection(&mut self, _xwm: XwmId, selection: SelectionTarget) {
        match selection {
            SelectionTarget::Clipboard => {
                if current_data_device_selection_userdata(&self.seat).is_some() {
                    clear_data_device_selection(&self.display_handle, &self.seat);
                }
            }
            SelectionTarget::Primary => {
                if current_primary_selection_userdata(&self.seat).is_some() {
                    clear_primary_selection(&self.display_handle, &self.seat);
                }
            }
        }
    }
}

impl NagiState {
    fn find_toplevel_id(&self, surface: &ToplevelSurface) -> Option<u64> {
        self.windows
            .iter()
            .find(|mw| mw.window.toplevel() == Some(surface))
            .map(|mw| mw.id)
    }

    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };
        let Some(window) = self.space.elements().find(|w| {
            w.toplevel()
                .map(|t| t.wl_surface() == &root)
                .unwrap_or(false)
        }) else {
            return;
        };
        let Some(output) = self.space.outputs().next() else {
            return;
        };
        let Some(output_geo) = self.space.output_geometry(output) else {
            return;
        };
        let Some(window_geo) = self.space.element_geometry(window) else {
            return;
        };

        let mut target = output_geo;
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= window_geo.loc;

        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}

fn check_pointer_grab(
    seat: &Seat<NagiState>,
    surface: &WlSurface,
    serial: Serial,
) -> Option<PointerGrabStartData<NagiState>> {
    let pointer = seat.get_pointer()?;
    if !pointer.has_grab(serial) {
        return None;
    }
    let start_data = pointer.grab_start_data()?;
    let (focus, _) = start_data.focus.as_ref()?;
    if !focus.id().same_client_as(&surface.id()) {
        return None;
    }
    Some(start_data)
}

fn xdg_edges_to_mask(edges: xdg_toplevel::ResizeEdge) -> ResizeEdgeMask {
    ResizeEdgeMask {
        top: matches!(
            edges,
            xdg_toplevel::ResizeEdge::Top
                | xdg_toplevel::ResizeEdge::TopLeft
                | xdg_toplevel::ResizeEdge::TopRight
        ),
        bottom: matches!(
            edges,
            xdg_toplevel::ResizeEdge::Bottom
                | xdg_toplevel::ResizeEdge::BottomLeft
                | xdg_toplevel::ResizeEdge::BottomRight
        ),
        left: matches!(
            edges,
            xdg_toplevel::ResizeEdge::Left
                | xdg_toplevel::ResizeEdge::TopLeft
                | xdg_toplevel::ResizeEdge::BottomLeft
        ),
        right: matches!(
            edges,
            xdg_toplevel::ResizeEdge::Right
                | xdg_toplevel::ResizeEdge::TopRight
                | xdg_toplevel::ResizeEdge::BottomRight
        ),
    }
}

smithay::delegate_dispatch2!(NagiState);
