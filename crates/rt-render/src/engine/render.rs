use super::*;

impl VulkanEngine {
    #[allow(clippy::type_complexity)]
    pub fn render(
        &mut self,
        window: &winit::window::Window,
        egui_ctx: &egui::Context,
        egui_state: &mut egui_winit::State,
        state: &AppState,
        file_dialog: &mut egui_file_dialog::FileDialog,
        gamepad_events: Vec<egui::Event>,
    ) -> Result<
        (
            Vec<EngineAction>,
            f32,
            f32,
            Option<f32>,
            Option<f32>,
            Option<f32>,
            f32,
            f32,
            f32,
            f32,
        ),
        wgpu::SurfaceStatus,
    > {
        let physical_size = window.inner_size();
        if physical_size.width > 0 && physical_size.height > 0 && physical_size != self.size {
            self.resize(physical_size);
        }
        if self.surface.is_none() {
            return Err(wgpu::SurfaceStatus::Lost);
        }

        let mut fft_shader_time_us = self.cached_fft_us;
        let mut fire_shader_time_us = self.cached_fire_us;
        let mut vis_shader_time_us = self.cached_vis_us;

        // NON-BLOCKING timestamp readback: poll without waiting, check if mapping completed
        if self.timestamp_mapping_active {
            // Non-blocking poll to process any completed GPU work
            let _ = self.device.poll(wgpu::PollType::Poll);

            if self.timestamp_map_complete.load(Ordering::Acquire)
                && let Some(read_buffer) = &self.query_read_buffer
            {
                let slice = read_buffer.slice(..);
                if let Ok(data) = slice.get_mapped_range() {
                    let mut ts = [0u64; 6];
                    for (dst, &bytes) in ts.iter_mut().zip(data.as_chunks::<8>().0) {
                        *dst = u64::from_le_bytes(bytes);
                    }

                    let [fft_start, fft_end, fire_start, fire_end, vis_start, vis_end] = ts;
                    if fft_end > fft_start {
                        let elapsed_ns = (fft_end - fft_start) as f32 * self.timestamp_period;
                        fft_shader_time_us = Some(elapsed_ns / 1_000.0);
                        self.cached_fft_us = fft_shader_time_us;
                    }

                    if fire_end > fire_start {
                        let elapsed_ns = (fire_end - fire_start) as f32 * self.timestamp_period;
                        fire_shader_time_us = Some(elapsed_ns / 1_000.0);
                        self.cached_fire_us = fire_shader_time_us;
                    }

                    if vis_end > vis_start {
                        let elapsed_ns = (vis_end - vis_start) as f32 * self.timestamp_period;
                        vis_shader_time_us = Some(elapsed_ns / 1_000.0);
                        self.cached_vis_us = vis_shader_time_us;
                    }

                    drop(data);
                }
                read_buffer.unmap();
                self.timestamp_mapping_active = false;
            }
            // If mapping not yet complete, we use cached values from last successful read
        }

        // Process egui UI
        let ui_start = std::time::Instant::now();
        let mut raw_input = egui_state.take_egui_input(window);
        if (state.hovered_file.is_some() || !raw_input.hovered_files.is_empty())
            && let Some([x, y]) = state.drag_cursor_pos
        {
            raw_input
                .events
                .push(egui::Event::PointerMoved(egui::pos2(x, y)));
        }
        raw_input.events.extend(gamepad_events);
        let mut central_rect = egui::Rect::from_min_max(
            Default::default(),
            egui::pos2(self.config.width as f32, self.config.height as f32),
        );
        let mut engine_actions: Vec<EngineAction> = Vec::new();

        let mut out_meters_rect = None;
        let mut out_fire_rect = None;
        let mut out_heatmap_rect = None;
        let mut out_track_info_rect = None;
        let mut out_top_panel_rect = None;
        let mut out_video_rect = None;

        let vis_name = crate::state::VISUALIZERS
            .get(state.current_visualizer_idx)
            .map(|v| v.name)
            .unwrap_or("Unknown");

        let mut video_info_str = None;
        if let Some(vs) = &self.video_state {
            use std::fmt::Write as _;
            let cs = match vs.color_space {
                9 | 10 => "HDR BT.2020",
                5 | 6 => "SD BT.601",
                _ => "HD BT.709",
            };
            let cr = match vs.color_range {
                2 => "Full Range",
                _ => "Limited Range",
            };
            let (disp_w, disp_h) = if vs.rotation == 90 || vs.rotation == 270 {
                (vs.height, vs.width)
            } else {
                (vs.width, vs.height)
            };
            let disp_bits = if vs.bit_depth == 16 { 10 } else { vs.bit_depth };
            let mut info = String::with_capacity(64);
            let _ = write!(info, "{}x{}", disp_w, disp_h);
            if state.stats.video_fps > 0.0 {
                if (state.stats.video_fps - state.stats.video_fps.round()).abs() < 0.05 {
                    let _ = write!(info, " @ {:.0} fps", state.stats.video_fps.round());
                } else {
                    let _ = write!(info, " @ {:.2} fps", state.stats.video_fps);
                }
            }
            let _ = write!(info, " | {} {}-bit {}", cs, disp_bits, cr);
            if !state.stats.video_hw_decoder.is_empty() {
                let _ = write!(info, " | {}", state.stats.video_hw_decoder);
            }
            video_info_str = Some(info);
        }

        let mut full_output = egui_ctx.run_ui(raw_input, |ctx| {
            self.build_ui_overlay(
                ctx,
                state,
                file_dialog,
                UiOverlayContext {
                    central_rect: &mut central_rect,
                    engine_actions: &mut engine_actions,
                    out_meters_rect: &mut out_meters_rect,
                    out_fire_rect: &mut out_fire_rect,
                    out_heatmap_rect: &mut out_heatmap_rect,
                    out_track_info_rect: &mut out_track_info_rect,
                    out_top_panel_rect: &mut out_top_panel_rect,
                    out_video_rect: &mut out_video_rect,
                    vis_name,
                    video_info_str: &video_info_str,
                },
            );
        });

        self.track_info_rect = out_track_info_rect.map(|r| [r.min.x, r.min.y, r.max.x, r.max.y]);

        let scale = egui_ctx.pixels_per_point();
        let w = self.config.width as f32;
        let h = self.config.height as f32;

        if let Some(r) = out_meters_rect {
            self.meters_uv_rect = [
                (r.min.x * scale) / w,
                (r.min.y * scale) / h,
                (r.max.x * scale) / w,
                (r.max.y * scale) / h,
            ];
        } else {
            self.meters_uv_rect = [0.0; 4];
        }

        if let Some(r) = out_fire_rect {
            self.fire_uv_rect = [
                (r.min.x * scale) / w,
                (r.min.y * scale) / h,
                (r.max.x * scale) / w,
                (r.max.y * scale) / h,
            ];
        } else {
            self.fire_uv_rect = [0.0; 4];
        }

        if let Some(r) = out_heatmap_rect {
            self.heatmap_uv_rect = [
                (r.min.x * scale) / w,
                (r.min.y * scale) / h,
                (r.max.x * scale) / w,
                (r.max.y * scale) / h,
            ];
        } else {
            self.heatmap_uv_rect = [0.0; 4];
        }

        egui_state.handle_platform_output(window, full_output.platform_output);
        let mut clipped_primitives =
            egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        if !state.file_loaded {
            clipped_primitives.insert(
                0,
                self.splash_cache.build_combined_bg_primitive(
                    egui_ctx,
                    central_rect,
                    self.smooth_time as f32,
                ),
            );
        }

        let ui_elapsed = ui_start.elapsed().as_micros() as f32;
        let phase_egui_layout_us = ui_elapsed; // Egui layout now accurately measures only UI logic and tessellation

        for (id, image_deltas) in full_output.textures_delta.set.drain() {
            for image_delta in &image_deltas {
                self.egui_renderer
                    .update_texture(&self.device, &self.queue, id, image_delta);
            }
        }
        let textures_to_free = std::mem::take(&mut full_output.textures_delta.free);

        // Acquire swapchain image AFTER CPU UI layout & tessellation ("Late Swapchain Acquire")
        // so Egui layout overlaps with the previous frame's GPU execution and VSync fence wait,
        // and GPU command submission happens immediately after VSync unblocks.
        let surface_start = std::time::Instant::now();
        let surface = self.surface.as_ref().ok_or(wgpu::SurfaceStatus::Lost)?;
        let output = surface.get_current_texture();
        let surface_texture = match output {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost => return Err(wgpu::SurfaceStatus::Lost),
            wgpu::CurrentSurfaceTexture::Outdated => return Err(wgpu::SurfaceStatus::Outdated),
            wgpu::CurrentSurfaceTexture::Timeout => return Err(wgpu::SurfaceStatus::Timeout),
            _ => return Err(wgpu::SurfaceStatus::Lost),
        };
        static BENCH_FRAMES_ENV_SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if cfg!(windows)
            && is_vsync_present_mode(self.config.present_mode)
            && crate::state::BENCH_FRAMES_OVERRIDE.load(Ordering::Relaxed) == 0
            && !*BENCH_FRAMES_ENV_SET.get_or_init(|| std::env::var_os("BENCH_FRAMES").is_some())
        {
            // In windowed mode over a lower-FPS VRR game, DWM FLIP_DISCARD can occasionally
            // recycle a queued backbuffer early and signal the waitable swapchain semaphore
            // before the display's physical minimum refresh period (1 / target_fps) has elapsed.
            // Clamp early wakeups to the monitor's max refresh rate ceiling (e.g. 144 Hz = 6.944 ms).
            let min_frame_time =
                std::time::Duration::from_secs_f32(1.0 / (state.target_fps.clamp(30, 500) as f32));
            if let Some(last_acq) = self.last_acquire_instant {
                let target_instant = last_acq + min_frame_time;
                let now = std::time::Instant::now();
                if target_instant > now {
                    let rem = target_instant - now;
                    let spin_margin = std::time::Duration::from_micros(1500);
                    if rem > spin_margin {
                        std::thread::sleep(rem - spin_margin);
                    }
                    while std::time::Instant::now() < target_instant {
                        std::hint::spin_loop();
                    }
                }
            }
            self.last_acquire_instant = Some(std::time::Instant::now());
        } else {
            self.last_acquire_instant = None;
        }
        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let phase_surface_us = surface_start.elapsed().as_micros() as f32;

        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: egui_ctx.pixels_per_point(),
        };
        let render_start = std::time::Instant::now();

        let scale_factor = egui_ctx.pixels_per_point();
        let vp_x =
            ((central_rect.min.x * scale_factor).clamp(0.0, self.config.width as f32)).round();
        let vp_y =
            ((central_rect.min.y * scale_factor).clamp(0.0, self.config.height as f32)).round();
        let max_w = (self.config.width as f32 - vp_x).max(1.0);
        let vp_w = ((central_rect.width() * scale_factor).clamp(1.0, max_w)).round();
        let max_h = (self.config.height as f32 - vp_y).max(1.0);
        let vp_h = ((central_rect.height() * scale_factor).clamp(1.0, max_h)).round();

        let is_portrait = self.config.width < self.config.height;
        let is_video_active = state.file_loaded
            && self.video_state.is_some()
            && (state.video_mode > 0
                || (is_portrait && state.mobile_hud_tab == crate::state::MobileHudTab::Video));

        let mut v_vp_x = 0.0;
        let mut v_vp_y = 0.0;
        let mut v_vp_w = self.config.width as f32;
        let mut v_vp_h = self.config.height as f32;

        if state.file_loaded && is_video_active {
            let target_rect = if state.video_mode == 3 {
                None // mode 3: full screen
            } else if is_portrait && state.mobile_hud_tab == crate::state::MobileHudTab::Video {
                out_video_rect
            } else if state.video_mode == 1 {
                out_track_info_rect
            } else if state.video_mode == 2 {
                out_video_rect.or(out_top_panel_rect)
            } else {
                None // mode 3: full screen
            };

            if let Some(r) = target_rect {
                v_vp_x = ((r.min.x * scale_factor).clamp(0.0, self.config.width as f32)).round();
                v_vp_y = ((r.min.y * scale_factor).clamp(0.0, self.config.height as f32)).round();
                let max_w = (self.config.width as f32 - v_vp_x).max(1.0);
                v_vp_w = ((r.width() * scale_factor).clamp(1.0, max_w)).round();
                let max_h = (self.config.height as f32 - v_vp_y).max(1.0);
                v_vp_h = ((r.height() * scale_factor).clamp(1.0, max_h)).round();
            }
        }

        if state.file_loaded {
            let mode_idx = state
                .current_visualizer_idx
                .min(self.render_pipelines.len() - 1);
            self.ensure_visualizer_pipeline(mode_idx);

            let aspect = vp_w / vp_h.max(1.0);
            self.last_aspect_ratio = aspect;

            if let Some(mut uniforms) = self.pending_uniforms.take() {
                uniforms.ui_meters_rect = self.meters_uv_rect;
                uniforms.ui_heatmap_rect = self.heatmap_uv_rect;
                uniforms.ui_fire_rect = self.fire_uv_rect;
                uniforms.aspect_ratio = aspect;
                self.queue
                    .write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[uniforms]));
            }

            let vis_def = &crate::state::VISUALIZERS[state.current_visualizer_idx];
            if matches!(
                vis_def.pipeline_type,
                crate::state::PipelineType::Mesh3D { .. }
            ) {
                // Adapt FOV when aspect ratio is square or portrait (< 1.0) so 3D scenes fit without horizontal clipping
                let is_room_vis = state.visualizer_mode == 31;
                let racer_time = wrap_host_phase_time(self.play_time);
                let active_racer_cam = types::synthwave_racer_auto_camera(self.play_time);
                let terrain_cam = if state.visualizer_mode == 13 {
                    Some(types::compute_synthwave_terrain_camera(
                        racer_time,
                        aspect,
                        self.last_racer_params.audio_bands[0],
                    ))
                } else {
                    None
                };
                let racer_cam = if state.visualizer_mode == 14 {
                    let (eye, target, up, base_cam_fov) =
                        types::compute_synthwave_racer_camera(racer_time, aspect, active_racer_cam);
                    let fov_surge = (self.last_racer_params.car_wheels[3] * 3.8
                        + self.last_racer_params.audio_bands[1] * 2.2)
                        .clamp(0.0, 5.5);
                    Some((eye, target, up, base_cam_fov + fov_surge))
                } else {
                    None
                };
                let base_fov = if is_room_vis {
                    64.0_f32.to_radians()
                } else if let Some((_, _, _, fov_deg)) = terrain_cam.or(racer_cam) {
                    fov_deg.to_radians()
                } else {
                    48.0_f32.to_radians()
                };
                let fov_y = if state.visualizer_mode == 19
                    || state.visualizer_mode == 23
                    || state.visualizer_mode == 29
                {
                    base_fov
                } else if state.visualizer_mode == 13 && aspect < 1.35 {
                    (base_fov.to_degrees() * (1.35 / aspect.clamp(0.70, 1.35)))
                        .min(76.0)
                        .to_radians()
                } else if aspect < 1.0 {
                    (base_fov / aspect.clamp(0.65, 1.0)).min(if is_room_vis {
                        85.0_f32.to_radians()
                    } else {
                        75.0_f32.to_radians()
                    })
                } else {
                    base_fov
                };
                let proj = glam::camera::rh::proj::opengl::perspective(fov_y, aspect, 0.1, 1000.0);
                let cam_view = if state.visualizer_mode == 20 {
                    let (eye, target, up) =
                        compute_biolum_camera(self.play_time, state.biolum_top_down);
                    glam::camera::rh::view::look_at_mat4(eye, target, up)
                } else if let Some((eye, target, up, _)) = terrain_cam.or(racer_cam) {
                    glam::camera::rh::view::look_at_mat4(eye, target, up)
                } else if state.visualizer_mode == 19 {
                    let vu_t = ((aspect - 0.85) / 0.40).clamp(0.0, 1.0);
                    let vu_smooth = vu_t * vu_t * (3.0 - 2.0 * vu_t);
                    let cam_z = ((12.0 + 1.5 * vu_smooth) / aspect).clamp(6.2, 22.0);
                    glam::camera::rh::view::look_at_mat4(
                        glam::Vec3::new(0.0, 0.0, cam_z),
                        glam::Vec3::new(0.0, 0.0, 0.0),
                        glam::Vec3::new(0.0, 1.0, 0.0),
                    )
                } else if state.visualizer_mode == 23 {
                    let lyrics_scale = (2.2 / aspect).max(1.0);
                    let eye_y = 0.45 + 0.95 * lyrics_scale;
                    let eye_z = 4.2 * lyrics_scale;
                    glam::camera::rh::view::look_at_mat4(
                        glam::Vec3::new(0.0, eye_y, eye_z),
                        glam::Vec3::new(0.0, 0.45, 0.0),
                        glam::Vec3::new(0.0, 1.0, 0.0),
                    )
                } else if state.visualizer_mode == 31 {
                    let (cam_eye, cam_target) = compute_neon_acoustic_studio_camera(self.play_time);
                    glam::camera::rh::view::look_at_mat4(cam_eye, cam_target, glam::Vec3::Y)
                } else if state.visualizer_mode == 29 {
                    glam::camera::rh::view::look_at_mat4(
                        glam::Vec3::new(0.0, 0.0, -6.5),
                        glam::Vec3::new(0.0, 0.0, 20.0),
                        glam::Vec3::new(0.0, 1.0, 0.0),
                    )
                } else {
                    glam::camera::rh::view::look_at_mat4(
                        glam::Vec3::new(0.0, 1.5, -2.0),
                        glam::Vec3::new(0.0, 1.5, 0.0),
                        glam::Vec3::new(0.0, 1.0, 0.0),
                    )
                };
                let camera_uniforms = CameraUniforms {
                    view_matrix: cam_view.to_cols_array_2d(),
                    proj_matrix: proj.to_cols_array_2d(),
                };
                self.queue.write_buffer(
                    &self.camera_uniform_buffer,
                    0,
                    bytemuck::cast_slice(&[camera_uniforms]),
                );
                if let Some((eye, _, _, fov_deg)) = terrain_cam {
                    let is_eclipse =
                        state.terrain_mode == crate::state::SynthwaveTerrainMode::SolarEclipse;
                    self.last_racer_params.cam_pos = [eye.x, eye.y, eye.z, fov_deg];
                    self.last_racer_params.flags = [
                        racer_time,
                        state.terrain_mode as u32 as f32,
                        if is_eclipse { 0.44 } else { 0.36 },
                        aspect,
                    ];
                    self.queue.write_buffer(
                        &self.racer_params_buffer,
                        0,
                        bytemuck::cast_slice(&[self.last_racer_params]),
                    );
                } else if let Some((eye, _, _, fov_deg)) = racer_cam {
                    self.last_racer_params.cam_pos = [eye.x, eye.y, eye.z, fov_deg];
                    self.last_racer_params.flags[0] = racer_time;
                    self.last_racer_params.flags[1] = active_racer_cam as u32 as f32;
                    self.queue.write_buffer(
                        &self.racer_params_buffer,
                        0,
                        bytemuck::cast_slice(&[self.last_racer_params]),
                    );
                }
            }

            if is_video_active && let Some(vs) = &mut self.video_state {
                let chroma_layout_u32 = vs.chroma_layout.shader_code();
                let params = VideoParams {
                    color_space: vs.color_space,
                    color_range: vs.color_range,
                    bit_depth: vs.bit_depth,
                    color_trc: vs.color_trc,
                    viewport_width: v_vp_w,
                    viewport_height: v_vp_h,
                    video_width: vs.width as f32,
                    video_height: vs.height as f32,
                    rotation: vs.rotation,
                    chroma_layout: chroma_layout_u32,
                    _pad2: 0.0,
                    _pad3: 0.0,
                };
                let params_bytes: [u8; std::mem::size_of::<VideoParams>()] = bytemuck::cast(params);
                if vs.last_uploaded_params != Some(params_bytes) {
                    self.queue.write_buffer(&vs.params_buffer, 0, &params_bytes);
                    vs.last_uploaded_params = Some(params_bytes);
                }
            }
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Render Encoder"),
            });

        // Pre-blur video borders at quarter resolution ONLY when a new decoded video frame
        // (generation) or color metadata arrives, eliminating 93 per-pixel fetches every refresh.
        if state.file_loaded
            && is_video_active
            && let Some(vs) = &mut self.video_state
        {
            let chroma_layout_u32 = vs.chroma_layout.shader_code();
            let color_key = (
                vs.color_space,
                vs.color_range,
                vs.bit_depth,
                vs.color_trc,
                chroma_layout_u32,
            );
            if vs.blurred_generation != vs.frame_generation || vs.blurred_color_key != color_key {
                const VIDEO_BLUR_CLEAR_COLOR: wgpu::Color = wgpu::Color::BLACK;
                let mut blur_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Video Quarter-Res Border Blur Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &vs.border_blur_view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(VIDEO_BLUR_CLEAR_COLOR),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                blur_pass.set_pipeline(&self.video_border_blur_pipeline);
                blur_pass.set_bind_group(0, &vs.blur_bind_group, &[]);
                blur_pass.draw(0..3, 0..1);
                drop(blur_pass);
                vs.blurred_generation = vs.frame_generation;
                vs.blurred_color_key = color_key;
            }
        }

        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_descriptor,
        );

        let is_bench =
            crate::state::BENCH_FRAMES_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed) > 0;
        let should_start_mapping = state.file_loaded
            && (state.show_stats || is_bench)
            && !self.timestamp_mapping_active
            && self.query_set.is_some();
        let active_query_set = if should_start_mapping {
            self.query_set.as_ref()
        } else {
            None
        };

        // GPU compute passes (skipped when paused and idle so paused frames do minimal GPU work)
        if state.file_loaded {
            let vis_def = &crate::state::VISUALIZERS[state.current_visualizer_idx];
            let need_heatmap_or_resynth =
                !state.is_paused || self.last_steps_to_fill > 0 || active_query_set.is_some();
            if need_heatmap_or_resynth {
                let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Heatmap & Resynth Compute Pass"),
                    timestamp_writes: active_query_set.map(|qs| wgpu::ComputePassTimestampWrites {
                        query_set: qs,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                });
                compute_pass.set_pipeline(&self.heatmap_compute_pipeline);
                compute_pass.set_bind_group(0, Some(&self.heatmap_bind_group), &[]);
                compute_pass.dispatch_workgroups(1, 1, 1); // 256x1x1 threads

                if vis_def.requires_resynth && !state.is_paused {
                    compute_pass.set_pipeline(&self.resynth_compute_pipeline);
                    compute_pass.set_bind_group(0, Some(&self.resynth_bind_group), &[]);
                    compute_pass.dispatch_workgroups(32, 2, 1); // 512/16=32, 32/16=2
                }
            }

            let mut sim_timestamp_written = false;
            let mut take_sim_timestamps = || {
                if sim_timestamp_written {
                    None
                } else {
                    active_query_set.map(|qs| {
                        sim_timestamp_written = true;
                        wgpu::ComputePassTimestampWrites {
                            query_set: qs,
                            beginning_of_pass_write_index: Some(2),
                            end_of_pass_write_index: Some(3),
                        }
                    })
                }
            };

            if !state.is_paused && vis_def.requires_flip_water {
                let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Acoustic FLIP Water Compute"),
                    timestamp_writes: take_sim_timestamps(),
                });
                compute_pass.set_pipeline(&self.flip_water_clear_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(512, 1, 1);

                compute_pass.set_pipeline(&self.flip_water_clear_render_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(1024, 1, 1);

                compute_pass.set_pipeline(&self.flip_water_p2g_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(256, 1, 1);

                compute_pass.set_pipeline(&self.flip_water_forces_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(512, 1, 1);

                compute_pass.set_pipeline(&self.flip_water_divergence_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(512, 1, 1);

                for _ in 0..8 {
                    compute_pass.set_pipeline(&self.flip_water_pressure_0_to_1_pipeline);
                    compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                    compute_pass.dispatch_workgroups(512, 1, 1);

                    compute_pass.set_pipeline(&self.flip_water_pressure_1_to_0_pipeline);
                    compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                    compute_pass.dispatch_workgroups(512, 1, 1);
                }

                compute_pass.set_pipeline(&self.flip_water_project_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(512, 1, 1);

                compute_pass.set_pipeline(&self.flip_water_g2p_advect_pipeline);
                compute_pass.set_bind_group(0, Some(&self.flip_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(256, 1, 1);
                drop(compute_pass);

                if vis_def.id == 23 {
                    encoder.copy_buffer_to_buffer(
                        &self.splash_compact_buffer,
                        0,
                        &self.splash_indirect_args_buffer,
                        0,
                        20,
                    );
                }
            }

            // Shared 2D Stable Fluids compute pass (IDs 6, 7, 16, 20, 28, 33).
            // Runs before biolum_compute_pipeline so ID 20 particles read fresh fluid_vel_a_buffer.
            let uses_fluid2d = matches!(vis_def.id, 6 | 7 | 16 | 20 | 28 | 33);
            let should_step_fluid2d = !state.is_paused
                || !self.fluid_score_initialized
                || (vis_def.id == 6 && self.fire_intensity > 0.001);
            if uses_fluid2d && should_step_fluid2d {
                let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Shared Stable Fluids 2D Compute"),
                    timestamp_writes: take_sim_timestamps(),
                });
                if !self.fluid_score_initialized {
                    compute_pass.set_pipeline(&self.fluid_init_sim_pipeline);
                    compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ab), &[]);
                    compute_pass.set_bind_group(1, Some(&self.fluid_compute_bg1_ab), &[]);
                    compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);
                    compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ba), &[]);
                    compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);

                    compute_pass.set_pipeline(&self.fluid_init_dye_pipeline);
                    compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ab), &[]);
                    compute_pass.set_bind_group(1, Some(&self.fluid_compute_bg1_ab), &[]);
                    compute_pass.dispatch_workgroups(FLUID_DYE_WG_X, FLUID_DYE_WG_Y, 1);
                    compute_pass.set_bind_group(1, Some(&self.fluid_compute_bg1_ba), &[]);
                    compute_pass.dispatch_workgroups(FLUID_DYE_WG_X, FLUID_DYE_WG_Y, 1);

                    compute_pass.set_pipeline(&self.fluid_init_particles_pipeline);
                    compute_pass.set_bind_group(1, Some(&self.fluid_compute_bg1_ab), &[]);
                    compute_pass.dispatch_workgroups(FLUID_PARTICLE_WG, 1, 1);

                    self.fluid_dye_ping = true;
                    self.fluid_score_initialized = true;
                }
                if !state.is_paused || (vis_def.id == 6 && self.fire_intensity > 0.001) {
                    let (p_adv_vel, p_div, p_red, p_blk, p_proj, p_adv_dye, p_part) =
                        match vis_def.id {
                            33 => (
                                &self.fluid_advect_vel_pipeline,
                                &self.fluid_divergence_pipeline,
                                &self.fluid_pressure_red_pipeline,
                                &self.fluid_pressure_black_pipeline,
                                &self.fluid_project_pipeline,
                                &self.fluid_advect_dye_pipeline,
                                &self.fluid_particles_pipeline,
                            ),
                            6 => (
                                &self.firesim_advect_vel_pipeline,
                                &self.firesim_divergence_pipeline,
                                &self.firesim_pressure_red_pipeline,
                                &self.firesim_pressure_black_pipeline,
                                &self.firesim_project_pipeline,
                                &self.firesim_advect_dye_pipeline,
                                &self.firesim_particles_pipeline,
                            ),
                            _ => (
                                &self.fluid_fx_advect_vel_pipeline,
                                &self.fluid_fx_divergence_pipeline,
                                &self.fluid_fx_pressure_red_pipeline,
                                &self.fluid_fx_pressure_black_pipeline,
                                &self.fluid_fx_project_pipeline,
                                &self.fluid_fx_advect_dye_pipeline,
                                &self.fluid_fx_particles_pipeline,
                            ),
                        };
                    let substeps = self.fluid_score_pending_substeps.clamp(1, 2);
                    for _ in 0..substeps {
                        let bg1_cur = if self.fluid_dye_ping {
                            &self.fluid_compute_bg1_ab
                        } else {
                            &self.fluid_compute_bg1_ba
                        };

                        compute_pass.set_pipeline(p_adv_vel);
                        compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ab), &[]);
                        compute_pass.set_bind_group(1, Some(bg1_cur), &[]);
                        compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);

                        compute_pass.set_pipeline(p_div);
                        compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ba), &[]);
                        compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);

                        compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ba), &[]);
                        for _ in 0..14 {
                            compute_pass.set_pipeline(p_red);
                            compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);
                            compute_pass.set_pipeline(p_blk);
                            compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);
                        }

                        compute_pass.set_pipeline(p_proj);
                        compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_proj), &[]);
                        compute_pass.dispatch_workgroups(FLUID_SIM_WG_X, FLUID_SIM_WG_Y, 1);

                        compute_pass.set_pipeline(p_adv_dye);
                        compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ab), &[]);
                        compute_pass.set_bind_group(1, Some(bg1_cur), &[]);
                        compute_pass.dispatch_workgroups(FLUID_DYE_WG_X, FLUID_DYE_WG_Y, 1);

                        if vis_def.id != 33 {
                            compute_pass.set_pipeline(p_part);
                            compute_pass.set_bind_group(0, Some(&self.fluid_compute_bg0_ab), &[]);
                            compute_pass.set_bind_group(1, Some(bg1_cur), &[]);
                            compute_pass.dispatch_workgroups(FLUID_PARTICLE_WG, 1, 1);
                        }

                        self.fluid_dye_ping = !self.fluid_dye_ping;
                    }
                }
            }

            if vis_def.id == 20 && (!state.is_paused || !self.biolum_initialized) {
                let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Bioluminescence Waves Sim Compute"),
                    timestamp_writes: take_sim_timestamps(),
                });
                compute_pass.set_pipeline(&self.biolum_compute_pipeline);
                compute_pass.set_bind_group(0, Some(&self.biolum_compute_bind_group), &[]);
                compute_pass.dispatch_workgroups(BIOLUM_WORKGROUPS, 1, 1);
                self.biolum_initialized = true;
            }

            if vis_def.id == 32 && (!state.is_paused || !self.flip_disc_initialized) {
                let mut compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Mechanical Flip-Disc Compute"),
                    timestamp_writes: take_sim_timestamps(),
                });
                if !self.flip_disc_initialized {
                    compute_pass.set_pipeline(&self.flip_disc_init_pipeline);
                    compute_pass.set_bind_group(0, Some(&self.flip_disc_compute_bg_a), &[]);
                    compute_pass.dispatch_workgroups(
                        FLIP_DISC_WORKGROUPS_X,
                        FLIP_DISC_WORKGROUPS_Y,
                        1,
                    );
                    compute_pass.set_bind_group(0, Some(&self.flip_disc_compute_bg_b), &[]);
                    compute_pass.dispatch_workgroups(
                        FLIP_DISC_WORKGROUPS_X,
                        FLIP_DISC_WORKGROUPS_Y,
                        1,
                    );
                    self.flip_disc_ping = true;
                    self.flip_disc_initialized = true;
                }
                if !state.is_paused {
                    let substeps = self.flip_disc_pending_substeps.min(2);
                    for _ in 0..substeps {
                        compute_pass.set_pipeline(&self.flip_disc_wave_pipeline);
                        let bg = if self.flip_disc_ping {
                            &self.flip_disc_compute_bg_a
                        } else {
                            &self.flip_disc_compute_bg_b
                        };
                        compute_pass.set_bind_group(0, Some(bg), &[]);
                        compute_pass.dispatch_workgroups(
                            FLIP_DISC_WORKGROUPS_X,
                            FLIP_DISC_WORKGROUPS_Y,
                            1,
                        );
                        self.flip_disc_ping = !self.flip_disc_ping;
                    }
                    let disc_bg = if self.flip_disc_ping {
                        &self.flip_disc_compute_bg_a
                    } else {
                        &self.flip_disc_compute_bg_b
                    };
                    compute_pass.set_pipeline(&self.flip_disc_step_pipeline);
                    compute_pass.set_bind_group(0, Some(disc_bg), &[]);
                    compute_pass.dispatch_workgroups(
                        FLIP_DISC_WORKGROUPS_X,
                        FLIP_DISC_WORKGROUPS_Y,
                        1,
                    );
                }
            }

            if vis_def.requires_acoustic_waves && state.room_volume_smoke {
                let needs_clear = !self.acoustic_wave_initialized;
                if needs_clear || !state.is_paused {
                    {
                        let mut compute_pass =
                            encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                                label: Some("Acoustic Wave Chamber Compute"),
                                timestamp_writes: take_sim_timestamps(),
                            });
                        compute_pass.set_bind_group(
                            0,
                            Some(&self.acoustic_wave_compute_bind_group),
                            &[],
                        );
                        if needs_clear {
                            compute_pass.set_pipeline(&self.acoustic_wave_clear_pipeline);
                            compute_pass.dispatch_workgroups(8, 8, 16);
                            self.acoustic_wave_initialized = true;
                            self.acoustic_smoke_ping = true;
                        }
                        if !state.is_paused {
                            compute_pass.set_pipeline(&self.acoustic_wave_step_ab_pipeline);
                            compute_pass.dispatch_workgroups(8, 8, 16);
                            compute_pass.set_pipeline(&self.acoustic_wave_step_ba_pipeline);
                            compute_pass.dispatch_workgroups(8, 8, 16);
                            compute_pass.set_pipeline(if self.acoustic_smoke_ping {
                                &self.acoustic_smoke_step_ab_pipeline
                            } else {
                                &self.acoustic_smoke_step_ba_pipeline
                            });
                            compute_pass.dispatch_workgroups(8, 8, 16);
                            self.acoustic_smoke_ping = !self.acoustic_smoke_ping;
                        }
                    }
                    encoder.copy_buffer_to_texture(
                        wgpu::TexelCopyBufferInfo {
                            buffer: &self.acoustic_packed_buffer,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(64 * 4),
                                rows_per_image: Some(32),
                            },
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.acoustic_volume_texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: 64,
                            height: 32,
                            depth_or_array_layers: 64,
                        },
                    );
                    encoder.copy_buffer_to_texture(
                        wgpu::TexelCopyBufferInfo {
                            buffer: &self.acoustic_smoke_packed_buffer,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(64 * 4),
                                rows_per_image: Some(32),
                            },
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.acoustic_smoke_texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: 64,
                            height: 32,
                            depth_or_array_layers: 64,
                        },
                    );
                }
            }

            if !sim_timestamp_written && let Some(qs) = active_query_set {
                encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Dummy Sim Pass"),
                    timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                        query_set: qs,
                        beginning_of_pass_write_index: Some(2),
                        end_of_pass_write_index: Some(3),
                    }),
                });
            }
        }

        let is_mesh_3d = state.file_loaded
            && matches!(
                crate::state::VISUALIZERS[state.current_visualizer_idx].pipeline_type,
                crate::state::PipelineType::Mesh3D { .. }
            );

        // If a 3D mesh visualizer is active, run its depth-buffered pass first, then overlay 2D HUD + Egui
        // without depth attachment. Otherwise (2D visualizers or Splash), execute a SINGLE swapchain render pass
        // with no depth attachment for minimal GPU overhead.
        if is_mesh_3d {
            let vis_def = &crate::state::VISUALIZERS[state.current_visualizer_idx];
            let mode_idx = state
                .current_visualizer_idx
                .min(self.render_pipelines.len() - 1);
            if (vis_def.id == 14
                && state.racer_mode == crate::state::SynthwaveRacerMode::OutRunPixel)
                || (vis_def.id == 13
                    && state.terrain_mode == crate::state::SynthwaveTerrainMode::RetroPixel)
            {
                let is_terrain = vis_def.id == 13;
                let mut pixel_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(if is_terrain {
                        "Terrain Retro Pixel Pass"
                    } else {
                        "Racer OutRun Pixel Pass"
                    }),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(APP_DEFAULT_BG_CLEAR_COLOR),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: active_query_set.map(|qs| wgpu::RenderPassTimestampWrites {
                        query_set: qs,
                        beginning_of_pass_write_index: Some(4),
                        end_of_pass_write_index: Some(5),
                    }),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pixel_pass.set_viewport(vp_x, vp_y, vp_w, vp_h, 0.0, 1.0);
                pixel_pass.set_scissor_rect(vp_x as u32, vp_y as u32, vp_w as u32, vp_h as u32);
                pixel_pass.set_pipeline(if is_terrain {
                    &self.terrain_pixel_pipeline
                } else {
                    &self.synthwave_pixel_pipeline
                });
                pixel_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pixel_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                pixel_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                pixel_pass.draw(0..3, 0..1);
            } else if vis_def.id == 14 || vis_def.id == 13 {
                // Shared 5-pass HDR + additive FX + half-res bloom + composite pipeline (IDs 13 & 14)
                const RACER_HDR_CLEAR_COLOR: wgpu::Color = wgpu::Color::BLACK;
                let is_terrain = vis_def.id == 13;
                {
                    let mut racer_hdr_pass =
                        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some(if is_terrain {
                                "Terrain HDR 3D Pass"
                            } else {
                                "Racer HDR 3D Pass"
                            }),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &self.racer_hdr_view,
                                resolve_target: None,
                                depth_slice: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(RACER_HDR_CLEAR_COLOR),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: Some(
                                wgpu::RenderPassDepthStencilAttachment {
                                    view: &self.depth_texture_view,
                                    depth_ops: Some(wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(1.0),
                                        store: wgpu::StoreOp::Store,
                                    }),
                                    stencil_ops: None,
                                },
                            ),
                            timestamp_writes: active_query_set.map(|qs| {
                                wgpu::RenderPassTimestampWrites {
                                    query_set: qs,
                                    beginning_of_pass_write_index: Some(4),
                                    end_of_pass_write_index: None,
                                }
                            }),
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });

                    racer_hdr_pass.set_viewport(vp_x, vp_y, vp_w, vp_h, 0.0, 1.0);
                    racer_hdr_pass.set_scissor_rect(
                        vp_x as u32,
                        vp_y as u32,
                        vp_w as u32,
                        vp_h as u32,
                    );

                    // Sky
                    racer_hdr_pass.set_pipeline(if is_terrain {
                        &self.terrain_sky_pipeline
                    } else {
                        &self.synthwave_sky_pipeline
                    });
                    racer_hdr_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                    racer_hdr_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                    racer_hdr_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                    racer_hdr_pass.draw(0..3, 0..1);

                    // Primary 3D mesh (120×120 canyon grid for ID 13; car + highway + scenery for ID 14)
                    if let Some(vis_pipeline) = self.render_pipelines[mode_idx].as_ref() {
                        racer_hdr_pass.set_pipeline(vis_pipeline);
                    }
                    racer_hdr_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                    racer_hdr_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                    racer_hdr_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                    if let crate::state::PipelineType::Mesh3D {
                        geometry,
                        instances,
                    } = &vis_def.pipeline_type
                        && let Some(mesh) = self.mesh_registry.get(geometry)
                    {
                        racer_hdr_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        racer_hdr_pass.set_index_buffer(
                            mesh.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        racer_hdr_pass.draw_indexed(0..mesh.index_count, 0, 0..*instances);
                    }

                    if is_terrain {
                        // Streetlamps (16 instances)
                        racer_hdr_pass.set_pipeline(&self.lamp_pipeline);
                        racer_hdr_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                        racer_hdr_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                        racer_hdr_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                        racer_hdr_pass.set_vertex_buffer(0, self.lamp_vertex_buffer.slice(..));
                        racer_hdr_pass.set_index_buffer(
                            self.lamp_index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        racer_hdr_pass.draw_indexed(0..self.lamp_index_count, 0, 0..16);

                        // Additive HDR FX quads (lamp cones, god-rays, embers)
                        racer_hdr_pass.set_pipeline(&self.terrain_fx_pipeline);
                        racer_hdr_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                        racer_hdr_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                        racer_hdr_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                        racer_hdr_pass
                            .draw(0..RACER_FX_VERTICES_PER_QUAD, 0..TERRAIN_FX_INSTANCE_COUNT);
                    } else {
                        // Rival coupes
                        if let Some(rival_pipe) = &self.racer_rival_pipeline {
                            racer_hdr_pass.set_pipeline(rival_pipe);
                            racer_hdr_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                            racer_hdr_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                            racer_hdr_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                            racer_hdr_pass.set_vertex_buffer(
                                0,
                                self.racer_rival_mesh.vertex_buffer.slice(..),
                            );
                            racer_hdr_pass.set_index_buffer(
                                self.racer_rival_mesh.index_buffer.slice(..),
                                wgpu::IndexFormat::Uint32,
                            );
                            racer_hdr_pass.draw_indexed(
                                0..self.racer_rival_mesh.index_count,
                                0,
                                0..RACER_RIVAL_COUNT as u32,
                            );
                        }

                        // Additive HDR FX quads
                        racer_hdr_pass.set_pipeline(&self.racer_fx_pipeline);
                        racer_hdr_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                        racer_hdr_pass.set_bind_group(1, &self.camera_bind_group, &[]);
                        racer_hdr_pass.set_bind_group(2, &self.racer_bind_group, &[]);
                        racer_hdr_pass
                            .draw(0..RACER_FX_VERTICES_PER_QUAD, 0..RACER_FX_INSTANCE_COUNT);
                    }
                }

                // Pass 2: Bloom Extract + H
                {
                    let mut bp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Racer Bloom Extract+H"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.racer_bloom_a_view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(RACER_HDR_CLEAR_COLOR),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    bp.set_pipeline(&self.racer_bloom_extract_h_pipeline);
                    bp.set_bind_group(0, &self.racer_post_bg_extract, &[]);
                    bp.draw(0..3, 0..1);
                }

                // Pass 3: Bloom V
                {
                    let mut bp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Racer Bloom V"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.racer_bloom_b_view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(RACER_HDR_CLEAR_COLOR),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    bp.set_pipeline(&self.racer_bloom_v_pipeline);
                    bp.set_bind_group(0, &self.racer_post_bg_v, &[]);
                    bp.draw(0..3, 0..1);
                }

                // Pass 4: Bloom H2
                {
                    let mut bp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Racer Bloom H2"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.racer_bloom_a_view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(RACER_HDR_CLEAR_COLOR),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    bp.set_pipeline(&self.racer_bloom_h2_pipeline);
                    bp.set_bind_group(0, &self.racer_post_bg_h2, &[]);
                    bp.draw(0..3, 0..1);
                }

                // Pass 5: Composite onto swapchain
                {
                    let mut comp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(if is_terrain {
                            "Terrain Composite Pass"
                        } else {
                            "Racer Composite Pass"
                        }),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(APP_DEFAULT_BG_CLEAR_COLOR),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: active_query_set.map(|qs| {
                            wgpu::RenderPassTimestampWrites {
                                query_set: qs,
                                beginning_of_pass_write_index: None,
                                end_of_pass_write_index: Some(5),
                            }
                        }),
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    comp.set_viewport(0.0, 0.0, w, h, 0.0, 1.0);
                    comp.set_scissor_rect(vp_x as u32, vp_y as u32, vp_w as u32, vp_h as u32);
                    comp.set_pipeline(&self.racer_composite_pipeline);
                    comp.set_bind_group(0, &self.racer_post_bg_composite, &[]);
                    comp.draw(0..3, 0..1);
                }
            } else {
                let mut render_pass_3d = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("3D Visualizer Render Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(APP_DEFAULT_BG_CLEAR_COLOR),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth_texture_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: active_query_set.map(|qs| wgpu::RenderPassTimestampWrites {
                        query_set: qs,
                        beginning_of_pass_write_index: Some(4),
                        end_of_pass_write_index: Some(5),
                    }),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                render_pass_3d.set_viewport(vp_x, vp_y, vp_w, vp_h, 0.0, 1.0);
                render_pass_3d.set_scissor_rect(vp_x as u32, vp_y as u32, vp_w as u32, vp_h as u32);

                if vis_def.id == 20 {
                    let biolum_bg = if self.fluid_dye_ping {
                        &self.biolum_render_bg_a
                    } else {
                        &self.biolum_render_bg_b
                    };
                    if let Some(bg_pipe) = &self.biolum_bg_pipeline {
                        render_pass_3d.set_pipeline(bg_pipe);
                        render_pass_3d.set_bind_group(0, &self.uniform_bind_group, &[]);
                        render_pass_3d.set_bind_group(1, &self.camera_bind_group, &[]);
                        render_pass_3d.draw(0..3, 0..1);
                    }
                    if let Some(ocean_pipe) = &self.biolum_ocean_pipeline {
                        render_pass_3d.set_pipeline(ocean_pipe);
                        render_pass_3d.set_bind_group(0, &self.uniform_bind_group, &[]);
                        render_pass_3d.set_bind_group(1, &self.camera_bind_group, &[]);
                        render_pass_3d.set_bind_group(2, biolum_bg, &[]);
                        render_pass_3d
                            .set_vertex_buffer(0, self.biolum_ocean_vertex_buffer.slice(..));
                        render_pass_3d.set_index_buffer(
                            self.biolum_ocean_index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        render_pass_3d.draw_indexed(0..self.biolum_ocean_index_count, 0, 0..1);
                    }
                } else if vis_def.id == 19 {
                    render_pass_3d.set_pipeline(&self.vumeters_bg_pipeline);
                    render_pass_3d.set_bind_group(0, &self.uniform_bind_group, &[]);
                    render_pass_3d.draw(0..3, 0..1);
                } else if vis_def.id != 13 && vis_def.id != 29 && vis_def.id != 31 {
                    render_pass_3d.set_pipeline(&self.clear_black_pipeline);
                    render_pass_3d.draw(0..3, 0..1);
                }

                if let Some(vis_pipeline) = self.render_pipelines[mode_idx].as_ref() {
                    render_pass_3d.set_pipeline(vis_pipeline);
                }
                render_pass_3d.set_bind_group(0, &self.uniform_bind_group, &[]);

                if let crate::state::PipelineType::Mesh3D {
                    geometry,
                    instances,
                } = &vis_def.pipeline_type
                {
                    if vis_def.id == 23 {
                        render_pass_3d.set_bind_group(1, &self.flip_render_bind_group, &[]);
                        render_pass_3d.set_bind_group(2, &self.camera_bind_group, &[]);
                    } else {
                        render_pass_3d.set_bind_group(1, &self.camera_bind_group, &[]);
                        if vis_def.id == 20 {
                            let biolum_bg = if self.fluid_dye_ping {
                                &self.biolum_render_bg_a
                            } else {
                                &self.biolum_render_bg_b
                            };
                            render_pass_3d.set_bind_group(2, biolum_bg, &[]);
                        } else if vis_def.id == 31 {
                            render_pass_3d.set_bind_group(2, &self.acoustic_render_bind_group, &[]);
                        }
                    }
                    if let Some(mesh) = self.mesh_registry.get(geometry) {
                        render_pass_3d.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        render_pass_3d.set_index_buffer(
                            mesh.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        if vis_def.id == 23 {
                            render_pass_3d
                                .draw_indexed_indirect(&self.lyrics_indirect_args_buffer, 0);
                        } else {
                            render_pass_3d.draw_indexed(0..mesh.index_count, 0, 0..*instances);
                        }
                    }

                    if vis_def.id == 23 {
                        render_pass_3d.set_pipeline(&self.water_splash_pipeline);
                        render_pass_3d
                            .set_vertex_buffer(0, self.splash_quad_vertex_buffer.slice(..));
                        render_pass_3d.set_index_buffer(
                            self.splash_quad_index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        render_pass_3d.draw_indexed_indirect(&self.splash_indirect_args_buffer, 0);
                    }
                }
            }
        }

        {
            let mut render_pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Main Render Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: if is_mesh_3d {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(APP_DEFAULT_BG_CLEAR_COLOR)
                            },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: if is_mesh_3d {
                        None
                    } else {
                        active_query_set.map(|qs| wgpu::RenderPassTimestampWrites {
                            query_set: qs,
                            beginning_of_pass_write_index: Some(4),
                            end_of_pass_write_index: Some(5),
                        })
                    },
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();

            if state.file_loaded {
                if !is_mesh_3d {
                    let mode_idx = state
                        .current_visualizer_idx
                        .min(self.render_pipelines.len() - 1);

                    render_pass.set_viewport(vp_x, vp_y, vp_w, vp_h, 0.0, 1.0);
                    render_pass.set_scissor_rect(
                        vp_x as u32,
                        vp_y as u32,
                        vp_w as u32,
                        vp_h as u32,
                    );

                    if let Some(vis_pipeline) = self.render_pipelines[mode_idx].as_ref() {
                        render_pass.set_pipeline(vis_pipeline);
                    }
                    render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                    if crate::state::VISUALIZERS[mode_idx].id == 32 {
                        render_pass.set_bind_group(1, &self.flip_disc_render_bind_group, &[]);
                    } else if matches!(crate::state::VISUALIZERS[mode_idx].id, 6 | 7 | 16 | 28 | 33)
                    {
                        let fluid_bg = if self.fluid_dye_ping {
                            &self.fluid_score_render_bg_a
                        } else {
                            &self.fluid_score_render_bg_b
                        };
                        render_pass.set_bind_group(1, fluid_bg, &[]);
                    }
                    render_pass.draw(0..3, 0..1);
                }

                if is_video_active {
                    render_pass.set_viewport(v_vp_x, v_vp_y, v_vp_w, v_vp_h, 0.0, 1.0);
                    render_pass.set_scissor_rect(
                        v_vp_x as u32,
                        v_vp_y as u32,
                        v_vp_w as u32,
                        v_vp_h as u32,
                    );

                    if let Some(vs) = &self.video_state {
                        render_pass.set_pipeline(&self.video_pipeline);
                        render_pass.set_bind_group(0, &vs.bind_group, &[]);
                        render_pass.draw(0..3, 0..1);
                    }
                }

                if state.show_hud
                    && state.video_mode != 3
                    && (out_meters_rect.is_some()
                        || out_heatmap_rect.is_some()
                        || out_fire_rect.is_some())
                {
                    render_pass.set_viewport(
                        0.0,
                        0.0,
                        self.config.width as f32,
                        self.config.height as f32,
                        0.0,
                        1.0,
                    );
                    render_pass.set_pipeline(&self.hud_pipeline);
                    render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);

                    let mut draw_rect = |r: Option<egui::Rect>| {
                        if let Some(rect) = r {
                            let x = ((rect.min.x * scale_factor)
                                .clamp(0.0, self.config.width as f32))
                            .round() as u32;
                            let y = ((rect.min.y * scale_factor)
                                .clamp(0.0, self.config.height as f32))
                            .round() as u32;

                            let w = if x < self.config.width {
                                let max_w = self.config.width - x;
                                ((rect.width() * scale_factor).round() as u32).clamp(1, max_w)
                            } else {
                                0
                            };

                            let h = if y < self.config.height {
                                let max_h = self.config.height - y;
                                ((rect.height() * scale_factor).round() as u32).clamp(1, max_h)
                            } else {
                                0
                            };

                            if w > 0 && h > 0 {
                                render_pass.set_scissor_rect(x, y, w, h);
                                render_pass.draw(0..3, 0..1);
                            }
                        }
                    };

                    draw_rect(out_meters_rect);
                    draw_rect(out_heatmap_rect);
                    draw_rect(out_fire_rect);
                }

                render_pass.set_viewport(
                    0.0,
                    0.0,
                    self.config.width as f32,
                    self.config.height as f32,
                    0.0,
                    1.0,
                );
                render_pass.set_scissor_rect(0, 0, self.config.width, self.config.height);
            }

            if !clipped_primitives.is_empty() {
                self.egui_renderer.render(
                    &mut render_pass,
                    &clipped_primitives,
                    &screen_descriptor,
                );
            }
        }

        // Resolve timestamp queries into the resolve buffer, then copy to the read buffer.
        // ONLY do this when stats are visible and no mapping is pending.
        if should_start_mapping
            && let (Some(qs), Some(res_buf), Some(read_buf)) = (
                &self.query_set,
                &self.query_resolve_buffer,
                &self.query_read_buffer,
            )
        {
            encoder.resolve_query_set(qs, 0..6, res_buf, 0);
            encoder.copy_buffer_to_buffer(res_buf, 0, read_buf, 0, 48);
        }

        static CAPTURE_ENV: std::sync::OnceLock<(Option<u32>, u32, bool)> =
            std::sync::OnceLock::new();
        let &(env_bench_frames, capture_count, env_capture_enabled) =
            CAPTURE_ENV.get_or_init(|| {
                let bf = std::env::var("BENCH_FRAMES")
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok());
                let cc = std::env::var("CAPTURE_FRAMES_COUNT")
                    .ok()
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(1);
                let cap = std::env::var("CAPTURE_FRAME").is_ok();
                (bf, cc, cap)
            });

        let bench_override = crate::state::BENCH_FRAMES_OVERRIDE.load(Ordering::Relaxed);
        let capture_frame = if bench_override > 0 {
            bench_override.saturating_sub(1)
        } else if let Some(bf) = env_bench_frames {
            bf.saturating_sub(1)
        } else {
            180
        };
        let capture_start = if capture_count > 1 {
            capture_frame.saturating_sub(capture_count.saturating_sub(1))
        } else {
            capture_frame
        };
        let do_capture = env_capture_enabled
            && self.frame_count >= capture_start
            && self.frame_count <= capture_frame;

        let mut readback_buffer = None;
        if do_capture {
            let bpr = (self.config.width * 4 + 255) & !255;
            let rb = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Readback"),
                size: (bpr * self.config.height) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &surface_texture.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &rb,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(bpr),
                        rows_per_image: Some(self.config.height),
                    },
                },
                wgpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                },
            );
            readback_buffer = Some(rb);
        }

        let command_buffer = encoder.finish();
        let phase_encode_us = render_start.elapsed().as_micros() as f32;
        let submit_start = std::time::Instant::now();

        self.queue.submit(std::iter::once(command_buffer));

        // Start async timestamp mapping AFTER submit (non-blocking)
        if should_start_mapping && let Some(read_buf) = &self.query_read_buffer {
            let flag = self.timestamp_map_complete.clone();
            flag.store(false, Ordering::Release);
            let slice = read_buf.slice(..);
            slice.map_async(wgpu::MapMode::Read, move |result| {
                if result.is_ok() {
                    flag.store(true, Ordering::Release);
                }
            });
            self.timestamp_mapping_active = true;
        }

        if let Some(rb) = readback_buffer {
            let slice = rb.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |v| {
                let _ = tx.send(v);
            });
            if self
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                })
                .is_ok()
                && rx.recv().is_ok_and(|res| res.is_ok())
                && let Ok(data) = slice.get_mapped_range()
            {
                let bpr = (self.config.width * 4 + 255) & !255;
                let is_bgra = matches!(
                    self.config.format,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                );
                let is_rgb10a2 = matches!(
                    self.config.format,
                    wgpu::TextureFormat::Rgb10a2Unorm | wgpu::TextureFormat::Rgb10a2Uint
                );
                let mut img = image::RgbaImage::new(self.config.width, self.config.height);
                for y in 0..self.config.height {
                    for x in 0..self.config.width {
                        let offset = (y * bpr + x * 4) as usize;
                        let (r, g, b) = if is_rgb10a2 {
                            let packed = u32::from_le_bytes([
                                data[offset],
                                data[offset + 1],
                                data[offset + 2],
                                data[offset + 3],
                            ]);
                            let r10 = packed & 0x3FF;
                            let g10 = (packed >> 10) & 0x3FF;
                            let b10 = (packed >> 20) & 0x3FF;
                            ((r10 >> 2) as u8, (g10 >> 2) as u8, (b10 >> 2) as u8)
                        } else if is_bgra {
                            (data[offset + 2], data[offset + 1], data[offset])
                        } else {
                            (data[offset], data[offset + 1], data[offset + 2])
                        };
                        img.put_pixel(x, y, image::Rgba([r, g, b, 255])); // Ignore A to force fully opaque screenshot
                    }
                }
                let base_capture_path =
                    std::env::var("CAPTURE_PATH").unwrap_or_else(|_| "screenshot.png".to_string());
                let capture_path = if capture_count > 1 {
                    if let Some(pos) = base_capture_path.rfind('.') {
                        format!(
                            "{}_{:03}{}",
                            &base_capture_path[..pos],
                            self.frame_count,
                            &base_capture_path[pos..]
                        )
                    } else {
                        format!("{}_{:03}.png", base_capture_path, self.frame_count)
                    }
                } else {
                    base_capture_path
                };
                if let Err(err) = img.save(&capture_path) {
                    eprintln!("[capture] Failed to save screenshot to {capture_path}: {err}");
                } else {
                    println!("Screenshot saved to {}", capture_path);
                }
            }
            if bench_override == 0
                && env_bench_frames.is_none()
                && self.frame_count == capture_frame
            {
                engine_actions.push(EngineAction::Quit);
            }
        }

        window.pre_present_notify();
        self.queue.present(surface_texture);

        for id in &textures_to_free {
            self.egui_renderer.free_texture(id);
        }

        let phase_submit_us = submit_start.elapsed().as_micros() as f32;
        let submit_elapsed = phase_encode_us + phase_submit_us;

        Ok((
            engine_actions,
            ui_elapsed,
            submit_elapsed,
            fire_shader_time_us,
            fft_shader_time_us,
            vis_shader_time_us,
            phase_surface_us,
            phase_egui_layout_us,
            phase_encode_us,
            phase_submit_us,
        ))
    }
}
