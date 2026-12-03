//! Mouse input: pan, zoom, hover and click-to-select. Input over an egui panel
//! is left to egui.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::EguiContexts;

use crate::view;
use crate::{MapData, Selection, View};

/// Zoom factor per wheel notch.
const ZOOM_STEP: f32 = 1.1;
/// Texels per logical pixel. Small is zoomed in, large is zoomed out.
const MIN_SCALE: f32 = 0.05;
const MAX_SCALE: f32 = 8.0;

/// Fits the whole map on screen the first frame the window has a size.
pub fn fit_view(
    mut view: ResMut<View>,
    data: Res<MapData>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    if view.fitted {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let (ww, wh) = (window.width(), window.height());
    if ww <= 0.0 || wh <= 0.0 {
        return;
    }
    let (mw, mh) = (data.id_map.width as f32, data.id_map.height as f32);
    view.scale = (mw / ww).max(mh / wh) * 1.05;
    view.fitted = true;
}

/// Pan with the middle or right button, zoom with the wheel around the cursor.
pub fn camera_controls(
    mut view: ResMut<View>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut contexts: EguiContexts,
) {
    if pointer_over_ui(&mut contexts) {
        return;
    }
    if buttons.pressed(MouseButton::Middle) || buttons.pressed(MouseButton::Right) {
        // Dragging right moves the map right, so the view centre moves left.
        let d = motion.delta;
        let s = view.scale;
        view.center += Vec2::new(-d.x, d.y) * s;
    }
    if scroll.delta.y != 0.0 {
        let factor = ZOOM_STEP.powf(-scroll.delta.y);
        let new_scale = (view.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        if let Ok(window) = windows.single()
            && let Some(cursor) = window.cursor_position()
        {
            // Keep the map point under the cursor where it is while zooming.
            let rel = cursor_offset(window, cursor);
            let anchor = view.center + rel * view.scale;
            view.center = anchor - rel * new_scale;
        }
        view.scale = new_scale;
    }
}

/// Hover follows the cursor; a left click selects the hovered location (or clears on water).
pub fn pick(
    view: Res<View>,
    data: Res<MapData>,
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut selection: ResMut<Selection>,
    mut contexts: EguiContexts,
) {
    let over_ui = pointer_over_ui(&mut contexts);
    let Ok(window) = windows.single() else {
        return;
    };
    let hovered = if over_ui {
        None
    } else {
        window.cursor_position().and_then(|cursor| {
            let (x, y) = cursor_to_texel(&view, window, cursor, &data.id_map);
            data.id_map.location_at(x, y, data.file.locations.len())
        })
    };
    selection.hovered = hovered;
    if !over_ui && buttons.just_pressed(MouseButton::Left) {
        selection.selected = hovered;
    }
}

fn pointer_over_ui(contexts: &mut EguiContexts) -> bool {
    contexts
        .ctx_mut()
        .map(|ctx| ctx.egui_wants_pointer_input())
        .unwrap_or(false)
}

/// Cursor offset from the window centre, in pixels, with y pointing up like the world.
fn cursor_offset(window: &Window, cursor: Vec2) -> Vec2 {
    let half = Vec2::new(window.width(), window.height()) * 0.5;
    Vec2::new(cursor.x - half.x, -(cursor.y - half.y))
}

/// Maps a cursor position to the texel under it.
fn cursor_to_texel(view: &View, window: &Window, cursor: Vec2, map: &view::IdMap) -> (i32, i32) {
    let world = view.center + cursor_offset(window, cursor) * view.scale;
    let x = world.x + map.width as f32 * 0.5;
    let y = map.height as f32 * 0.5 - world.y;
    (x.floor() as i32, y.floor() as i32)
}
