use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use anyhow::Result;
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{ExportMem, damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::EventLoop,
    reexports::wayland_server::Display,
    utils::{Buffer as BufferCoord, Rectangle, Transform},
};

use crate::render::build_output_elements;
use crate::state::NagiState;

pub fn run_winit(open_demo_menu: bool, auto_screenshot: Option<String>) -> Result<()> {
    let mut event_loop: EventLoop<'static, NagiState> = EventLoop::try_new()?;
    let display: Display<NagiState> = Display::new()?;

    let (backend, winit_evt_loop) =
        winit::init::<GlesRenderer>().map_err(|e| anyhow::anyhow!("winit init failed: {e:?}"))?;

    let mut state = NagiState::new(&mut event_loop, display, "winit");

    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };

    let output = Output::new(
        "NAGI-WINIT-1".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Nagi".into(),
            model: "Nested Wayland Window".into(),
            serial_number: "0001".into(),
        },
    );
    let _global = output.create_global::<NagiState>(&state.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));

    state.start_xwayland();

    for cmd in state.config.autostart.clone() {
        state.spawn_command(&cmd);
    }

    if open_demo_menu {
        let snap = state.sys_monitor.snapshot().clone();
        state
            .menu
            .open_at(84, 96, &state.config, &mut state.scanner, &snap);
        state.mark_redraw();
    }

    if let Some(shot_path) = auto_screenshot {
        event_loop
            .handle()
            .insert_source(
                smithay::reexports::calloop::timer::Timer::from_duration(Duration::from_millis(
                    600,
                )),
                move |_, _, st| {
                    st.pending_screenshot = Some(shot_path.clone().into());
                    st.mark_redraw();
                    smithay::reexports::calloop::timer::TimeoutAction::Drop
                },
            )
            .map_err(|e| anyhow::anyhow!("failed to insert screenshot timer: {e}"))?;
    }

    let mut damage_tracker = OutputDamageTracker::from_output(&output);
    let quit_after_auto_shot = state.pending_screenshot.is_none();
    let backend_rc = Rc::new(RefCell::new(backend));
    let backend_for_loop = backend_rc.clone();

    event_loop
        .handle()
        .insert_source(winit_evt_loop, move |event, _, state| {
            let mut backend = backend_for_loop.borrow_mut();
            match event {
                WinitEvent::Resized { size, .. } => {
                    output.change_current_state(
                        Some(Mode {
                            size,
                            refresh: 60_000,
                        }),
                        None,
                        None,
                        None,
                    );
                    state.wallpaper_dirty = true;
                    state.indicator_dirty = true;
                    state.popover_dirty = true;
                    state.mark_redraw();
                    backend.window().request_redraw();
                }
                WinitEvent::Focus(_) => {
                    state.mark_redraw();
                    backend.window().request_redraw();
                }
                WinitEvent::Input(evt) => {
                    state.process_input_event(evt);
                    if state.needs_redraw {
                        backend.window().request_redraw();
                    }
                }
                WinitEvent::Redraw => {
                    let size = backend.window_size();
                    let age = backend.buffer_age().unwrap_or(0);
                    let mut captured_and_done = false;
                    let mut submit_damage: Option<Vec<Rectangle<i32, smithay::utils::Physical>>> =
                        None;
                    let mut rendered_ok = false;

                    let mut pending_shot = None;
                    {
                        let Ok((renderer, mut framebuffer)) = backend.bind() else {
                            return;
                        };
                        let (elements, clear_color) =
                            build_output_elements(state, renderer, &output, false, None);
                        if let Ok(res) = damage_tracker.render_output(
                            renderer,
                            &mut framebuffer,
                            age,
                            &elements,
                            clear_color,
                        ) {
                            rendered_ok = true;
                            submit_damage = res.damage.cloned();
                            pending_shot = state.pending_screenshot.take();
                            if let Some(ref path) = pending_shot {
                                save_gles_screenshot(renderer, &framebuffer, size.w, size.h, path);
                            }
                        }
                    }

                    if pending_shot.is_some()
                        && std::env::var("NAGI_EXIT_AFTER_SCREENSHOT").is_ok()
                        && quit_after_auto_shot
                    {
                        captured_and_done = true;
                    } else if rendered_ok {
                        if backend.submit(submit_damage.as_deref()).is_ok() {
                            state.lock_frame_presented(&output);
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
                    state.space.refresh();
                    state.popups.cleanup();
                    let _ = state.display_handle.flush_clients();

                    // Battery-first event-driven rendering: DO NOT request another redraw when idle!
                    state.needs_redraw = false;

                    if captured_and_done {
                        state.request_quit();
                    }
                }
                WinitEvent::CloseRequested => {
                    state.request_quit();
                }
            }
        })
        .map_err(|e| anyhow::anyhow!("failed to insert winit source: {e}"))?;

    while state.running {
        event_loop.dispatch(None, &mut state)?;
        let _ = state.display_handle.flush_clients();
        if state.needs_redraw {
            backend_rc.borrow().window().request_redraw();
        }
    }

    Ok(())
}

fn save_gles_screenshot<R>(
    renderer: &mut R,
    framebuffer: &R::Framebuffer<'_>,
    w: i32,
    h: i32,
    path: &Path,
) where
    R: ExportMem,
{
    let region: Rectangle<i32, BufferCoord> = Rectangle::from_size((w, h).into());
    let Ok(mapping) = renderer.copy_framebuffer(framebuffer, region, Fourcc::Abgr8888) else {
        tracing::warn!("Failed to read framebuffer for screenshot");
        return;
    };
    let Ok(bytes) = renderer.map_texture(&mapping) else {
        tracing::warn!("Failed to map screenshot texture");
        return;
    };
    if let Some(mut img) = image::RgbaImage::from_raw(w as u32, h as u32, bytes.to_vec()) {
        image::imageops::flip_vertical_in_place(&mut img);
        for px in img.pixels_mut() {
            px.0[3] = 255;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(err) = img.save(path) {
            tracing::warn!("Failed to save screenshot {}: {err}", path.display());
        } else {
            tracing::info!("Saved screenshot to {}", path.display());
        }
    }
}
