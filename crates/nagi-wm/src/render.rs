use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Color32F, ImportAll, ImportMem, Renderer, Texture,
            element::{
                AsRenderElements, Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
        },
    },
    desktop::Window,
    input::pointer::CursorImageStatus,
    output::Output,
    render_elements,
    utils::{Physical, Point, Scale, Transform},
};

use nagi_core::RectI32;
use nagi_shell::RgbaBuffer;

use crate::state::NagiState;

render_elements! {
    pub NagiRenderElement<R> where R: ImportAll + ImportMem;
    Memory = MemoryRenderBufferRenderElement<R>,
    Surface = WaylandSurfaceRenderElement<R>,
}

impl<R> std::fmt::Debug for NagiRenderElement<R>
where
    R: Renderer + ImportAll + ImportMem,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Memory(m) => f.debug_tuple("Memory").field(m).finish(),
            Self::Surface(s) => f.debug_tuple("Surface").field(s).finish(),
            Self::_GenericCatcher(g) => f.debug_tuple("_GenericCatcher").field(g).finish(),
        }
    }
}

/// Converts a `nagi-shell` premultiplied `RgbaBuffer` into a GPU-uploadable `MemoryRenderBuffer`.
pub fn to_memory_buffer(buf: &RgbaBuffer, opaque: bool) -> MemoryRenderBuffer {
    let opaque_regions = if opaque {
        Some(vec![smithay::utils::Rectangle::from_size(
            (buf.width, buf.height).into(),
        )])
    } else {
        None
    };
    MemoryRenderBuffer::from_slice(
        &buf.data,
        Fourcc::Abgr8888,
        (buf.width, buf.height),
        1,
        Transform::Normal,
        opaque_regions,
    )
}

/// Collects all desktop render elements in strict front-to-back order for damage-tracked rendering.
pub fn build_output_elements<R>(
    state: &mut NagiState,
    renderer: &mut R,
    output: &Output,
    draw_software_cursor: bool,
    cursor_fallback_buf: Option<&MemoryRenderBuffer>,
) -> (Vec<NagiRenderElement<R>>, Color32F)
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Texture + Clone + Send + 'static,
{
    let scale = Scale::from(output.current_scale().fractional_scale());
    let out_geo = state
        .space
        .output_geometry(output)
        .unwrap_or_else(|| smithay::utils::Rectangle::from_size((1280, 800).into()));

    if state.locked {
        let mut elements = Vec::new();
        if let Some((_, surface)) = state
            .lock_surfaces
            .iter()
            .find(|(o, s)| o == output && s.alive())
        {
            let rendered: Vec<WaylandSurfaceRenderElement<R>> = render_elements_from_surface_tree(
                renderer,
                surface.wl_surface(),
                (0, 0),
                scale,
                1.0,
                Kind::Unspecified,
            );
            elements.extend(rendered.into_iter().map(NagiRenderElement::Surface));
        }
        return (elements, Color32F::new(0.0, 0.0, 0.0, 1.0));
    }

    state.sync_shell_textures(out_geo.size.w, out_geo.size.h);

    let mut elements: Vec<NagiRenderElement<R>> = Vec::with_capacity(24);

    // 1. Software cursor (TTY/udev)
    if draw_software_cursor {
        let ptr_loc = state.pointer_location();
        let phys_loc: Point<i32, Physical> = (ptr_loc - out_geo.loc.to_f64())
            .to_physical(scale)
            .to_i32_round();
        match &state.cursor_status {
            CursorImageStatus::Hidden => {}
            CursorImageStatus::Surface(surface) => {
                let surf_elems: Vec<WaylandSurfaceRenderElement<R>> =
                    render_elements_from_surface_tree(
                        renderer,
                        surface,
                        phys_loc,
                        scale,
                        1.0,
                        Kind::Cursor,
                    );
                elements.extend(surf_elems.into_iter().map(NagiRenderElement::Surface));
            }
            CursorImageStatus::Named(_) => {
                if let Some(cbuf) = cursor_fallback_buf
                    && let Ok(elem) = MemoryRenderBufferRenderElement::from_buffer(
                        renderer,
                        phys_loc.to_f64(),
                        cbuf,
                        None,
                        None,
                        None,
                        Kind::Cursor,
                    )
                {
                    elements.push(NagiRenderElement::Memory(elem));
                }
            }
        }
    }

    if let Some((rect, ref buf)) = state.gpu_confirmation {
        push_mem_elem(&mut elements, renderer, rect, buf, scale);
    }

    // 2. Right-click context menu (submenu on top of root menu)
    if state.menu.open {
        if let Some((rect, ref buf)) = state.gpu_menu_sub {
            push_mem_elem(&mut elements, renderer, rect, buf, scale);
        }
        if let Some((rect, ref buf)) = state.gpu_menu_root {
            push_mem_elem(&mut elements, renderer, rect, buf, scale);
        }
    }

    // 3. Indicator mini-popover
    if let Some((rect, ref buf)) = state.gpu_popover {
        push_mem_elem(&mut elements, renderer, rect, buf, scale);
    }

    // 4. Top-right floating indicator pill
    if let Some((rect, ref buf)) = state.gpu_indicator {
        push_mem_elem(&mut elements, renderer, rect, buf, scale);
    }

    // 5. Edge-snap translucent preview overlay while dragging
    if let Some((rect, ref buf)) = state.gpu_snap_preview {
        push_mem_elem(&mut elements, renderer, rect, buf, scale);
    }

    // 6. Mapped windows + their server-side minimal titlebar decorations (top-most window first)
    let show_tb = state.config.window.show_titlebar && state.theme.titlebar_height > 0;
    let windows_top_first: Vec<Window> = state.space.elements().cloned().collect();
    for win in windows_top_first.into_iter().rev() {
        let Some(loc) = state.space.element_location(&win) else {
            continue;
        };
        let render_loc: Point<i32, Physical> =
            (loc.to_f64() - out_geo.loc.to_f64() - win.geometry().loc.to_f64())
                .to_physical_precise_round(scale);
        let win_elems: Vec<WaylandSurfaceRenderElement<R>> =
            AsRenderElements::<R>::render_elements(&win, renderer, render_loc, scale, 1.0);
        elements.extend(win_elems.into_iter().map(NagiRenderElement::Surface));

        if show_tb
            && let Some(id) = state.window_id_for(&win)
            && let Some(tb) = state.gpu_titlebars.get(&id)
        {
            push_mem_elem(&mut elements, renderer, tb.rect, &tb.buffer, scale);
        }
    }

    // 7. Wallpaper at bottom
    if let Some((rect, ref buf)) = state.gpu_wallpaper {
        push_mem_elem(&mut elements, renderer, rect, buf, scale);
    }

    let bg = state.theme.wallpaper_top.to_f32_array();
    (elements, Color32F::new(bg[0], bg[1], bg[2], 1.0))
}

fn push_mem_elem<R>(
    out: &mut Vec<NagiRenderElement<R>>,
    renderer: &mut R,
    rect: RectI32,
    buf: &MemoryRenderBuffer,
    scale: Scale<f64>,
) where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Texture + Clone + Send + 'static,
{
    let phys_loc = Point::<f64, smithay::utils::Logical>::from((rect.x as f64, rect.y as f64))
        .to_physical(scale);
    if let Ok(elem) = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        phys_loc,
        buf,
        None,
        None,
        None,
        Kind::Unspecified,
    ) {
        out.push(NagiRenderElement::Memory(elem));
    }
}
