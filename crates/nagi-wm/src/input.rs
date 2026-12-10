use std::time::Instant;

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    desktop::Window,
    input::{
        keyboard::{FilterResult, Keysym, ModifiersState},
        pointer::{
            AxisFrame, ButtonEvent, Focus, GrabStartData as PointerGrabStartData, MotionEvent,
            PointerGrab, PointerInnerHandle, RelativeMotionEvent,
        },
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{IsAlive, Logical, Point, SERIAL_COUNTER, Serial},
};

use nagi_core::{
    RectI32, ResizeEdgeMask, SnapZone, TitlebarHit,
    layout::hit_test_decorated_window,
};
use nagi_shell::{
    IndicatorAction, IndicatorSegmentKind,
    indicator::popover_for_segment,
};
use nagi_system::{audio, backlight};

use crate::state::NagiState;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

// --- Interactive Window Move Grab (with Edge-Snap Preview!) ---

pub struct MoveWindowGrab {
    pub start_data: PointerGrabStartData<NagiState>,
    pub window_id: u64,
    pub window: Window,
    pub initial_window_location: Point<i32, Logical>,
}

impl PointerGrab<NagiState> for MoveWindowGrab {
    fn motion(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        if !self.window.alive() {
            data.active_snap_preview = None;
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        }

        // Unsnap back to saved floating size if dragging a maximized/snapped window
        if let Some(mw) = data.windows.iter_mut().find(|w| w.id == self.window_id)
            && mw.snapped.is_some()
        {
            mw.snapped = None;
            if let Some(saved) = mw.saved_floating.take() {
                if let Some(tl) = self.window.toplevel() {
                    tl.with_pending_state(|st| {
                        st.size = Some((saved.w, saved.h).into());
                        st.states.unset(xdg_toplevel::State::Maximized);
                    });
                    tl.send_pending_configure();
                } else if let Some(x11) = self.window.x11_surface() {
                    let _ = x11.configure(smithay::utils::Rectangle::new(
                        (self.initial_window_location.x, self.initial_window_location.y).into(),
                        (saved.w, saved.h).into(),
                    ));
                }
            }
        }

        let delta = event.location - self.start_data.location;
        let new_loc = self.initial_window_location.to_f64() + delta;
        let ix = new_loc.x.round() as i32;
        let iy = new_loc.y.round().max(data.titlebar_height() as f64) as i32;
        data.space.map_element(self.window.clone(), (ix, iy), true);
        if let Some(x11) = self.window.x11_surface() {
            let sz = self.window.geometry().size;
            let _ = x11.configure(smithay::utils::Rectangle::new((ix, iy).into(), sz));
        }

        if data.config.window.edge_snap {
            let screen = data.primary_output_rect();
            data.active_snap_preview = SnapZone::detect(
                event.location.x,
                event.location.y,
                screen,
                data.config.window.snap_threshold_px,
            );
        }
        data.mark_redraw();
    }

    fn relative_motion(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }

    fn button(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        if !handle.current_pressed().contains(&self.start_data.button) {
            if let Some(zone) = data.active_snap_preview.take() {
                data.snap_window_to_zone(self.window_id, zone);
            }
            data.mark_redraw();
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        details: AxisFrame,
    ) {
        handle.axis(data, details);
    }

    fn frame(&mut self, data: &mut NagiState, handle: &mut PointerInnerHandle<'_, NagiState>) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(data, event);
    }

    fn gesture_swipe_update(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(data, event);
    }

    fn gesture_swipe_end(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(data, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(data, event);
    }

    fn gesture_pinch_update(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(data, event);
    }

    fn gesture_pinch_end(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(data, event);
    }

    fn gesture_hold_begin(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(data, event);
    }

    fn gesture_hold_end(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(data, event);
    }

    fn start_data(&self) -> &PointerGrabStartData<NagiState> {
        &self.start_data
    }

    fn unset(&mut self, data: &mut NagiState) {
        data.active_snap_preview = None;
    }
}

// --- Interactive Window Resize Grab ---

pub struct ResizeWindowGrab {
    pub start_data: PointerGrabStartData<NagiState>,
    pub window_id: u64,
    pub window: Window,
    pub edges: ResizeEdgeMask,
    pub initial_rect: RectI32,
}

impl PointerGrab<NagiState> for ResizeWindowGrab {
    fn motion(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        if !self.window.alive() {
            handle.unset_grab(self, data, event.serial, event.time, true);
            return;
        }
        let dx = (event.location.x - self.start_data.location.x).round() as i32;
        let dy = (event.location.y - self.start_data.location.y).round() as i32;

        let mut x = self.initial_rect.x;
        let mut y = self.initial_rect.y;
        let mut w = self.initial_rect.w;
        let mut h = self.initial_rect.h;

        if self.edges.right {
            w = (self.initial_rect.w + dx).max(160);
        } else if self.edges.left {
            let nw = (self.initial_rect.w - dx).max(160);
            x = self.initial_rect.x + (self.initial_rect.w - nw);
            w = nw;
        }
        if self.edges.bottom {
            h = (self.initial_rect.h + dy).max(120);
        } else if self.edges.top {
            let nh = (self.initial_rect.h - dy).max(120);
            y = (self.initial_rect.y + (self.initial_rect.h - nh)).max(data.titlebar_height());
            h = nh;
        }

        if let Some(mw) = data.windows.iter_mut().find(|mw| mw.id == self.window_id) {
            mw.snapped = None;
        }
        data.apply_window_rect(&self.window, RectI32::new(x, y, w, h), false);
    }

    fn relative_motion(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, focus, event);
    }

    fn button(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        if !handle.current_pressed().contains(&self.start_data.button) {
            if let Some(tl) = self.window.toplevel() {
                tl.with_pending_state(|st| {
                    st.states.unset(xdg_toplevel::State::Resizing);
                });
                tl.send_pending_configure();
            }
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        details: AxisFrame,
    ) {
        handle.axis(data, details);
    }

    fn frame(&mut self, data: &mut NagiState, handle: &mut PointerInnerHandle<'_, NagiState>) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(data, event);
    }

    fn gesture_swipe_update(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(data, event);
    }

    fn gesture_swipe_end(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(data, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(data, event);
    }

    fn gesture_pinch_update(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(data, event);
    }

    fn gesture_pinch_end(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(data, event);
    }

    fn gesture_hold_begin(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(data, event);
    }

    fn gesture_hold_end(
        &mut self,
        data: &mut NagiState,
        handle: &mut PointerInnerHandle<'_, NagiState>,
        event: &smithay::input::pointer::GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(data, event);
    }

    fn start_data(&self) -> &PointerGrabStartData<NagiState> {
        &self.start_data
    }

    fn unset(&mut self, _data: &mut NagiState) {}
}

// --- Main Compositor Input Dispatcher ---

impl NagiState {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        self.last_input_instant = Instant::now();

        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = Event::time_msec(&event);
                let key_state = event.state();
                let Some(kb) = self.seat.get_keyboard() else {
                    return;
                };

                let mut action: Option<KeyAction> = None;
                kb.input::<(), _>(
                    self,
                    event.key_code(),
                    key_state,
                    serial,
                    time,
                    |state, modifiers, handle| {
                        if key_state == KeyState::Pressed {
                            let sym = handle.modified_sym();
                            if state.locked {
                                return FilterResult::Forward;
                            }
                            if let Some(dialog) = state.confirmation.as_mut() {
                                match sym {
                                    Keysym::Escape => action = Some(KeyAction::CancelSession),
                                    Keysym::Tab | Keysym::Left | Keysym::Right => {
                                        dialog.confirm_selected = !dialog.confirm_selected;
                                        state.mark_redraw();
                                    }
                                    Keysym::Return | Keysym::space => {
                                        action = Some(if dialog.confirm_selected {
                                            KeyAction::ConfirmSession
                                        } else {
                                            KeyAction::CancelSession
                                        })
                                    }
                                    _ => {}
                                }
                                return FilterResult::Intercept(());
                            }
                            if let Some(act) = match_keybinding(state, *modifiers, sym) {
                                action = Some(act);
                                return FilterResult::Intercept(());
                            }
                        }
                        FilterResult::Forward
                    },
                );

                if let Some(act) = action {
                    self.run_key_action(act);
                }
            }

            InputEvent::PointerMotion { event, .. } => {
                let screen = self.primary_output_rect();
                let cur = self.pointer.current_location();
                let nx = (cur.x + event.delta().x)
                    .clamp(screen.x as f64, (screen.x + screen.w - 1) as f64);
                let ny = (cur.y + event.delta().y)
                    .clamp(screen.y as f64, (screen.y + screen.h - 1) as f64);
                self.handle_pointer_move(Point::from((nx, ny)), event.time_msec());
                self.mark_redraw();
            }

            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(output) = self.space.outputs().next().cloned() else {
                    return;
                };
                let Some(out_geo) = self.space.output_geometry(&output) else {
                    return;
                };
                let pos = event.position_transformed(out_geo.size) + out_geo.loc.to_f64();
                self.handle_pointer_move(pos, event.time_msec());
                self.mark_redraw();
            }

            InputEvent::PointerButton { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let button = event.button_code();
                let button_state = event.state();
                let time = event.time_msec();
                let pos = self.pointer.current_location();

                if button_state == ButtonState::Pressed && !self.pointer.is_grabbed() {
                    if self.intercept_shell_button_press(pos, button, serial, time) {
                        return;
                    }
                }

                let ptr = self.pointer.clone();
                ptr.button(
                    self,
                    &ButtonEvent {
                        button,
                        state: button_state,
                        serial,
                        time,
                    },
                );
                ptr.frame(self);
            }

            InputEvent::PointerAxis { event, .. } => {
                if self.confirmation.is_some() {
                    return;
                }
                if self.locked {
                    let frame = AxisFrame::new(event.time_msec())
                        .source(event.source())
                        .value(Axis::Vertical, event.amount(Axis::Vertical).unwrap_or(0.0))
                        .value(
                            Axis::Horizontal,
                            event.amount(Axis::Horizontal).unwrap_or(0.0),
                        );
                    let ptr = self.pointer.clone();
                    ptr.axis(self, frame);
                    ptr.frame(self);
                    return;
                }
                let pos = self.pointer.current_location();
                let v_amt = event.amount(Axis::Vertical).unwrap_or_else(|| {
                    event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.0
                });
                let h_amt = event.amount(Axis::Horizontal).unwrap_or_else(|| {
                    event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.0
                });

                // 1. Scroll inside open right-click submenu (e.g. Applications list)
                if self.menu.open && self.menu.contains_point(pos.x, pos.y) {
                    if v_amt.abs() > 0.1 {
                        let step = if v_amt > 0.0 { 2 } else { -2 };
                        if self.menu.on_scroll(pos.x, pos.y, step) {
                            self.mark_redraw();
                        }
                    }
                    return;
                }

                // 2. Scroll directly on Top-Right Indicator Pill (Volume / Brightness!)
                if let Some(ref pill) = self.indicator_layout
                    && let Some(seg) = pill.hit_test(pos.x, pos.y)
                {
                    if v_amt.abs() > 0.1 {
                        let delta = if v_amt < 0.0 { 5 } else { -5 };
                        match seg {
                            IndicatorSegmentKind::Volume => {
                                audio::adjust_volume_percent(delta);
                                self.sys_monitor
                                    .refresh_fast(&self.config.indicator.clock_format);
                                self.indicator_dirty = true;
                                self.popover_dirty = true;
                                self.mark_redraw();
                                return;
                            }
                            IndicatorSegmentKind::Brightness => {
                                backlight::adjust_backlight_percent(delta);
                                self.sys_monitor
                                    .refresh_fast(&self.config.indicator.clock_format);
                                self.indicator_dirty = true;
                                self.popover_dirty = true;
                                self.mark_redraw();
                                return;
                            }
                            _ => {}
                        }
                    }
                }

                // 3. Forward scroll to Wayland/X11 client
                let source = event.source();
                let mut frame = AxisFrame::new(event.time_msec()).source(source);
                if h_amt != 0.0 {
                    frame = frame.value(Axis::Horizontal, h_amt);
                    if let Some(d) = event.amount_v120(Axis::Horizontal) {
                        frame = frame.v120(Axis::Horizontal, d as i32);
                    }
                }
                if v_amt != 0.0 {
                    frame = frame.value(Axis::Vertical, v_amt);
                    if let Some(d) = event.amount_v120(Axis::Vertical) {
                        frame = frame.v120(Axis::Vertical, d as i32);
                    }
                }
                if source == AxisSource::Finger {
                    if event.amount(Axis::Horizontal) == Some(0.0) {
                        frame = frame.stop(Axis::Horizontal);
                    }
                    if event.amount(Axis::Vertical) == Some(0.0) {
                        frame = frame.stop(Axis::Vertical);
                    }
                }
                let ptr = self.pointer.clone();
                ptr.axis(self, frame);
                ptr.frame(self);
            }

            _ => {}
        }
    }

    fn handle_pointer_move(&mut self, pos: Point<f64, Logical>, time: u32) {
        if self.locked || self.confirmation.is_some() {
            let under = self.surface_under(pos);
            let ptr = self.pointer.clone();
            ptr.motion(
                self,
                under,
                &MotionEvent {
                    location: pos,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            ptr.frame(self);
            return;
        }
        // Update right-click menu hover if open
        if self.menu.open {
            let snap = self.sys_monitor.snapshot().clone();
            if self
                .menu
                .on_pointer_move(pos.x, pos.y, &self.config, &self.apps, &snap)
            {
                self.mark_redraw();
            }
        }

        // Update top-right indicator hover highlight
        let next_hov = self
            .indicator_layout
            .as_ref()
            .and_then(|l| l.hit_test(pos.x, pos.y));
        if next_hov != self.hovered_indicator {
            self.hovered_indicator = next_hov;
            self.indicator_dirty = true;
            self.mark_redraw();
        }

        // Focus-follows-mouse option
        if self.config.window.focus_follows_mouse
            && !self.menu.open
            && self.active_popover.is_none()
            && !self.pointer.is_grabbed()
            && let Some((win, _)) = self.space.element_under(pos).map(|(w, l)| (w.clone(), l))
            && self.window_id_for(&win) != self.focused_window_id
        {
            self.focus_window(&win);
        }

        let under = if self.menu.open && self.menu.contains_point(pos.x, pos.y) {
            None
        } else {
            self.surface_under(pos)
        };
        let serial = SERIAL_COUNTER.next_serial();
        let ptr = self.pointer.clone();
        ptr.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial,
                time,
            },
        );
        ptr.frame(self);
    }

    /// Returns `true` if the shell (context menu, top-right indicator, popover, or window decoration)
    /// consumed the button press so it shouldn't be forwarded to client surfaces.
    fn intercept_shell_button_press(
        &mut self,
        pos: Point<f64, Logical>,
        button: u32,
        serial: Serial,
        _time: u32,
    ) -> bool {
        if self.locked {
            return false;
        }
        if self.confirmation.is_some() {
            if button == BTN_LEFT {
                let layout = nagi_shell::ConfirmationLayout::new(self.primary_output_rect());
                if layout.cancel.contains(pos.x, pos.y) {
                    self.finish_session_confirmation(false);
                } else if layout.confirm.contains(pos.x, pos.y) {
                    self.finish_session_confirmation(true);
                }
            }
            return true;
        }
        // 1. Open right-click context menu interaction
        if self.menu.open {
            if self.menu.contains_point(pos.x, pos.y) {
                if button == BTN_LEFT {
                    let snap = self.sys_monitor.snapshot().clone();
                    let apps = self.apps.clone();
                    let cfg = self.config.clone();
                    if let Some(act) = self.menu.on_click(pos.x, pos.y, &cfg, &apps, &snap) {
                        self.execute_menu_action(act);
                    }
                    self.mark_redraw();
                }
                return true;
            } else {
                self.menu.close();
                self.mark_redraw();
                if button == BTN_LEFT {
                    // Dismiss menu on outside left-click
                    return true;
                }
            }
        }

        // 2. Open indicator mini-popover interaction
        if self.active_popover.is_some() {
            if let Some(ref pop_layout) = self.popover_layout
                && pop_layout.screen_rect.contains(pos.x, pos.y)
            {
                if button == BTN_LEFT
                    && let Some(act) = pop_layout.hit_test_click(pos.x, pos.y)
                {
                    self.execute_indicator_action(act);
                }
                return true;
            }
            // Clicking outside popover closes it (unless clicking the pill itself, handled next)
            let on_pill = self
                .indicator_layout
                .as_ref()
                .map(|l| l.screen_rect.contains(pos.x, pos.y))
                .unwrap_or(false);
            if !on_pill {
                self.active_popover = None;
                self.indicator_dirty = true;
                self.mark_redraw();
            }
        }

        // 3. Top-right floating indicator pill clicks
        if let Some(ref pill) = self.indicator_layout
            && let Some(seg) = pill.hit_test(pos.x, pos.y)
        {
            if button == BTN_MIDDLE && seg == IndicatorSegmentKind::Volume {
                self.execute_indicator_action(IndicatorAction::ToggleMute);
                return true;
            }
            if button == BTN_LEFT {
                let pop = popover_for_segment(seg);
                self.execute_indicator_action(IndicatorAction::TogglePopover(pop));
                return true;
            }
            return true;
        }

        // 4. Super + Left/Right mouse drag anywhere on a window (classic Linux WM convenience!)
        let mods = self
            .seat
            .get_keyboard()
            .map(|kb| kb.modifier_state())
            .unwrap_or_default();

        // 5. Check windows in top-to-bottom stacking order (including server-side titlebar & resize borders!)
        let tb_h = self.titlebar_height();
        let top_to_bottom: Vec<Window> = self.space.elements().cloned().rev().collect();
        for win in top_to_bottom {
            let Some(loc) = self.space.element_location(&win) else {
                continue;
            };
            let sz = win.geometry().size;
            let client_rect = RectI32::new(loc.x, loc.y, sz.w.max(80), sz.h.max(60));
            let Some(hit) = hit_test_decorated_window(pos.x, pos.y, client_rect, tb_h, 6) else {
                continue;
            };

            let Some(win_id) = self.window_id_for(&win) else {
                continue;
            };
            self.focus_window(&win);

            if mods.logo && button == BTN_LEFT {
                self.start_move_grab(win_id, win, loc, pos, button, serial);
                return true;
            }
            if mods.logo && button == BTN_RIGHT {
                let mask = ResizeEdgeMask {
                    top: false,
                    left: false,
                    right: true,
                    bottom: true,
                };
                self.start_resize_grab(win_id, win, client_rect, mask, pos, button, serial);
                return true;
            }

            if button == BTN_LEFT {
                match hit {
                    TitlebarHit::CloseButton => {
                        self.close_window(win_id);
                        return true;
                    }
                    TitlebarHit::MaximizeButton => {
                        self.toggle_maximize_window(win_id);
                        return true;
                    }
                    TitlebarHit::MinimizeButton => {
                        self.minimize_window(win_id);
                        return true;
                    }
                    TitlebarHit::TitleDrag => {
                        self.start_move_grab(win_id, win, loc, pos, button, serial);
                        return true;
                    }
                    TitlebarHit::Resize(mask) => {
                        self.start_resize_grab(win_id, win, client_rect, mask, pos, button, serial);
                        return true;
                    }
                    TitlebarHit::ClientArea => {
                        // Let client receive normal click inside client surface
                        return false;
                    }
                }
            }
            // Right/middle click inside client area goes to the application
            return false;
        }

        // 6. Click landed on bare Desktop Wallpaper!
        if let Some(kb) = self.seat.get_keyboard() {
            kb.set_focus(self, Option::<WlSurface>::None, serial);
        }
        self.focused_window_id = None;

        if button == BTN_RIGHT {
            self.active_popover = None;
            self.indicator_dirty = true;
            let snap = self.sys_monitor.snapshot().clone();
            self.menu.open_at(
                pos.x.round() as i32,
                pos.y.round() as i32,
                &self.config,
                &mut self.scanner,
                &snap,
            );
            self.mark_redraw();
            return true;
        }

        false
    }

    fn start_move_grab(
        &mut self,
        window_id: u64,
        window: Window,
        initial_window_location: Point<i32, Logical>,
        pos: Point<f64, Logical>,
        button: u32,
        serial: Serial,
    ) {
        let start_data = PointerGrabStartData {
            focus: None,
            button,
            location: pos,
        };
        let ptr = self.pointer.clone();
        ptr.set_grab(
            self,
            MoveWindowGrab {
                start_data,
                window_id,
                window,
                initial_window_location,
            },
            serial,
            Focus::Clear,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn start_resize_grab(
        &mut self,
        window_id: u64,
        window: Window,
        initial_rect: RectI32,
        edges: ResizeEdgeMask,
        pos: Point<f64, Logical>,
        button: u32,
        serial: Serial,
    ) {
        if let Some(tl) = window.toplevel() {
            tl.with_pending_state(|st| {
                st.states.set(xdg_toplevel::State::Resizing);
            });
            tl.send_pending_configure();
        }
        let start_data = PointerGrabStartData {
            focus: None,
            button,
            location: pos,
        };
        let ptr = self.pointer.clone();
        ptr.set_grab(
            self,
            ResizeWindowGrab {
                start_data,
                window_id,
                window,
                edges,
                initial_rect,
            },
            serial,
            Focus::Clear,
        );
    }

    fn run_key_action(&mut self, act: KeyAction) {
        match act {
            KeyAction::ConfirmSession => self.finish_session_confirmation(true),
            KeyAction::CancelSession => self.finish_session_confirmation(false),
            KeyAction::DismissOverlays => {
                let mut changed = self.menu.close();
                if self.active_popover.take().is_some() {
                    self.indicator_dirty = true;
                    changed = true;
                }
                if changed {
                    self.mark_redraw();
                }
            }
            KeyAction::LaunchTerminal => {
                let cmd = self.config.terminal.clone();
                self.spawn_command(&cmd);
            }
            KeyAction::LaunchBrowser => {
                let cmd = self.config.browser.clone();
                self.spawn_command(&cmd);
            }
            KeyAction::OpenSettings(tab) => self.open_settings_tab(tab),
            KeyAction::ToggleContextMenu => {
                if self.menu.open {
                    self.menu.close();
                } else {
                    let pos = self.pointer.current_location();
                    let snap = self.sys_monitor.snapshot().clone();
                    self.menu.open_at(
                        pos.x.round() as i32,
                        pos.y.round() as i32,
                        &self.config,
                        &mut self.scanner,
                        &snap,
                    );
                }
                self.mark_redraw();
            }
            KeyAction::CloseFocused => {
                if let Some(id) = self.focused_window_id {
                    self.close_window(id);
                }
            }
            KeyAction::MinimizeFocused => {
                if let Some(id) = self.focused_window_id {
                    self.minimize_window(id);
                }
            }
            KeyAction::MaximizeFocused => {
                if let Some(id) = self.focused_window_id {
                    self.toggle_maximize_window(id);
                }
            }
            KeyAction::SnapFocused(zone) => {
                if let Some(id) = self.focused_window_id {
                    self.snap_window_to_zone(id, zone);
                }
            }
            KeyAction::CycleFocus => self.cycle_focus(),
            KeyAction::VolumeDelta(d) => {
                audio::adjust_volume_percent(d);
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
                self.mark_redraw();
            }
            KeyAction::VolumeMute => {
                self.execute_indicator_action(IndicatorAction::ToggleMute);
            }
            KeyAction::BrightnessDelta(d) => {
                backlight::adjust_backlight_percent(d);
                self.sys_monitor
                    .refresh_fast(&self.config.indicator.clock_format);
                self.indicator_dirty = true;
                self.popover_dirty = true;
                self.mark_redraw();
            }
            KeyAction::SwitchVt(vt) => {
                self.vt_switch_request = Some(vt);
            }
            KeyAction::Quit => self.request_quit(),
        }
    }
}

enum KeyAction {
    ConfirmSession,
    CancelSession,
    DismissOverlays,
    LaunchTerminal,
    LaunchBrowser,
    OpenSettings(&'static str),
    ToggleContextMenu,
    CloseFocused,
    MinimizeFocused,
    MaximizeFocused,
    SnapFocused(SnapZone),
    CycleFocus,
    VolumeDelta(i32),
    VolumeMute,
    BrightnessDelta(i32),
    SwitchVt(i32),
    Quit,
}

fn match_keybinding(state: &NagiState, mods: ModifiersState, sym: Keysym) -> Option<KeyAction> {
    let raw = sym.raw();

    // VT switching on TTY (`Ctrl + Alt + F1..F12`)
    if (Keysym::XF86_Switch_VT_1.raw()..=Keysym::XF86_Switch_VT_12.raw()).contains(&raw) {
        let vt = (raw - Keysym::XF86_Switch_VT_1.raw() + 1) as i32;
        return Some(KeyAction::SwitchVt(vt));
    }

    // Hardware media / laptop brightness & audio keys
    match sym {
        Keysym::XF86_AudioRaiseVolume => return Some(KeyAction::VolumeDelta(5)),
        Keysym::XF86_AudioLowerVolume => return Some(KeyAction::VolumeDelta(-5)),
        Keysym::XF86_AudioMute => return Some(KeyAction::VolumeMute),
        Keysym::XF86_MonBrightnessUp => return Some(KeyAction::BrightnessDelta(5)),
        Keysym::XF86_MonBrightnessDown => return Some(KeyAction::BrightnessDelta(-5)),
        Keysym::Escape if state.menu.open || state.active_popover.is_some() => {
            return Some(KeyAction::DismissOverlays);
        }
        _ => {}
    }

    if mods.alt && !mods.ctrl && !mods.logo {
        match sym {
            Keysym::Tab => return Some(KeyAction::CycleFocus),
            Keysym::F4 => return Some(KeyAction::CloseFocused),
            _ => {}
        }
    }

    if mods.logo {
        if mods.shift && matches!(sym, Keysym::E | Keysym::e | Keysym::Q | Keysym::q) {
            return Some(KeyAction::Quit);
        }
        match sym {
            Keysym::Return => return Some(KeyAction::LaunchTerminal),
            Keysym::b | Keysym::B => return Some(KeyAction::LaunchBrowser),
            Keysym::s | Keysym::S => return Some(KeyAction::OpenSettings("general")),
            Keysym::t | Keysym::T => return Some(KeyAction::OpenSettings("theme-editor")),
            Keysym::space | Keysym::d | Keysym::D => return Some(KeyAction::ToggleContextMenu),
            Keysym::q | Keysym::Q => return Some(KeyAction::CloseFocused),
            Keysym::m | Keysym::M => return Some(KeyAction::MinimizeFocused),
            Keysym::f | Keysym::F | Keysym::Up => return Some(KeyAction::MaximizeFocused),
            Keysym::Left => return Some(KeyAction::SnapFocused(SnapZone::LeftHalf)),
            Keysym::Right => return Some(KeyAction::SnapFocused(SnapZone::RightHalf)),
            _ => {}
        }
    }

    None
}
