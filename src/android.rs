use jni::JNIEnv;
use jni::objects::{JClass, JString};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    platform::android::EventLoopBuilderExtAndroid,
    platform::android::activity::AndroidApp,
    window::{Window, WindowId},
};

use crate::engine::{EngineAction, VulkanEngine};
use crate::state::{AppState, VISUALIZERS};
use crate::touch::{TouchGesture, TouchGestureController};

#[derive(Debug, Clone)]
pub enum FilePickerEvent {
    LoadingStarted(String),
    Selected(String),
}

static FILE_PICKER_CHANNEL: OnceLock<(Sender<FilePickerEvent>, Mutex<Receiver<FilePickerEvent>>)> =
    OnceLock::new();
static GLOBAL_APP_STATE: OnceLock<Arc<Mutex<AppState>>> = OnceLock::new();

#[derive(Debug)]
pub enum AppCustomEvent {
    Destroy,
    Wake,
}

static EVENT_LOOP_PROXY: OnceLock<
    Mutex<Option<winit::event_loop::EventLoopProxy<AppCustomEvent>>>,
> = OnceLock::new();

fn get_file_channel() -> &'static (Sender<FilePickerEvent>, Mutex<Receiver<FilePickerEvent>>) {
    FILE_PICKER_CHANNEL.get_or_init(|| {
        let (tx, rx) = channel();
        (tx, Mutex::new(rx))
    })
}

fn wake_event_loop() {
    if let Some(lock) = EVENT_LOOP_PROXY.get()
        && let Ok(guard) = lock.lock()
        && let Some(proxy) = guard.as_ref()
    {
        let _ = proxy.send_event(AppCustomEvent::Wake);
    }
}

fn handle_back_navigation(app_state: &Arc<Mutex<AppState>>) -> bool {
    if let Ok(mut state) = app_state.lock() {
        if state.is_url_dialog_open {
            state.is_url_dialog_open = false;
            return true;
        }
        if state.show_vis_picker {
            state.show_vis_picker = false;
            return true;
        }
        if state.show_help {
            state.show_help = false;
            return true;
        }
        if state.show_stats {
            state.show_stats = false;
            return true;
        }
        if state.video_mode == 3 {
            state.video_mode = 0;
            return true;
        }
        if state.file_loaded && !state.show_hud {
            state.show_hud = true;
            return true;
        }
    }
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_rusttracker_app_MainActivity_nativeOnBackPressed<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jni::sys::jboolean {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(app_state) = GLOBAL_APP_STATE.get()
            && handle_back_navigation(app_state)
        {
            return jni::sys::JNI_TRUE;
        }
        jni::sys::JNI_FALSE
    }))
    .unwrap_or(jni::sys::JNI_FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_rusttracker_app_MainActivity_nativeOnDestroy<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eprintln!("[RustTracker] JNI: nativeOnDestroy invoked from Android Activity");
        if let Some(lock) = EVENT_LOOP_PROXY.get()
            && let Ok(guard) = lock.lock()
            && let Some(proxy) = guard.as_ref()
        {
            let _ = proxy.send_event(AppCustomEvent::Destroy);
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_rusttracker_app_MainActivity_nativeOnFileLoadingStarted<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    display_name: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Ok(name) = env.get_string(&display_name) {
            let name_str: String = name.into();
            eprintln!("[RustTracker] JNI: File loading started: {}", name_str);
            if let Some(app_state) = GLOBAL_APP_STATE.get()
                && let Ok(mut state) = app_state.lock()
            {
                state.is_paused = true;
                state.song_title = format!("Loading {}...", name_str);
                state.osd_text = Some(format!("Loading {}...", name_str));
                state.osd_timer = 15.0;
                let prev_total = state.file_transfer.as_ref().and_then(|ft| ft.total_bytes);
                let prev_elapsed = state
                    .file_transfer
                    .as_ref()
                    .map(|ft| ft.elapsed_secs)
                    .unwrap_or(0.0);
                state.file_transfer = Some(crate::state::FileTransferState {
                    file_name: name_str.clone(),
                    status_text: format!("Loading {}...", name_str),
                    bytes_copied: 0,
                    total_bytes: prev_total,
                    elapsed_secs: prev_elapsed,
                });
            }
            let (tx, _) = get_file_channel();
            let _ = tx.send(FilePickerEvent::LoadingStarted(name_str));
            wake_event_loop();
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_rusttracker_app_MainActivity_nativeOnFileTransferProgress<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    display_name: JString<'local>,
    status_text: JString<'local>,
    bytes_copied: jni::sys::jlong,
    total_bytes: jni::sys::jlong,
    elapsed_ms: jni::sys::jlong,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let name_str: String = env
            .get_string(&display_name)
            .map(Into::into)
            .unwrap_or_else(|_| "Media File".to_string());
        let status_str: String = env
            .get_string(&status_text)
            .map(Into::into)
            .unwrap_or_else(|_| format!("Loading {}...", name_str));
        let copied = bytes_copied.max(0) as u64;
        let total = if total_bytes > 0 {
            Some(total_bytes as u64)
        } else {
            None
        };
        let elapsed_secs = (elapsed_ms.max(0) as f32) / 1000.0;

        if let Some(app_state) = GLOBAL_APP_STATE.get()
            && let Ok(mut state) = app_state.lock()
        {
            state.file_transfer = Some(crate::state::FileTransferState {
                file_name: name_str.clone(),
                status_text: status_str.clone(),
                bytes_copied: copied,
                total_bytes: total,
                elapsed_secs,
            });
            let osd_summary = if let Some(tot) = total
                && tot > 0
                && copied > 0
            {
                let pct = ((copied as f64 / tot as f64) * 100.0).clamp(0.0, 100.0);
                format!(
                    "{} {:.0}% ({:.1} / {:.1} MB)",
                    status_str,
                    pct,
                    copied as f64 / (1024.0 * 1024.0),
                    tot as f64 / (1024.0 * 1024.0)
                )
            } else if let Some(tot) = total
                && tot >= 1024 * 1024
            {
                format!(
                    "{} ({:.1} MB, {:.1}s)",
                    status_str,
                    tot as f64 / (1024.0 * 1024.0),
                    elapsed_secs
                )
            } else if elapsed_secs >= 0.5 {
                format!("{} ({:.1}s)", status_str, elapsed_secs)
            } else {
                status_str
            };
            state.osd_text = Some(osd_summary);
            state.osd_timer = 10.0;
        }
        wake_event_loop();
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_rusttracker_app_MainActivity_nativeOnFileSelected<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    file_path: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Ok(path) = env.get_string(&file_path) {
            let path_str: String = path.into();
            eprintln!("[RustTracker] JNI: Selected file path: {}", path_str);
            let (tx, _) = get_file_channel();
            let _ = tx.send(FilePickerEvent::Selected(path_str));
            wake_event_loop();
        }
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn Java_com_rusttracker_app_MainActivity_nativeOnFileStatus<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    status_msg: JString<'local>,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Ok(msg) = env.get_string(&status_msg) {
            let msg_str: String = msg.into();
            eprintln!("[RustTracker] JNI: File status: {}", msg_str);
            if let Some(app_state) = GLOBAL_APP_STATE.get()
                && let Ok(mut state) = app_state.lock()
            {
                if msg_str.starts_with("Failed") || msg_str.contains("empty") {
                    state.file_transfer = None;
                } else if let Some(ref mut ft) = state.file_transfer {
                    ft.status_text = msg_str.clone();
                }
                state.osd_text = Some(msg_str);
                state.osd_timer = 8.0;
            }
            wake_event_loop();
        }
    }));
}

pub fn trigger_android_file_picker(app: &AndroidApp) {
    eprintln!("[RustTracker] Requesting Android SAF file picker...");
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    if let Ok(vm) = vm {
        if let Ok(mut env) = vm.attach_current_thread() {
            let activity_obj =
                unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr() as *mut _) };
            if let Err(e) = env.call_method(&activity_obj, "openFilePicker", "()V", &[]) {
                eprintln!(
                    "[RustTracker] Failed to call openFilePicker on activity: {:?}",
                    e
                );
            } else {
                eprintln!("[RustTracker] Successfully invoked openFilePicker via JNI!");
            }
        } else {
            eprintln!("[RustTracker] Failed to attach current thread to JavaVM");
        }
    }
}

pub fn query_android_display_refresh_rate(app: &AndroidApp) -> f32 {
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    if let Ok(vm) = vm
        && let Ok(mut env) = vm.attach_current_thread()
    {
        let activity_obj =
            unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr() as *mut _) };
        if let Ok(val) = env.call_method(&activity_obj, "getDisplayRefreshRate", "()F", &[])
            && let Ok(hz) = val.f()
            && (30.0..=240.0).contains(&hz)
        {
            return hz;
        }
    }
    60.0
}

pub fn ensure_android_record_audio_permission(app: &AndroidApp, mic_uri: &str) -> bool {
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    if let Ok(vm) = vm
        && let Ok(mut env) = vm.attach_current_thread()
    {
        let activity_obj =
            unsafe { jni::objects::JObject::from_raw(app.activity_as_ptr() as *mut _) };
        if let Ok(val) = env.call_method(&activity_obj, "hasRecordAudioPermission", "()Z", &[])
            && let Ok(granted) = val.z()
        {
            if granted {
                return true;
            }
            log_android(
                4,
                &format!(
                    "[RustTracker] RECORD_AUDIO permission not granted yet; requesting runtime permission for {}",
                    mic_uri
                ),
            );
            if let Ok(j_uri) = env.new_string(mic_uri) {
                let j_obj: jni::objects::JObject = j_uri.into();
                let _ = env.call_method(
                    &activity_obj,
                    "requestRecordAudioPermission",
                    "(Ljava/lang/String;)V",
                    &[jni::objects::JValue::Object(&j_obj)],
                );
            }
            return false;
        }
    }
    true
}

struct AndroidRustTrackerApp {
    android_app: AndroidApp,
    app_state: Arc<Mutex<AppState>>,
    ui_state: AppState,
    window: Option<Arc<Window>>,
    engine: Option<VulkanEngine>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    file_dialog: egui_file_dialog::FileDialog,
    touch_controller: TouchGestureController,
    active_stream: Option<crate::audio::PlaybackHandle>,
    last_frame_time: Instant,
    last_touch_scrub_seek: Instant,
    frame_dt_ring: [f32; 60],
    frame_dt_idx: usize,
    display_refresh_hz: f32,
    is_suspended: bool,
    frame_count: u64,
}

fn create_egui_context() -> egui::Context {
    let egui_ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "kenney_icons".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/kenney-icon-font.ttf")).into(),
    );
    fonts.font_data.insert(
        "orbitron".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Orbitron-Black.ttf")).into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("Orbitron".into()),
        vec!["orbitron".to_owned()],
    );
    fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .unwrap()
        .push("kenney_icons".to_owned());
    egui_ctx.set_fonts(fonts);
    egui_ctx
}

impl ApplicationHandler<AppCustomEvent> for AndroidRustTrackerApp {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppCustomEvent) {
        match event {
            AppCustomEvent::Destroy => {
                eprintln!(
                    "[RustTracker] Android Lifecycle: Received Destroy event, exiting event loop..."
                );
                event_loop.exit();
            }
            AppCustomEvent::Wake => {
                if !self.is_suspended
                    && let Some(ref win) = self.window
                {
                    win.request_redraw();
                }
            }
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        eprintln!("[RustTracker] Android Lifecycle: Exiting event loop, cleaning up resources...");
        if let Some(ref mut eng) = self.engine {
            eng.suspend_surface();
        }
        self.window = None;
        self.engine = None;
        self.egui_state = None;
        self.active_stream = None;
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        eprintln!("[RustTracker] Android Lifecycle: Resumed");
        self.is_suspended = false;
        self.touch_controller.reset();
        self.last_frame_time = Instant::now();
        self.display_refresh_hz = query_android_display_refresh_rate(&self.android_app);
        let vsync_dt = 1.0 / self.display_refresh_hz.max(30.0);
        self.frame_dt_ring = [vsync_dt; 60];
        self.frame_dt_idx = 0;
        self.frame_count = 0;
        eprintln!(
            "[RustTracker] Display VSync refresh rate: {:.2} Hz ({:.2} ms)",
            self.display_refresh_hz,
            vsync_dt * 1000.0
        );

        if self.window.is_none() {
            let win_attrs = Window::default_attributes().with_title("RustTracker");
            match event_loop.create_window(win_attrs) {
                Ok(win) => {
                    let win = Arc::new(win);
                    eprintln!(
                        "[RustTracker] Created Android Native Window: {:?}",
                        win.inner_size()
                    );

                    let egui_ctx = self.egui_ctx.clone();
                    let state = egui_winit::State::new(
                        egui_ctx,
                        egui::ViewportId::ROOT,
                        &win,
                        Some(win.scale_factor() as f32),
                        None,
                        None,
                    );

                    if let Some(ref mut eng) = self.engine {
                        eprintln!(
                            "[RustTracker] Re-attaching existing VulkanEngine to resumed window..."
                        );
                        eng.resume_surface(win.clone());
                    } else {
                        eprintln!("[RustTracker] Initializing VulkanEngine for the first time...");
                        let eng = pollster::block_on(VulkanEngine::new(win.clone()));
                        {
                            let mut app_state =
                                self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                            app_state.apply_gpu_capability_profile(
                                &crate::engine::gpu_adapter_profile_from_wgpu(&eng.adapter_info),
                                eng.config.width,
                                eng.config.height,
                            );
                            eprintln!(
                                "[RustTracker] GPU Adapter: '{}' ({:?}) @ {}x{} -> Tier: {:?}",
                                eng.adapter_info.name,
                                eng.adapter_info.device_type,
                                eng.config.width,
                                eng.config.height,
                                app_state.gpu_capability_tier
                            );
                        }
                        self.engine = Some(eng);
                    }

                    win.request_redraw();
                    self.window = Some(win);
                    self.egui_state = Some(state);
                }
                Err(err) => {
                    eprintln!(
                        "[RustTracker] Failed to create window on Android: {:?}",
                        err
                    );
                }
            }
        } else if let Some(ref win) = self.window {
            win.request_redraw();
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        eprintln!("[RustTracker] Android Lifecycle: Suspended");
        self.is_suspended = true;
        self.touch_controller.reset();
        self.app_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .cancel_touch_scrub();
        if let Some(ref mut eng) = self.engine {
            eng.suspend_surface();
        }
        self.window = None;
        self.egui_state = None;
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(win) = self.window.clone() else {
            return;
        };
        if window_id != win.id() {
            return;
        };

        if let Some(ref mut st) = self.egui_state {
            let _ = st.on_window_event(&win, &event);
        }

        match event {
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key:
                            Key::Named(NamedKey::BrowserBack) | Key::Named(NamedKey::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                if handle_back_navigation(&self.app_state) {
                    win.set_ime_allowed(false);
                    win.request_redraw();
                } else {
                    eprintln!("[RustTracker] Back/Escape key pressed, exiting event loop...");
                    event_loop.exit();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Character(ref c),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } if c.eq_ignore_ascii_case("s") => {
                let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                if !state.is_url_dialog_open {
                    state.show_stats = !state.show_stats;
                    state.osd_text = Some(if state.show_stats {
                        "Engine Stats: Visible".to_string()
                    } else {
                        "Engine Stats: Hidden".to_string()
                    });
                    state.osd_timer = 1.5;
                }
            }
            WindowEvent::Resized(physical_size) => {
                eprintln!("[RustTracker] Android Window Resized: {:?}", physical_size);
                if physical_size.width > 0
                    && physical_size.height > 0
                    && let Some(ref mut eng) = self.engine
                {
                    eng.resize(physical_size);
                }
            }
            WindowEvent::Touch(touch) => {
                let (modal_open, already_touch_scrubbing) = {
                    let st = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        st.is_url_dialog_open || st.show_vis_picker,
                        st.is_touch_scrubbing,
                    )
                };
                if modal_open || (self.egui_ctx.egui_is_using_pointer() && !already_touch_scrubbing)
                {
                    self.touch_controller.reset();
                    self.app_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .cancel_touch_scrub();
                } else {
                    let size = win.inner_size();
                    let scale_factor = (win.scale_factor() as f32).max(1.0);
                    self.touch_controller.set_scale_factor(scale_factor);
                    let is_portrait = size.width < size.height;
                    let (split_ratio, show_hud, state_has_video) = {
                        let st = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                        (st.panel_split_ratio, st.show_hud, st.has_video_stream)
                    };
                    let min_h_px = 220.0 * scale_factor;
                    let clamped_split_y = (size.height as f32 * split_ratio)
                        .clamp(min_h_px, (size.height as f32 - min_h_px).max(min_h_px));
                    let split_y = if show_hud { clamped_split_y } else { 0.0 };
                    let has_video = state_has_video
                        || self
                            .engine
                            .as_ref()
                            .map(|e| e.has_video_stream())
                            .unwrap_or(false);
                    let touch_ev = crate::engine::touch_event_from_winit(&touch);
                    if let Some(gesture) = self.touch_controller.handle_touch(
                        &touch_ev,
                        size.width as f32,
                        size.height as f32,
                        is_portrait,
                        split_y,
                    ) {
                        if !matches!(gesture, TouchGesture::Scrub { .. }) {
                            eprintln!("[RustTracker Touch] Detected gesture: {:?}", gesture);
                        }
                        let redraw_needed = matches!(
                            gesture,
                            TouchGesture::Scrub { .. }
                                | TouchGesture::ScrubEnd
                                | TouchGesture::ScrubCancel
                        );
                        if let Some(EngineAction::OpenFile) = Self::handle_gesture_static(
                            &self.app_state,
                            gesture,
                            has_video,
                            size.width as f32,
                            size.height as f32,
                            scale_factor,
                            &mut self.last_touch_scrub_seek,
                        ) {
                            self.touch_controller.reset();
                            trigger_android_file_picker(&self.android_app);
                        } else if redraw_needed {
                            win.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested if !self.is_suspended => {
                let now = Instant::now();
                let raw_dt = now.duration_since(self.last_frame_time).as_secs_f32();
                self.last_frame_time = now;
                let dt = raw_dt.clamp(0.001, 0.1);

                let size = win.inner_size();
                let scale_factor = (win.scale_factor() as f32).max(1.0);
                self.touch_controller.set_scale_factor(scale_factor);
                let has_video = self
                    .app_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .has_video_stream
                    || self
                        .engine
                        .as_ref()
                        .map(|e| e.has_video_stream())
                        .unwrap_or(false);

                // Check for single tap timeout
                if let Some(gesture) = self.touch_controller.update_pending_tap() {
                    let wants_pointer = self.egui_ctx.egui_wants_pointer_input()
                        || self.egui_ctx.is_pointer_over_egui();
                    if !wants_pointer
                        && let Some(EngineAction::OpenFile) = Self::handle_gesture_static(
                            &self.app_state,
                            gesture,
                            has_video,
                            size.width as f32,
                            size.height as f32,
                            scale_factor,
                            &mut self.last_touch_scrub_seek,
                        )
                    {
                        self.touch_controller.reset();
                        trigger_android_file_picker(&self.android_app);
                    }
                }

                // Check for SAF file picker events
                let (_, rx_lock) = get_file_channel();
                if let Ok(rx) = rx_lock.try_lock() {
                    let mut latest_selected_path = None;
                    while let Ok(evt) = rx.try_recv() {
                        match evt {
                            FilePickerEvent::LoadingStarted(display_name) => {
                                eprintln!(
                                    "[RustTracker] Stopping active stream while cloud/storage file loads: {}",
                                    display_name
                                );
                                self.active_stream = None;
                                latest_selected_path = None;
                                if let Some(engine) = self.engine.as_mut() {
                                    engine.clear_video_state();
                                }
                                let mut state =
                                    self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                state.is_paused = true;
                                state.current_seconds = 0.0;
                                state.duration_seconds = 0.0;
                                state.song_title = format!("Loading {}...", display_name);
                                state.raw_channel_vus.fill(0.0);
                                state.channel_vus.fill(0.0);
                                state.peak_vus.fill(0.0);
                                state.raw_spectrum_data.fill(0.0);
                                state.spectrum_data.fill(0.0);
                                state.fire_heat.fill(0.0);
                                state.sync_rt_control();
                            }
                            FilePickerEvent::Selected(path) => {
                                latest_selected_path = Some(path);
                            }
                        }
                    }
                    if let Some(path) = latest_selected_path {
                        eprintln!(
                            "[RustTracker] Starting playback of SAF selected file: {}",
                            path
                        );
                        self.load_and_play_file(&path);
                    }
                }

                // Check for audio device reconnect / track ended / playlist auto-advance / pending load requests
                let (pending_load, resume_pos_on_reload) = {
                    let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                    state.sync_rt_control();
                    let mut resume_pos_on_reload: Option<f64> = None;
                    if state.audio_device_lost {
                        state.audio_device_lost = false;
                        if state.playlist_index < state.playlist.len() {
                            let reload = state.playlist[state.playlist_index].clone();
                            if !reload.is_empty() {
                                state.load_request = Some(reload);
                                state.surround_upmix.user_overridden = false;
                                resume_pos_on_reload = Some(state.current_seconds);
                                state.osd_text = Some("Audio Output Reconnected".to_string());
                                state.osd_timer = 3.0;
                            }
                        }
                    }
                    if let Some(osd_msg) = state.audio_topology_reload_request.take()
                        && state.playlist_index < state.playlist.len()
                    {
                        let reload = state.playlist[state.playlist_index].clone();
                        if !reload.is_empty() && state.file_loaded {
                            state.load_request = Some(reload);
                            state.surround_upmix.user_overridden = false;
                            resume_pos_on_reload = Some(state.current_seconds);
                            state.osd_text = Some(osd_msg);
                            state.osd_timer = 3.0;
                        }
                    }
                    if let Some(new_dev) = state.audio_device_change_request.take() {
                        let is_mic = state.is_mic_input;
                        let reload = if is_mic {
                            crate::state::mic_uri_for_device(&new_dev)
                        } else if state.playlist_index < state.playlist.len() {
                            state.playlist[state.playlist_index].clone()
                        } else {
                            String::new()
                        };
                        if !reload.is_empty() {
                            if is_mic && !state.playlist.is_empty() {
                                std::sync::Arc::make_mut(&mut state.playlist)[0] = reload.clone();
                            }
                            state.load_request = Some(reload);
                            state.surround_upmix.user_overridden = false;
                            if !is_mic {
                                resume_pos_on_reload = Some(state.current_seconds);
                            }
                            state.osd_text = Some(if is_mic {
                                format!("🔊 Audio Input: {}", new_dev)
                            } else {
                                format!("Audio Output: {}", new_dev)
                            });
                            state.osd_timer = 3.0;
                        }
                    }
                    if state.track_ended && state.load_request.is_none() {
                        if state.playlist_index + 1 < state.playlist.len() {
                            state.track_ended = false;
                            let _ = state.rt_control.take_track_ended();
                            state.is_paused = false;
                            state.playlist_index += 1;
                            state.load_request = Some(state.playlist[state.playlist_index].clone());
                        } else {
                            state.is_paused = true;
                        }
                    }
                    if resume_pos_on_reload.is_none() && state.load_request.is_some() {
                        state.surround_upmix.user_overridden = false;
                    }
                    state.sync_rt_control();
                    (state.load_request.take(), resume_pos_on_reload)
                };
                if let Some(load_path) = pending_load {
                    self.load_and_play_file(&load_path);
                    if let Some(pos) = resume_pos_on_reload
                        && pos > 0.1
                    {
                        let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                        state.current_seconds = pos;
                        state.seek_request = Some(pos);
                        state.seek_epoch += 1;
                        state.sync_rt_control();
                    }
                }

                let (Some(ref mut eng), Some(ref mut st)) =
                    (self.engine.as_mut(), self.egui_state.as_mut())
                else {
                    return;
                };

                self.frame_count += 1;
                if self.frame_count > 2 && raw_dt > 0.0 && raw_dt < 0.25 {
                    self.frame_dt_ring[self.frame_dt_idx] = raw_dt;
                    self.frame_dt_idx = (self.frame_dt_idx + 1) % self.frame_dt_ring.len();
                }
                let min_vsync_dt = 1.0 / self.display_refresh_hz.max(30.0);
                let avg_dt = (self.frame_dt_ring.iter().sum::<f32>()
                    / (self.frame_dt_ring.len() as f32))
                    .max(min_vsync_dt);
                let fps = 1.0 / avg_dt;

                // Per-frame state update, decay & smoothing (mirrors desktop pipeline)
                let phase_timer = Instant::now();
                let (phase_lock_update_us, phase_snapshot_us) = {
                    let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                    state.current_fps = fps;
                    state.update_visualizer_perf_guard(dt, self.display_refresh_hz);
                    let time_scale = (dt * 60.0).clamp(0.2, 5.0);

                    if state.file_loaded {
                        if state.is_paused || state.track_ended {
                            state.raw_channel_vus.fill(0.0);
                            state.raw_spectrum_data.fill(0.0);
                            if state.gpu_spectrum_data.iter().any(|&v| v != 0.0) {
                                state.gpu_spectrum_data.fill(0.0);
                                state.waveform_history_push_count =
                                    state.waveform_history_push_count.wrapping_add(1);
                            }
                        }
                        // VU decay
                        if state.channel_vus.len() != state.raw_channel_vus.len() {
                            state.channel_vus = vec![0.0; state.raw_channel_vus.len()];
                        }
                        for i in 0..state.raw_channel_vus.len() {
                            if state.raw_channel_vus[i] > state.channel_vus[i] {
                                state.channel_vus[i] = state.raw_channel_vus[i];
                            } else {
                                state.channel_vus[i] = (state.channel_vus[i]
                                    - (0.015 * time_scale))
                                    .max(state.raw_channel_vus[i]);
                            }
                        }

                        if state.peak_vus.len() != state.channel_vus.len() {
                            state.peak_vus = vec![0.0; state.channel_vus.len()];
                        }
                        for i in 0..state.channel_vus.len() {
                            state.peak_vus[i] = (state.peak_vus[i] - (0.005 * time_scale)).max(0.0);
                            if state.channel_vus[i] > state.peak_vus[i] {
                                state.peak_vus[i] = state.channel_vus[i];
                            }
                        }

                        // Spectrum & Fire Heat decay
                        if state.spectrum_data.len() != state.raw_spectrum_data.len() {
                            state.spectrum_data = vec![0.0; state.raw_spectrum_data.len()];
                        }
                        for i in 0..state.raw_spectrum_data.len() {
                            if state.raw_spectrum_data[i] > state.spectrum_data[i] {
                                state.spectrum_data[i] = state.raw_spectrum_data[i];
                            } else {
                                state.spectrum_data[i] = (state.spectrum_data[i]
                                    - (1.5 * time_scale))
                                    .max(state.raw_spectrum_data[i]);
                            }

                            if state.raw_spectrum_data[i] > state.fire_heat[i] {
                                state.fire_heat[i] = state.raw_spectrum_data[i];
                            } else {
                                state.fire_heat[i] =
                                    (state.fire_heat[i] - (1.5 * time_scale)).max(0.0);
                            }
                        }

                        // Spectrum History (reuse front allocation instead of cloning a new Vec every frame)
                        let mut recycled = if state.spectrum_history.len() > 120 {
                            state.spectrum_history.pop_front().unwrap_or_default()
                        } else {
                            Vec::with_capacity(state.spectrum_data.len())
                        };
                        recycled.clear();
                        recycled.extend_from_slice(&state.spectrum_data);
                        state.spectrum_history.push_back(recycled);
                    }

                    // OSD timer
                    state.tick_osd_timer(dt);
                    state.sync_rt_control();

                    // Upload GPU uniforms
                    eng.update(&state, dt);
                    let lock_update_us = phase_timer.elapsed().as_micros() as f32;

                    let snap_timer = Instant::now();
                    state.render_snapshot_into(&mut self.ui_state);
                    let snap_us = snap_timer.elapsed().as_micros() as f32;
                    (lock_update_us, snap_us)
                };

                match eng.render(
                    &win,
                    &self.egui_ctx,
                    st,
                    &self.ui_state,
                    &mut self.file_dialog,
                    Vec::new(),
                ) {
                    Ok((
                        actions,
                        ui_time,
                        render_time,
                        fire_time,
                        fft_time,
                        vis_shader_time,
                        phase_surface_us,
                        phase_egui_us,
                        phase_encode_us,
                        phase_submit_us,
                    )) => {
                        let post_timer = Instant::now();
                        {
                            let mut state =
                                self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                            state.vis_picker_scroll_to_cursor = false;
                            state.stats.ui_us = state.stats.ui_us * 0.9 + ui_time * 0.1;
                            state.stats.render_us = state.stats.render_us * 0.9 + render_time * 0.1;
                            if let Some(sh) = fire_time {
                                state.stats.fire_us = state.stats.fire_us * 0.9 + sh * 0.1;
                            }
                            if let Some(vis) = vis_shader_time {
                                state.stats.shader_us = state.stats.shader_us * 0.9 + vis * 0.1;
                            }
                            if let Some(ft) = fft_time {
                                state.stats.gpu_compute_us =
                                    state.stats.gpu_compute_us * 0.9 + ft * 0.1;
                            }
                            let post_us = post_timer.elapsed().as_micros() as f32;
                            state.stats.phase_lock_update_us =
                                state.stats.phase_lock_update_us * 0.9 + phase_lock_update_us * 0.1;
                            state.stats.phase_snapshot_us =
                                state.stats.phase_snapshot_us * 0.9 + phase_snapshot_us * 0.1;
                            state.stats.phase_surface_us =
                                state.stats.phase_surface_us * 0.9 + phase_surface_us * 0.1;
                            state.stats.phase_egui_layout_us =
                                state.stats.phase_egui_layout_us * 0.9 + phase_egui_us * 0.1;
                            state.stats.phase_encode_us =
                                state.stats.phase_encode_us * 0.9 + phase_encode_us * 0.1;
                            state.stats.phase_submit_us =
                                state.stats.phase_submit_us * 0.9 + phase_submit_us * 0.1;
                            state.stats.phase_post_us =
                                state.stats.phase_post_us * 0.9 + post_us * 0.1;
                        }

                        for action in actions {
                            match action {
                                EngineAction::OpenFile => {
                                    self.touch_controller.reset();
                                    trigger_android_file_picker(&self.android_app);
                                }
                                EngineAction::LoadFiles(files, append) => {
                                    if !files.is_empty() {
                                        let is_mic = self
                                            .app_state
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .is_mic_input;
                                        if append && !is_mic {
                                            let mut state = self
                                                .app_state
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            std::sync::Arc::make_mut(&mut state.playlist)
                                                .extend(files);
                                        } else {
                                            self.load_and_play_file(&files[0]);
                                            let mut state = self
                                                .app_state
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            state.playlist = std::sync::Arc::new(files);
                                            state.playlist_index = 0;
                                        }
                                    }
                                }
                                EngineAction::SetAppendToPlaylist(val) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .append_to_playlist = val;
                                }
                                EngineAction::SetPassthrough(val) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .passthrough_enabled = val;
                                }
                                EngineAction::SetSplitRatio(val) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .panel_split_ratio = val;
                                }
                                EngineAction::ScrubPreview(pct, delta) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    let target = (state.duration_seconds * pct as f64)
                                        .clamp(0.0, state.duration_seconds);
                                    state.scrub_target_seconds = Some(target);
                                    if delta == 0.0
                                        && state.duration_seconds > 0.0
                                        && self.last_touch_scrub_seek.elapsed()
                                            >= std::time::Duration::from_millis(80)
                                        && (target - state.current_seconds).abs() > 0.25
                                    {
                                        state.seek_request = Some(target);
                                        state.current_seconds = target;
                                        state.track_ended = false;
                                        self.last_touch_scrub_seek = Instant::now();
                                    }
                                    if delta != 0.0 {
                                        if state.osd_timer > 0.0
                                            && state
                                                .osd_text
                                                .as_ref()
                                                .is_some_and(|s| s.starts_with("Scrubbing"))
                                        {
                                            state.cumulative_scrub += delta;
                                        } else {
                                            state.cumulative_scrub = delta;
                                        }
                                        state.osd_timer = 0.5;
                                        let sign = if state.cumulative_scrub > 0.0 {
                                            "+"
                                        } else {
                                            "-"
                                        };
                                        state.osd_text = Some(format!(
                                            "Scrubbing {}{:.1}s",
                                            sign,
                                            state.cumulative_scrub.abs()
                                        ));
                                    }
                                }
                                EngineAction::ScrubEnd => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.finish_touch_scrub();
                                }
                                EngineAction::Seek(pct) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    let target = (pct as f64 * state.duration_seconds)
                                        .clamp(0.0, state.duration_seconds);
                                    state.seek_request = Some(target);
                                    state.current_seconds = target;
                                    state.scrub_target_seconds = None;
                                    state.is_touch_scrubbing = false;
                                    state.track_ended = false;
                                }
                                EngineAction::SetForceStereo(force) => {
                                    self.app_state
                                        .lock()
                                        .unwrap()
                                        .set_force_stereo_downmix(force);
                                }
                                EngineAction::ToggleAudioTrackInMix(track_idx) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    if state.audio_tracks.len() > 1
                                        && track_idx < state.audio_tracks.len()
                                    {
                                        if state.active_audio_tracks.is_empty() {
                                            state.active_audio_tracks =
                                                vec![state.selected_audio_track];
                                        }
                                        if let Some(pos) = state
                                            .active_audio_tracks
                                            .iter()
                                            .position(|&t| t == track_idx)
                                        {
                                            if state.active_audio_tracks.len() > 1 {
                                                state.active_audio_tracks.remove(pos);
                                            }
                                        } else {
                                            state.active_audio_tracks.push(track_idx);
                                            state.active_audio_tracks.sort();
                                        }
                                        state.multi_track_mix_mode =
                                            state.active_audio_tracks.len() > 1;
                                        if state.audio_track_volumes.len()
                                            != state.audio_tracks.len()
                                        {
                                            state.audio_track_volumes =
                                                vec![1.0; state.audio_tracks.len()];
                                        }
                                        let mix: Vec<(usize, f32)> = state
                                            .active_audio_tracks
                                            .iter()
                                            .map(|&idx| {
                                                (
                                                    idx,
                                                    state
                                                        .audio_track_volumes
                                                        .get(idx)
                                                        .copied()
                                                        .unwrap_or(1.0),
                                                )
                                            })
                                            .collect();
                                        state.audio_mix_request = Some(mix.clone());
                                        crate::android::log_android(
                                            3,
                                            &format!(
                                                "[RustTracker] ToggleAudioTrackInMix: track_idx={}, active={:?}",
                                                track_idx, state.active_audio_tracks
                                            ),
                                        );
                                    }
                                }
                                EngineAction::SetAudioTrackVolume(track_idx, volume) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    if track_idx < state.audio_tracks.len() {
                                        if state.audio_track_volumes.len()
                                            != state.audio_tracks.len()
                                        {
                                            state.audio_track_volumes =
                                                vec![1.0; state.audio_tracks.len()];
                                        }
                                        state.audio_track_volumes[track_idx] =
                                            volume.clamp(0.0, 1.0);
                                        let mix: Vec<(usize, f32)> = state
                                            .active_audio_tracks
                                            .iter()
                                            .map(|&idx| {
                                                (
                                                    idx,
                                                    state
                                                        .audio_track_volumes
                                                        .get(idx)
                                                        .copied()
                                                        .unwrap_or(1.0),
                                                )
                                            })
                                            .collect();
                                        state.audio_mix_request = Some(mix);
                                    }
                                }
                                EngineAction::SetAudioMixTracks(tracks) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.multi_track_mix_mode = tracks.len() > 1;
                                    state.active_audio_tracks =
                                        tracks.iter().map(|(idx, _)| *idx).collect();
                                    if state.audio_track_volumes.len() != state.audio_tracks.len() {
                                        state.audio_track_volumes =
                                            vec![1.0; state.audio_tracks.len()];
                                    }
                                    for &(idx, vol) in &tracks {
                                        if idx < state.audio_track_volumes.len() {
                                            state.audio_track_volumes[idx] = vol;
                                        }
                                    }
                                    if let Some(&(first_idx, _)) = tracks.first() {
                                        state.selected_audio_track = first_idx;
                                        if tracks.len() == 1 {
                                            state.audio_track_request = Some(first_idx);
                                        }
                                    }
                                    let mix_desc = if tracks.len() > 1 {
                                        let track_nums: Vec<String> = tracks
                                            .iter()
                                            .map(|(idx, _)| (idx + 1).to_string())
                                            .collect();
                                        format!("🎛 Mix: Tracks {}", track_nums.join("+"))
                                    } else if let Some(&(idx, _)) = tracks.first() {
                                        let track_title = state
                                            .audio_tracks
                                            .get(idx)
                                            .map(|t| t.title.clone())
                                            .unwrap_or_else(|| format!("Track {}", idx + 1));
                                        format!("🎛 Audio: {}", track_title)
                                    } else {
                                        "🎛 Audio Mix".to_string()
                                    };
                                    state.osd_text = Some(mix_desc);
                                    state.osd_timer = 2.0;
                                    crate::android::log_android(
                                        3,
                                        &format!(
                                            "[RustTracker] SetAudioMixTracks: tracks={:?}",
                                            tracks
                                        ),
                                    );
                                    state.audio_mix_request = Some(tracks);
                                }
                                EngineAction::VisPickerSelect(idx) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    if idx < VISUALIZERS.len() {
                                        state.vis_user_overridden[idx] = true;
                                        state.current_visualizer_idx = idx;
                                        state.visualizer_mode = VISUALIZERS[idx].id;
                                        state.osd_text = Some(VISUALIZERS[idx].name.to_string());
                                        state.osd_timer = 2.0;
                                        state.show_vis_picker = false;
                                    }
                                }
                                EngineAction::ToggleVisPicker => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.show_vis_picker = !state.show_vis_picker;
                                    if state.show_vis_picker {
                                        state.vis_picker_cursor = state.current_visualizer_idx;
                                        state.vis_picker_scroll_to_cursor = true;
                                    }
                                }
                                EngineAction::VisPickerToggleEnabled(idx) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    if idx != 0 && idx < state.vis_enabled.len() {
                                        state.vis_enabled[idx] = !state.vis_enabled[idx];
                                        state.vis_user_overridden[idx] = true;
                                    }
                                }
                                EngineAction::VisPickerSetCursor(idx) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .vis_picker_cursor = idx;
                                }
                                EngineAction::VisPickerEnableAll => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.vis_enabled.fill(true);
                                    state.vis_user_overridden.fill(true);
                                }
                                EngineAction::VisPickerEnableNone => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    for (i, enabled) in state.vis_enabled.iter_mut().enumerate() {
                                        *enabled = i == 0;
                                    }
                                }
                                EngineAction::OpenUrlDialog => {
                                    self.touch_controller.reset();
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.set_audio_devices(
                                        Vec::new(),
                                        crate::audio::get_available_audio_devices(true),
                                    );
                                    state.is_url_dialog_open = true;
                                    state.focus_url_input = true;
                                    win.set_ime_allowed(true);
                                }
                                EngineAction::ClearFocusUrlInput => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .focus_url_input = false;
                                }
                                EngineAction::CloseUrlDialog => {
                                    self.touch_controller.reset();
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .is_url_dialog_open = false;
                                    win.set_ime_allowed(false);
                                }
                                EngineAction::SetUrlInput(url) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .url_input_text = url;
                                }
                                EngineAction::EditUrl(url) => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.url_input_text = url;
                                    state.focus_url_input = true;
                                    win.set_ime_allowed(true);
                                }
                                EngineAction::LoadInputDevice(device_name) => {
                                    self.touch_controller.reset();
                                    let mic_uri = crate::state::mic_uri_for_device(&device_name);
                                    win.set_ime_allowed(false);
                                    {
                                        let mut state = self
                                            .app_state
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner());
                                        state.is_url_dialog_open = false;
                                        state.set_mic_input_mode(true, Some(device_name.clone()));
                                        state.osd_text =
                                            Some(format!("🔊 Audio Input: {}", device_name));
                                        state.osd_timer = 3.0;
                                    }
                                    self.load_and_play_file(&mic_uri);
                                }
                                EngineAction::LoadUrl(url) => {
                                    self.touch_controller.reset();
                                    let mut final_url = url;
                                    win.set_ime_allowed(false);
                                    if crate::state::is_mic_uri(&final_url) {
                                        let dev_name =
                                            crate::state::device_from_mic_uri(&final_url)
                                                .unwrap_or(
                                                    crate::audio::SYSTEM_DEFAULT_AUDIO_DEVICE,
                                                )
                                                .to_string();
                                        let mic_uri = crate::state::mic_uri_for_device(&dev_name);
                                        {
                                            let mut state = self
                                                .app_state
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            state.is_url_dialog_open = false;
                                            state.url_input_text.clear();
                                            state.set_mic_input_mode(true, Some(dev_name.clone()));
                                            state.osd_text =
                                                Some(format!("🔊 Audio Input: {}", dev_name));
                                            state.osd_timer = 3.0;
                                        }
                                        self.load_and_play_file(&mic_uri);
                                    } else {
                                        if !final_url.starts_with("http://")
                                            && !final_url.starts_with("https://")
                                        {
                                            final_url = format!("https://{}", final_url);
                                        }
                                        {
                                            let mut state = self
                                                .app_state
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            state.set_mic_input_mode(false, None);
                                            state.is_url_dialog_open = false;
                                            state.url_input_text.clear();
                                            state.playlist =
                                                std::sync::Arc::new(vec![final_url.clone()]);
                                            state.playlist_index = 0;
                                            state.load_request = Some(final_url.clone());
                                            state.file_loaded = true;
                                            if let Some(idx) = state
                                                .url_history
                                                .iter()
                                                .position(|(u, _)| u == &final_url)
                                            {
                                                let item = state.url_history.remove(idx);
                                                state.url_history.push(item);
                                            } else {
                                                state.url_history.push((
                                                    final_url,
                                                    "Network Stream".to_string(),
                                                ));
                                            }
                                            let mut out = String::new();
                                            for (u, t) in &state.url_history {
                                                out.push_str(&format!("{}|{}\n", u, t));
                                            }
                                            let _ = std::fs::write(
                                                crate::state::get_history_file_path(),
                                                out,
                                            );
                                        }
                                    }
                                }
                                EngineAction::SetAudioDevice(dev) => {
                                    let is_mic = {
                                        let mut state = self
                                            .app_state
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner());
                                        state.selected_audio_device = Some(dev.clone());
                                        if !state.is_mic_input {
                                            state.audio_device_change_request = Some(dev.clone());
                                        } else {
                                            state.osd_text =
                                                Some(format!("🔊 Audio Input: {}", dev));
                                            state.osd_timer = 3.0;
                                        }
                                        state.is_mic_input
                                    };
                                    if is_mic {
                                        let mic_uri = crate::state::mic_uri_for_device(&dev);
                                        self.load_and_play_file(&mic_uri);
                                    }
                                }
                                EngineAction::ToggleSurroundUpmix(val) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .set_surround_upmix(val);
                                }
                                EngineAction::ToggleMpeghBitstream(val) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .set_mpegh_bitstream(val);
                                }
                                EngineAction::SetSurroundUpmix(cfg) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .surround_upmix = cfg;
                                }
                                EngineAction::SetShowSurroundEq(val) => {
                                    self.app_state
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .set_show_surround_eq(val);
                                }
                                EngineAction::ToggleRoomVolumeSmoke => {
                                    let mut state =
                                        self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                                    state.room_volume_smoke = !state.room_volume_smoke;
                                    state.osd_text = Some(if state.room_volume_smoke {
                                        "💨 Smoke Volume: ON".to_string()
                                    } else {
                                        "💨 Smoke Volume: OFF".to_string()
                                    });
                                    state.osd_timer = 2.0;
                                }
                                EngineAction::None | EngineAction::Quit => {}
                            }
                        }
                        self.app_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .sync_rt_control();
                    }
                    Err(wgpu::SurfaceStatus::Lost | wgpu::SurfaceStatus::Outdated) => {
                        eprintln!("[RustTracker] Surface lost or outdated, resizing...");
                        let size = win.inner_size();
                        if size.width > 0 && size.height > 0 {
                            eng.resize(size);
                        }
                    }
                    Err(err) => {
                        eprintln!("[RustTracker] Android Render error: {:?}", err);
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.is_suspended {
            if let Some(ref win) = self.window {
                win.request_redraw();
            }
            let transfer_active = self
                .app_state
                .lock()
                .map(|s| s.file_transfer.is_some())
                .unwrap_or(false);
            if transfer_active {
                event_loop.set_control_flow(ControlFlow::Poll);
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

impl AndroidRustTrackerApp {
    fn handle_gesture_static(
        app_state: &Arc<Mutex<AppState>>,
        gesture: TouchGesture,
        has_video: bool,
        window_width: f32,
        window_height: f32,
        scale_factor: f32,
        last_touch_scrub_seek: &mut Instant,
    ) -> Option<EngineAction> {
        let mut state = app_state.lock().unwrap_or_else(|e| e.into_inner());
        let sf = scale_factor.max(1.0);
        let res = match gesture {
            // Top pane swipe in portrait: cycle HUD tabs (Channels -> Heatmap/Lyrics -> Info -> Video)
            TouchGesture::TopPaneSwipeLeft => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                }
                state.mobile_hud_tab = state.mobile_hud_tab.next(has_video);
                state.osd_text = Some(match state.mobile_hud_tab {
                    crate::state::MobileHudTab::Channels => "Channels".to_string(),
                    crate::state::MobileHudTab::Heatmap => {
                        if state.lyrics.is_some() {
                            "Lyrics".to_string()
                        } else {
                            "Heatmap".to_string()
                        }
                    }
                    crate::state::MobileHudTab::Info => "Track Info".to_string(),
                    crate::state::MobileHudTab::Video => "Video Stream".to_string(),
                });
                state.osd_timer = 1.5;
                None
            }
            TouchGesture::TopPaneSwipeRight => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                }
                state.mobile_hud_tab = state.mobile_hud_tab.prev(has_video);
                state.osd_text = Some(match state.mobile_hud_tab {
                    crate::state::MobileHudTab::Channels => "Channels".to_string(),
                    crate::state::MobileHudTab::Heatmap => {
                        if state.lyrics.is_some() {
                            "Lyrics".to_string()
                        } else {
                            "Heatmap".to_string()
                        }
                    }
                    crate::state::MobileHudTab::Info => "Track Info".to_string(),
                    crate::state::MobileHudTab::Video => "Video Stream".to_string(),
                });
                state.osd_timer = 1.5;
                None
            }
            // Top pane swipe up in portrait: If on video pane or video exists, toggle fullscreen video!
            TouchGesture::TopPaneSwipeUp => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                } else if has_video {
                    state.video_mode = 3;
                    state.mobile_hud_tab = crate::state::MobileHudTab::Video;
                }
                None
            }
            // Top pane swipe down in portrait: If in fullscreen video, return to split view
            TouchGesture::TopPaneSwipeDown => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                }
                None
            }
            // Bottom pane swipe in portrait OR Horizontal swipe in landscape: cycle visualizers
            TouchGesture::BottomPaneSwipeLeft | TouchGesture::LandscapeSwipeLeft => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                }
                let len = VISUALIZERS.len();
                let mut idx = state.current_visualizer_idx;
                for _ in 0..len {
                    idx = (idx + 1) % len;
                    if state.vis_enabled.get(idx).copied().unwrap_or(true) {
                        break;
                    }
                }
                state.current_visualizer_idx = idx;
                state.visualizer_mode = VISUALIZERS[idx].id;
                state.osd_text = Some(VISUALIZERS[idx].name.to_string());
                state.osd_timer = 2.0;
                None
            }
            TouchGesture::BottomPaneSwipeRight | TouchGesture::LandscapeSwipeRight => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                }
                let len = VISUALIZERS.len();
                let mut idx = state.current_visualizer_idx;
                for _ in 0..len {
                    idx = if idx == 0 { len - 1 } else { idx - 1 };
                    if state.vis_enabled.get(idx).copied().unwrap_or(true) {
                        break;
                    }
                }
                state.current_visualizer_idx = idx;
                state.visualizer_mode = VISUALIZERS[idx].id;
                state.osd_text = Some(VISUALIZERS[idx].name.to_string());
                state.osd_timer = 2.0;
                None
            }
            TouchGesture::BottomPaneSwipeUp => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                } else {
                    state.cycle_visualizer_variant(true);
                }
                None
            }
            TouchGesture::BottomPaneSwipeDown => {
                if state.video_mode == 3 {
                    state.video_mode = 0;
                } else {
                    state.cycle_visualizer_variant(false);
                }
                None
            }
            // Vertical swipe in landscape: cycle active visualizer variant when supported,
            // otherwise toggle Fullscreen Video / HUD visibility.
            TouchGesture::LandscapeSwipeUp => {
                if !state.cycle_visualizer_variant(true) {
                    if has_video && state.video_mode != 3 {
                        state.video_mode = 3;
                        state.osd_text = Some("Fullscreen Video".to_string());
                    } else {
                        state.show_hud = !state.show_hud;
                        state.osd_text = Some(if state.show_hud {
                            "HUD: Visible".to_string()
                        } else {
                            "HUD: Hidden".to_string()
                        });
                    }
                    state.osd_timer = 1.5;
                }
                None
            }
            TouchGesture::LandscapeSwipeDown => {
                if !state.cycle_visualizer_variant(false) {
                    if state.video_mode == 3 {
                        state.video_mode = 0;
                        state.show_hud = true;
                        state.osd_text = Some("HUD: Visible".to_string());
                    } else {
                        state.show_hud = !state.show_hud;
                        state.osd_text = Some(if state.show_hud {
                            "HUD: Visible".to_string()
                        } else {
                            "HUD: Hidden".to_string()
                        });
                    }
                    state.osd_timer = 1.5;
                }
                None
            }
            TouchGesture::SingleTap { x: _, y } => {
                // If no file loaded, keep splash screen and HUD active
                if !state.file_loaded {
                    return None;
                }

                // Restrict pause/play single tap functionality to the bottom panel only
                let min_h_pixels = 220.0f32 * sf;
                let top_panel_height = (window_height * state.panel_split_ratio).clamp(
                    min_h_pixels,
                    (window_height - min_h_pixels).max(min_h_pixels),
                );
                let in_bottom_panel = !state.show_hud || y >= (top_panel_height + 24.0 * sf);

                if in_bottom_panel {
                    state.is_paused = !state.is_paused;
                    if !state.is_paused {
                        state.track_ended = false;
                        if state.duration_seconds > 0.0
                            && state.current_seconds >= state.duration_seconds - 0.15
                        {
                            state.seek_request = Some(0.0);
                            state.current_seconds = 0.0;
                        }
                    }
                    state.osd_text = Some(if state.is_paused {
                        "Paused".to_string()
                    } else {
                        "Playing".to_string()
                    });
                    state.osd_timer = 1.5;
                }
                None
            }
            TouchGesture::TwoFingerTap => {
                if state.audio_tracks.len() > 1 {
                    let next_track = (state.selected_audio_track + 1) % state.audio_tracks.len();
                    state.selected_audio_track = next_track;
                    state.active_audio_tracks = vec![next_track];
                    state.audio_track_request = Some(next_track);
                    state.audio_mix_request = Some(vec![(next_track, 1.0)]);
                    let track_title = state
                        .audio_tracks
                        .get(next_track)
                        .map(|t| t.title.clone())
                        .unwrap_or_default();
                    let title_display = if track_title.to_lowercase().starts_with("track") {
                        track_title
                    } else {
                        format!("Track {}: {}", next_track + 1, track_title)
                    };
                    state.osd_text = Some(title_display.clone());
                    state.osd_timer = 2.0;
                    crate::android::log_android(
                        3,
                        &format!(
                            "[RustTracker] TwoFingerTap: Switched to track {} ({})",
                            next_track, title_display
                        ),
                    );
                } else {
                    state.osd_text = Some("1 Audio Track Present".to_string());
                    state.osd_timer = 1.5;
                }
                None
            }
            TouchGesture::ThreeFingerTap => {
                state.show_stats = !state.show_stats;
                state.osd_text = Some(if state.show_stats {
                    "Engine Stats: Visible".to_string()
                } else {
                    "Engine Stats: Hidden".to_string()
                });
                state.osd_timer = 1.5;
                None
            }
            TouchGesture::DoubleTap { x: _, y } => {
                // Double tap toggles HUD visibility when in the bottom panel (or anywhere if HUD is hidden)
                let min_h_pixels = 220.0f32 * sf;
                let top_panel_height = (window_height * state.panel_split_ratio).clamp(
                    min_h_pixels,
                    (window_height - min_h_pixels).max(min_h_pixels),
                );
                let in_bottom_panel = !state.show_hud || y >= top_panel_height;

                if in_bottom_panel {
                    state.show_hud = !state.show_hud;
                    state.osd_text = Some(if state.show_hud {
                        "HUD: Visible".to_string()
                    } else {
                        "HUD: Hidden".to_string()
                    });
                    state.osd_timer = 1.5;
                }
                None
            }
            TouchGesture::Scrub { pct } => {
                let allow_live_seek =
                    last_touch_scrub_seek.elapsed() >= std::time::Duration::from_millis(80);
                if state.apply_touch_scrub(pct, allow_live_seek) {
                    *last_touch_scrub_seek = Instant::now();
                }
                None
            }
            TouchGesture::ScrubEnd => {
                state.finish_touch_scrub();
                None
            }
            TouchGesture::ScrubCancel => {
                state.cancel_touch_scrub();
                None
            }
        };
        state.sync_rt_control();
        res
    }

    fn load_and_play_file(&mut self, path: &str) {
        log_android(3, &format!("Loading and playing file: {}", path));
        let is_mic = crate::state::is_mic_uri(path);
        if is_mic && !ensure_android_record_audio_permission(&self.android_app, path) {
            let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
            let preferred_dev = crate::state::device_from_mic_uri(path).map(|s| s.to_string());
            state.set_mic_input_mode(true, preferred_dev);
            state.file_transfer = None;
            state.osd_text = Some("Requesting Microphone Permission...".to_string());
            state.osd_timer = 5.0;
            return;
        }

        self.active_stream = None;
        {
            let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
            state.has_video_stream = false;
            state.video_frame_rx = None;
            state.free_video_frame_tx = None;
            state.video_info = None;
            state.stats.video_buffer_fill_pct = 0.0;
            state.stats.video_decode_us = 0.0;
            state.audio_tracks.clear();
            state.selected_audio_track = 0;
            state.lyrics = None;
            state.spectrum_history.clear();
            for _ in 0..120 {
                state.spectrum_history.push_back(vec![0.0; 1024]);
            }
            state.raw_channel_vus.fill(0.0);
            state.channel_vus.fill(0.0);
            state.peak_vus.fill(0.0);
            state.raw_spectrum_data.fill(0.0);
            state.spectrum_data.fill(0.0);
            state.fire_heat.fill(0.0);
            let _ = state.rt_control.take_track_ended();
            state.sync_rt_control();
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.clear_video_state();
        }

        {
            let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
            let preferred_dev = crate::state::device_from_mic_uri(path).map(|s| s.to_string());
            state.set_mic_input_mode(is_mic, preferred_dev);
        }

        match crate::audio::start_audio_thread(path, is_mic, Arc::clone(&self.app_state)) {
            Ok(stream) => {
                log_android(
                    3,
                    &format!("Successfully started audio thread for {}", path),
                );
                eprintln!(
                    "[RustTracker] Successfully started audio thread for {}",
                    path
                );
                let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                state.file_transfer = None;
                state.file_loaded = true;
                state.is_paused = false;
                state.track_ended = false;
                let _ = state.rt_control.take_track_ended();
                state.sync_rt_control();
                let clean_name = if is_mic {
                    "Microphone Input".to_string()
                } else {
                    let raw_name = if path.starts_with("http://") || path.starts_with("https://") {
                        path.to_string()
                    } else {
                        std::path::Path::new(path)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string()
                    };
                    if let Some(rest) = raw_name.strip_prefix("track_")
                        && let Some(idx) = rest.find('_')
                        && idx > 0
                        && rest[..idx].chars().all(|c| c.is_ascii_digit())
                    {
                        rest[idx + 1..].to_string()
                    } else {
                        raw_name
                    }
                };
                state.song_title = clean_name;
                let already_at_active_slot = state
                    .playlist
                    .get(state.playlist_index)
                    .is_some_and(|p| p == path);
                if !already_at_active_slot {
                    state.playlist = std::sync::Arc::new(vec![path.to_string()]);
                    state.playlist_index = 0;
                }
                state.lyrics = if is_mic {
                    None
                } else {
                    crate::lyrics::load_lyrics_for_file(path).map(std::sync::Arc::new)
                };
                state.spectrum_history.clear();
                for _ in 0..120 {
                    state.spectrum_history.push_back(vec![0.0; 1024]);
                }
                state.raw_channel_vus.fill(0.0);
                state.channel_vus.fill(0.0);
                state.peak_vus.fill(0.0);
                state.raw_spectrum_data.fill(0.0);
                state.spectrum_data.fill(0.0);
                state.fire_heat.fill(0.0);
                if let Some(l) = &state.lyrics {
                    log_android(
                        3,
                        &format!("Loaded {} lines from {:?}", l.lines.len(), l.file_name),
                    );
                    eprintln!(
                        "[RustTracker Lyrics] Loaded {} lines from {:?}",
                        l.lines.len(),
                        l.file_name
                    );
                }
                self.active_stream = Some(stream);
            }
            Err(e) => {
                log_android(6, &format!("Failed to start audio thread: {:?}", e));
                eprintln!("[RustTracker] Failed to start audio thread: {:?}", e);
                let mut state = self.app_state.lock().unwrap_or_else(|e| e.into_inner());
                state.file_transfer = None;
                state.osd_text = Some("Load Failed".to_string());
                state.osd_timer = 3.0;
            }
        }
    }
}

pub use rt_core::android_log::log_android;

unsafe extern "C" {
    fn pipe(pipefd: *mut i32) -> i32;
    fn dup2(oldfd: i32, newfd: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn signal(sig: i32, handler: usize) -> usize;
}

const SIGPIPE: i32 = 13;
const SIG_IGN: usize = 1;

static STDIO_REDIRECTED: std::sync::Once = std::sync::Once::new();

pub fn init_android_stdio_redirection() {
    STDIO_REDIRECTED.call_once(|| unsafe {
        let mut pfd = [0i32; 2];
        if pipe(pfd.as_mut_ptr()) == 0 {
            dup2(pfd[1], 1); // redirect stdout
            dup2(pfd[1], 2); // redirect stderr
            close(pfd[1]);

            use std::os::fd::FromRawFd;
            let read_fd = pfd[0];
            let _ = std::thread::Builder::new()
                .name("LogcatRedirect".to_string())
                .spawn(move || {
                    use std::io::BufRead;
                    let file = std::fs::File::from_raw_fd(read_fd);
                    let reader = std::io::BufReader::new(file);
                    for l in reader.lines().map_while(Result::ok) {
                        log_android(3, &l);
                    }
                });
        }
    });
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    unsafe {
        let _ = signal(SIGPIPE, SIG_IGN);
    }
    init_android_stdio_redirection();

    if let Some(data_path) = app.internal_data_path() {
        let _ = crate::state::CACHE_DIR_OVERRIDE.set(data_path);
    }

    std::panic::set_hook(Box::new(|panic_info| {
        let msg = format!("[PANIC] {}", panic_info);
        log_android(6, &msg);
    }));

    log_android(
        3,
        "Starting RustTracker on Android with Touch Gestures, SAF, and Audio Engine...",
    );
    eprintln!("[RustTracker] Starting on Android with Touch Gestures, SAF, and Audio Engine...");

    let event_loop: EventLoop<AppCustomEvent> = match EventLoop::<AppCustomEvent>::with_user_event()
        .with_android_app(app.clone())
        .build()
    {
        Ok(el) => el,
        Err(e) => {
            let err_msg = format!(
                "[RustTracker] EventLoop creation failed: {:?}. Exiting process to allow clean restart.",
                e
            );
            log_android(6, &err_msg);
            eprintln!("{}", err_msg);
            std::process::exit(0);
        }
    };

    let proxy = event_loop.create_proxy();
    *EVENT_LOOP_PROXY
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(proxy);

    let app_state = Arc::new(Mutex::new(AppState::new("RustTracker Mobile".to_string())));
    app_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_audio_devices(
            crate::audio::get_available_audio_devices(false),
            crate::audio::get_available_audio_devices(true),
        );
    let _ = GLOBAL_APP_STATE.set(Arc::clone(&app_state));
    let egui_ctx = create_egui_context();

    event_loop.set_control_flow(ControlFlow::Wait);

    let mut android_app = AndroidRustTrackerApp {
        android_app: app,
        app_state,
        ui_state: AppState::new("RustTracker Mobile".to_string()),
        window: None,
        engine: None,
        egui_ctx,
        egui_state: None,
        file_dialog: egui_file_dialog::FileDialog::new(),
        touch_controller: TouchGestureController::new(),
        active_stream: None,
        last_frame_time: Instant::now(),
        last_touch_scrub_seek: Instant::now(),
        frame_dt_ring: [1.0 / 60.0; 60],
        frame_dt_idx: 0,
        display_refresh_hz: 60.0,
        is_suspended: false,
        frame_count: 0,
    };

    let _ = event_loop.run_app(&mut android_app);

    *EVENT_LOOP_PROXY
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = None;
    eprintln!("[RustTracker] android_main thread exited cleanly, terminating process.");
    std::process::exit(0);
}
