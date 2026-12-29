use crate::state::AppState;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::window::Window;

mod fire;
mod flip_disc;
mod fluid_score;
mod meshes;
mod pipelines;
mod racer;
mod render;
mod splash;
mod types;
mod ui_overlay;
mod update;

pub use flip_disc::*;
pub use fluid_score::*;
pub(crate) use meshes::generate_vumeter_rack_mesh;
pub use meshes::{
    generate_biolum_ocean_mesh, generate_glass_lyrics_mesh, generate_lamp_mesh,
    generate_neon_room_mesh, generate_synthwave_racer_mesh, generate_synthwave_racer_rival_mesh,
};
pub use racer::*;
pub(crate) use splash::{SplashCache, StatsDisplayCache};
pub use types::*;

pub struct VulkanEngine {
    instance: wgpu::Instance,
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub adapter_info: wgpu::AdapterInfo,
    pub negotiated_features: NegotiatedGpuFeatures,
    pub config: wgpu::SurfaceConfiguration,
    pub size: winit::dpi::PhysicalSize<u32>,
    render_pipelines: Vec<Option<wgpu::RenderPipeline>>,
    shader_sources: Vec<String>,
    fallback_pipeline: wgpu::RenderPipeline,
    fallback_pipeline_3d: wgpu::RenderPipeline,
    render_pipeline_layout: wgpu::PipelineLayout,
    render_pipeline_layout_3d: wgpu::PipelineLayout,
    lyrics_render_pipeline_layout_3d: wgpu::PipelineLayout,
    pipeline_cache: Option<wgpu::PipelineCache>,
    pipeline_cache_path: Option<std::path::PathBuf>,
    hud_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    waveform_storage_buffer: wgpu::Buffer,
    _history_texture: wgpu::Texture,
    fire_grid_texture: wgpu::Texture,
    uniform_bind_group: wgpu::BindGroup,
    pub egui_renderer: egui_wgpu::Renderer,
    timestamp_period: f32,
    timestamp_mapping_active: bool,
    timestamp_map_complete: Arc<AtomicBool>,
    cached_fft_us: Option<f32>,
    cached_fire_us: Option<f32>,
    cached_vis_us: Option<f32>,
    query_set: Option<wgpu::QuerySet>,
    query_resolve_buffer: Option<wgpu::Buffer>,
    query_read_buffer: Option<wgpu::Buffer>,

    pub meters_uv_rect: [f32; 4],
    pub heatmap_uv_rect: [f32; 4],
    pub fire_uv_rect: [f32; 4],
    pub track_info_rect: Option<[f32; 4]>,

    // GPU compute fire simulation (reuses shared Fluid2D buffer pool)
    firesim_advect_vel_pipeline: wgpu::ComputePipeline,
    firesim_divergence_pipeline: wgpu::ComputePipeline,
    firesim_pressure_red_pipeline: wgpu::ComputePipeline,
    firesim_pressure_black_pipeline: wgpu::ComputePipeline,
    firesim_project_pipeline: wgpu::ComputePipeline,
    firesim_advect_dye_pipeline: wgpu::ComputePipeline,
    firesim_particles_pipeline: wgpu::ComputePipeline,

    // Authentic DOOM Fire simulation state (visualizer ID 5: Retro Fire)
    retro_fire_cells: Box<[u8; 320 * 180]>,
    retro_fire_upload: Vec<f32>,
    retro_fire_rng: u32,
    retro_fire_accum: f32,
    retro_fire_cold_uploaded: bool,

    pub heatmap_row: u32,
    heatmap_compute_pipeline: wgpu::ComputePipeline,
    heatmap_bind_group: wgpu::BindGroup,

    // GPU FLIP Acoustic Water simulation (shared FLIP buffers & water compute/render pipelines)
    flip_compute_bind_group: wgpu::BindGroup,
    flip_render_bind_group: wgpu::BindGroup,
    flip_water_clear_pipeline: wgpu::ComputePipeline,
    flip_water_clear_render_pipeline: wgpu::ComputePipeline,
    flip_water_p2g_pipeline: wgpu::ComputePipeline,
    flip_water_forces_pipeline: wgpu::ComputePipeline,
    flip_water_divergence_pipeline: wgpu::ComputePipeline,
    flip_water_pressure_0_to_1_pipeline: wgpu::ComputePipeline,
    flip_water_pressure_1_to_0_pipeline: wgpu::ComputePipeline,
    flip_water_project_pipeline: wgpu::ComputePipeline,
    flip_water_g2p_advect_pipeline: wgpu::ComputePipeline,
    water_splash_pipeline: wgpu::RenderPipeline,
    splash_quad_vertex_buffer: wgpu::Buffer,
    splash_quad_index_buffer: wgpu::Buffer,
    splash_compact_buffer: wgpu::Buffer,
    splash_indirect_args_buffer: wgpu::Buffer,
    lyrics_indirect_args_buffer: wgpu::Buffer,

    // GPU compute bioluminescent waves simulation
    _biolum_particles_buffer: wgpu::Buffer,
    biolum_compute_pipeline: wgpu::ComputePipeline,
    biolum_compute_bind_group: wgpu::BindGroup,
    biolum_render_bg_a: wgpu::BindGroup,
    biolum_render_bg_b: wgpu::BindGroup,
    _biolum_render_pipeline_layout: wgpu::PipelineLayout,
    biolum_ocean_vertex_buffer: wgpu::Buffer,
    biolum_ocean_index_buffer: wgpu::Buffer,
    biolum_ocean_index_count: u32,
    biolum_initialized: bool,

    // GPU FFT was removed (FFT is computed on the CPU); the dummy timestamp
    // pass in render() keeps the query-slot layout intact.
    resynth_compute_pipeline: wgpu::ComputePipeline,
    resynth_bind_group: wgpu::BindGroup,
    _gpu_spectrum_buffer: wgpu::Buffer,

    acoustic_wave_clear_pipeline: wgpu::ComputePipeline,
    acoustic_wave_step_ab_pipeline: wgpu::ComputePipeline,
    acoustic_wave_step_ba_pipeline: wgpu::ComputePipeline,
    acoustic_smoke_step_ab_pipeline: wgpu::ComputePipeline,
    acoustic_smoke_step_ba_pipeline: wgpu::ComputePipeline,
    acoustic_wave_compute_bind_group: wgpu::BindGroup,
    _acoustic_wave_a_buffer: wgpu::Buffer,
    _acoustic_wave_b_buffer: wgpu::Buffer,
    acoustic_packed_buffer: wgpu::Buffer,
    acoustic_volume_texture: wgpu::Texture,
    _acoustic_smoke_a_buffer: wgpu::Buffer,
    _acoustic_smoke_b_buffer: wgpu::Buffer,
    acoustic_smoke_packed_buffer: wgpu::Buffer,
    acoustic_smoke_texture: wgpu::Texture,
    neon_acoustic_render_pipeline_layout_3d: wgpu::PipelineLayout,
    acoustic_render_bind_group: wgpu::BindGroup,
    acoustic_wave_initialized: bool,
    acoustic_smoke_ping: bool,

    // Mechanical Flip-Disc compute & render state (visualizer ID 32)
    flip_disc_params_buffer: wgpu::Buffer,
    _flip_disc_wave_a_buffer: wgpu::Buffer,
    _flip_disc_wave_b_buffer: wgpu::Buffer,
    _flip_disc_state_buffer: wgpu::Buffer,
    flip_disc_compute_bg_a: wgpu::BindGroup,
    flip_disc_compute_bg_b: wgpu::BindGroup,
    flip_disc_init_pipeline: wgpu::ComputePipeline,
    flip_disc_wave_pipeline: wgpu::ComputePipeline,
    flip_disc_step_pipeline: wgpu::ComputePipeline,
    flip_disc_render_pipeline_layout: wgpu::PipelineLayout,
    flip_disc_render_bind_group: wgpu::BindGroup,
    flip_disc_ping: bool,
    flip_disc_initialized: bool,
    flip_disc_sim: FlipDiscSimState,
    flip_disc_pending_substeps: u32,

    // Harmonic Fluid Score compute & render state (visualizer ID 33)
    fluid_score_params_buffer: wgpu::Buffer,
    fluid_score_lanes_buffer: wgpu::Buffer,
    _fluid_vel_a_buffer: wgpu::Buffer,
    _fluid_vel_b_buffer: wgpu::Buffer,
    _fluid_press_a_buffer: wgpu::Buffer,
    _fluid_press_b_buffer: wgpu::Buffer,
    _fluid_dye_a_buffer: wgpu::Buffer,
    _fluid_dye_b_buffer: wgpu::Buffer,
    _fluid_particles_buffer: wgpu::Buffer,
    _fluid_sparkle_grid_buffer: wgpu::Buffer,
    fluid_compute_bg0_ab: wgpu::BindGroup,
    fluid_compute_bg0_ba: wgpu::BindGroup,
    fluid_compute_bg0_proj: wgpu::BindGroup,
    fluid_compute_bg1_ab: wgpu::BindGroup,
    fluid_compute_bg1_ba: wgpu::BindGroup,
    fluid_init_sim_pipeline: wgpu::ComputePipeline,
    fluid_init_dye_pipeline: wgpu::ComputePipeline,
    fluid_init_particles_pipeline: wgpu::ComputePipeline,
    fluid_advect_vel_pipeline: wgpu::ComputePipeline,
    fluid_divergence_pipeline: wgpu::ComputePipeline,
    fluid_pressure_red_pipeline: wgpu::ComputePipeline,
    fluid_pressure_black_pipeline: wgpu::ComputePipeline,
    fluid_project_pipeline: wgpu::ComputePipeline,
    fluid_advect_dye_pipeline: wgpu::ComputePipeline,
    fluid_particles_pipeline: wgpu::ComputePipeline,
    fluid_fx_advect_vel_pipeline: wgpu::ComputePipeline,
    fluid_fx_divergence_pipeline: wgpu::ComputePipeline,
    fluid_fx_pressure_red_pipeline: wgpu::ComputePipeline,
    fluid_fx_pressure_black_pipeline: wgpu::ComputePipeline,
    fluid_fx_project_pipeline: wgpu::ComputePipeline,
    fluid_fx_advect_dye_pipeline: wgpu::ComputePipeline,
    fluid_fx_particles_pipeline: wgpu::ComputePipeline,
    fluid_score_render_pipeline_layout: wgpu::PipelineLayout,
    fluid_score_render_bg_a: wgpu::BindGroup,
    fluid_score_render_bg_b: wgpu::BindGroup,
    fluid_dye_ping: bool,
    fluid_score_initialized: bool,
    fluid2d_owner_vis_id: Option<u32>,
    fluid_score_sim: FluidScoreSimState,
    fluid_score_pending_substeps: u32,

    depth_texture_view: wgpu::TextureView,

    // Pre-allocated buffers to avoid per-frame heap allocations
    waveform_history_flat: Vec<f32>,
    waveform_history_packed: Vec<u32>,
    tape_timeline_scratch: Vec<f32>,

    // Video
    video_blur_bind_group_layout: wgpu::BindGroupLayout,
    video_bind_group_layout: wgpu::BindGroupLayout,
    video_border_blur_pipeline: wgpu::RenderPipeline,
    video_pipeline: wgpu::RenderPipeline,
    video_state: Option<VideoState>,
    video_repack_scratch: Vec<u8>,
    clear_black_pipeline: wgpu::RenderPipeline,
    biolum_bg_pipeline: Option<wgpu::RenderPipeline>,
    biolum_ocean_pipeline: Option<wgpu::RenderPipeline>,
    synthwave_sky_pipeline: wgpu::RenderPipeline,
    synthwave_pixel_pipeline: wgpu::RenderPipeline,
    terrain_sky_pipeline: wgpu::RenderPipeline,
    terrain_fx_pipeline: wgpu::RenderPipeline,
    terrain_pixel_pipeline: wgpu::RenderPipeline,
    racer_sim: RacerSimState,
    last_racer_params: RacerParams,
    racer_params_buffer: wgpu::Buffer,
    racer_bind_group: wgpu::BindGroup,
    racer_pipeline_layout: wgpu::PipelineLayout,
    racer_rival_mesh: MeshBuffers,
    racer_rival_pipeline: Option<wgpu::RenderPipeline>,
    racer_fx_pipeline: wgpu::RenderPipeline,
    racer_hdr_view: wgpu::TextureView,
    racer_bloom_a_view: wgpu::TextureView,
    racer_bloom_b_view: wgpu::TextureView,
    racer_post_bgl: wgpu::BindGroupLayout,
    racer_post_sampler: wgpu::Sampler,
    racer_post_bg_extract: wgpu::BindGroup,
    racer_post_bg_v: wgpu::BindGroup,
    racer_post_bg_h2: wgpu::BindGroup,
    racer_post_bg_composite: wgpu::BindGroup,
    racer_bloom_extract_h_pipeline: wgpu::RenderPipeline,
    racer_bloom_v_pipeline: wgpu::RenderPipeline,
    racer_bloom_h2_pipeline: wgpu::RenderPipeline,
    racer_composite_pipeline: wgpu::RenderPipeline,
    vumeters_bg_pipeline: wgpu::RenderPipeline,

    pending_uniforms: Option<AudioUniforms>,
    cached_meta_path: String,
    cached_file_dir: String,
    cached_file_len: Option<u64>,
    last_acquire_instant: Option<std::time::Instant>,

    // 3D Engine Extensions
    camera_uniform_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    mesh_registry: std::collections::HashMap<crate::state::Geometry, MeshBuffers>,
    lamp_vertex_buffer: wgpu::Buffer,
    lamp_index_buffer: wgpu::Buffer,
    lamp_index_count: u32,
    lamp_pipeline: wgpu::RenderPipeline,
    frame_count: u32,
    last_history_cam_z: f64,
    smooth_time: f64,
    play_time: f64,
    smooth_audio_seconds: f64,
    last_raw_state_seconds: f64,
    pub smooth_dt: f64,
    last_history_push_count: u64,
    time_since_last_push: f64,
    measured_push_interval: f64,
    vu_needle_angles: Vec<f32>,
    vu_needle_velocities: Vec<f32>,
    channel_phases: [f32; 32],
    neon_spatial_env: [f32; 16],
    vu_prev_active_segments: [u32; 32],
    vu_segment_glows: [[f32; 30]; 32],
    vu_prev_num_channels: u32,
    // Change detection & GPU ring-buffer state for waveform history uploads
    last_uploaded_push_count: u64,
    last_uploaded_vis_width: u32,
    last_uploaded_vis_id: u32,
    last_uploaded_hist_len: usize,
    waveform_ring_head: usize,
    waveform_ring_base: u32,
    pub lyric_slam_timer: f64,
    pub last_lyric_line_idx: Option<usize>,
    pub current_lyric_mesh_text: String,
    pub fire_intensity: f32,
    pub(crate) splash_cache: SplashCache,
    pub(crate) stats_cache: StatsDisplayCache,
    pub(crate) is_game_mode: bool,
    pub(crate) last_steps_to_fill: u32,
    pub(crate) last_aspect_ratio: f32,
}

impl VulkanEngine {
    pub async fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();

        // On Windows 11, default to the native DX12 backend (DXGI_SWAP_EFFECT_FLIP_DISCARD +
        // DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT + SetMaximumFrameLatency(2)) over
        // Vulkan's VK_KHR_win32_surface unless WGPU_BACKEND is explicitly overridden.
        // AMDVLK's windowed Vulkan surface does not pace to DWM's waitable VBlank/VRR flip clock
        // when a background game is driving VRR, causing unpaced >144 FPS presentation and flicker.
        let explicit_backend = wgpu::Backends::from_env();
        let preferred_backends = explicit_backend.unwrap_or(if cfg!(target_os = "windows") {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::PRIMARY
        });

        let mut instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: preferred_backends,
            flags: wgpu::InstanceFlags::default(),
            backend_options: wgpu::BackendOptions::from_env_or_default(),
            display: None,
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        });

        let mut surface = instance.create_surface(window.clone()).unwrap();

        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
        {
            Ok(a) => a,
            Err(_) if explicit_backend.is_none() && cfg!(target_os = "windows") => {
                instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::PRIMARY,
                    flags: wgpu::InstanceFlags::default(),
                    backend_options: wgpu::BackendOptions::from_env_or_default(),
                    display: None,
                    memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
                });
                surface = instance.create_surface(window.clone()).unwrap();
                instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::HighPerformance,
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: false,
                        apply_limit_buckets: false,
                    })
                    .await
                    .unwrap()
            }
            Err(e) => panic!("Failed to request GPU adapter: {:?}", e),
        };
        let adapter_info = adapter.get_info();

        let is_bench =
            crate::state::BENCH_FRAMES_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed) > 0;
        let want_timestamps = if cfg!(target_os = "android") {
            false
        } else {
            is_bench
                || std::env::var("RUSTTRACKER_PROFILE")
                    .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
                    .unwrap_or(true)
        };
        let pipeline_cache_enabled = std::env::var("RUSTTRACKER_PIPELINE_CACHE")
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        let negotiated_features = negotiate_optional_gpu_features(
            adapter.features(),
            want_timestamps,
            pipeline_cache_enabled,
        );
        let supports_timestamps = negotiated_features.timestamp_query;
        let required_features = negotiated_features.required_features;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: None,
                required_features,
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::default(),
                ..Default::default()
            })
            .await
            .unwrap();

        device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| {
            eprintln!("WGPU VALIDATION ERROR: {:?}", e);
        }));

        // --- Pipeline Cache (persist compiled GPU pipelines across launches) ---
        // Keyed by the adapter so caches from different devices don't collide.
        let pipeline_cache_path: Option<std::path::PathBuf> = (|| {
            let key = wgpu::util::pipeline_cache_key(&adapter.get_info())?;
            let dir = crate::state::CACHE_DIR_OVERRIDE
                .get()
                .cloned()
                .or_else(|| {
                    std::env::var("RUSTTRACKER_CACHE_DIR")
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .map(std::path::PathBuf::from)
                })
                .or_else(|| {
                    directories::ProjectDirs::from("com", "RustTracker", "RustTracker")
                        .map(|p| p.cache_dir().to_path_buf())
                })?;
            let _ = std::fs::create_dir_all(&dir);
            Some(dir.join(format!("pipeline_cache_{}.bin", key)))
        })();
        let pipeline_cache_data: Option<Vec<u8>> = pipeline_cache_path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok());
        // SAFETY: `data` is `None` on first run, and otherwise comes from a prior
        // `PipelineCache::get_data()` for this same adapter (keyed via
        // `util::pipeline_cache_key`), which is the documented-valid source.
        // `fallback: true` ensures a fresh empty cache is created if the stored
        // data is rejected (e.g. driver/version change).
        //
        // Pipeline caching is enabled by default to eliminate shader recompilation hitches,
        // with opt-out via RUSTTRACKER_PIPELINE_CACHE=0.
        let pipeline_cache = if pipeline_cache_enabled
            && device.features().contains(wgpu::Features::PIPELINE_CACHE)
        {
            Some(unsafe {
                device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                    label: Some("RustTracker Pipeline Cache"),
                    data: pipeline_cache_data.as_deref(),
                    fallback: true,
                })
            })
        } else {
            None
        };
        // Borrow that satisfies `cache: Option<&PipelineCache>` at every descriptor.
        let pipeline_cache_ref = pipeline_cache.as_ref();

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(surface_caps.formats[0]);

        // Default to strict hardware VSync (PresentMode::Fifo / VK_PRESENT_MODE_FIFO_KHR)
        // across all platforms unless uncapped mode or an explicit override is requested.
        // Avoid defaulting to FifoRelaxed on desktop: in Windows windowed mode under DWM/MPO,
        // FifoRelaxed tears/flickers whenever a frame arrives slightly after VBlank.
        let present_mode = if crate::state::UNCAPPED_PRESENT_MODE.load(Ordering::Relaxed) {
            wgpu::PresentMode::AutoNoVsync
        } else if let Ok(mode_str) = std::env::var("RUSTTRACKER_PRESENT_MODE") {
            match mode_str.trim().to_ascii_lowercase().as_str() {
                "novsync" | "immediate" => wgpu::PresentMode::AutoNoVsync,
                "mailbox"
                    if surface_caps
                        .present_modes
                        .contains(&wgpu::PresentMode::Mailbox) =>
                {
                    wgpu::PresentMode::Mailbox
                }
                "fiforelaxed" | "adaptive"
                    if surface_caps
                        .present_modes
                        .contains(&wgpu::PresentMode::FifoRelaxed) =>
                {
                    wgpu::PresentMode::FifoRelaxed
                }
                "fifo" => wgpu::PresentMode::Fifo,
                _ => wgpu::PresentMode::Fifo,
            }
        } else {
            wgpu::PresentMode::Fifo
        };

        let alpha_mode = surface_caps
            .alpha_modes
            .iter()
            .copied()
            .find(|&m| m == wgpu::CompositeAlphaMode::Opaque)
            .unwrap_or(surface_caps.alpha_modes[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Audio Uniform Buffer"),
            size: std::mem::size_of::<AudioUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let gpu_spectrum_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GPU FFT Spectrum Buffer"),
            size: 32 * 1024 * 8, // 32 channels, 1024 bins, vec2<f32>
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let waveform_storage_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Waveform History Storage (f16 Packed)"),
            size: (1024 * 144 * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let history_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Heatmap History Texture"),
            size: wgpu::Extent3d {
                width: 256,
                height: 1024,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let history_view = history_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let fire_grid_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Fire Grid Texture"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 576,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let fire_grid_view = fire_grid_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
            label: Some("audio_bind_group_layout"),
        });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: waveform_storage_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&history_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&fire_grid_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: gpu_spectrum_buffer.as_entire_binding(),
                },
            ],
            label: Some("audio_bind_group"),
        });

        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Camera Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Render Pipeline Layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });

        let render_pipeline_layout_3d =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("3D Render Pipeline Layout"),
                bind_group_layouts: &[Some(&bind_group_layout), Some(&camera_bind_group_layout)],
                immediate_size: 0,
            });

        let biolum_render_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Biolum Render Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let biolum_render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Biolum Render Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&camera_bind_group_layout),
                    Some(&biolum_render_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let flip_render_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("FLIP Render Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let lyrics_render_pipeline_layout_3d =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Lyrics 3D Render Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&flip_render_bind_group_layout),
                    Some(&camera_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let acoustic_render_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Acoustic Wave Volume Render Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

        let neon_acoustic_render_pipeline_layout_3d =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Neon Acoustic Studio 3D Render Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&camera_bind_group_layout),
                    Some(&acoustic_render_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let flip_disc_render_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Flip-Disc Render Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let flip_disc_render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Flip-Disc Render Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&flip_disc_render_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let fluid_score_render_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Fluid Score Render Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let fluid_score_render_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Fluid Score Render Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&fluid_score_render_bind_group_layout),
                ],
                immediate_size: 0,
            });

        // Shared shader headers — included at compile time, resolved via simple string replacement.
        // This is the single source of truth for AudioUniforms layout and glyph font.
        const SHADER_COMMON: &str = include_str!("../../../../src/shaders/_common.wgsl");
        const SHADER_GLYPH_FONT: &str = include_str!("../../../../src/shaders/_glyph_font.wgsl");

        let resolve_shader_includes = |source: &str| -> String {
            source
                .replace("// INCLUDE: common", SHADER_COMMON)
                .replace("// INCLUDE: glyph_font", SHADER_GLYPH_FONT)
        };

        let get_shader_source = |id: u32| -> &'static str {
            match id {
                0 => include_str!("../../../../src/shaders/vis_spectrum.wgsl"),
                1 => include_str!("../../../../src/shaders/vis_oscilloscope.wgsl"),
                3 => include_str!("../../../../src/shaders/vis_3doscilloscope_raster.wgsl"),
                4 => include_str!("../../../../src/shaders/vis_3doscilloscope_freq.wgsl"),
                5 => include_str!("../../../../src/shaders/vis_flame.wgsl"),
                6 => include_str!("../../../../src/shaders/vis_firesim.wgsl"),
                7 => include_str!("../../../../src/shaders/vis_solar.wgsl"),
                13 => include_str!("../../../../src/shaders/vis_synthwave.wgsl"),
                14 => include_str!("../../../../src/shaders/vis_synthwave_racer_3d.wgsl"),
                16 => include_str!("../../../../src/shaders/vis_rain.wgsl"),
                19 => include_str!("../../../../src/shaders/vis_vumeters_3d.wgsl"),
                20 => include_str!("../../../../src/shaders/vis_bioluminescence.wgsl"),
                23 => include_str!("../../../../src/shaders/vis_lyrics.wgsl"),
                24 => include_str!("../../../../src/shaders/vis_tape_head.wgsl"),
                25 => include_str!("../../../../src/shaders/vis_spectrum_led.wgsl"),
                27 => include_str!("../../../../src/shaders/vis_flip_ferrofluid.wgsl"),
                28 => include_str!("../../../../src/shaders/vis_glass_water.wgsl"),
                29 => include_str!("../../../../src/shaders/vis_spectrum_canyon.wgsl"),
                31 => include_str!("../../../../src/shaders/vis_neon_acoustic_room.wgsl"),
                32 => include_str!("../../../../src/shaders/vis_flip_disc.wgsl"),
                33 => include_str!("../../../../src/shaders/vis_fluid_score.wgsl"),
                _ => include_str!("../../../../src/shaders/vis_spectrum.wgsl"),
            }
        };

        let shader_sources: Vec<String> = crate::state::VISUALIZERS
            .iter()
            .map(|v| resolve_shader_includes(get_shader_source(v.id)))
            .collect();

        let render_pipelines: Vec<Option<wgpu::RenderPipeline>> =
            (0..shader_sources.len()).map(|_| None).collect();

        let scope_fallback = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let fallback_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Fallback Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&shader_sources[0])),
        });

        let fallback_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Fallback Render Pipeline"),
            layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &fallback_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &fallback_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let fallback_pipeline_3d = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Fallback 3D Render Pipeline"),
            layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &fallback_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &fallback_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });
        let _ = scope_fallback.pop().await;

        let lamp_pipeline = fallback_pipeline_3d.clone();

        // --- Video Pipeline (Quarter-Res Border Blur + Main Display Pass) ---
        let video_blur_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Video Border Blur Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        // Y
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        // U (or UV interleaved Rg8Unorm / Rg16Unorm)
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        // V (or 1x1 placeholder for SemiPlanar420)
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        // Sampler
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        // Params
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let video_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Video Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        // Pre-blurred quarter-res ambient border texture
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

        let video_blur_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Video Border Blur Pipeline Layout"),
                bind_group_layouts: &[Some(&video_blur_bind_group_layout)],
                immediate_size: 0,
            });

        let video_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Video Pipeline Layout"),
                bind_group_layouts: &[Some(&video_bind_group_layout)],
                immediate_size: 0,
            });

        let video_shader = device.create_shader_module(wgpu::include_wgsl!(
            "../../../../src/shaders/vis_video.wgsl"
        ));
        let video_border_blur_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Video Quarter-Res Border Blur Pipeline"),
                layout: Some(&video_blur_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &video_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &video_shader,
                    entry_point: Some("fs_border_blur"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8UnormSrgb,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: pipeline_cache_ref,
            });

        let video_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Video Render Pipeline (No Depth)"),
            layout: Some(&video_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &video_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &video_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let hud_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("HUD Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let hud_source = resolve_shader_includes(include_str!("../../../../src/shaders/hud.wgsl"));
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("HUD Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&hud_source)),
        });
        let hud_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("HUD Pipeline"),
            layout: Some(&hud_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &hud_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &hud_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let solid_black_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Solid Black Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                r#"
                struct VertexOutput {
                    @builtin(position) clip_position: vec4<f32>,
                }
                @vertex
                fn vs_main(@builtin(vertex_index) in_vertex_index: u32) -> VertexOutput {
                    var out: VertexOutput;
                    let x = f32((in_vertex_index << 1u) & 2u) * 2.0 - 1.0;
                    let y = f32(in_vertex_index & 2u) * 2.0 - 1.0;
                    out.clip_position = vec4<f32>(x, y, 1.0, 1.0);
                    return out;
                }
                @fragment
                fn fs_main() -> @location(0) vec4<f32> {
                    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
                }
            "#,
            )),
        });

        let clear_black_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Clear Black Layout"),
            bind_group_layouts: &[],
            immediate_size: 0,
        });

        let clear_black_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Clear Black Pipeline"),
            layout: Some(&clear_black_layout),
            vertex: wgpu::VertexState {
                module: &solid_black_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &solid_black_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let racer_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Racer Params Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let racer_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Racer 3D Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&camera_bind_group_layout),
                    Some(&racer_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let racer_sim = RacerSimState::default();
        let last_racer_params = RacerParams::default();
        let racer_params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Racer Params Uniform Buffer"),
            size: std::mem::size_of::<RacerParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &racer_params_buffer,
            0,
            bytemuck::cast_slice(&[last_racer_params]),
        );

        let racer_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Racer Params Bind Group"),
            layout: &racer_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: racer_params_buffer.as_entire_binding(),
            }],
        });

        let (rival_verts, rival_inds) = generate_synthwave_racer_rival_mesh();
        let rival_v_cap = (rival_verts.len() * std::mem::size_of::<Vertex>()).max(64) as u64;
        let rival_i_cap = (rival_inds.len() * std::mem::size_of::<u32>()).max(64) as u64;
        let rival_vbuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Racer Rival Vertex Buffer"),
            size: rival_v_cap,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&rival_vbuf, 0, bytemuck::cast_slice(&rival_verts));
        let rival_ibuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Racer Rival Index Buffer"),
            size: rival_i_cap,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&rival_ibuf, 0, bytemuck::cast_slice(&rival_inds));
        let racer_rival_mesh = MeshBuffers {
            vertex_buffer: rival_vbuf,
            index_buffer: rival_ibuf,
            vertex_capacity: rival_v_cap,
            index_capacity: rival_i_cap,
            index_count: rival_inds.len() as u32,
        };

        let synthwave_sky_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_racer_sky.wgsl"
        ));
        let synthwave_sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave Sky Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(synthwave_sky_shader_src)),
        });

        let synthwave_sky_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Synthwave Sky Pipeline"),
                layout: Some(&racer_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &synthwave_sky_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &synthwave_sky_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba16Float,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: pipeline_cache_ref,
            });

        let synthwave_pixel_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_racer_pixel.wgsl"
        ));
        let synthwave_pixel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave OutRun Pixel Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(synthwave_pixel_shader_src)),
        });

        let synthwave_pixel_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Synthwave OutRun Pixel Pipeline"),
                layout: Some(&racer_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &synthwave_pixel_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &synthwave_pixel_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: pipeline_cache_ref,
            });

        let terrain_sky_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_terrain_sky.wgsl"
        ));
        let terrain_sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave Terrain Sky Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(terrain_sky_shader_src)),
        });

        let terrain_sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Synthwave Terrain Sky Pipeline"),
            layout: Some(&racer_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &terrain_sky_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &terrain_sky_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let terrain_fx_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_terrain_fx.wgsl"
        ));
        let terrain_fx_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave Terrain FX Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(terrain_fx_shader_src)),
        });

        let terrain_fx_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Synthwave Terrain Additive FX Pipeline"),
            layout: Some(&racer_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &terrain_fx_shader,
                entry_point: Some("vs_fx"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &terrain_fx_shader,
                entry_point: Some("fs_fx"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let terrain_pixel_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_terrain_pixel.wgsl"
        ));
        let terrain_pixel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave Terrain Retro Pixel Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(terrain_pixel_shader_src)),
        });

        let terrain_pixel_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Synthwave Terrain Retro Pixel Pipeline"),
                layout: Some(&racer_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &terrain_pixel_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &terrain_pixel_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: pipeline_cache_ref,
            });

        let racer_fx_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_racer_fx.wgsl"
        ));
        let racer_fx_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave Racer FX Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(racer_fx_shader_src)),
        });

        let racer_fx_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Synthwave Racer Additive FX Pipeline"),
            layout: Some(&racer_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &racer_fx_shader,
                entry_point: Some("vs_fx"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &racer_fx_shader,
                entry_point: Some("fs_fx"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let racer_post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Racer Post Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let racer_post_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Racer Post Pipeline Layout"),
                bind_group_layouts: &[Some(&racer_post_bgl)],
                immediate_size: 0,
            });

        let racer_post_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Racer Post Linear Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let racer_post_shader_src = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_synthwave_racer_post.wgsl"
        ));
        let racer_post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Synthwave Racer Post Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(racer_post_shader_src)),
        });

        let make_racer_post_pipe = |label: &str, fs_entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&racer_post_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &racer_post_shader,
                    entry_point: Some("vs_post"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &racer_post_shader,
                    entry_point: Some(fs_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: pipeline_cache_ref,
            })
        };

        let racer_bloom_extract_h_pipeline = make_racer_post_pipe(
            "Racer Bloom Extract+H Pipeline",
            "fs_bloom_extract_h",
            wgpu::TextureFormat::Rgba16Float,
        );
        let racer_bloom_v_pipeline = make_racer_post_pipe(
            "Racer Bloom V Pipeline",
            "fs_bloom_v",
            wgpu::TextureFormat::Rgba16Float,
        );
        let racer_bloom_h2_pipeline = make_racer_post_pipe(
            "Racer Bloom H2 Pipeline",
            "fs_bloom_h2",
            wgpu::TextureFormat::Rgba16Float,
        );
        let racer_composite_pipeline =
            make_racer_post_pipe("Racer Composite Pipeline", "fs_composite", config.format);

        let (
            racer_hdr_view,
            racer_bloom_a_view,
            racer_bloom_b_view,
            racer_post_bg_extract,
            racer_post_bg_v,
            racer_post_bg_h2,
            racer_post_bg_composite,
        ) = Self::create_racer_targets_and_bgs(
            &device,
            config.width,
            config.height,
            &racer_post_bgl,
            &racer_post_sampler,
            &racer_params_buffer,
        );

        let vumeters_bg_shader_src =
            resolve_shader_includes(include_str!("../../../../src/shaders/vis_vumeters_bg.wgsl"));
        let vumeters_bg_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("VU Meters Background Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(vumeters_bg_shader_src)),
        });

        let vumeters_bg_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("VU Meters Background Pipeline"),
            layout: Some(&render_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vumeters_bg_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &vumeters_bg_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: pipeline_cache_ref,
        });

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d {
                width: config.width.max(1),
                height: config.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_texture_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            config.format,
            egui_wgpu::RendererOptions {
                depth_stencil_format: None,
                ..Default::default()
            },
        );

        // --- Heatmap Compute Pipeline ---
        let heatmap_compute_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("heatmap_compute_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::R32Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let heatmap_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("heatmap_bind_group"),
            layout: &heatmap_compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&history_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: gpu_spectrum_buffer.as_entire_binding(),
                },
            ],
        });
        let heatmap_source =
            resolve_shader_includes(include_str!("../../../../src/shaders/heatmap_compute.wgsl"));
        let heatmap_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Heatmap Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&heatmap_source)),
        });
        let heatmap_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("heatmap_compute_layout"),
                bind_group_layouts: &[Some(&heatmap_compute_layout)],
                immediate_size: 0,
            });
        let heatmap_compute_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Heatmap Compute Pipeline"),
                layout: Some(&heatmap_compute_pipeline_layout),
                module: &heatmap_compute_shader,
                entry_point: Some("main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: pipeline_cache_ref,
            });

        // --- Quantum FLIP Ferrofluid Compute & Render Setup ---
        let flip_particles = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Particles"),
            size: (65536 * 32) as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });

        let flip_grid_accum = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Grid Accum"),
            size: (131072 * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let flip_grid_vel_new = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Grid Vel New"),
            size: (131072 * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let flip_grid_vel_old = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Grid Vel Old"),
            size: (131072 * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let flip_pressure_0 = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Pressure 0"),
            size: (131072 * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let flip_pressure_1 = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Pressure 1"),
            size: (131072 * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let flip_render_grid = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("FLIP Render Grid"),
            size: (512 * 512 * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // GPU-compacted active airborne splash droplet header (8 u32 words, starting with
        // DrawIndexedIndirectArgs: [index_count=6, instance_count=0, 0, 0, 0]) + 65,536 active indices.
        let splash_compact_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Splash Compact Active Indices"),
            size: ((8 + 65536) * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let initial_splash_header: [u32; 8] = [6, 0, 0, 0, 0, 0, 0, 0];
        queue.write_buffer(
            &splash_compact_buffer,
            0,
            bytemuck::cast_slice(&initial_splash_header),
        );

        let splash_indirect_args_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Splash DrawIndexedIndirect Args"),
            size: 20,
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &splash_indirect_args_buffer,
            0,
            bytemuck::cast_slice(&initial_splash_header[..5]),
        );

        let flip_compute_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("flip_compute_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 8,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let flip_compute_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("flip_compute_bg"),
            layout: &flip_compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: flip_particles.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: flip_grid_accum.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: flip_grid_vel_new.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: flip_grid_vel_old.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: flip_pressure_0.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: flip_pressure_1.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: flip_render_grid.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: splash_compact_buffer.as_entire_binding(),
                },
            ],
        });

        let flip_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("flip_compute_layout"),
                bind_group_layouts: &[Some(&flip_compute_layout)],
                immediate_size: 0,
            });

        let flip_render_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("FLIP Render BG"),
            layout: &flip_render_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: flip_render_grid.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: flip_particles.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: splash_compact_buffer.as_entire_binding(),
                },
            ],
        });

        // --- Acoustic FLIP Water Compute Pipelines ---
        let flip_water_compute_source = resolve_shader_includes(include_str!(
            "../../../../src/shaders/flip_water_compute.wgsl"
        ));
        let flip_water_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FLIP Water Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                &flip_water_compute_source,
            )),
        });

        let flip_water_clear_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Clear"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_clear"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_clear_render_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Clear Render"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_clear_render"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_p2g_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water P2G"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_p2g"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_forces_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Forces"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_grid_forces"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_divergence_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Divergence"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_divergence"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_pressure_0_to_1_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Pressure 0->1"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_pressure_0_to_1"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_pressure_1_to_0_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Pressure 1->0"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_pressure_1_to_0"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_project_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water Project"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_grid_project"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        let flip_water_g2p_advect_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("FLIP Water G2P Advect"),
                layout: Some(&flip_compute_pipeline_layout),
                module: &flip_water_compute_shader,
                entry_point: Some("cs_g2p_advect_splat"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        // --- 3D Airborne Water Splash Droplet Pipeline ---
        let splash_quad_verts = [
            Vertex {
                position: [-0.5, -0.5, 0.0],
                normal: [0.0, 0.0, 1.0],
                tex_coords: [0.0, 0.0],
            },
            Vertex {
                position: [0.5, -0.5, 0.0],
                normal: [0.0, 0.0, 1.0],
                tex_coords: [1.0, 0.0],
            },
            Vertex {
                position: [0.5, 0.5, 0.0],
                normal: [0.0, 0.0, 1.0],
                tex_coords: [1.0, 1.0],
            },
            Vertex {
                position: [-0.5, 0.5, 0.0],
                normal: [0.0, 0.0, 1.0],
                tex_coords: [0.0, 1.0],
            },
        ];
        let splash_quad_inds: [u32; 6] = [0, 1, 2, 0, 2, 3];

        let splash_quad_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Splash Quad Vertex Buffer"),
            size: (splash_quad_verts.len() * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &splash_quad_vertex_buffer,
            0,
            bytemuck::cast_slice(&splash_quad_verts),
        );

        let splash_quad_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Splash Quad Index Buffer"),
            size: (splash_quad_inds.len() * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &splash_quad_index_buffer,
            0,
            bytemuck::cast_slice(&splash_quad_inds),
        );

        let water_splash_source = resolve_shader_includes(include_str!(
            "../../../../src/shaders/vis_water_splash.wgsl"
        ));
        let water_splash_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Water Splash Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&water_splash_source)),
        });

        let water_splash_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Water Splash Droplet Pipeline"),
                layout: Some(&lyrics_render_pipeline_layout_3d),
                vertex: wgpu::VertexState {
                    module: &water_splash_shader,
                    entry_point: Some("vs_splash"),
                    buffers: &[Some(Vertex::desc())],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &water_splash_shader,
                    entry_point: Some("fs_splash"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: pipeline_cache_ref,
            });

        // --- Bioluminescent Waves Compute & Render Setup ---
        let biolum_particles_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Bioluminescent Particles"),
            size: (BIOLUM_PARTICLE_COUNT as u64) * 32, // 36,864 particles * 32 bytes/particle
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });

        let biolum_compute_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Biolum Compute Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let biolum_compute_source =
            resolve_shader_includes(include_str!("../../../../src/shaders/biolum_compute.wgsl"));
        let biolum_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Biolum Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&biolum_compute_source)),
        });

        let biolum_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Biolum Compute Pipeline Layout"),
                bind_group_layouts: &[Some(&biolum_compute_layout)],
                immediate_size: 0,
            });

        let biolum_compute_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Biolum Compute Pipeline"),
                layout: Some(&biolum_compute_pipeline_layout),
                module: &biolum_compute_shader,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        // --- End Bioluminescent Waves Setup ---

        let mut query_set = None;
        let mut query_resolve_buffer = None;
        let mut query_read_buffer = None;
        let timestamp_period = queue.get_timestamp_period();

        if supports_timestamps {
            query_set = Some(device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Shader Timestamps"),
                count: 6, // 0-1 for FFT, 2-3 for Fire, 4-5 for Main Vis Render
                ty: wgpu::QueryType::Timestamp,
            }));

            query_resolve_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Query Resolve Buffer"),
                size: 48, // 6 * 8 bytes
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }));

            query_read_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Query Read Buffer"),
                size: 48,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
        }

        // --- Resynth compute (consumes the CPU-filled GPU spectrum buffer + AudioUniforms) ---
        let resynth_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("resynth_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let resynth_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("resynth_bind_group"),
            layout: &resynth_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu_spectrum_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: uniform_buffer.as_entire_binding(),
                },
            ],
        });
        let resynth_compute_source =
            resolve_shader_includes(include_str!("../../../../src/shaders/resynth_compute.wgsl"));
        let resynth_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Resynth Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&resynth_compute_source)),
        });
        let resynth_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("resynth_compute_layout"),
                bind_group_layouts: &[Some(&resynth_bind_group_layout)],
                immediate_size: 0,
            });
        let resynth_compute_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Resynth Compute Pipeline"),
                layout: Some(&resynth_compute_pipeline_layout),
                module: &resynth_compute_shader,
                entry_point: Some("main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: pipeline_cache_ref,
            });

        // --- Acoustic Wave Chamber 3D FDTD Compute Pipeline ---
        const ACOUSTIC_GRID_VOXELS: u64 = 64 * 32 * 64;
        let acoustic_wave_a_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Acoustic Wave Field A"),
            size: ACOUSTIC_GRID_VOXELS * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acoustic_wave_b_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Acoustic Wave Field B"),
            size: ACOUSTIC_GRID_VOXELS * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acoustic_packed_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Acoustic Wave Packed Volume Buffer"),
            size: ACOUSTIC_GRID_VOXELS * 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acoustic_volume_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Acoustic Wave 3D Volume Texture"),
            size: wgpu::Extent3d {
                width: 64,
                height: 32,
                depth_or_array_layers: 64,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let acoustic_volume_view =
            acoustic_volume_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let acoustic_volume_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Acoustic Wave Volume Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let acoustic_smoke_a_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Acoustic Smoke Field A"),
            size: ACOUSTIC_GRID_VOXELS * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acoustic_smoke_b_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Acoustic Smoke Field B"),
            size: ACOUSTIC_GRID_VOXELS * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acoustic_smoke_packed_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Acoustic Smoke Packed Buffer"),
            size: ACOUSTIC_GRID_VOXELS * 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let acoustic_smoke_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Acoustic Smoke 3D Texture"),
            size: wgpu::Extent3d {
                width: 64,
                height: 32,
                depth_or_array_layers: 64,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let acoustic_smoke_view =
            acoustic_smoke_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let acoustic_render_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Acoustic Wave Volume Render Bind Group"),
            layout: &acoustic_render_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&acoustic_volume_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&acoustic_volume_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&acoustic_smoke_view),
                },
            ],
        });
        let acoustic_wave_compute_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Acoustic Wave Compute Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let acoustic_wave_compute_bind_group =
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Acoustic Wave Compute Bind Group"),
                layout: &acoustic_wave_compute_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: acoustic_wave_a_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: acoustic_wave_b_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: acoustic_packed_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: acoustic_smoke_a_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: acoustic_smoke_b_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: acoustic_smoke_packed_buffer.as_entire_binding(),
                    },
                ],
            });
        let acoustic_wave_compute_source = resolve_shader_includes(include_str!(
            "../../../../src/shaders/acoustic_wave_compute.wgsl"
        ));
        let acoustic_wave_compute_shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Acoustic Wave Compute Shader"),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                    &acoustic_wave_compute_source,
                )),
            });
        let acoustic_wave_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Acoustic Wave Compute Pipeline Layout"),
                bind_group_layouts: &[Some(&acoustic_wave_compute_layout)],
                immediate_size: 0,
            });
        let acoustic_wave_clear_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Acoustic Wave Clear Pipeline"),
                layout: Some(&acoustic_wave_compute_pipeline_layout),
                module: &acoustic_wave_compute_shader,
                entry_point: Some("cs_clear_waves"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        let acoustic_wave_step_ab_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Acoustic Wave Step A->B Pipeline"),
                layout: Some(&acoustic_wave_compute_pipeline_layout),
                module: &acoustic_wave_compute_shader,
                entry_point: Some("cs_step_ab"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        let acoustic_wave_step_ba_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Acoustic Wave Step B->A Pipeline"),
                layout: Some(&acoustic_wave_compute_pipeline_layout),
                module: &acoustic_wave_compute_shader,
                entry_point: Some("cs_step_ba"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        let acoustic_smoke_step_ab_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Acoustic Smoke Step A->B Pipeline"),
                layout: Some(&acoustic_wave_compute_pipeline_layout),
                module: &acoustic_wave_compute_shader,
                entry_point: Some("cs_step_smoke_ab"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        let acoustic_smoke_step_ba_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Acoustic Smoke Step B->A Pipeline"),
                layout: Some(&acoustic_wave_compute_pipeline_layout),
                module: &acoustic_wave_compute_shader,
                entry_point: Some("cs_step_smoke_ba"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        // --- Mechanical Flip-Disc Compute & Render Setup (Visualizer ID 32) ---
        let flip_disc_buf_bytes = (FLIP_DISC_COUNT as u64) * 16;
        let flip_disc_params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Flip-Disc Params Uniform"),
            size: std::mem::size_of::<FlipDiscParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let flip_disc_wave_a_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Flip-Disc Wave A"),
            size: flip_disc_buf_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let flip_disc_wave_b_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Flip-Disc Wave B"),
            size: flip_disc_buf_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let flip_disc_state_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Flip-Disc State Buffer"),
            size: flip_disc_buf_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let flip_disc_compute_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Flip-Disc Compute Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let flip_disc_compute_bg_a = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Flip-Disc Compute BG A"),
            layout: &flip_disc_compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: flip_disc_params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: flip_disc_wave_a_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: flip_disc_wave_b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: flip_disc_state_buffer.as_entire_binding(),
                },
            ],
        });

        let flip_disc_compute_bg_b = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Flip-Disc Compute BG B"),
            layout: &flip_disc_compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: flip_disc_params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: flip_disc_wave_b_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: flip_disc_wave_a_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: flip_disc_state_buffer.as_entire_binding(),
                },
            ],
        });

        let flip_disc_render_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Flip-Disc Render Bind Group"),
            layout: &flip_disc_render_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: flip_disc_state_buffer.as_entire_binding(),
            }],
        });

        let flip_disc_compute_source = resolve_shader_includes(include_str!(
            "../../../../src/shaders/flip_disc_compute.wgsl"
        ));
        let flip_disc_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Flip-Disc Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&flip_disc_compute_source)),
        });
        let flip_disc_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Flip-Disc Compute Pipeline Layout"),
                bind_group_layouts: &[Some(&flip_disc_compute_layout)],
                immediate_size: 0,
            });
        let flip_disc_init_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Flip-Disc Init Pipeline"),
                layout: Some(&flip_disc_compute_pipeline_layout),
                module: &flip_disc_compute_shader,
                entry_point: Some("cs_init"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        let flip_disc_wave_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Flip-Disc Wave Step Pipeline"),
                layout: Some(&flip_disc_compute_pipeline_layout),
                module: &flip_disc_compute_shader,
                entry_point: Some("cs_wave_step"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });
        let flip_disc_step_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Flip-Disc Disc Step Pipeline"),
                layout: Some(&flip_disc_compute_pipeline_layout),
                module: &flip_disc_compute_shader,
                entry_point: Some("cs_disc_step"),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            });

        // Harmonic Fluid Score buffers, layouts & compute pipelines (visualizer ID 33)
        let fluid_sim_bytes = (FLUID_SIM_COUNT as u64) * 16;
        let fluid_dye_bytes = (FLUID_DYE_COUNT as u64) * 16;
        let fluid_particle_bytes = (FLUID_PARTICLE_COUNT as u64) * 32;
        let fluid_sparkle_bytes = (FLUID_DYE_COUNT as u64) * 4;
        let fluid_lanes_bytes = (FLUID_SCORE_LANE_COUNT as u64) * 16;

        let fluid_score_params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Score Params"),
            size: std::mem::size_of::<FluidScoreParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_score_lanes_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Score Lanes"),
            size: fluid_lanes_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_vel_a_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Vel A"),
            size: fluid_sim_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_vel_b_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Vel B"),
            size: fluid_sim_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_press_a_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Press A"),
            size: fluid_sim_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_press_b_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Press B"),
            size: fluid_sim_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_dye_a_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Dye A"),
            size: fluid_dye_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_dye_b_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Dye B"),
            size: fluid_dye_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_particles_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Particles"),
            size: fluid_particle_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fluid_sparkle_grid_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fluid Sparkle Grid"),
            size: fluid_sparkle_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let fluid_compute_bg0_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Fluid Compute BG0 Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let fluid_compute_bg1_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Fluid Compute BG1 Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        let make_fluid_bg0 = |label: &str,
                              v_in: &wgpu::Buffer,
                              v_out: &wgpu::Buffer,
                              p_in: &wgpu::Buffer,
                              p_out: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &fluid_compute_bg0_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: fluid_score_params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: v_in.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: v_out.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: p_in.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: p_out.as_entire_binding(),
                    },
                ],
            })
        };

        let fluid_compute_bg0_ab = make_fluid_bg0(
            "Fluid Compute BG0 AB",
            &fluid_vel_a_buffer,
            &fluid_vel_b_buffer,
            &fluid_press_a_buffer,
            &fluid_press_b_buffer,
        );
        let fluid_compute_bg0_ba = make_fluid_bg0(
            "Fluid Compute BG0 BA",
            &fluid_vel_b_buffer,
            &fluid_vel_a_buffer,
            &fluid_press_b_buffer,
            &fluid_press_a_buffer,
        );
        let fluid_compute_bg0_proj = make_fluid_bg0(
            "Fluid Compute BG0 Proj",
            &fluid_vel_b_buffer,
            &fluid_vel_a_buffer,
            &fluid_press_a_buffer,
            &fluid_press_b_buffer,
        );

        let make_fluid_bg1 = |label: &str, d_in: &wgpu::Buffer, d_out: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &fluid_compute_bg1_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: d_in.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: d_out.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: fluid_particles_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: fluid_sparkle_grid_buffer.as_entire_binding(),
                    },
                ],
            })
        };

        let fluid_compute_bg1_ab = make_fluid_bg1(
            "Fluid Compute BG1 AB",
            &fluid_dye_a_buffer,
            &fluid_dye_b_buffer,
        );
        let fluid_compute_bg1_ba = make_fluid_bg1(
            "Fluid Compute BG1 BA",
            &fluid_dye_b_buffer,
            &fluid_dye_a_buffer,
        );

        let make_fluid_render_bg = |label: &str, dye_buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &fluid_score_render_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: fluid_score_params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: dye_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: fluid_sparkle_grid_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: fluid_score_lanes_buffer.as_entire_binding(),
                    },
                ],
            })
        };

        let fluid_score_render_bg_a =
            make_fluid_render_bg("Fluid Score Render BG A", &fluid_dye_a_buffer);
        let fluid_score_render_bg_b =
            make_fluid_render_bg("Fluid Score Render BG B", &fluid_dye_b_buffer);

        let fluid_compute_source = resolve_shader_includes(include_str!(
            "../../../../src/shaders/fluid_score_compute.wgsl"
        ));
        let fluid_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Fluid Score Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&fluid_compute_source)),
        });
        let fluid_compute_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Fluid Score Compute Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&fluid_compute_bg0_layout),
                    Some(&fluid_compute_bg1_layout),
                ],
                immediate_size: 0,
            });
        let make_fluid_cp = |label: &str, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&fluid_compute_pipeline_layout),
                module: &fluid_compute_shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            })
        };
        let fluid_init_sim_pipeline = make_fluid_cp("Fluid Init Sim", "cs_init_sim");
        let fluid_init_dye_pipeline = make_fluid_cp("Fluid Init Dye", "cs_init_dye");
        let fluid_init_particles_pipeline =
            make_fluid_cp("Fluid Init Particles", "cs_init_particles");
        let fluid_advect_vel_pipeline = make_fluid_cp("Fluid Advect Vel", "cs_advect_vel_forces");
        let fluid_divergence_pipeline = make_fluid_cp("Fluid Divergence", "cs_divergence");
        let fluid_pressure_red_pipeline = make_fluid_cp("Fluid Pressure Red", "cs_pressure_red");
        let fluid_pressure_black_pipeline =
            make_fluid_cp("Fluid Pressure Black", "cs_pressure_black");
        let fluid_project_pipeline = make_fluid_cp("Fluid Project", "cs_project_and_curl");
        let fluid_advect_dye_pipeline = make_fluid_cp("Fluid Advect Dye", "cs_advect_dye");
        let fluid_particles_pipeline = make_fluid_cp("Fluid Particles", "cs_step_particles");

        // Fire Simulation compute pipelines (ID 6, sharing Fluid2D buffer pool)
        let firesim_compute_source =
            resolve_shader_includes(include_str!("../../../../src/shaders/firesim_compute.wgsl"));
        let firesim_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("FireSim Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&firesim_compute_source)),
        });
        let make_firesim_cp = |label: &str, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&fluid_compute_pipeline_layout),
                module: &firesim_compute_shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            })
        };
        let firesim_advect_vel_pipeline =
            make_firesim_cp("FireSim Advect Vel", "cs_advect_vel_forces");
        let firesim_divergence_pipeline = make_firesim_cp("FireSim Divergence", "cs_divergence");
        let firesim_pressure_red_pipeline =
            make_firesim_cp("FireSim Pressure Red", "cs_pressure_red");
        let firesim_pressure_black_pipeline =
            make_firesim_cp("FireSim Pressure Black", "cs_pressure_black");
        let firesim_project_pipeline = make_firesim_cp("FireSim Project", "cs_project_and_curl");
        let firesim_advect_dye_pipeline = make_firesim_cp("FireSim Advect Dye", "cs_advect_dye");
        let firesim_particles_pipeline = make_firesim_cp("FireSim Particles", "cs_step_particles");

        // Shared 2D fluid effects compute pipelines (IDs 7, 16, 20, 28)
        let fluid_fx_compute_source = resolve_shader_includes(include_str!(
            "../../../../src/shaders/fluid_effects_compute.wgsl"
        ));
        let fluid_fx_compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Fluid Effects Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(&fluid_fx_compute_source)),
        });
        let make_fluid_fx_cp = |label: &str, entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&fluid_compute_pipeline_layout),
                module: &fluid_fx_compute_shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: pipeline_cache_ref,
            })
        };
        let fluid_fx_advect_vel_pipeline =
            make_fluid_fx_cp("FluidFX Advect Vel", "cs_advect_vel_forces");
        let fluid_fx_divergence_pipeline = make_fluid_fx_cp("FluidFX Divergence", "cs_divergence");
        let fluid_fx_pressure_red_pipeline =
            make_fluid_fx_cp("FluidFX Pressure Red", "cs_pressure_red");
        let fluid_fx_pressure_black_pipeline =
            make_fluid_fx_cp("FluidFX Pressure Black", "cs_pressure_black");
        let fluid_fx_project_pipeline = make_fluid_fx_cp("FluidFX Project", "cs_project_and_curl");
        let fluid_fx_advect_dye_pipeline = make_fluid_fx_cp("FluidFX Advect Dye", "cs_advect_dye");
        let fluid_fx_particles_pipeline =
            make_fluid_fx_cp("FluidFX Particles", "cs_step_particles");

        // Bioluminescent Waves bind groups referencing shared Fluid2D velocity & dye buffers
        let biolum_compute_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Biolum Compute Bind Group"),
            layout: &biolum_compute_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: biolum_particles_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: fluid_vel_a_buffer.as_entire_binding(),
                },
            ],
        });
        let make_biolum_render_bg = |label: &str, dye_buf: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &biolum_render_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: biolum_particles_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: dye_buf.as_entire_binding(),
                    },
                ],
            })
        };
        let biolum_render_bg_a = make_biolum_render_bg("Biolum Render BG A", &fluid_dye_a_buffer);
        let biolum_render_bg_b = make_biolum_render_bg("Biolum Render BG B", &fluid_dye_b_buffer);

        // --- 3D Engine Extensions Init ---
        let mut mesh_registry = std::collections::HashMap::new();
        let mut unique_geometries = std::collections::HashSet::new();
        for vis in crate::state::VISUALIZERS {
            if let crate::state::PipelineType::Mesh3D { geometry, .. } = &vis.pipeline_type {
                unique_geometries.insert(geometry.clone());
            }
        }

        for geom in unique_geometries {
            let (vertices, indices) = match &geom {
                crate::state::Geometry::Grid { width, depth } => {
                    let mut vertices = Vec::new();
                    let mut indices = Vec::new();
                    let grid_width = *width;
                    let grid_depth = *depth;
                    for z in 0..=grid_depth {
                        for x in 0..=grid_width {
                            let px = x as f32 - (grid_width as f32) / 2.0;
                            let pz = z as f32 - (grid_depth as f32) / 2.0;
                            vertices.push(Vertex {
                                position: [px, 0.0, pz],
                                normal: [0.0, 1.0, 0.0],
                                tex_coords: [
                                    x as f32 / grid_width as f32,
                                    z as f32 / grid_depth as f32,
                                ],
                            });
                        }
                    }
                    for z in 0..grid_depth {
                        for x in 0..grid_width {
                            let start = z * (grid_width + 1) + x;
                            indices.push(start);
                            indices.push(start + 1);
                            indices.push(start + grid_width + 1);
                            indices.push(start + 1);
                            indices.push(start + grid_width + 2);
                            indices.push(start + grid_width + 1);
                        }
                    }
                    (vertices, indices)
                }
                crate::state::Geometry::UnitQuad => {
                    let mut vertices = Vec::new();
                    let mut indices = Vec::new();
                    let start_idx = 0;
                    vertices.push(Vertex {
                        position: [-0.5, -0.5, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        tex_coords: [0.0, 0.0],
                    });
                    vertices.push(Vertex {
                        position: [0.5, -0.5, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        tex_coords: [1.0, 0.0],
                    });
                    vertices.push(Vertex {
                        position: [0.5, 0.5, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        tex_coords: [1.0, 1.0],
                    });
                    vertices.push(Vertex {
                        position: [-0.5, 0.5, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        tex_coords: [0.0, 1.0],
                    });
                    indices.extend_from_slice(&[
                        start_idx,
                        start_idx + 1,
                        start_idx + 2,
                        start_idx,
                        start_idx + 2,
                        start_idx + 3,
                    ]);
                    (vertices, indices)
                }
                crate::state::Geometry::UnitBox => {
                    let mut vertices = Vec::with_capacity(4);
                    let mut indices = Vec::with_capacity(6);
                    // Front-facing (-Z) quad for instanced 3D bars (eliminates 83% culled back/side faces)
                    let normal = [0.0, 0.0, -1.0];
                    let quad = [
                        [0.5, -0.5, -0.5],
                        [-0.5, -0.5, -0.5],
                        [-0.5, 0.5, -0.5],
                        [0.5, 0.5, -0.5],
                    ];
                    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
                    for (i, pos) in quad.into_iter().enumerate() {
                        vertices.push(Vertex {
                            position: pos,
                            normal,
                            tex_coords: uvs[i],
                        });
                    }
                    indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                    (vertices, indices)
                }
                crate::state::Geometry::NeonRoom => generate_neon_room_mesh(),
                crate::state::Geometry::SynthwaveRacerScene => generate_synthwave_racer_mesh(),
                crate::state::Geometry::VuMeterRack => generate_vumeter_rack_mesh(),
                crate::state::Geometry::GlassLyricsScene => {
                    generate_glass_lyrics_mesh("RUSTTRACKER")
                }
            };

            let vertex_capacity = (vertices.len() * std::mem::size_of::<Vertex>()).max(64) as u64;
            let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("Mesh Vertex Buffer {:?}", geom)),
                size: vertex_capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&vertex_buffer, 0, bytemuck::cast_slice(&vertices));

            let index_capacity = (indices.len() * std::mem::size_of::<u32>()).max(64) as u64;
            let index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("Mesh Index Buffer {:?}", geom)),
                size: index_capacity,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&index_buffer, 0, bytemuck::cast_slice(&indices));
            let index_count = indices.len() as u32;

            mesh_registry.insert(
                geom,
                MeshBuffers {
                    vertex_buffer,
                    index_buffer,
                    vertex_capacity,
                    index_capacity,
                    index_count,
                },
            );
        }

        let initial_lyrics_idx_count = mesh_registry
            .get(&crate::state::Geometry::GlassLyricsScene)
            .map(|m| m.index_count)
            .unwrap_or(0);
        let lyrics_indirect_args_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Lyrics DrawIndexedIndirect Args"),
            size: 20,
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let initial_lyrics_indirect: [u32; 5] = [initial_lyrics_idx_count, 1, 0, 0, 0];
        queue.write_buffer(
            &lyrics_indirect_args_buffer,
            0,
            bytemuck::cast_slice(&initial_lyrics_indirect),
        );

        let camera_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Camera Uniforms"),
            size: std::mem::size_of::<CameraUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Camera Bind Group"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_uniform_buffer.as_entire_binding(),
            }],
        });
        let (lamp_verts, lamp_inds) = generate_lamp_mesh();
        let lamp_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Lamp Vertex Buffer"),
            size: (lamp_verts.len() * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&lamp_vertex_buffer, 0, bytemuck::cast_slice(&lamp_verts));

        let lamp_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Lamp Index Buffer"),
            size: (lamp_inds.len() * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&lamp_index_buffer, 0, bytemuck::cast_slice(&lamp_inds));
        let lamp_index_count = lamp_inds.len() as u32;

        let (biolum_ocean_verts, biolum_ocean_inds) = generate_biolum_ocean_mesh();
        let biolum_ocean_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Biolum Ocean Vertex Buffer"),
            size: (biolum_ocean_verts.len() * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &biolum_ocean_vertex_buffer,
            0,
            bytemuck::cast_slice(&biolum_ocean_verts),
        );

        let biolum_ocean_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Biolum Ocean Index Buffer"),
            size: (biolum_ocean_inds.len() * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &biolum_ocean_index_buffer,
            0,
            bytemuck::cast_slice(&biolum_ocean_inds),
        );
        let biolum_ocean_index_count = biolum_ocean_inds.len() as u32;
        // --- END 3D Engine Extensions Init ---

        let pipeline_cache_path = if pipeline_cache_enabled {
            pipeline_cache_path
        } else {
            None
        };

        let mut engine = Self {
            instance,
            surface: Some(surface),
            device,
            queue,
            adapter_info,
            negotiated_features,
            config,
            size,
            render_pipelines,
            shader_sources,
            fallback_pipeline,
            fallback_pipeline_3d,
            render_pipeline_layout,
            render_pipeline_layout_3d,
            lyrics_render_pipeline_layout_3d,
            pipeline_cache,
            pipeline_cache_path,
            hud_pipeline,
            uniform_buffer,
            waveform_storage_buffer,
            _history_texture: history_texture,
            fire_grid_texture,
            uniform_bind_group,
            egui_renderer,
            query_set,
            query_resolve_buffer,
            query_read_buffer,
            timestamp_period,
            timestamp_mapping_active: false,
            timestamp_map_complete: Arc::new(AtomicBool::new(false)),
            cached_fft_us: None,
            cached_fire_us: None,
            cached_vis_us: None,
            meters_uv_rect: [0.0; 4],
            heatmap_uv_rect: [0.0; 4],
            fire_uv_rect: [0.0; 4],
            track_info_rect: None,
            firesim_advect_vel_pipeline,
            firesim_divergence_pipeline,
            firesim_pressure_red_pipeline,
            firesim_pressure_black_pipeline,
            firesim_project_pipeline,
            firesim_advect_dye_pipeline,
            firesim_particles_pipeline,
            retro_fire_cells: vec![0u8; 320 * 180]
                .into_boxed_slice()
                .try_into()
                .expect("retro_fire_cells fixed size"),
            retro_fire_upload: vec![0.0f32; 1024 * 576],
            retro_fire_rng: 0x12345678,
            retro_fire_accum: 0.0,
            retro_fire_cold_uploaded: false,
            heatmap_row: 0,
            heatmap_compute_pipeline,
            heatmap_bind_group,

            flip_compute_bind_group,
            flip_render_bind_group,

            flip_water_clear_pipeline,
            flip_water_clear_render_pipeline,
            flip_water_p2g_pipeline,
            flip_water_forces_pipeline,
            flip_water_divergence_pipeline,
            flip_water_pressure_0_to_1_pipeline,
            flip_water_pressure_1_to_0_pipeline,
            flip_water_project_pipeline,
            flip_water_g2p_advect_pipeline,
            water_splash_pipeline,
            splash_quad_vertex_buffer,
            splash_quad_index_buffer,
            splash_compact_buffer,
            splash_indirect_args_buffer,
            lyrics_indirect_args_buffer,

            _biolum_particles_buffer: biolum_particles_buffer,
            biolum_compute_pipeline,
            biolum_compute_bind_group,
            biolum_render_bg_a,
            biolum_render_bg_b,
            _biolum_render_pipeline_layout: biolum_render_pipeline_layout,
            biolum_ocean_vertex_buffer,
            biolum_ocean_index_buffer,
            biolum_ocean_index_count,
            biolum_initialized: false,

            resynth_compute_pipeline,
            resynth_bind_group,
            _gpu_spectrum_buffer: gpu_spectrum_buffer,

            acoustic_wave_clear_pipeline,
            acoustic_wave_step_ab_pipeline,
            acoustic_wave_step_ba_pipeline,
            acoustic_smoke_step_ab_pipeline,
            acoustic_smoke_step_ba_pipeline,
            acoustic_wave_compute_bind_group,
            _acoustic_wave_a_buffer: acoustic_wave_a_buffer,
            _acoustic_wave_b_buffer: acoustic_wave_b_buffer,
            acoustic_packed_buffer,
            acoustic_volume_texture,
            _acoustic_smoke_a_buffer: acoustic_smoke_a_buffer,
            _acoustic_smoke_b_buffer: acoustic_smoke_b_buffer,
            acoustic_smoke_packed_buffer,
            acoustic_smoke_texture,
            neon_acoustic_render_pipeline_layout_3d,
            acoustic_render_bind_group,
            acoustic_wave_initialized: false,
            acoustic_smoke_ping: true,

            flip_disc_params_buffer,
            _flip_disc_wave_a_buffer: flip_disc_wave_a_buffer,
            _flip_disc_wave_b_buffer: flip_disc_wave_b_buffer,
            _flip_disc_state_buffer: flip_disc_state_buffer,
            flip_disc_compute_bg_a,
            flip_disc_compute_bg_b,
            flip_disc_init_pipeline,
            flip_disc_wave_pipeline,
            flip_disc_step_pipeline,
            flip_disc_render_pipeline_layout,
            flip_disc_render_bind_group,
            flip_disc_ping: true,
            flip_disc_initialized: false,
            flip_disc_sim: FlipDiscSimState::default(),
            flip_disc_pending_substeps: 0,

            fluid_score_params_buffer,
            fluid_score_lanes_buffer,
            _fluid_vel_a_buffer: fluid_vel_a_buffer,
            _fluid_vel_b_buffer: fluid_vel_b_buffer,
            _fluid_press_a_buffer: fluid_press_a_buffer,
            _fluid_press_b_buffer: fluid_press_b_buffer,
            _fluid_dye_a_buffer: fluid_dye_a_buffer,
            _fluid_dye_b_buffer: fluid_dye_b_buffer,
            _fluid_particles_buffer: fluid_particles_buffer,
            _fluid_sparkle_grid_buffer: fluid_sparkle_grid_buffer,
            fluid_compute_bg0_ab,
            fluid_compute_bg0_ba,
            fluid_compute_bg0_proj,
            fluid_compute_bg1_ab,
            fluid_compute_bg1_ba,
            fluid_init_sim_pipeline,
            fluid_init_dye_pipeline,
            fluid_init_particles_pipeline,
            fluid_advect_vel_pipeline,
            fluid_divergence_pipeline,
            fluid_pressure_red_pipeline,
            fluid_pressure_black_pipeline,
            fluid_project_pipeline,
            fluid_advect_dye_pipeline,
            fluid_particles_pipeline,
            fluid_fx_advect_vel_pipeline,
            fluid_fx_divergence_pipeline,
            fluid_fx_pressure_red_pipeline,
            fluid_fx_pressure_black_pipeline,
            fluid_fx_project_pipeline,
            fluid_fx_advect_dye_pipeline,
            fluid_fx_particles_pipeline,
            fluid_score_render_pipeline_layout,
            fluid_score_render_bg_a,
            fluid_score_render_bg_b,
            fluid_dye_ping: true,
            fluid_score_initialized: false,
            fluid2d_owner_vis_id: None,
            fluid_score_sim: FluidScoreSimState::default(),
            fluid_score_pending_substeps: 0,

            depth_texture_view,

            waveform_history_flat: vec![0.0; 2048 * WAVEFORM_HISTORY_RING_CAP],
            waveform_history_packed: vec![0u32; 1024 * WAVEFORM_HISTORY_RING_CAP],
            tape_timeline_scratch: vec![0.0; 600 * 8],
            video_blur_bind_group_layout,
            video_bind_group_layout,
            video_border_blur_pipeline,
            video_pipeline,
            video_state: None,
            video_repack_scratch: Vec::new(),
            clear_black_pipeline,
            biolum_bg_pipeline: None,
            biolum_ocean_pipeline: None,
            synthwave_sky_pipeline,
            synthwave_pixel_pipeline,
            terrain_sky_pipeline,
            terrain_fx_pipeline,
            terrain_pixel_pipeline,
            racer_sim,
            last_racer_params,
            racer_params_buffer,
            racer_bind_group,
            racer_pipeline_layout,
            racer_rival_mesh,
            racer_rival_pipeline: None,
            racer_fx_pipeline,
            racer_hdr_view,
            racer_bloom_a_view,
            racer_bloom_b_view,
            racer_post_bgl,
            racer_post_sampler,
            racer_post_bg_extract,
            racer_post_bg_v,
            racer_post_bg_h2,
            racer_post_bg_composite,
            racer_bloom_extract_h_pipeline,
            racer_bloom_v_pipeline,
            racer_bloom_h2_pipeline,
            racer_composite_pipeline,
            vumeters_bg_pipeline,

            pending_uniforms: None,
            cached_meta_path: String::new(),
            cached_file_dir: String::new(),
            cached_file_len: None,
            last_acquire_instant: None,

            camera_uniform_buffer,
            camera_bind_group,
            mesh_registry,
            lamp_vertex_buffer,
            lamp_index_buffer,
            lamp_index_count,
            lamp_pipeline,
            frame_count: 0,
            last_history_cam_z: 0.0f64,
            smooth_time: 0.0f64,
            play_time: 0.0f64,
            smooth_audio_seconds: 0.0f64,
            last_raw_state_seconds: 0.0f64,
            smooth_dt: 1.0f64 / 60.0f64,
            last_history_push_count: 0,
            time_since_last_push: 0.0,
            measured_push_interval: 1.0f64 / 144.0f64,
            vu_needle_angles: vec![0.0; 32],
            vu_needle_velocities: vec![0.0; 32],
            channel_phases: [0.0; 32],
            neon_spatial_env: [0.0; 16],
            vu_prev_active_segments: [0; 32],
            vu_segment_glows: [[0.0; 30]; 32],
            vu_prev_num_channels: 0,
            last_uploaded_push_count: u64::MAX,
            last_uploaded_vis_width: 0,
            last_uploaded_vis_id: u32::MAX,
            last_uploaded_hist_len: 0,
            waveform_ring_head: 0,
            waveform_ring_base: 0,
            lyric_slam_timer: 0.0,
            last_lyric_line_idx: None,
            current_lyric_mesh_text: "RUSTTRACKER".to_string(),
            fire_intensity: 0.0,
            splash_cache: SplashCache::default(),
            stats_cache: StatsDisplayCache::default(),
            is_game_mode: crate::state::is_steam_game_mode(),
            last_steps_to_fill: 0,
            last_aspect_ratio: size.width as f32 / size.height.max(1) as f32,
        };
        engine.ensure_visualizer_pipeline(0);
        engine
    }

    fn create_racer_targets_and_bgs(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        post_bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        params_buffer: &wgpu::Buffer,
    ) -> (
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::TextureView,
        wgpu::BindGroup,
        wgpu::BindGroup,
        wgpu::BindGroup,
        wgpu::BindGroup,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        let hw = (w / 2).max(1);
        let hh = (h / 2).max(1);

        let make_rt = |label: &str, tw: u32, th: u32| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: tw,
                        height: th,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };

        let hdr_view = make_rt("Racer HDR Color Target", w, h);
        let bloom_a_view = make_rt("Racer Bloom A Target", hw, hh);
        let bloom_b_view = make_rt("Racer Bloom B Target", hw, hh);

        let make_bg = |label: &str, src: &wgpu::TextureView, bloom: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: post_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(src),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(bloom),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: params_buffer.as_entire_binding(),
                    },
                ],
            })
        };

        let bg_extract = make_bg("Racer Post BG Extract+H", &hdr_view, &hdr_view);
        let bg_v = make_bg("Racer Post BG V", &bloom_a_view, &hdr_view);
        let bg_h2 = make_bg("Racer Post BG H2", &bloom_b_view, &hdr_view);
        let bg_composite = make_bg("Racer Post BG Composite", &hdr_view, &bloom_a_view);

        (
            hdr_view,
            bloom_a_view,
            bloom_b_view,
            bg_extract,
            bg_v,
            bg_h2,
            bg_composite,
        )
    }

    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.size = new_size;
            self.config.width = new_size.width.max(1);
            self.config.height = new_size.height.max(1);
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }

            let depth_texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Depth Texture"),
                size: wgpu::Extent3d {
                    width: self.config.width.max(1),
                    height: self.config.height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.depth_texture_view =
                depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

            let (
                racer_hdr_view,
                racer_bloom_a_view,
                racer_bloom_b_view,
                racer_post_bg_extract,
                racer_post_bg_v,
                racer_post_bg_h2,
                racer_post_bg_composite,
            ) = Self::create_racer_targets_and_bgs(
                &self.device,
                self.config.width,
                self.config.height,
                &self.racer_post_bgl,
                &self.racer_post_sampler,
                &self.racer_params_buffer,
            );
            self.racer_hdr_view = racer_hdr_view;
            self.racer_bloom_a_view = racer_bloom_a_view;
            self.racer_bloom_b_view = racer_bloom_b_view;
            self.racer_post_bg_extract = racer_post_bg_extract;
            self.racer_post_bg_v = racer_post_bg_v;
            self.racer_post_bg_h2 = racer_post_bg_h2;
            self.racer_post_bg_composite = racer_post_bg_composite;
        }
    }

    pub fn suspend_surface(&mut self) {
        eprintln!("[RustTracker Engine] Suspending surface...");
        self.surface = None;
    }

    pub fn resume_surface(&mut self, window: Arc<Window>) {
        let size = window.inner_size();
        eprintln!(
            "[RustTracker Engine] Resuming surface with size: {:?}",
            size
        );
        match self.instance.create_surface(window) {
            Ok(surface) => {
                self.surface = Some(surface);
                self.resize(size);
                eprintln!("[RustTracker Engine] Surface successfully resumed and configured!");
            }
            Err(e) => {
                eprintln!(
                    "[RustTracker Engine] Failed to create resumed surface: {:?}",
                    e
                );
            }
        }
    }

    /// Extracts inter-channel phase relationships, spectral centroid oscillator phase, and
    /// 3 orbiting 3D object stem coordinates into the 32-float `channel_phases` uniform block
    /// used by Acoustic Wave Chamber (`id == 31` Neon Acoustic Studio).
    #[allow(clippy::too_many_arguments)]
    pub fn extract_acoustic_wave_phases(
        phases_out: &mut [f32; 32],
        raw_audio_channels: &[Vec<f32>],
        spectrum_data: &[f32],
        spatial_channels: &[f32; 16],
        num_spatial_channels: u32,
        frame_dt: f32,
        is_playing: bool,
        play_time_s: f32,
    ) {
        use std::f32::consts::{PI, TAU};
        let dt = frame_dt.clamp(0.0005, 0.05);
        let phi_alpha = (dt * 24.0).clamp(0.15, 0.65);

        // 1. Choose active reference channel (prefer Ch 0 / Left if active)
        let ch_limit = raw_audio_channels.len().min(16);
        let tail_rms_sq = |samples: &[f32], n: usize| -> f32 {
            let start = samples.len().saturating_sub(n);
            let slice = &samples[start..];
            if slice.is_empty() {
                return 0.0;
            }
            let mean = slice.iter().sum::<f32>() / slice.len() as f32;
            slice.iter().map(|&s| (s - mean) * (s - mean)).sum::<f32>()
        };

        let mut ref_idx = 0usize;
        if ch_limit > 0 {
            if tail_rms_sq(&raw_audio_channels[0], 256) < 1e-7 {
                let mut best_e = 1e-7;
                for (i, buf) in raw_audio_channels.iter().take(ch_limit).enumerate() {
                    let e = tail_rms_sq(buf, 256);
                    if e > best_e {
                        best_e = e;
                        ref_idx = i;
                    }
                }
            }

            let ref_buf = &raw_audio_channels[ref_idx];
            let n = ref_buf.len().min(256);
            if n >= 4 {
                let ref_slice = &ref_buf[ref_buf.len() - n..];
                let ref_mean = ref_slice.iter().sum::<f32>() / n as f32;
                let mut ref_c = [0.0f32; 256];
                let mut d_ref = [0.0f32; 256];
                let mut e_ref = 0.0f32;
                let mut e_dref = 0.0f32;
                for k in 0..n {
                    let v = ref_slice[k] - ref_mean;
                    ref_c[k] = v;
                    e_ref += v * v;
                    let dv = if k == 0 {
                        ref_slice[1] - ref_slice[0]
                    } else if k + 1 == n {
                        ref_slice[n - 1] - ref_slice[n - 2]
                    } else {
                        0.5 * (ref_slice[k + 1] - ref_slice[k - 1])
                    };
                    d_ref[k] = dv;
                    e_dref += dv * dv;
                }

                for (c, buf) in raw_audio_channels.iter().take(ch_limit).enumerate() {
                    if c == ref_idx {
                        phases_out[c] = 0.0;
                        continue;
                    }
                    if buf.len() >= n && e_ref > 1e-7 {
                        let ch_slice = &buf[buf.len() - n..];
                        let ch_mean = ch_slice.iter().sum::<f32>() / n as f32;
                        let mut e_c = 0.0f32;
                        let mut dot_i = 0.0f32;
                        let mut dot_q = 0.0f32;
                        for k in 0..n {
                            let cv = ch_slice[k] - ch_mean;
                            e_c += cv * cv;
                            dot_i += cv * ref_c[k];
                            dot_q += cv * d_ref[k];
                        }
                        if e_c > 1e-7 {
                            let i_norm = dot_i / (e_c * e_ref).sqrt();
                            let q_norm = if e_dref > 1e-10 {
                                dot_q / (e_c * e_dref).sqrt()
                            } else {
                                0.0
                            };
                            let target_phi = q_norm.atan2(i_norm);
                            let delta = (target_phi - phases_out[c] + PI).rem_euclid(TAU) - PI;
                            let next_phi = phases_out[c] + delta * phi_alpha;
                            phases_out[c] = (next_phi + PI).rem_euclid(TAU) - PI;
                        } else {
                            phases_out[c] *= 1.0 - (dt * 4.0).clamp(0.0, 0.5);
                        }
                    } else {
                        phases_out[c] *= 1.0 - (dt * 4.0).clamp(0.0, 0.5);
                    }
                }
            }
        }
        for slot in &mut phases_out[ch_limit..16] {
            *slot *= 1.0 - (dt * 4.0).clamp(0.0, 0.5);
        }

        // 2. Spectral centroid -> f_vis [16] and wrap-safe continuous base_osc [17]
        let mut weighted_bin = 0.0f32;
        let mut total_mag = 0.0f32;
        let max_scan = spectrum_data.len().min(96);
        for (bin, &mag) in spectrum_data.iter().enumerate().take(max_scan).skip(1) {
            let m = mag.max(0.0);
            weighted_bin += (bin as f32) * m;
            total_mag += m;
        }
        let target_f_vis = if total_mag > 1e-3 {
            let centroid = weighted_bin / total_mag;
            (centroid.ln_1p() / 96.0f32.ln_1p()).clamp(0.0, 1.0)
        } else {
            0.35
        };
        let f_alpha = (dt * 8.0).clamp(0.05, 0.40);
        phases_out[16] += (target_f_vis - phases_out[16]) * f_alpha;
        if is_playing {
            let omega = 28.0 + 14.0 * phases_out[16].clamp(0.0, 1.0);
            phases_out[17] = (phases_out[17] + dt * omega).rem_euclid(TAU);
        }

        // 3. Three dynamic 3D object / stem monopoles [18..30] with <=2-decimal time factors
        let slice_avg = |start: usize, end: usize, norm: f32, max_cap: f32| -> f32 {
            let lo = start.min(spectrum_data.len());
            let hi = end.min(spectrum_data.len());
            if hi <= lo {
                return 0.0;
            }
            let sum: f32 = spectrum_data[lo..hi].iter().copied().sum();
            (sum / ((hi - lo) as f32 * norm)).clamp(0.0, max_cap)
        };
        let obj0_e_raw = slice_avg(26, 80, 35.0, 0.85);
        let obj1_e_raw = slice_avg(8, 26, 45.0, 0.85);
        let obj2_e_raw = slice_avg(2, 8, 55.0, 0.85);
        let bass_kick_raw = slice_avg(1, 6, 65.0, 1.0);

        let e_alpha = (dt * 14.0).clamp(0.08, 0.55);
        phases_out[18] = (play_time_s * 0.45).sin() * 4.8;
        phases_out[19] = 2.2 + (play_time_s * 0.28).cos() * 1.3;
        phases_out[20] = (play_time_s * 0.36).cos() * 4.2;
        phases_out[21] += (obj0_e_raw - phases_out[21]) * e_alpha;

        phases_out[22] = -(play_time_s * 0.32).cos() * 3.6;
        phases_out[23] = 1.0 + (play_time_s * 0.52).sin() * 1.1;
        phases_out[24] = (play_time_s * 0.41).sin() * 3.8;
        phases_out[25] += (obj1_e_raw - phases_out[25]) * e_alpha;

        phases_out[26] = (play_time_s * 0.24).sin() * 3.2;
        phases_out[27] = 0.1 + (play_time_s * 0.38).sin().abs() * 1.2;
        phases_out[28] = -(play_time_s * 0.29).cos() * 3.4;
        phases_out[29] += (obj2_e_raw - phases_out[29]) * e_alpha;

        // 4. Bass transient follower [30] and master simulation intensity [31]
        let kick_alpha = if bass_kick_raw > phases_out[30] {
            (dt * 28.0).clamp(0.2, 0.85)
        } else {
            (dt * 7.0).clamp(0.04, 0.25)
        };
        phases_out[30] += (bass_kick_raw - phases_out[30]) * kick_alpha;

        let active_sp = (num_spatial_channels as usize).clamp(1, 16);
        let sp_peak = spatial_channels[..active_sp]
            .iter()
            .copied()
            .fold(0.0f32, f32::max);
        let sim_target =
            (sp_peak * 0.85 + (obj0_e_raw + obj1_e_raw + bass_kick_raw) * 0.20).clamp(0.0, 1.0);
        let sim_alpha = (dt * 10.0).clamp(0.05, 0.45);
        phases_out[31] += (sim_target - phases_out[31]) * sim_alpha;
    }

    /// Asymmetric attack/release envelope smoothing for Neon Acoustic Studio speaker motion.
    pub fn step_neon_speaker_envelopes(
        envelopes: &mut [f32; 16],
        targets: &[f32; 16],
        frame_dt: f32,
    ) {
        let dt = frame_dt.clamp(0.0005, 0.05);
        let alpha_up = 1.0 - (-dt / 0.032).exp();
        let alpha_down = 1.0 - (-dt / 0.140).exp();
        for (env, &raw_target) in envelopes.iter_mut().zip(targets.iter()) {
            let target = raw_target.clamp(0.0, 1.0);
            let alpha = if target > *env { alpha_up } else { alpha_down };
            let next = *env + (target - *env) * alpha;
            *env = if next < 1e-4 && target <= 1e-4 {
                0.0
            } else {
                next
            };
        }
    }

    pub fn clear_video_state(&mut self) {
        self.video_state = None;
        self.vu_prev_active_segments = [0; 32];
        self.vu_segment_glows = [[0.0; 30]; 32];
        self.vu_prev_num_channels = 0;
        self.channel_phases = [0.0; 32];
        self.neon_spatial_env = [0.0; 16];
        self.acoustic_wave_initialized = false;
        self.biolum_initialized = false;
        self.cached_meta_path.clear();
    }

    pub fn has_video_stream(&self) -> bool {
        self.video_state.is_some()
    }

    /// Advances the EMA-smoothed frame delta and modular host clock `smooth_time`,
    /// returning the clamped frame delta for animation integrators.
    pub(crate) fn step_smooth_frame_time(
        smooth_dt: &mut f64,
        smooth_time: &mut f64,
        dt: f32,
    ) -> f32 {
        let alpha = 0.03f64;
        *smooth_dt = *smooth_dt * (1.0 - alpha) + (dt as f64).clamp(0.001, 0.1) * alpha;
        *smooth_time = (*smooth_time + *smooth_dt).rem_euclid(HOST_TIME_WRAP_PERIOD_SECS);
        (*smooth_dt as f32).clamp(0.0005, 0.1)
    }

    /// Extracts true source-ordered `[L, R]` VU levels, handling tracker layouts where
    /// `channel_vus` is `[L_Peak, Track1..N, R_Peak]` and `spatial_channels` holds tracks.
    fn extract_stereo_lr_pair(state: &AppState) -> [f32; 2] {
        if state.tracker_channels.is_some() && state.channel_vus.len() >= 2 {
            [
                state.channel_vus[0],
                state.channel_vus[state.channel_vus.len() - 1],
            ]
        } else {
            let l = state.channel_vus.first().copied().unwrap_or(0.0);
            let r = state.channel_vus.get(1).copied().unwrap_or(l);
            [l, r]
        }
    }
}

#[cfg(test)]
mod tests;
