use crate::state::AppState;

/// Computes clamped initial inner logical size, minimum inner logical size, and centered outer
/// physical position so that the window (including titlebar/borders and OS taskbar reserve)
/// never exceeds the monitor's display area or draws outside the display area on load.
pub(crate) fn clamp_window_geometry_to_monitor(
    mon_phys_w: u32,
    mon_phys_h: u32,
    mon_pos_x: i32,
    mon_pos_y: i32,
    scale: f64,
    desired_logical_w: f64,
    desired_logical_h: f64,
) -> ((f64, f64), (f64, f64), (i32, i32)) {
    let scale = scale.max(1.0);
    let mon_logical_w = mon_phys_w as f64 / scale;
    let mon_logical_h = mon_phys_h as f64 / scale;

    // On Steam Deck / Gamescope (1280x800 monitor with 1280x800 desired geometry),
    // occupy the full 1280x800 display rather than subtracting desktop window frame/taskbar margins.
    if (mon_logical_w - desired_logical_w).abs() < 1.0
        && (mon_logical_h - desired_logical_h).abs() < 1.0
        && desired_logical_w == 1280.0
        && desired_logical_h == 800.0
    {
        return ((1280.0, 800.0), (1024.0, 600.0), (mon_pos_x, mon_pos_y));
    }

    // Reserve logical margin for window decorations (borders + titlebar) and OS taskbar/dock
    let max_inner_w = (mon_logical_w - 48.0).min(mon_logical_w * 0.94).max(320.0);
    let max_inner_h = (mon_logical_h - 96.0).min(mon_logical_h * 0.88).max(240.0);

    let target_w = desired_logical_w.min(max_inner_w).floor();
    let target_h = desired_logical_h.min(max_inner_h).floor();
    let min_w = 1024.0_f64.min(target_w);
    let min_h = 600.0_f64.min(target_h);

    let est_outer_w = ((target_w + 16.0) * scale).round() as i32;
    let est_outer_h = ((target_h + 38.0) * scale).round() as i32;
    let usable_phys_w = mon_phys_w as i32;
    let taskbar_phys = (48.0 * scale).round() as i32;
    let usable_phys_h = (mon_phys_h as i32 - taskbar_phys).max(est_outer_h);

    let pos_x = mon_pos_x + ((usable_phys_w - est_outer_w).max(0) / 2);
    let pos_y = mon_pos_y + ((usable_phys_h - est_outer_h).max(0) / 2);

    ((target_w, target_h), (min_w, min_h), (pos_x, pos_y))
}

pub(crate) const MIN_PANEL_SPLIT_RATIO: f32 = 0.15;
pub(crate) const MAX_PANEL_SPLIT_RATIO: f32 = 0.85;
pub(crate) const MIN_PANEL_HEIGHT_PX: f32 = 120.0;

pub(crate) fn clamp_panel_split_ratio(ratio: f32, total_h: f32) -> f32 {
    let clamped = ratio.clamp(MIN_PANEL_SPLIT_RATIO, MAX_PANEL_SPLIT_RATIO);
    if total_h > 0.0 {
        let min_r = (MIN_PANEL_HEIGHT_PX / total_h).clamp(0.0, 1.0);
        let max_r = ((total_h - MIN_PANEL_HEIGHT_PX) / total_h).clamp(0.0, 1.0);
        clamped.clamp(min_r.min(max_r), min_r.max(max_r))
    } else {
        clamped
    }
}

pub(crate) fn apply_gamepad_stick_panel_resize(
    state: &mut AppState,
    left_stick_y: f32,
    right_stick_y: f32,
    dt: f32,
) -> bool {
    if state.show_vis_picker || state.is_file_picker_open || state.is_url_dialog_open {
        return false;
    }
    let stick_y = if left_stick_y.abs() >= right_stick_y.abs() {
        left_stick_y
    } else {
        right_stick_y
    };
    if stick_y.abs() > 0.1 {
        let scaled_delta = stick_y * dt * 1.0; // Subtract moving UP (positive Y stick)
        state.panel_split_ratio = (state.panel_split_ratio - scaled_delta)
            .clamp(MIN_PANEL_SPLIT_RATIO, MAX_PANEL_SPLIT_RATIO);
        if state.file_loaded {
            if !state.show_hud {
                state.show_hud = true;
            }
            if state.video_mode == 3 {
                state.video_mode = 0;
            }
        }
        true
    } else {
        false
    }
}

/// Edge-triggered horizontal Right-Stick cycling for visualizer cameras & pattern modes.
/// Deflecting past +/-0.65 advances forward (Right) or backward (Left) once until the stick
/// returns inside the 0.30 center zone.
pub(crate) fn apply_gamepad_stick_variant_cycle(
    state: &mut AppState,
    right_stick_x: f32,
    right_stick_y: f32,
    armed: &mut bool,
) -> bool {
    if right_stick_x.abs() < 0.30 {
        *armed = true;
        return false;
    }
    if state.show_vis_picker || state.is_file_picker_open || state.is_url_dialog_open {
        return false;
    }
    if *armed && right_stick_x.abs() >= 0.65 && right_stick_x.abs() > right_stick_y.abs() * 1.35 {
        *armed = false;
        return state.cycle_visualizer_variant(right_stick_x > 0.0);
    }
    false
}

pub(crate) fn clear_spectrum_history_in_place(state: &mut AppState) {
    if state.spectrum_history.len() == 120
        && state.spectrum_history.iter().all(|row| row.len() == 1024)
    {
        for row in &mut state.spectrum_history {
            row.fill(0.0);
        }
    } else {
        state.spectrum_history.clear();
        for _ in 0..120 {
            state.spectrum_history.push_back(vec![0.0; 1024]);
        }
    }
}

pub(crate) fn apply_gamepad_trigger_scrub(state: &mut AppState, lt: f32, rt: f32, dt: f32) -> bool {
    if !state.file_loaded
        || state.duration_seconds <= 0.0
        || state.show_vis_picker
        || state.is_file_picker_open
        || state.is_url_dialog_open
    {
        return false;
    }
    let scrub_delta = rt - lt;
    if scrub_delta.abs() > 0.05 {
        let scrub_amount =
            (scrub_delta * dt) as f64 * (state.duration_seconds * 0.1).clamp(2.0, 30.0);
        let target = (state.current_seconds + scrub_amount).clamp(0.0, state.duration_seconds);
        state.seek_request = Some(target);
        state.current_seconds = target;
        state.track_ended = false;
        clear_spectrum_history_in_place(state);

        let sign = if scrub_delta > 0.0 { "+" } else { "" };
        state.osd_text = Some(format!("Scrubbing {}{:.1}x", sign, scrub_delta * 10.0));
        state.osd_timer = 0.5;
        true
    } else {
        false
    }
}

pub(crate) fn apply_gamepad_playback_button(state: &mut AppState, button: gilrs::Button) -> bool {
    match button {
        gilrs::Button::LeftTrigger => {
            if state.show_vis_picker {
                return false;
            }
            // L1 Bumper: Previous Track (or -60s seek)
            if !state.playlist.is_empty() && state.playlist.len() > 1 && state.playlist_index > 0 {
                state.playlist_index -= 1;
                state.load_request = Some(state.playlist[state.playlist_index].clone());
                state.is_paused = false;
                state.osd_text = Some("Previous Track".to_string());
                state.osd_timer = 2.0;
                true
            } else if state.file_loaded && state.duration_seconds > 0.0 {
                let target = (state.current_seconds - 60.0).max(0.0);
                state.seek_request = Some(target);
                state.current_seconds = target;
                state.track_ended = false;
                clear_spectrum_history_in_place(state);
                state.record_seek_osd(-60.0);
                true
            } else {
                false
            }
        }
        gilrs::Button::RightTrigger => {
            if state.show_vis_picker {
                return false;
            }
            // R1 Bumper: Next Track (or +60s seek)
            if !state.playlist.is_empty()
                && state.playlist.len() > 1
                && state.playlist_index + 1 < state.playlist.len()
            {
                state.playlist_index += 1;
                state.load_request = Some(state.playlist[state.playlist_index].clone());
                state.is_paused = false;
                state.osd_text = Some("Next Track".to_string());
                state.osd_timer = 2.0;
                true
            } else if state.file_loaded && state.duration_seconds > 0.0 {
                let target = (state.current_seconds + 60.0).clamp(0.0, state.duration_seconds);
                state.seek_request = Some(target);
                state.current_seconds = target;
                state.track_ended = false;
                clear_spectrum_history_in_place(state);
                state.record_seek_osd(60.0);
                true
            } else {
                false
            }
        }
        gilrs::Button::LeftThumb => {
            if state.show_vis_picker {
                return false;
            }
            // L3 thumbstick click -> Toggle HUD Visibility (no collision with L2/R2 analog scrubbing)
            state.show_hud = !state.show_hud;
            state.video_mode = 0;
            state.osd_text = Some(format!(
                "HUD: {}",
                if state.show_hud { "Visible" } else { "Hidden" }
            ));
            state.osd_timer = 2.0;
            true
        }
        gilrs::Button::RightThumb => {
            if state.show_vis_picker {
                return false;
            }
            // R3 thumbstick click -> Toggle Auto Surround & Height Upmix
            state.toggle_surround_upmix();
            true
        }
        gilrs::Button::North => {
            if state.show_vis_picker {
                return false;
            }
            // 'Y' or Triangle -> Open File
            state.open_file_request = true;
            true
        }
        gilrs::Button::West => {
            // 'X' or Square -> Toggle Video / View Mode (or rotation in Visualizer Picker)
            if state.show_vis_picker {
                let cursor = state.vis_picker_cursor;
                if cursor != 0 && cursor < state.vis_enabled.len() {
                    state.vis_enabled[cursor] = !state.vis_enabled[cursor];
                    state.vis_user_overridden[cursor] = true;
                }
            } else if state.video_frame_rx.is_some() || state.has_video_stream {
                state.video_mode = (state.video_mode + 1) % 4;
                let mode_name = match state.video_mode {
                    0 => "Standard View",
                    1 => "Video in Track Info",
                    2 => "Video in Top Panel",
                    3 => "Full Screen Video",
                    _ => "Video",
                };
                state.osd_text = Some(format!("View: {}", mode_name));
                state.osd_timer = 2.0;
            } else {
                state.show_hud = !state.show_hud;
                state.video_mode = 0;
                let mode_name = if state.show_hud {
                    "Standard View"
                } else {
                    "Full Screen Visualizer"
                };
                state.osd_text = Some(format!("View: {}", mode_name));
                state.osd_timer = 2.0;
            }
            true
        }
        gilrs::Button::East => {
            // 'B' or Circle -> Close topmost open modal or Toggle Stats
            if state.show_vis_picker {
                state.show_vis_picker = false;
            } else if state.show_help {
                state.show_help = false;
            } else if state.show_surround_eq {
                state.show_surround_eq = false;
            } else {
                state.show_stats = !state.show_stats;
            }
            true
        }
        gilrs::Button::DPadRight => {
            if !state.show_vis_picker && state.file_loaded && state.duration_seconds > 0.0 {
                let target = (state.current_seconds + 10.0).clamp(0.0, state.duration_seconds);
                state.seek_request = Some(target);
                state.current_seconds = target;
                state.track_ended = false;
                clear_spectrum_history_in_place(state);
                state.record_seek_osd(10.0);
                true
            } else {
                false
            }
        }
        gilrs::Button::DPadLeft => {
            if !state.show_vis_picker && state.file_loaded && state.duration_seconds > 0.0 {
                let target = (state.current_seconds - 10.0).max(0.0);
                state.seek_request = Some(target);
                state.current_seconds = target;
                state.track_ended = false;
                clear_spectrum_history_in_place(state);
                state.record_seek_osd(-10.0);
                true
            } else {
                false
            }
        }
        gilrs::Button::DPadUp => {
            if state.show_vis_picker {
                if state.vis_picker_cursor == 0 {
                    state.vis_picker_cursor = crate::state::VISUALIZERS.len() - 1;
                } else {
                    state.vis_picker_cursor -= 1;
                }
                state.vis_picker_scroll_to_cursor = true;
            } else {
                let len = crate::state::VISUALIZERS.len();
                let mut idx = state.current_visualizer_idx;
                for _ in 0..len {
                    idx = (idx + 1) % len;
                    if state.vis_enabled[idx] {
                        break;
                    }
                }
                state.current_visualizer_idx = idx;
                state.visualizer_mode = crate::state::VISUALIZERS[idx].id;
                state.osd_text = Some(crate::state::VISUALIZERS[idx].name.to_string());
                state.osd_timer = 2.0;
            }
            true
        }
        gilrs::Button::DPadDown => {
            if state.show_vis_picker {
                state.vis_picker_cursor =
                    (state.vis_picker_cursor + 1) % crate::state::VISUALIZERS.len();
                state.vis_picker_scroll_to_cursor = true;
            } else {
                let len = crate::state::VISUALIZERS.len();
                let mut idx = state.current_visualizer_idx;
                for _ in 0..len {
                    idx = if idx == 0 { len - 1 } else { idx - 1 };
                    if state.vis_enabled[idx] {
                        break;
                    }
                }
                state.current_visualizer_idx = idx;
                state.visualizer_mode = crate::state::VISUALIZERS[idx].id;
                state.osd_text = Some(crate::state::VISUALIZERS[idx].name.to_string());
                state.osd_timer = 2.0;
            }
            true
        }
        gilrs::Button::South => {
            if state.show_vis_picker {
                let cursor = state.vis_picker_cursor;
                if cursor < state.vis_user_overridden.len() {
                    state.vis_user_overridden[cursor] = true;
                }
                state.current_visualizer_idx = cursor;
                state.visualizer_mode = crate::state::VISUALIZERS[cursor].id;
                state.osd_text = Some(crate::state::VISUALIZERS[cursor].name.to_string());
                state.osd_timer = 2.0;
                state.show_vis_picker = false;
            } else if state.track_ended
                || (state.current_seconds >= state.duration_seconds - 0.1
                    && state.duration_seconds > 0.0)
            {
                state.track_ended = false;
                let _ = state.rt_control.take_track_ended();
                state.seek_request = Some(0.0);
                clear_spectrum_history_in_place(state);
                state.is_paused = false;
            } else if state.playlist_index >= state.playlist.len() && !state.playlist.is_empty() {
                if state.duration_seconds == 0.0 {
                    state.playlist_index = state.playlist.len() - 1;
                } else {
                    state.playlist_index = 0;
                }
                state.load_request = Some(state.playlist[state.playlist_index].clone());
                state.is_paused = false;
            } else {
                state.is_paused = !state.is_paused;
            }
            state.sync_rt_control();
            true
        }
        // Note: LeftTrigger2 (L2) and RightTrigger2 (R2) are strictly analog timeline scrubbers
        // handled in `apply_gamepad_trigger_scrub` so pulling L2 never toggles the HUD mid-scrub.
        _ => false,
    }
}

pub(crate) fn cached_fps_limit() -> Option<f32> {
    static FPS_LIMIT: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *FPS_LIMIT.get_or_init(|| {
        std::env::var("RUSTTRACKER_FPS_LIMIT")
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|&fps| fps.is_finite() && fps > 0.0)
    })
}

pub(crate) fn sync_keep_awake(
    keep_awake: &mut Option<keepawake::KeepAwake>,
    active_mode: &mut Option<(bool, bool)>,
    needs_keepawake: bool,
    keep_display_on: bool,
) {
    let desired = needs_keepawake.then_some((true, keep_display_on));
    if *active_mode == desired {
        return;
    }
    *keep_awake = if needs_keepawake {
        keepawake::Builder::default()
            .display(keep_display_on)
            .idle(true)
            .create()
            .ok()
    } else {
        None
    };
    *active_mode = desired;
}

pub(crate) fn apply_picked_file_paths_to_state(
    state: &mut AppState,
    paths: Vec<String>,
    initial_dir: &mut std::path::PathBuf,
) -> bool {
    if paths.is_empty() {
        return false;
    }
    if let Some(parent) = std::path::Path::new(&paths[0]).parent() {
        *initial_dir = parent.to_path_buf();
    }
    let expanded = crate::playlist::expand_input_paths(&paths);
    let append = state.append_to_playlist;
    if append && state.file_loaded && !state.playlist.is_empty() && !state.is_mic_input {
        std::sync::Arc::make_mut(&mut state.playlist).extend(expanded);
    } else if !expanded.is_empty() {
        state.set_mic_input_mode(false, None);
        state.playlist = std::sync::Arc::new(expanded);
        state.playlist_index = 0;
        state.load_request = Some(state.playlist[0].clone());
        state.file_loaded = true;
        state.is_paused = false;
        state.track_ended = false;
        let _ = state.rt_control.take_track_ended();
        state.sync_rt_control();
    }
    state.is_file_picker_open = false;
    true
}

pub(crate) fn apply_picked_file_paths(
    state: &mut AppState,
    paths: Vec<String>,
    initial_dir: &mut std::path::PathBuf,
    window: &winit::window::Window,
) {
    if apply_picked_file_paths_to_state(state, paths, initial_dir) {
        window.request_redraw();
    }
}

pub(crate) fn apply_ipc_file_paths_to_state(state: &mut AppState, raw_paths: Vec<String>) -> bool {
    if raw_paths.is_empty() {
        return false;
    }
    let expanded = crate::playlist::expand_input_paths(&raw_paths);
    if expanded.is_empty() {
        return false;
    }
    if !state.file_loaded || state.playlist.is_empty() || state.is_mic_input {
        state.set_mic_input_mode(false, None);
        state.playlist = std::sync::Arc::new(expanded);
        state.playlist_index = 0;
        state.load_request = Some(state.playlist[0].clone());
        state.file_loaded = true;
    } else {
        let first_new_idx = state.playlist.len();
        std::sync::Arc::make_mut(&mut state.playlist).extend(expanded.clone());
        state.playlist_index = first_new_idx;
        state.load_request = Some(state.playlist[first_new_idx].clone());
        let file_name = std::path::Path::new(&expanded[0])
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if expanded.len() == 1 {
            state.osd_text = Some(format!("Now Playing: {}", file_name));
        } else {
            state.osd_text = Some(format!(
                "Added {} tracks (Playing {})",
                expanded.len(),
                file_name
            ));
        }
        state.osd_timer = 3.0;
    }
    state.is_paused = false;
    state.track_ended = false;
    let _ = state.rt_control.take_track_ended();
    state.sync_rt_control();
    true
}

pub(crate) fn apply_ipc_file_paths(
    state: &mut AppState,
    raw_paths: Vec<String>,
    window: &winit::window::Window,
) {
    if raw_paths.is_empty() {
        window.set_minimized(false);
        window.focus_window();
        window.request_redraw();
        return;
    }
    if apply_ipc_file_paths_to_state(state, raw_paths) {
        window.set_minimized(false);
        window.focus_window();
        window.request_redraw();
    }
}

pub(crate) fn advance_playlist_on_track_ended(state: &mut AppState) -> bool {
    if !state.track_ended || state.load_request.is_some() {
        return false;
    }
    if state.playlist_index + 1 < state.playlist.len() {
        state.track_ended = false;
        let _ = state.rt_control.take_track_ended();
        state.is_paused = false;
        state.playlist_index += 1;
        state.load_request = Some(state.playlist[state.playlist_index].clone());
        true
    } else {
        state.is_paused = true;
        false
    }
}

#[inline]
pub(crate) fn effective_window_scale(
    window: &winit::window::Window,
    force_unit_scale: bool,
) -> f64 {
    if force_unit_scale {
        1.0
    } else {
        window.scale_factor().max(1.0)
    }
}

pub(crate) fn compute_initial_window_geometry(
    monitor: Option<winit::monitor::MonitorHandle>,
    desired_logical_w: f64,
    desired_logical_h: f64,
    force_unit_scale: bool,
) -> (
    winit::dpi::Size,
    winit::dpi::Size,
    Option<winit::dpi::PhysicalPosition<i32>>,
) {
    let to_size = |w: f64, h: f64| -> winit::dpi::Size {
        if force_unit_scale {
            winit::dpi::PhysicalSize::new(w.round().max(1.0) as u32, h.round().max(1.0) as u32)
                .into()
        } else {
            winit::dpi::LogicalSize::new(w, h).into()
        }
    };
    if let Some(mon) = monitor {
        let mon_phys = mon.size();
        if mon_phys.width > 0 && mon_phys.height > 0 {
            let mon_pos = mon.position();
            let scale = if force_unit_scale {
                1.0
            } else {
                mon.scale_factor()
            };
            let ((target_w, target_h), (min_w, min_h), (pos_x, pos_y)) =
                clamp_window_geometry_to_monitor(
                    mon_phys.width,
                    mon_phys.height,
                    mon_pos.x,
                    mon_pos.y,
                    scale,
                    desired_logical_w,
                    desired_logical_h,
                );
            return (
                to_size(target_w, target_h),
                to_size(min_w, min_h),
                Some(winit::dpi::PhysicalPosition::new(pos_x, pos_y)),
            );
        }
    }
    (
        to_size(desired_logical_w, desired_logical_h),
        to_size(
            1024.0_f64.min(desired_logical_w),
            600.0_f64.min(desired_logical_h),
        ),
        None,
    )
}

pub(crate) fn constrain_window_to_monitor(
    window: &winit::window::Window,
    desired_logical_w: Option<f64>,
    desired_logical_h: Option<f64>,
    center: bool,
    force_unit_scale: bool,
) {
    let Some(mon) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
        .or_else(|| window.available_monitors().next())
    else {
        return;
    };

    let scale = effective_window_scale(window, force_unit_scale);
    let mon_phys = mon.size();
    let mon_pos = mon.position();
    if mon_phys.width == 0 || mon_phys.height == 0 {
        return;
    }

    let taskbar_margin_phys = (48.0 * scale).round() as u32;
    let avail_w = mon_phys.width;
    let avail_h = mon_phys.height.saturating_sub(taskbar_margin_phys).max(240);

    let mon_logical_w = mon_phys.width as f64 / scale;
    let mon_logical_h = mon_phys.height as f64 / scale;
    let is_deck_full_display = desired_logical_w == Some(1280.0)
        && desired_logical_h == Some(800.0)
        && (mon_logical_w - 1280.0).abs() < 1.0
        && (mon_logical_h - 800.0).abs() < 1.0;
    if is_deck_full_display {
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(
            mon_phys.width,
            mon_phys.height,
        ));
        window.set_outer_position(winit::dpi::PhysicalPosition::new(mon_pos.x, mon_pos.y));
        return;
    }
    let safe_max_logical_w = (mon_logical_w - 48.0).min(mon_logical_w * 0.94).max(320.0);
    let safe_max_logical_h = (mon_logical_h - 96.0).min(mon_logical_h * 0.88).max(240.0);

    let outer = window.outer_size();
    let inner = window.inner_size();
    let frame_w = outer.width.saturating_sub(inner.width);
    let frame_h = outer.height.saturating_sub(inner.height);

    let max_inner_phys_w = avail_w
        .saturating_sub(frame_w)
        .min((safe_max_logical_w.floor() * scale).round() as u32)
        .max(320);
    let max_inner_phys_h = avail_h
        .saturating_sub(frame_h)
        .min((safe_max_logical_h.floor() * scale).round() as u32)
        .max(240);

    let want_phys_w = desired_logical_w
        .map(|w| (w * scale).round() as u32)
        .unwrap_or(inner.width);
    let want_phys_h = desired_logical_h
        .map(|h| (h * scale).round() as u32)
        .unwrap_or(inner.height);

    let new_inner_w = want_phys_w.min(max_inner_phys_w);
    let new_inner_h = want_phys_h.min(max_inner_phys_h);

    let min_logical_w = 1024.0_f64.min(new_inner_w as f64 / scale);
    let min_logical_h = 600.0_f64.min(new_inner_h as f64 / scale);
    let min_size: winit::dpi::Size = if force_unit_scale {
        winit::dpi::PhysicalSize::new(
            min_logical_w.round().max(1.0) as u32,
            min_logical_h.round().max(1.0) as u32,
        )
        .into()
    } else {
        winit::dpi::LogicalSize::new(min_logical_w, min_logical_h).into()
    };
    window.set_min_inner_size(Some(min_size));

    if new_inner_w != inner.width || new_inner_h != inner.height {
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(new_inner_w, new_inner_h));
    }

    let final_outer_w = (new_inner_w + frame_w) as i32;
    let final_outer_h = (new_inner_h + frame_h) as i32;
    let min_x = mon_pos.x;
    let min_y = mon_pos.y;
    let max_x = mon_pos.x + avail_w as i32;
    let max_y = mon_pos.y + avail_h as i32;

    if center {
        let pos_x = min_x + ((avail_w as i32 - final_outer_w).max(0) / 2);
        let pos_y = min_y + ((avail_h as i32 - final_outer_h).max(0) / 2);
        window.set_outer_position(winit::dpi::PhysicalPosition::new(pos_x, pos_y));
    } else if let Ok(pos) = window.outer_position() {
        let clamped_x = pos.x.min(max_x - final_outer_w).max(min_x);
        let clamped_y = pos.y.min(max_y - final_outer_h).max(min_y);
        if clamped_x != pos.x || clamped_y != pos.y {
            window.set_outer_position(winit::dpi::PhysicalPosition::new(clamped_x, clamped_y));
        }
    }
}

/// Queries the live cursor position in logical points relative to the window's client area.
/// During external OS file drag-and-drop, winit 0.30 does not emit `WindowEvent::CursorMoved`
/// (and `CursorLeft` clears egui's pointer state when leaving the window to grab a file),
/// so we query the windowing system directly during `HoveredFile` / `DroppedFile`.
pub(crate) fn query_window_cursor_pos(
    window: &winit::window::Window,
    force_unit_scale: bool,
) -> Option<egui::Pos2> {
    #[cfg(target_os = "linux")]
    {
        use winit::raw_window_handle::{
            HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
        };
        let dh = window.display_handle().ok()?.as_raw();
        let wh = window.window_handle().ok()?.as_raw();
        let (display_ptr, xwindow) = match (dh, wh) {
            (RawDisplayHandle::Xlib(d), RawWindowHandle::Xlib(w)) => {
                (d.display?.as_ptr(), w.window)
            }
            _ => return None,
        };
        type XQueryPointerFn = unsafe extern "C" fn(
            display: *mut std::ffi::c_void,
            w: std::ffi::c_ulong,
            root_return: *mut std::ffi::c_ulong,
            child_return: *mut std::ffi::c_ulong,
            root_x_return: *mut std::ffi::c_int,
            root_y_return: *mut std::ffi::c_int,
            win_x_return: *mut std::ffi::c_int,
            win_y_return: *mut std::ffi::c_int,
            mask_return: *mut std::ffi::c_uint,
        ) -> std::ffi::c_int;

        static XQUERY_POINTER: std::sync::OnceLock<Option<XQueryPointerFn>> =
            std::sync::OnceLock::new();
        let func = (*XQUERY_POINTER.get_or_init(|| unsafe {
            unsafe extern "C" {
                fn dlopen(
                    filename: *const std::ffi::c_char,
                    flags: std::ffi::c_int,
                ) -> *mut std::ffi::c_void;
                fn dlsym(
                    handle: *mut std::ffi::c_void,
                    symbol: *const std::ffi::c_char,
                ) -> *mut std::ffi::c_void;
            }
            // RTLD_LAZY = 1
            let lib = dlopen(c"libX11.so.6".as_ptr(), 1);
            if lib.is_null() {
                return None;
            }
            let sym = dlsym(lib, c"XQueryPointer".as_ptr());
            if sym.is_null() {
                None
            } else {
                Some(std::mem::transmute::<*mut std::ffi::c_void, XQueryPointerFn>(sym))
            }
        }))?;

        let mut root_ret: std::ffi::c_ulong = 0;
        let mut child_ret: std::ffi::c_ulong = 0;
        let mut root_x: std::ffi::c_int = 0;
        let mut root_y: std::ffi::c_int = 0;
        let mut win_x: std::ffi::c_int = 0;
        let mut win_y: std::ffi::c_int = 0;
        let mut mask_ret: std::ffi::c_uint = 0;
        let ok = unsafe {
            func(
                display_ptr,
                xwindow,
                &mut root_ret,
                &mut child_ret,
                &mut root_x,
                &mut root_y,
                &mut win_x,
                &mut win_y,
                &mut mask_ret,
            )
        };
        if ok != 0 {
            let sf = effective_window_scale(window, force_unit_scale) as f32;
            Some(egui::pos2(win_x as f32 / sf, win_y as f32 / sf))
        } else {
            None
        }
    }
    #[cfg(windows)]
    {
        let _ = force_unit_scale;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetCursorPos(lpPoint: *mut [i32; 2]) -> i32;
        }
        let mut pt = [0i32; 2];
        if unsafe { GetCursorPos(&mut pt) } != 0
            && let Ok(inner_pos) = window.inner_position()
        {
            let sf = window.scale_factor().max(1.0) as f32;
            Some(egui::pos2(
                (pt[0] - inner_pos.x) as f32 / sf,
                (pt[1] - inner_pos.y) as f32 / sf,
            ))
        } else {
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = force_unit_scale;
        use objc2::encode::{Encode, Encoding};
        use objc2::msg_send;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        #[repr(C)]
        #[derive(Copy, Clone)]
        struct NSPoint {
            x: f64,
            y: f64,
        }
        unsafe impl Encode for NSPoint {
            const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
        }

        let wh = window.window_handle().ok()?.as_raw();
        if let RawWindowHandle::AppKit(handle) = wh {
            let ns_view = handle.ns_view.as_ptr() as *mut objc2::runtime::AnyObject;
            if !ns_view.is_null() {
                unsafe {
                    let ns_window: *mut objc2::runtime::AnyObject = msg_send![ns_view, window];
                    if !ns_window.is_null() {
                        let win_pt: NSPoint =
                            msg_send![ns_window, mouseLocationOutsideOfEventStream];
                        let null_view: *const objc2::runtime::AnyObject = std::ptr::null();
                        let view_pt: NSPoint =
                            msg_send![ns_view, convertPoint: win_pt, fromView: null_view];
                        return Some(egui::pos2(view_pt.x as f32, view_pt.y as f32));
                    }
                }
            }
        }
        None
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = (window, force_unit_scale);
        None
    }
}
