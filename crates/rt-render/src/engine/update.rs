use super::*;

impl VulkanEngine {
    pub fn update(&mut self, state: &AppState, dt: f32) {
        self.frame_count = self.frame_count.wrapping_add(1);

        let frame_dt = Self::step_smooth_frame_time(&mut self.smooth_dt, &mut self.smooth_time, dt);

        if !state.file_loaded {
            self.smooth_audio_seconds = 0.0;
            self.last_raw_state_seconds = 0.0;
            self.fire_intensity = 0.0;
            self.vu_prev_active_segments = [0; 32];
            self.vu_segment_glows = [[0.0; 30]; 32];
            self.vu_prev_num_channels = 0;
            self.channel_phases = [0.0; 32];
            self.acoustic_wave_initialized = false;
            self.biolum_initialized = false;
            return;
        }

        // Track pushes to synchronize scrolling phase with physical buffer updates
        if state.waveform_history_push_count < self.last_history_push_count {
            self.last_history_push_count = state.waveform_history_push_count;
            self.time_since_last_push = 0.0;
        }

        let mut steps = 0;
        if state.waveform_history_push_count != self.last_history_push_count {
            let diff = state
                .waveform_history_push_count
                .saturating_sub(self.last_history_push_count);
            steps = diff as u32;
            self.heatmap_row = (self.heatmap_row + steps) % 1024;

            // Measure the actual elapsed time between buffer pushes to stay in perfect
            // phase with the audio callback cadence (e.g. PipeWire/ALSA vs WASAPI)
            if self.time_since_last_push > 0.002 && self.time_since_last_push < 0.25 {
                let interval_per_step = self.time_since_last_push / (steps as f64).max(1.0);
                self.measured_push_interval =
                    self.measured_push_interval * 0.8 + interval_per_step * 0.2;
            }

            self.time_since_last_push = 0.0;
            self.last_history_push_count = state.waveform_history_push_count;
        } else if !state.is_paused && state.file_loaded && !state.track_ended {
            // Use the real frame dt (not the heavily-smoothed EMA) so the
            // sub-frame scroll interpolation stays in phase with the actual
            // DSP push cadence and does not judder.
            self.time_since_last_push += (dt as f64).clamp(0.0, 0.1);
        }

        // Target interval between pushes: use measured cadence with fallback to target_fps
        let push_interval =
            if self.measured_push_interval > 0.002 && self.measured_push_interval < 0.25 {
                self.measured_push_interval
            } else if state.target_fps > 0 {
                1.0 / state.target_fps as f64
            } else {
                1.0 / 60.0
            };

        // Smoothly interpolate within the current frame push window
        let step_fraction = (self.time_since_last_push / push_interval).clamp(0.0, 1.0) as f32;

        // Animation time: advances in real time, scaled by 2.88 to preserve the
        // look that was tuned at 144fps (144 pushes/s * 0.02s = 2.88 anim-seconds
        // per real second). Render-framerate independent. Uses the EMA-smoothed
        // dt to avoid CPU scheduling judder. Only advances while playing.
        if !state.is_paused && state.file_loaded && !state.track_ended {
            self.play_time += self.smooth_dt * 2.88;
        }

        // Smooth display-rate audio playhead clock for visualizers (such as Retro Tape Head)
        if let Some(scrub_t) = state.scrub_target_seconds {
            self.smooth_audio_seconds = scrub_t;
            self.last_raw_state_seconds = state.current_seconds;
        } else if !state.file_loaded {
            self.smooth_audio_seconds = 0.0;
            self.last_raw_state_seconds = 0.0;
        } else if state.is_paused
            || state.track_ended
            || state.seek_request.is_some()
            || (state.current_seconds - self.last_raw_state_seconds).abs() > 0.20
        {
            self.smooth_audio_seconds = state.current_seconds;
            self.last_raw_state_seconds = state.current_seconds;
        } else {
            self.smooth_audio_seconds += (dt as f64).clamp(0.0, 0.1);
            let drift = state.current_seconds - self.smooth_audio_seconds;
            if drift.abs() > 0.12 {
                self.smooth_audio_seconds = state.current_seconds;
            } else if (state.current_seconds - self.last_raw_state_seconds).abs() > 1e-6 {
                self.smooth_audio_seconds += drift * 0.25;
            }
            if state.duration_seconds > 0.0 {
                self.smooth_audio_seconds =
                    self.smooth_audio_seconds.clamp(0.0, state.duration_seconds);
            }
            self.last_raw_state_seconds = state.current_seconds;
        }

        // Progress bar fire dies off when playback stops / pauses / ends / reaches end of song
        self.fire_intensity = Self::step_fire_intensity(self.fire_intensity, state, frame_dt);

        // World-Z camera position locked to history rows (0.5 units/row), used by
        // visualizers that scroll with the waveform/spectrum history ring buffer.
        // Wrapped modulo 6000.0 (12,000 rows) in integer math first to maintain precision.
        self.last_history_cam_z =
            (((self.last_history_push_count % 12_000) as f64 + step_fraction as f64) * 0.5)
                % 6000.0;
        let upmix_active = state
            .surround_upmix
            .is_active_for_hardware(state.hardware_channels);
        let canyon_lr = if state.visualizer_mode == 29 {
            Self::extract_stereo_lr_pair(state)
        } else {
            [0.0, 0.0]
        };
        let mut uniforms = AudioUniforms {
            spectrum: [0.0; 1024],
            fire_heat: [0.0; 1024],
            channels: [0.0; 32],
            channel_peaks: [0.0; 32],
            spatial_channels: [0.0; 16],
            display_order: [0; 16],
            channel_phases: self.channel_phases,
            vu_segment_glows: [0; 256],
            num_channels: state.channel_vus.len().min(32) as u32,
            mode: state.visualizer_mode,
            time: if state.duration_seconds > 0.0 {
                self.smooth_audio_seconds as f32
            } else {
                wrap_host_phase_time(self.smooth_audio_seconds)
            },
            duration: state.duration_seconds as f32,
            smooth_time: wrap_host_phase_time(self.play_time),
            heatmap_row: self.heatmap_row,
            fft_channels: state.raw_audio_channels.len() as u32,
            num_spatial_channels: if upmix_active {
                state.channel_vus.len().min(16) as u32
            } else if let Some(tc) = state.tracker_channels.filter(|&n| n > 0) {
                (tc as u32).min(16)
            } else {
                state.channel_vus.len().min(16) as u32
            },
            ui_meters_rect: self.meters_uv_rect,
            ui_heatmap_rect: self.heatmap_uv_rect,
            ui_fire_rect: self.fire_uv_rect,
            waveform_resolution: 1024,
            waveform_history_size: 144,
            frame_count: self.frame_count,
            step_fraction,
            steps_to_fill: steps,
            aspect_ratio: self.last_aspect_ratio,
            frame_dt,
            history_cam_z: self.last_history_cam_z as f32,
            fire_intensity: self.fire_intensity,
            waveform_history_ring_base: self.waveform_ring_base,
            _pad2: if state.room_volume_smoke { 0.0 } else { 1.0 },
            _pad3: if state.ferrofluid_pool_mode { 1.0 } else { 0.0 },
            vis_variant: if state.visualizer_mode == 29 {
                state.canyon_mode.as_u32()
            } else if state.visualizer_mode == 13 {
                state.terrain_mode as u32
            } else if state.visualizer_mode == 14 {
                state.racer_mode as u32
            } else {
                0
            },
            vis_param0: canyon_lr[0],
            vis_param1: canyon_lr[1],
            _pad6: 0,
        };
        self.last_steps_to_fill = steps;

        uniforms.spectrum.copy_from_slice(&state.spectrum_data);
        uniforms.fire_heat.copy_from_slice(&state.fire_heat);

        // Update needle physics for 3D retro VU meters
        let ch_count = state.channel_vus.len().clamp(2, 32);
        if self.vu_needle_angles.len() < ch_count {
            self.vu_needle_angles.resize(ch_count, 0.0);
            self.vu_needle_velocities.resize(ch_count, 0.0);
        }

        let rise_time_secs = 0.30;
        let damping_ratio = 0.85;
        let omega_n = 4.8 / rise_time_secs;
        let spring = omega_n * omega_n;
        let damping = 2.0 * damping_ratio * omega_n;

        let dt_clamped = frame_dt.min(0.05);
        for i in 0..ch_count {
            let target = if i < state.raw_channel_vus.len() {
                state.raw_channel_vus[i]
            } else if !state.file_loaded {
                // Sway gently if no file is loaded
                let t = self.smooth_time as f32;
                let offset = if i == 0 { 0.0 } else { 1.5 };
                (0.12 * (t * 2.0 + offset).sin() + 0.15 * (t * 3.7 - offset).cos() + 0.2)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let angle = self.vu_needle_angles[i];
            let vel = self.vu_needle_velocities[i];

            let acceleration = spring * (target - angle) - damping * vel;
            let new_vel = vel + acceleration * dt_clamped;
            let mut new_angle = angle + new_vel * dt_clamped;

            if new_angle < -0.05 {
                new_angle = -0.05;
                self.vu_needle_velocities[i] = 0.0;
            } else if new_angle > 1.1 {
                new_angle = 1.1;
                self.vu_needle_velocities[i] = -new_vel * 0.2; // pin bounce
            } else {
                self.vu_needle_velocities[i] = new_vel;
            }
            self.vu_needle_angles[i] = new_angle;
        }

        let ch_len = state.channel_vus.len().min(32);

        // 1. Populate UI Display Channels (may be visually remapped)
        let mut display_order: Vec<usize> = (0..ch_len).collect();
        if state.tracker_channels.is_none() || upmix_active {
            if ch_len == 6 {
                display_order = vec![4, 0, 2, 3, 1, 5]; // Ls, L, C, LFE, R, Rs
            } else if ch_len == 8 {
                // SMPTE 7.1: ch4=Ls(side), ch5=Rs(side), ch6=Lrs(rear), ch7=Rrs(rear)
                display_order = vec![6, 4, 0, 2, 3, 1, 5, 7]; // Lrs, Ls, L, C, LFE, R, Rs, Rrs
            } else if ch_len == 12 {
                // 7.1.4 HUD display order matching ["Ltr", "Ltf", "Ls", "L", "C", "LFE", "R", "Rs", "Rtf", "Rtr", "Lrs", "Rrs"]
                display_order = vec![10, 8, 4, 0, 2, 3, 1, 5, 9, 11, 6, 7];
            } else if ch_len == 16 {
                // 16 channels: fan out symmetrically from C with LFE (3) positioned physically but skipped by shaders
                display_order = vec![14, 12, 10, 8, 6, 4, 0, 2, 3, 1, 5, 7, 9, 11, 13, 15];
            }
        }

        for (disp_idx, &src_idx) in display_order.iter().enumerate() {
            if disp_idx < 16 {
                uniforms.display_order[disp_idx] = src_idx as u32;
            }
            if src_idx < state.channel_vus.len() {
                uniforms.channels[disp_idx] = state.channel_vus[src_idx];
                uniforms.channel_peaks[disp_idx] =
                    state.peak_vus.get(src_idx).copied().unwrap_or(0.0);
            }
        }

        // 2. Populate Raw Spatial Channels (strict spatial mapping without UI reordering,
        // blending fast raw_channel_vus for crisp per-note speaker cone & light transients;
        // Neon Acoustic Studio uses a calmer raw blend + asymmetric envelope smoothing).
        let raw_vu_weight = if state.visualizer_mode == 31 {
            0.25
        } else {
            0.72
        };
        let get_fast_vu = |idx: usize| -> f32 {
            let smoothed = state.channel_vus.get(idx).copied().unwrap_or(0.0);
            if let Some(&raw) = state.raw_channel_vus.get(idx) {
                raw * raw_vu_weight + smoothed * (1.0 - raw_vu_weight)
            } else {
                smoothed
            }
        };
        if let Some(num_tracks) = state.tracker_channels.filter(|&n| n > 0 && !upmix_active) {
            // For tracker files, channel_vus is [L_Peak, Track1..N, R_Peak].
            // Map individual tracker tracks into spatial channels so surround/room visualizers
            // light up each speaker with its actual instrument track!
            let tracks_count = (num_tracks as usize).min(state.channel_vus.len().saturating_sub(2));
            if tracks_count > 0 {
                let count = tracks_count.min(16);
                for (i, dst) in uniforms.spatial_channels.iter_mut().enumerate().take(count) {
                    *dst = get_fast_vu(i + 1);
                }
            } else if state.channel_vus.len() >= 2 {
                uniforms.spatial_channels[0] = get_fast_vu(0);
                uniforms.spatial_channels[1] = get_fast_vu(state.channel_vus.len() - 1);
            }
        } else {
            let spatial_count = state.channel_vus.len().min(16);
            for (i, dst) in uniforms
                .spatial_channels
                .iter_mut()
                .enumerate()
                .take(spatial_count)
            {
                *dst = get_fast_vu(i);
            }
        }
        if state.visualizer_mode == 31 {
            Self::step_neon_speaker_envelopes(
                &mut self.neon_spatial_env,
                &uniforms.spatial_channels,
                frame_dt,
            );
            uniforms.spatial_channels = self.neon_spatial_env;
        }

        if state.visualizer_mode == 19 {
            let actual_ch = state.channel_vus.len().clamp(2, 32);
            uniforms.num_channels = actual_ch as u32;
            for (disp_idx, &src_idx) in display_order.iter().enumerate() {
                if disp_idx < 32 {
                    uniforms.channels[disp_idx] = if src_idx < self.vu_needle_angles.len() {
                        self.vu_needle_angles[src_idx]
                    } else {
                        0.0
                    };
                }
            }
            let (needle_l, needle_r) = if let Some(num_tracks) =
                state.tracker_channels.filter(|&n| n > 0 && !upmix_active)
                && self.vu_needle_angles.len() > num_tracks as usize + 1
            {
                (
                    self.vu_needle_angles[0],
                    self.vu_needle_angles[self.vu_needle_angles.len() - 1],
                )
            } else {
                (
                    self.vu_needle_angles.first().copied().unwrap_or(0.0),
                    self.vu_needle_angles.get(1).copied().unwrap_or(0.0),
                )
            };
            uniforms.spatial_channels[0] = needle_l;
            uniforms.spatial_channels[1] = needle_r;
        }

        if uniforms.num_channels != self.vu_prev_num_channels {
            self.vu_prev_active_segments = [0; 32];
            self.vu_segment_glows = [[0.0; 30]; 32];
            self.vu_prev_num_channels = uniforms.num_channels;
        }
        uniforms.vu_segment_glows = Self::step_vu_phosphor_ghosts(
            &mut self.vu_prev_active_segments,
            &mut self.vu_segment_glows,
            &uniforms.channels,
            uniforms.num_channels,
            frame_dt,
        );

        if state.visualizer_mode == 23 {
            let display_secs = state.scrub_target_seconds.unwrap_or(state.current_seconds);
            let active_idx = state
                .lyrics
                .as_ref()
                .and_then(|l| l.find_current_line_idx(display_secs));

            // Smooth 500+ FPS frame-interpolated slam timer accumulated in f64
            if active_idx != self.last_lyric_line_idx {
                self.last_lyric_line_idx = active_idx;
                self.lyric_slam_timer = 0.0;
            } else if !state.is_paused && state.file_loaded && !state.track_ended {
                self.lyric_slam_timer += self.smooth_dt.clamp(0.0005, 0.1);
            }

            let (char_bytes, line_progress, is_instrumental, line_duration) =
                if let Some(lyrics) = &state.lyrics {
                    if !lyrics.lines.is_empty() {
                        if let Some(idx) = active_idx {
                            let cur_time = lyrics.lines[idx].time_seconds;
                            let next_time = if idx + 1 < lyrics.lines.len() {
                                lyrics.lines[idx + 1].time_seconds
                            } else {
                                cur_time + 4.0
                            };
                            let dur = (next_time - cur_time).max(0.1) as f32;
                            let elapsed = (display_secs - cur_time).max(0.0) as f32;
                            let prog = (elapsed / dur).clamp(0.0, 1.0);
                            let text = lyrics.lines[idx].text.trim().to_uppercase();
                            let bytes = text.into_bytes();

                            let gap = (next_time - display_secs) as f32;
                            let is_inst =
                                if (next_time - cur_time) > 4.5 && elapsed > 2.5 && gap > 1.5 {
                                    1.0
                                } else {
                                    0.0
                                };
                            (bytes, prog, is_inst, dur)
                        } else {
                            // Intro
                            let first_time = lyrics.lines[0].time_seconds;
                            let prog = (display_secs / first_time.max(0.1)).clamp(0.0, 1.0) as f32;
                            ("RUSTTRACKER".to_string().into_bytes(), prog, 1.0, 4.0)
                        }
                    } else {
                        let title = if !state.song_title.is_empty() {
                            state.song_title.trim().to_uppercase()
                        } else {
                            "RUSTTRACKER".to_string()
                        };
                        (title.into_bytes(), 0.0, 1.0, 4.0)
                    }
                } else {
                    let title = if !state.song_title.is_empty() {
                        state.song_title.trim().to_uppercase()
                    } else {
                        "RUSTTRACKER".to_string()
                    };
                    (title.into_bytes(), 0.0, 1.0, 4.0)
                };

            let slam_t_f64 = self.lyric_slam_timer;
            let bass = if state.spectrum_data.len() > 4 {
                (state.spectrum_data[1..5]
                    .iter()
                    .copied()
                    .fold(0.0f32, f32::max)
                    / 65.0)
                    .clamp(0.0, 1.5)
            } else {
                0.0
            };

            // Calculate exact slam vertical drop, water plunge, and continuous fluid buoyancy in f64
            let slam_y = if slam_t_f64 < 0.28 {
                // Gravity drop from y = 3.5 down to 0.0
                let t_norm = (slam_t_f64 / 0.28).clamp(0.0, 1.0) as f32;
                3.5 * (1.0 - t_norm * t_norm)
            } else {
                // Water impact, plunge and damped spring bobbing
                let dt_impact = slam_t_f64 - 0.28;
                let impact_spring =
                    (-0.32 * (-3.6 * dt_impact).exp() * (9.5 * dt_impact).cos()) as f32;
                // Gentle continuous idle buoyancy on the water surface after impact settles
                let settle = (1.0 - (-2.0 * dt_impact).exp()) as f32;
                let idle_bob = (((slam_t_f64 * 1.6).sin() * 0.022
                    + (slam_t_f64 * 0.85).cos() * 0.014) as f32)
                    * settle;
                let bass_swell = bass * 0.03 * settle;
                impact_spring + idle_bob + bass_swell
            };
            let slam_t = if slam_t_f64 > 10.0 {
                10.0 + ((slam_t_f64 - 10.0).rem_euclid(HOST_TIME_WRAP_PERIOD_SECS)) as f32
            } else {
                slam_t_f64 as f32
            };

            let char_count = char_bytes.len().min(64);

            // Store lyric parameters in fire_heat array (without touching ui_meters_rect or display_order!)
            uniforms.fire_heat[0] = slam_t;
            uniforms.fire_heat[1] = slam_y;
            uniforms.fire_heat[2] = line_progress;
            uniforms.fire_heat[3] = char_count as f32;
            uniforms.fire_heat[4] = line_duration;
            uniforms.fire_heat[5] = is_instrumental;
            uniforms.fire_heat[6] = bass;
            uniforms.fire_heat[7] = ((char_count as f32) * 0.28).clamp(1.5, 5.0); // Estimated text half-width

            for (i, &b) in char_bytes.iter().take(64).enumerate() {
                uniforms.fire_heat[16 + i] = b as f32;
            }

            if self.current_lyric_mesh_text.as_bytes() != char_bytes.as_slice() {
                let active_text_str = String::from_utf8_lossy(&char_bytes).into_owned();
                let (vertices, indices) = generate_glass_lyrics_mesh(&active_text_str);
                let req_v_bytes = (vertices.len() * std::mem::size_of::<Vertex>()).max(64) as u64;
                let req_i_bytes = (indices.len() * std::mem::size_of::<u32>()).max(64) as u64;
                let index_count = indices.len() as u32;

                if let Some(existing) = self
                    .mesh_registry
                    .get_mut(&crate::state::Geometry::GlassLyricsScene)
                {
                    if req_v_bytes > existing.vertex_capacity {
                        let new_cap = (req_v_bytes * 3 / 2).max(4096);
                        existing.vertex_buffer =
                            self.device.create_buffer(&wgpu::BufferDescriptor {
                                label: Some("Mesh Vertex Buffer GlassLyricsScene"),
                                size: new_cap,
                                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                                mapped_at_creation: false,
                            });
                        existing.vertex_capacity = new_cap;
                    }
                    if !vertices.is_empty() {
                        self.queue.write_buffer(
                            &existing.vertex_buffer,
                            0,
                            bytemuck::cast_slice(&vertices),
                        );
                    }

                    if req_i_bytes > existing.index_capacity {
                        let new_cap = (req_i_bytes * 3 / 2).max(4096);
                        existing.index_buffer =
                            self.device.create_buffer(&wgpu::BufferDescriptor {
                                label: Some("Mesh Index Buffer GlassLyricsScene"),
                                size: new_cap,
                                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                                mapped_at_creation: false,
                            });
                        existing.index_capacity = new_cap;
                    }
                    if !indices.is_empty() {
                        self.queue.write_buffer(
                            &existing.index_buffer,
                            0,
                            bytemuck::cast_slice(&indices),
                        );
                    }
                    existing.index_count = index_count;
                } else {
                    let vertex_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Mesh Vertex Buffer GlassLyricsScene"),
                        size: req_v_bytes,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    self.queue
                        .write_buffer(&vertex_buffer, 0, bytemuck::cast_slice(&vertices));
                    let index_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Mesh Index Buffer GlassLyricsScene"),
                        size: req_i_bytes,
                        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    self.queue
                        .write_buffer(&index_buffer, 0, bytemuck::cast_slice(&indices));
                    self.mesh_registry.insert(
                        crate::state::Geometry::GlassLyricsScene,
                        MeshBuffers {
                            vertex_buffer,
                            index_buffer,
                            vertex_capacity: req_v_bytes,
                            index_capacity: req_i_bytes,
                            index_count,
                        },
                    );
                }

                let lyrics_indirect: [u32; 5] = [index_count, 1, 0, 0, 0];
                self.queue.write_buffer(
                    &self.lyrics_indirect_args_buffer,
                    0,
                    bytemuck::cast_slice(&lyrics_indirect),
                );
                self.current_lyric_mesh_text = active_text_str;
            }
        }

        let vis_def = &crate::state::VISUALIZERS[state.current_visualizer_idx];
        if vis_def.id == 13 {
            let lr_pair = Self::extract_stereo_lr_pair(state);
            let bass_hint = state
                .spectrum_data
                .get(1..6)
                .map(|s| s.iter().copied().fold(0.0_f32, f32::max) / 72.0)
                .unwrap_or(0.0)
                .clamp(0.0, 1.5);
            let (eye, _target, _up, fov_deg) = compute_synthwave_terrain_camera(
                uniforms.smooth_time,
                self.last_aspect_ratio,
                bass_hint,
            );
            let params = self.racer_sim.step_terrain(
                &state.spectrum_data,
                lr_pair,
                state.bpm,
                frame_dt,
                !state.is_paused && !state.track_ended,
                uniforms.history_cam_z,
                uniforms.smooth_time,
                state.terrain_mode,
                self.last_aspect_ratio,
                eye,
                fov_deg,
            );
            self.last_racer_params = params;
            self.queue.write_buffer(
                &self.racer_params_buffer,
                0,
                bytemuck::cast_slice(&[params]),
            );
        }
        if vis_def.id == 14 {
            let lr_pair = Self::extract_stereo_lr_pair(state);
            let active_racer_cam = types::synthwave_racer_auto_camera(self.play_time);
            let (eye, _target, _up, fov_deg) = compute_synthwave_racer_camera(
                uniforms.smooth_time,
                self.last_aspect_ratio,
                active_racer_cam,
            );
            let params = self.racer_sim.step(
                &state.spectrum_data,
                lr_pair,
                state.bpm,
                frame_dt,
                !state.is_paused && !state.track_ended,
                uniforms.smooth_time,
                active_racer_cam,
                eye,
                fov_deg,
            );
            self.last_racer_params = params;
            self.queue.write_buffer(
                &self.racer_params_buffer,
                0,
                bytemuck::cast_slice(&[params]),
            );
        }
        if vis_def.id == 32 {
            let lr_pair = Self::extract_stereo_lr_pair(state);
            let (fd_params, substeps) = self.flip_disc_sim.step(
                &state.spectrum_data,
                &lr_pair,
                frame_dt,
                self.last_aspect_ratio,
                !state.is_paused && !state.track_ended,
                uniforms.smooth_time,
                self.flip_disc_initialized,
                state.flip_disc_mode,
            );
            self.flip_disc_pending_substeps = substeps;
            self.queue.write_buffer(
                &self.flip_disc_params_buffer,
                0,
                bytemuck::cast_slice(&[fd_params]),
            );
        }
        let uses_fluid2d = matches!(vis_def.id, 6 | 7 | 16 | 20 | 28 | 33);
        if uses_fluid2d && self.fluid2d_owner_vis_id != Some(vis_def.id) {
            self.fluid_score_initialized = false;
            self.fluid2d_owner_vis_id = Some(vis_def.id);
        }
        if vis_def.id == 33 {
            let (fs_params, fs_lanes, substeps) = self.fluid_score_sim.step(
                &state.spectrum_data,
                &state.channel_vus,
                &state.tracker_patterns_by_order,
                state.current_tracker_order,
                state.current_tracker_row,
                state.tracker_channels,
                frame_dt,
                self.last_aspect_ratio,
                !state.is_paused && !state.track_ended,
                uniforms.smooth_time,
                self.fluid_score_initialized,
            );
            self.fluid_score_pending_substeps = substeps;
            self.queue.write_buffer(
                &self.fluid_score_params_buffer,
                0,
                bytemuck::cast_slice(&[fs_params]),
            );
            self.queue.write_buffer(
                &self.fluid_score_lanes_buffer,
                0,
                bytemuck::cast_slice(&fs_lanes),
            );
        } else if let Some(fx_mode) = match vis_def.id {
            6 => Some(FluidEffectMode::FireSim),
            7 => Some(FluidEffectMode::SolarPhotosphere),
            16 => Some(FluidEffectMode::StormClouds),
            20 => Some(FluidEffectMode::BiolumOcean),
            28 => Some(FluidEffectMode::GlassWaterSubsurface),
            _ => None,
        } {
            let intensity_gate = if vis_def.id == 6 {
                self.fire_intensity
            } else {
                1.0
            };
            let is_playing_fx = !state.is_paused && !state.track_ended;
            let (fx_params, substeps) = self.fluid_score_sim.step_effect(
                fx_mode,
                &state.spectrum_data,
                &state.channel_vus,
                frame_dt,
                self.last_aspect_ratio,
                is_playing_fx,
                uniforms.smooth_time,
                intensity_gate,
                self.fluid_score_initialized,
            );
            self.fluid_score_pending_substeps = substeps;
            self.queue.write_buffer(
                &self.fluid_score_params_buffer,
                0,
                bytemuck::cast_slice(&[fx_params]),
            );
        }
        if vis_def.requires_acoustic_waves {
            Self::extract_acoustic_wave_phases(
                &mut self.channel_phases,
                &state.raw_audio_channels,
                &state.spectrum_data,
                &uniforms.spatial_channels,
                uniforms.num_spatial_channels,
                frame_dt,
                !state.is_paused && !state.track_ended,
                uniforms.smooth_time,
            );
            uniforms.channel_phases = self.channel_phases;
        }
        let vis_width = state.visual_width.clamp(128, 2048);
        uniforms.waveform_resolution = vis_width;
        let max_hist_rows = if vis_def.id == 3 { 96usize } else { 144usize };
        let hist_len = state.waveform_history.len();
        let logical_rows = if vis_def.id == 3 {
            96usize
        } else {
            hist_len.min(WAVEFORM_HISTORY_RING_CAP)
        };
        uniforms.waveform_history_size = logical_rows as u32;
        uniforms.step_fraction = step_fraction;

        // Only upload waveform history when the active visualizer requires it,
        // and only when new rows were pushed or the width/mode changed (uploads
        // only newly pushed 8KB rows into the 144-slot GPU ring buffer in steady state).
        let history_dirty = is_waveform_history_dirty(
            state.waveform_history_push_count,
            self.last_uploaded_push_count,
            hist_len,
            self.last_uploaded_hist_len,
            vis_width,
            self.last_uploaded_vis_width,
            vis_def.id,
            self.last_uploaded_vis_id,
        );
        if vis_def.id == 24 && (!state.is_paused || history_dirty) {
            crate::audio::update_lookahead_timeline_from_queue(
                &state.lookahead_queue,
                &state.raw_waveform,
                &state.raw_channel_vus,
                self.smooth_audio_seconds,
                &mut self.tape_timeline_scratch,
            );
            self.last_uploaded_push_count = state.waveform_history_push_count;
            self.last_uploaded_vis_width = vis_width;
            self.last_uploaded_vis_id = vis_def.id;
            self.last_uploaded_hist_len = usize::MAX;
            self.waveform_ring_head = 0;
            self.waveform_ring_base = 0;
            self.queue.write_buffer(
                &self.waveform_storage_buffer,
                0,
                bytemuck::cast_slice(&self.tape_timeline_scratch),
            );
        } else if vis_def.requires_history && history_dirty {
            let new_rows = state
                .waveform_history_push_count
                .wrapping_sub(self.last_uploaded_push_count);
            let smooth_rows = vis_def.id != 3;
            let can_append_ring = vis_def.id == self.last_uploaded_vis_id
                && vis_width == self.last_uploaded_vis_width
                && self.last_uploaded_hist_len > 0
                && (1..=16).contains(&new_rows)
                && hist_len
                    == (self.last_uploaded_hist_len + new_rows as usize)
                        .min(WAVEFORM_HISTORY_RING_CAP);

            self.last_uploaded_push_count = state.waveform_history_push_count;
            self.last_uploaded_vis_width = vis_width;
            self.last_uploaded_vis_id = vis_def.id;
            self.last_uploaded_hist_len = hist_len;

            let visual_width_usize = vis_width as usize;
            let format_wave_row = |dst: &mut [f32], wave: &[f32]| {
                let wave_len = wave.len().min(visual_width_usize);
                if wave_len > 0 {
                    dst[..wave_len].copy_from_slice(&wave[..wave_len]);
                    if wave_len < visual_width_usize {
                        dst[wave_len..visual_width_usize].fill(0.0);
                    }
                    // Simple pre-smoothing inline for 2D CRT trace (skip for 3D Oscilloscope
                    // so 3D ridges retain crisp transient height)
                    if smooth_rows && wave_len > 2 {
                        let mut prev = dst[0];
                        for j in 1..wave_len - 1 {
                            let curr = dst[j];
                            let next = dst[j + 1];
                            dst[j] = (prev + curr * 2.0 + next) / 4.0;
                            prev = curr;
                        }
                    }
                } else {
                    dst[..visual_width_usize].fill(0.0);
                }
            };

            if can_append_ring {
                let append_count = new_rows as usize;
                for i in 0..append_count {
                    let wave = &state.waveform_history[hist_len - append_count + i];
                    let offset = i * 2048;
                    format_wave_row(&mut self.waveform_history_flat[offset..offset + 2048], wave);
                    if visual_width_usize < 2048 {
                        self.waveform_history_flat[offset + visual_width_usize..offset + 2048]
                            .fill(0.0);
                    }
                    pack_wave_row_f16(
                        &self.waveform_history_flat[offset..offset + 2048],
                        &mut self.waveform_history_packed[i * 1024..(i + 1) * 1024],
                    );
                }
                let first_rows =
                    append_count.min(WAVEFORM_HISTORY_RING_CAP - self.waveform_ring_head);
                self.queue.write_buffer(
                    &self.waveform_storage_buffer,
                    (self.waveform_ring_head * 1024 * 4) as u64,
                    bytemuck::cast_slice(&self.waveform_history_packed[..first_rows * 1024]),
                );
                if first_rows < append_count {
                    self.queue.write_buffer(
                        &self.waveform_storage_buffer,
                        0,
                        bytemuck::cast_slice(
                            &self.waveform_history_packed[first_rows * 1024..append_count * 1024],
                        ),
                    );
                }
                self.waveform_ring_head =
                    (self.waveform_ring_head + append_count) % WAVEFORM_HISTORY_RING_CAP;
                self.waveform_ring_base =
                    compute_waveform_ring_base(self.waveform_ring_head, logical_rows);
            } else {
                // Full linear resync: upload up to max_hist_rows most recent frames
                // (right-aligned with leading zero-padding for 3D Oscilloscope), packed 2× as f16.
                let start = hist_len.saturating_sub(max_hist_rows);
                let count = hist_len.min(max_hist_rows);
                let pad_slots = if vis_def.id == 3 {
                    max_hist_rows.saturating_sub(count)
                } else {
                    0
                };
                if pad_slots > 0 {
                    self.waveform_history_flat[..pad_slots * 2048].fill(0.0);
                    self.waveform_history_packed[..pad_slots * 1024].fill(0);
                }

                for (i, wave) in state
                    .waveform_history
                    .iter()
                    .skip(start)
                    .enumerate()
                    .take(max_hist_rows)
                {
                    let slot = pad_slots + i;
                    let offset = slot * 2048;
                    format_wave_row(&mut self.waveform_history_flat[offset..offset + 2048], wave);
                    if visual_width_usize < 2048 {
                        self.waveform_history_flat[offset + visual_width_usize..offset + 2048]
                            .fill(0.0);
                    }
                    pack_wave_row_f16(
                        &self.waveform_history_flat[offset..offset + 2048],
                        &mut self.waveform_history_packed[slot * 1024..(slot + 1) * 1024],
                    );
                }
                let total_slots = pad_slots + count;
                if total_slots > 0 {
                    self.queue.write_buffer(
                        &self.waveform_storage_buffer,
                        0,
                        bytemuck::cast_slice(&self.waveform_history_packed[..total_slots * 1024]),
                    );
                }
                self.waveform_ring_head = total_slots % WAVEFORM_HISTORY_RING_CAP;
                self.waveform_ring_base = 0;
            }
        }

        uniforms.waveform_history_ring_base = self.waveform_ring_base;
        self.pending_uniforms = Some(uniforms);

        if vis_def.requires_fire
            && vis_def.id == 5
            && (!state.is_paused || self.fire_intensity > 0.001)
        {
            let start_sim = std::time::Instant::now();
            self.update_retro_fire(state, &uniforms);
            let elapsed_us = start_sim.elapsed().as_micros() as f32;
            self.cached_fire_us = Some(elapsed_us);
        }

        // GPU spectrum is consumed only by resynth compute (requires_resynth, id 4) —
        // skip the 256KB upload otherwise, and only upload when new audio FFT data arrived
        if vis_def.requires_resynth && !state.gpu_spectrum_data.is_empty() && history_dirty {
            self.last_uploaded_push_count = state.waveform_history_push_count;
            self.last_uploaded_vis_width = vis_width;
            self.last_uploaded_vis_id = vis_def.id;
            self.queue.write_buffer(
                &self._gpu_spectrum_buffer,
                0,
                bytemuck::cast_slice(&state.gpu_spectrum_data),
            );
        }

        if let Some(rx) = &state.video_frame_rx {
            let mut latest_frame = None;
            while let Ok(frame) = rx.try_recv() {
                if let Some(old_frame) = latest_frame.take()
                    && let Some(tx) = &state.free_video_frame_tx
                {
                    let _ = tx.try_send(old_frame);
                }
                latest_frame = Some(frame);
            }

            if let Some(frame) = latest_frame {
                if frame.width >= 2 && frame.height >= 2 {
                    let use_16bit =
                        frame.bit_depth > 8 && self.negotiated_features.texture_format_16bit_norm;
                    let effective_bit_depth = if frame.bit_depth > 8 && !use_16bit {
                        8u32
                    } else {
                        frame.bit_depth as u32
                    };
                    let is_semi_planar = frame.chroma_layout.is_semi_planar();
                    let needs_init = !self.video_state.as_ref().is_some_and(|vs| {
                        vs.width == frame.width
                            && vs.height == frame.height
                            && vs.use_16bit_textures == use_16bit
                            && vs.chroma_layout.is_semi_planar() == is_semi_planar
                    });
                    if needs_init {
                        let y_format = if use_16bit {
                            wgpu::TextureFormat::R16Unorm
                        } else {
                            wgpu::TextureFormat::R8Unorm
                        };
                        let u_format = match (is_semi_planar, use_16bit) {
                            (true, true) => wgpu::TextureFormat::Rg16Unorm,
                            (true, false) => wgpu::TextureFormat::Rg8Unorm,
                            (false, true) => wgpu::TextureFormat::R16Unorm,
                            (false, false) => wgpu::TextureFormat::R8Unorm,
                        };
                        let v_format = if is_semi_planar {
                            wgpu::TextureFormat::R8Unorm
                        } else {
                            y_format
                        };
                        let y_texture = self.device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("Video Y Texture"),
                            size: wgpu::Extent3d {
                                width: frame.width,
                                height: frame.height,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: y_format,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING
                                | wgpu::TextureUsages::COPY_DST,
                            view_formats: &[],
                        });
                        let u_texture = self.device.create_texture(&wgpu::TextureDescriptor {
                            label: Some(if is_semi_planar {
                                "Video UV Texture (NV12/NV21/P010)"
                            } else {
                                "Video U Texture"
                            }),
                            size: wgpu::Extent3d {
                                width: frame.width / 2,
                                height: frame.height / 2,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: u_format,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING
                                | wgpu::TextureUsages::COPY_DST,
                            view_formats: &[],
                        });
                        let v_texture = self.device.create_texture(&wgpu::TextureDescriptor {
                            label: Some(if is_semi_planar {
                                "Video V Placeholder 1x1"
                            } else {
                                "Video V Texture"
                            }),
                            size: wgpu::Extent3d {
                                width: if is_semi_planar { 1 } else { frame.width / 2 },
                                height: if is_semi_planar { 1 } else { frame.height / 2 },
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: v_format,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING
                                | wgpu::TextureUsages::COPY_DST,
                            view_formats: &[],
                        });
                        let border_blur_texture =
                            self.device.create_texture(&wgpu::TextureDescriptor {
                                label: Some("Video Quarter-Res Border Blur Texture"),
                                size: wgpu::Extent3d {
                                    width: (frame.width / 4).max(1),
                                    height: (frame.height / 4).max(1),
                                    depth_or_array_layers: 1,
                                },
                                mip_level_count: 1,
                                sample_count: 1,
                                dimension: wgpu::TextureDimension::D2,
                                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                                    | wgpu::TextureUsages::TEXTURE_BINDING,
                                view_formats: &[],
                            });
                        let y_view = y_texture.create_view(&wgpu::TextureViewDescriptor::default());
                        let u_view = u_texture.create_view(&wgpu::TextureViewDescriptor::default());
                        let v_view = v_texture.create_view(&wgpu::TextureViewDescriptor::default());
                        let border_blur_view = border_blur_texture
                            .create_view(&wgpu::TextureViewDescriptor::default());

                        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
                            label: Some("Video Sampler"),
                            address_mode_u: wgpu::AddressMode::ClampToEdge,
                            address_mode_v: wgpu::AddressMode::ClampToEdge,
                            address_mode_w: wgpu::AddressMode::ClampToEdge,
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
                            ..Default::default()
                        });

                        let params_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("Video Params Buffer"),
                            size: std::mem::size_of::<VideoParams>() as u64,
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });

                        let blur_bind_group =
                            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("Video Border Blur Bind Group"),
                                layout: &self.video_blur_bind_group_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(&y_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: wgpu::BindingResource::TextureView(&u_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: wgpu::BindingResource::TextureView(&v_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 3,
                                        resource: wgpu::BindingResource::Sampler(&sampler),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 4,
                                        resource: params_buffer.as_entire_binding(),
                                    },
                                ],
                            });

                        let bind_group =
                            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("Video Bind Group"),
                                layout: &self.video_bind_group_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(&y_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: wgpu::BindingResource::TextureView(&u_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: wgpu::BindingResource::TextureView(&v_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 3,
                                        resource: wgpu::BindingResource::Sampler(&sampler),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 4,
                                        resource: params_buffer.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 5,
                                        resource: wgpu::BindingResource::TextureView(
                                            &border_blur_view,
                                        ),
                                    },
                                ],
                            });

                        self.video_state = Some(VideoState {
                            y_texture,
                            u_texture,
                            v_texture,
                            border_blur_texture,
                            border_blur_view,
                            blur_bind_group,
                            bind_group,
                            params_buffer,
                            last_uploaded_params: None,
                            width: frame.width,
                            height: frame.height,
                            rotation: frame.rotation,
                            color_space: frame.color_space,
                            color_range: frame.color_range,
                            bit_depth: effective_bit_depth,
                            color_trc: frame.color_trc,
                            chroma_layout: frame.chroma_layout,
                            use_16bit_textures: use_16bit,
                            frame_generation: 0,
                            blurred_generation: u64::MAX,
                            blurred_color_key: (u32::MAX, 0, 0, 0, 0),
                        });
                    } else if let Some(vs) = &mut self.video_state {
                        vs.rotation = frame.rotation;
                        vs.color_space = frame.color_space;
                        vs.color_range = frame.color_range;
                        vs.bit_depth = effective_bit_depth;
                        vs.color_trc = frame.color_trc;
                        vs.chroma_layout = frame.chroma_layout;
                    }

                    if let Some(vs) = &mut self.video_state {
                        vs.frame_generation = if frame.generation != 0 {
                            frame.generation
                        } else {
                            vs.frame_generation.wrapping_add(1).max(1)
                        };

                        let upload_plane =
                            |queue: &wgpu::Queue,
                             scratch: &mut Vec<u8>,
                             tex: &wgpu::Texture,
                             plane: &[u8],
                             src_stride: usize,
                             tex_w: u32,
                             tex_h: u32,
                             channels: usize,
                             src_16bit: bool,
                             dst_16bit: bool,
                             src_bit_depth: u8| {
                                let dst_bps = if dst_16bit { 2 } else { 1 };
                                let dst_row_bytes = tex_w as usize * channels * dst_bps;
                                let aligned_stride =
                                    crate::state::align_wgpu_row_bytes(dst_row_bytes);
                                let rows = tex_h as usize;

                                if src_16bit == dst_16bit
                                    && src_stride == aligned_stride
                                    && plane.len() >= aligned_stride * rows
                                {
                                    // Zero-copy / zero-repack fast path (FFmpeg & Android decoders pre-align to 256B)
                                    queue.write_texture(
                                        wgpu::TexelCopyTextureInfo {
                                            texture: tex,
                                            mip_level: 0,
                                            origin: wgpu::Origin3d::ZERO,
                                            aspect: wgpu::TextureAspect::All,
                                        },
                                        &plane[..aligned_stride * rows],
                                        wgpu::TexelCopyBufferLayout {
                                            offset: 0,
                                            bytes_per_row: Some(aligned_stride as u32),
                                            rows_per_image: Some(tex_h),
                                        },
                                        wgpu::Extent3d {
                                            width: tex_w,
                                            height: tex_h,
                                            depth_or_array_layers: 1,
                                        },
                                    );
                                    return;
                                }

                                let needed = aligned_stride * rows;
                                if scratch.len() < needed {
                                    scratch.resize(needed, 0);
                                }
                                if src_16bit && !dst_16bit {
                                    // Graceful 16-bit -> 8-bit fallback for GPUs without TEXTURE_FORMAT_16BIT_NORM
                                    let shift = match src_bit_depth {
                                        10 => 2u32,
                                        12 => 4u32,
                                        _ => 8u32,
                                    };
                                    let samples_per_row = tex_w as usize * channels;
                                    for r in 0..rows {
                                        let src_row = r * src_stride;
                                        let dst_row = r * aligned_stride;
                                        for s in 0..samples_per_row {
                                            let idx = src_row + s * 2;
                                            if idx + 1 < plane.len() {
                                                let v16 = u16::from_le_bytes([
                                                    plane[idx],
                                                    plane[idx + 1],
                                                ]);
                                                scratch[dst_row + s] =
                                                    ((v16 >> shift).min(255)) as u8;
                                            }
                                        }
                                    }
                                } else {
                                    for r in 0..rows {
                                        let src_start = r * src_stride;
                                        let dst_start = r * aligned_stride;
                                        if src_start < plane.len() {
                                            let copy_len =
                                                dst_row_bytes.min(plane.len() - src_start);
                                            scratch[dst_start..dst_start + copy_len]
                                                .copy_from_slice(
                                                    &plane[src_start..src_start + copy_len],
                                                );
                                        }
                                    }
                                }
                                queue.write_texture(
                                    wgpu::TexelCopyTextureInfo {
                                        texture: tex,
                                        mip_level: 0,
                                        origin: wgpu::Origin3d::ZERO,
                                        aspect: wgpu::TextureAspect::All,
                                    },
                                    &scratch[..needed],
                                    wgpu::TexelCopyBufferLayout {
                                        offset: 0,
                                        bytes_per_row: Some(aligned_stride as u32),
                                        rows_per_image: Some(tex_h),
                                    },
                                    wgpu::Extent3d {
                                        width: tex_w,
                                        height: tex_h,
                                        depth_or_array_layers: 1,
                                    },
                                );
                            };

                        let src_16bit = frame.bit_depth > 8;
                        upload_plane(
                            &self.queue,
                            &mut self.video_repack_scratch,
                            &vs.y_texture,
                            &frame.y_plane,
                            frame.y_stride,
                            frame.width,
                            frame.height,
                            1,
                            src_16bit,
                            use_16bit,
                            frame.bit_depth,
                        );
                        upload_plane(
                            &self.queue,
                            &mut self.video_repack_scratch,
                            &vs.u_texture,
                            &frame.u_plane,
                            frame.u_stride,
                            frame.width / 2,
                            frame.height / 2,
                            if is_semi_planar { 2 } else { 1 },
                            src_16bit,
                            use_16bit,
                            frame.bit_depth,
                        );
                        if !is_semi_planar {
                            upload_plane(
                                &self.queue,
                                &mut self.video_repack_scratch,
                                &vs.v_texture,
                                &frame.v_plane,
                                frame.v_stride,
                                frame.width / 2,
                                frame.height / 2,
                                1,
                                src_16bit,
                                use_16bit,
                                frame.bit_depth,
                            );
                        }
                    }
                }

                if let Some(tx) = &state.free_video_frame_tx {
                    let _ = tx.try_send(frame);
                }
            }
        }
    }
}
