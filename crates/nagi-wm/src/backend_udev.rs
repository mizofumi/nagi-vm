use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use smithay::{
    backend::{
        allocator::{
            Fourcc, Modifier,
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmEvent, DrmNode, NodeType,
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLContext, EGLDevice, EGLDisplay, context::ContextPriority},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            element::memory::MemoryRenderBuffer,
            gles::GlesRenderer,
            multigpu::{GpuManager, MultiRenderer, gbm::GbmGlesBackend},
        },
        session::{
            Event as SessionEvent, Session,
            libseat::LibSeatSession,
        },
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    desktop::utils::OutputPresentationFeedback,
    output::{Mode as WlMode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{EventLoop, RegistrationToken},
        drm::control::{ModeTypeFlags, connector, crtc},
        input::{AccelProfile, Libinput, TapButtonMap},
        rustix::fs::OFlags,
        wayland_server::{Display, backend::GlobalId},
    },
    utils::{DeviceFd, Transform},
};
use smithay_drm_extras::drm_scanner::{DrmScanEvent, DrmScanner};

use crate::cursor::SystemCursor;
use crate::render::{NagiRenderElement, build_output_elements};
use crate::state::NagiState;

const COLOR_FORMATS: &[Fourcc] = &[Fourcc::Abgr8888, Fourcc::Argb8888];

type UdevRenderer<'a> = MultiRenderer<
    'a,
    'a,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
>;

type NagiDrmOutput = DrmOutput<
    GbmAllocator<DrmDeviceFd>,
    GbmFramebufferExporter<DrmDeviceFd>,
    OutputPresentationFeedback,
    DrmDeviceFd,
>;

/// Coalesce changes during a page flip without losing the last requested redraw.
#[derive(Default)]
struct FrameSchedule {
    pending: bool,
    redraw: bool,
}

impl FrameSchedule {
    fn request_render(&mut self) -> bool {
        if self.pending {
            self.redraw = true;
            false
        } else {
            true
        }
    }

    fn submitted(&mut self) -> bool {
        self.pending = false;
        std::mem::take(&mut self.redraw)
    }
}

struct CrtcSurface {
    output: Output,
    _global: GlobalId,
    drm_output: NagiDrmOutput,
    render_node: DrmNode,
    frames: FrameSchedule,
    lock_frame_pending: bool,
}

struct GpuDevice {
    _token: RegistrationToken,
    render_node: DrmNode,
    drm_output_manager: DrmOutputManager<
        GbmAllocator<DrmDeviceFd>,
        GbmFramebufferExporter<DrmDeviceFd>,
        OutputPresentationFeedback,
        DrmDeviceFd,
    >,
    scanner: DrmScanner,
    surfaces: HashMap<crtc::Handle, CrtcSurface>,
}

struct UdevRuntime {
    session: LibSeatSession,
    primary_gpu: DrmNode,
    gpus: GpuManager<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>,
    devices: HashMap<DrmNode, GpuDevice>,
    cursor: SystemCursor,
    cursor_buf: MemoryRenderBuffer,
}

pub fn run_tty() -> Result<()> {
    let mut event_loop: EventLoop<'static, NagiState> = EventLoop::try_new()?;
    let display: Display<NagiState> = Display::new()?;

    let (mut session, notifier) =
        LibSeatSession::new().context("failed to open libseat session (run from TTY or SDDM)")?;
    let seat_name = session.seat();

    let primary_gpu = primary_gpu(&seat_name)
        .ok()
        .flatten()
        .and_then(|p| {
            DrmNode::from_path(&p)
                .ok()?
                .node_with_type(NodeType::Render)?
                .ok()
        })
        .or_else(|| {
            all_gpus(&seat_name)
                .ok()?
                .into_iter()
                .find_map(|p| DrmNode::from_path(p).ok())
        })
        .ok_or_else(|| anyhow!("no DRM/KMS GPU found on seat {seat_name}"))?;

    tracing::info!("Nagi WM TTY mode using primary GPU: {primary_gpu}");

    let gpus = GpuManager::new(GbmGlesBackend::with_factory(|display| {
        let context = EGLContext::new_with_priority(display, ContextPriority::Medium)?;
        let caps = unsafe { GlesRenderer::supported_capabilities(&context)? };
        Ok(unsafe { GlesRenderer::with_capabilities(context, caps)? })
    }))
    .map_err(|e| anyhow!("failed to initialize GBM/GLES GPU manager: {e}"))?;

    let mut state = NagiState::new(&mut event_loop, display, &seat_name);

    let cursor = SystemCursor::load();
    let cimg = cursor.get_image(1, Duration::ZERO);
    let cursor_buf = MemoryRenderBuffer::from_slice(
        &cimg.pixels_argb,
        Fourcc::Argb8888,
        (cimg.width as i32, cimg.height as i32),
        1,
        Transform::Normal,
        None,
    );

    let mut runtime = UdevRuntime {
        session: session.clone(),
        primary_gpu,
        gpus,
        devices: HashMap::new(),
        cursor,
        cursor_buf,
    };

    // Initialize udev & libinput
    let udev_backend =
        UdevBackend::new(&seat_name).map_err(|e| anyhow!("udev backend error: {e:?}"))?;

    let mut libinput_ctx = Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(
        session.clone().into(),
    );
    libinput_ctx
        .udev_assign_seat(&seat_name)
        .map_err(|_| anyhow!("failed to assign libinput seat"))?;
    let libinput_backend = LibinputInputBackend::new(libinput_ctx.clone());

    let tap_to_click = state.config.input.tap_to_click;
    let natural_scroll = state.config.input.natural_scroll;

    event_loop
        .handle()
        .insert_source(libinput_backend, move |mut event, _, st| {
            if let InputEvent::DeviceAdded { device } = &mut event {
                let _ = device.config_tap_set_enabled(tap_to_click);
                let _ = device.config_tap_set_button_map(TapButtonMap::LeftRightMiddle);
                if device.config_scroll_has_natural_scroll() {
                    let _ = device.config_scroll_set_natural_scroll_enabled(natural_scroll);
                }
                let _ = device.config_accel_set_profile(AccelProfile::Adaptive);
            }
            st.process_input_event(event);
        })
        .map_err(|e| anyhow!("failed to insert libinput source: {e}"))?;

    // Register initial GPUs & connectors
    let initial_devs: Vec<(DrmNode, std::path::PathBuf)> = udev_backend
        .device_list()
        .filter_map(|(dev_id, path)| {
            DrmNode::from_dev_id(dev_id)
                .ok()
                .map(|n| (n, path.to_path_buf()))
        })
        .collect();

    for (node, path) in initial_devs {
        if let Err(err) = add_gpu_device(&mut runtime, &mut state, node, &path) {
            tracing::warn!("Skipping DRM node {node} ({}): {err:#}", path.display());
        }
    }

    // Shared runtime wrapped in Rc<RefCell> for Calloop udev/session callbacks
    let rt_cell = std::rc::Rc::new(std::cell::RefCell::new(runtime));

    {
        let rt_session = rt_cell.clone();
        event_loop
            .handle()
            .insert_source(notifier, move |event, _, st| {
                let mut rt = rt_session.borrow_mut();
                match event {
                    SessionEvent::PauseSession => {
                        libinput_ctx.suspend();
                        for dev in rt.devices.values_mut() {
                            dev.drm_output_manager.pause();
                        }
                    }
                    SessionEvent::ActivateSession => {
                        let _ = libinput_ctx.resume();
                        for dev in rt.devices.values_mut() {
                            let _ = dev.drm_output_manager.lock().activate(false);
                            for surf in dev.surfaces.values_mut() {
                                surf.frames = FrameSchedule::default();
                            }
                        }
                        st.mark_redraw();
                    }
                }
            })
            .map_err(|e| anyhow!("failed to insert session notifier: {e}"))?;
    }

    {
        let rt_udev = rt_cell.clone();
        event_loop
            .handle()
            .insert_source(udev_backend, move |event, _, st| {
                let mut rt = rt_udev.borrow_mut();
                match event {
                    UdevEvent::Added { device_id, path } => {
                        if let Ok(node) = DrmNode::from_dev_id(device_id) {
                            let _ = add_gpu_device(&mut rt, st, node, &path);
                        }
                    }
                    UdevEvent::Changed { device_id } => {
                        if let Ok(node) = DrmNode::from_dev_id(device_id) {
                            scan_connectors(&mut rt, st, node);
                        }
                    }
                    UdevEvent::Removed { device_id } => {
                        if let Ok(node) = DrmNode::from_dev_id(device_id) {
                            if let Some(dev) = rt.devices.remove(&node) {
                                st.loop_handle.remove(dev._token);
                                for surf in dev.surfaces.values() {
                                    st.space.unmap_output(&surf.output);
                                    st.lock_frame_presented(&surf.output);
                                }
                                st.mark_redraw();
                            }
                        }
                    }
                }
            })
            .map_err(|e| anyhow!("failed to insert udev source: {e}"))?;
    }

    state.start_xwayland();
    for cmd in state.config.autostart.clone() {
        state.spawn_command(&cmd);
    }

    // Main battery-saving event loop: sleeps inside epoll until wake event, renders ONLY when `needs_redraw`!
    while state.running {
        if let Some(vt) = state.vt_switch_request.take() {
            let _ = session.change_vt(vt);
        }

        // Retire every page flip before attempting another commit on that CRTC.
        {
            let mut rt = rt_cell.borrow_mut();
            for (node, crtc) in std::mem::take(&mut state.drm_vblanks) {
                if let Some(surf) = rt
                    .devices
                    .get_mut(&node)
                    .and_then(|d| d.surfaces.get_mut(&crtc))
                {
                    let presented = match surf.drm_output.frame_submitted() {
                        Ok(_) => true,
                        Err(err) => {
                            tracing::warn!("Failed to retire DRM frame on {crtc:?}: {err:?}");
                            false
                        }
                    };
                    if surf.frames.submitted() || !presented {
                        state.mark_redraw();
                    }
                    if presented && surf.lock_frame_pending {
                        surf.lock_frame_pending = false;
                        state.lock_frame_presented(&surf.output);
                    }
                }
            }
        }

        if state.needs_redraw && session.is_active() {
            let mut rt = rt_cell.borrow_mut();
            state.needs_redraw = false;
            render_all_drm_outputs(&mut rt, &mut state);
        }

        // Frame callbacks and lock acknowledgements generated above must reach clients
        // before sleeping for their next commit.
        let _ = state.display_handle.flush_clients();
        event_loop.dispatch(None, &mut state)?;
    }

    Ok(())
}

fn add_gpu_device(
    rt: &mut UdevRuntime,
    state: &mut NagiState,
    node: DrmNode,
    path: &Path,
) -> Result<()> {
    let fd = rt
        .session
        .open(
            path,
            OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
        )
        .map_err(|e| anyhow!("libseat open {} failed: {e:?}", path.display()))?;
    let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (drm, drm_notifier) =
        DrmDevice::new(drm_fd.clone(), true).map_err(|e| anyhow!("DrmDevice::new: {e:?}"))?;
    let gbm = GbmDevice::new(drm_fd).map_err(|e| anyhow!("GbmDevice::new: {e:?}"))?;

    let display = unsafe { EGLDisplay::new(gbm.clone())? };
    let egl_dev = EGLDevice::device_for_display(&display)?;
    let render_node = egl_dev.try_get_render_node().ok().flatten().unwrap_or(node);
    rt.gpus.as_mut().add_node(render_node, gbm.clone())?;

    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );
    let exporter = GbmFramebufferExporter::new(gbm.clone(), Some(render_node).into());

    let mut renderer = rt.gpus.single_renderer(&render_node)?;
    let render_formats: FormatSet = renderer
        .as_mut()
        .egl_context()
        .dmabuf_render_formats()
        .iter()
        .filter(|f| f.modifier != Modifier::Invalid)
        .copied()
        .collect();

    let drm_output_manager = DrmOutputManager::new(
        drm,
        allocator,
        exporter,
        Some(gbm),
        COLOR_FORMATS.iter().copied(),
        render_formats,
    );

    let token = state
        .loop_handle
        .insert_source(drm_notifier, move |event, _meta, st| match event {
            DrmEvent::VBlank(crtc) => st.drm_vblanks.push((node, crtc)),
            DrmEvent::Error(err) => tracing::warn!("DRM event error on {node}: {err:?}"),
        })
        .map_err(|e| anyhow!("insert drm_notifier: {e}"))?;

    rt.devices.insert(
        node,
        GpuDevice {
            _token: token,
            render_node,
            drm_output_manager,
            scanner: DrmScanner::new(),
            surfaces: HashMap::new(),
        },
    );

    scan_connectors(rt, state, node);
    Ok(())
}

fn scan_connectors(rt: &mut UdevRuntime, state: &mut NagiState, node: DrmNode) {
    let Some(dev) = rt.devices.get_mut(&node) else {
        return;
    };
    let Ok(scan_res) = dev.scanner.scan_connectors(dev.drm_output_manager.device()) else {
        return;
    };
    let events: Vec<DrmScanEvent> = scan_res.into_iter().collect();

    for evt in events {
        match evt {
            DrmScanEvent::Connected {
                connector,
                crtc: Some(crtc),
            } => {
                setup_connector(rt, state, node, connector, crtc);
            }
            DrmScanEvent::Disconnected {
                crtc: Some(crtc), ..
            } => {
                if let Some(dev) = rt.devices.get_mut(&node)
                    && let Some(surf) = dev.surfaces.remove(&crtc)
                {
                    state.space.unmap_output(&surf.output);
                    state.lock_frame_presented(&surf.output);
                    state.mark_redraw();
                }
            }
            _ => {}
        }
    }
}

fn setup_connector(
    rt: &mut UdevRuntime,
    state: &mut NagiState,
    node: DrmNode,
    conn: connector::Info,
    crtc: crtc::Handle,
) {
    let Some(dev) = rt.devices.get_mut(&node) else {
        return;
    };
    let Some(&drm_mode) = conn
        .modes()
        .iter()
        .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or_else(|| conn.modes().first())
    else {
        return;
    };

    let wl_mode = WlMode::from(drm_mode);
    let out_name = format!("{}-{}", conn.interface().as_str(), conn.interface_id());
    let (phys_w, phys_h) = conn.size().unwrap_or((0, 0));

    let output = Output::new(
        out_name.clone(),
        PhysicalProperties {
            size: (phys_w as i32, phys_h as i32).into(),
            subpixel: Subpixel::Unknown,
            make: "DRM".into(),
            model: out_name,
            serial_number: "0".into(),
        },
    );
    let global = output.create_global::<NagiState>(&state.display_handle);
    let x_offset: i32 = state
        .space
        .outputs()
        .filter_map(|o| state.space.output_geometry(o).map(|g| g.loc.x + g.size.w))
        .max()
        .unwrap_or(0);

    output.change_current_state(
        Some(wl_mode),
        Some(Transform::Normal),
        None,
        Some((x_offset, 0).into()),
    );
    output.set_preferred(wl_mode);
    state.space.map_output(&output, (x_offset, 0));

    let render_node = dev.render_node;
    let Ok(mut renderer) = rt.gpus.single_renderer(&render_node) else {
        return;
    };
    let planes = dev.drm_output_manager.device().planes(&crtc).ok();

    let Ok(drm_output) = dev
        .drm_output_manager
        .lock()
        .initialize_output::<_, NagiRenderElement<UdevRenderer<'_>>>(
            crtc,
            drm_mode,
            &[conn.handle()],
            &output,
            planes,
            &mut renderer,
            &DrmOutputRenderElements::default(),
        )
    else {
        tracing::warn!("Failed to initialize DRM output on {crtc:?}");
        return;
    };

    dev.surfaces.insert(
        crtc,
        CrtcSurface {
            output,
            _global: global,
            drm_output,
            render_node,
            frames: FrameSchedule::default(),
            lock_frame_pending: false,
        },
    );
    state.wallpaper_dirty = true;
    state.indicator_dirty = true;
    state.mark_redraw();
}

fn render_all_drm_outputs(rt: &mut UdevRuntime, state: &mut NagiState) {
    let _ = &rt.cursor;
    let primary = rt.primary_gpu;
    let cursor_buf = rt.cursor_buf.clone();

    let node_keys: Vec<DrmNode> = rt.devices.keys().copied().collect();
    for node in node_keys {
        let crtc_keys: Vec<crtc::Handle> = rt
            .devices
            .get(&node)
            .map(|d| d.surfaces.keys().copied().collect())
            .unwrap_or_default();

        for crtc in crtc_keys {
            if let Some(surf) = rt
                .devices
                .get_mut(&node)
                .and_then(|d| d.surfaces.get_mut(&crtc))
                && !surf.frames.request_render()
            {
                continue;
            }
            let Some(render_node) = rt
                .devices
                .get(&node)
                .and_then(|d| d.surfaces.get(&crtc))
                .map(|s| s.render_node)
            else {
                continue;
            };

            let Ok(mut renderer) = (if primary == render_node {
                rt.gpus.single_renderer(&render_node)
            } else {
                let fmt = rt.devices[&node].surfaces[&crtc].drm_output.format();
                rt.gpus.renderer(&primary, &render_node, fmt)
            }) else {
                continue;
            };

            let output = rt.devices[&node].surfaces[&crtc].output.clone();
            let (elements, clear_color) =
                build_output_elements(state, &mut renderer, &output, true, Some(&cursor_buf));

            if let Some(surf) = rt
                .devices
                .get_mut(&node)
                .and_then(|d| d.surfaces.get_mut(&crtc))
            {
                match surf.drm_output.render_frame(
                    &mut renderer,
                    &elements,
                    clear_color,
                    FrameFlags::empty(),
                ) {
                    Ok(res) if !res.is_empty => {
                        let feedback = OutputPresentationFeedback::new(&output);
                        match surf.drm_output.queue_frame(feedback) {
                            Ok(()) => {
                                surf.frames.pending = true;
                                surf.lock_frame_pending = state.locked;
                            }
                            Err(err) => {
                                tracing::warn!("Failed to queue DRM frame on {crtc:?}: {err:?}")
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(err) => tracing::warn!("Failed to render DRM frame on {crtc:?}: {err:?}"),
                }
            }

            for (lock_output, surface) in &state.lock_surfaces {
                if lock_output == &output && surface.alive() {
                    smithay::desktop::utils::send_frames_surface_tree(
                        surface.wl_surface(),
                        &output,
                        state.start_time.elapsed(),
                        Some(Duration::ZERO),
                        |_, _| Some(output.clone()),
                    );
                }
            }
            state.space.elements().for_each(|window| {
                window.send_frame(
                    &output,
                    state.start_time.elapsed(),
                    Some(Duration::ZERO),
                    |_, _| Some(output.clone()),
                );
            });
        }
    }
    state.space.refresh();
    state.popups.cleanup();
}

#[cfg(test)]
mod tests {
    use super::FrameSchedule;

    #[test]
    fn input_during_page_flip_is_repainted_after_completion() {
        let mut frames = FrameSchedule::default();
        assert!(frames.request_render());
        frames.pending = true;
        // Mouse movement and clock changes may arrive before the flip completes.
        assert!(!frames.request_render());
        assert!(!frames.request_render());
        assert!(frames.submitted());
        assert!(frames.request_render());
        frames.pending = true;
        // Presenting that update alone must not start a continuous render loop.
        assert!(!frames.submitted());
    }
}
