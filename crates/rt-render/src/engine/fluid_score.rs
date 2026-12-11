use std::f32::consts::TAU;

pub const FLUID_SIM_W: u32 = 256;
pub const FLUID_SIM_H: u32 = 144;
pub const FLUID_SIM_COUNT: u32 = FLUID_SIM_W * FLUID_SIM_H;
pub const FLUID_SIM_WG_X: u32 = FLUID_SIM_W / 16;
pub const FLUID_SIM_WG_Y: u32 = FLUID_SIM_H / 16;

pub const FLUID_DYE_W: u32 = 512;
pub const FLUID_DYE_H: u32 = 288;
pub const FLUID_DYE_COUNT: u32 = FLUID_DYE_W * FLUID_DYE_H;
pub const FLUID_DYE_WG_X: u32 = FLUID_DYE_W / 16;
pub const FLUID_DYE_WG_Y: u32 = FLUID_DYE_H / 16;

pub const FLUID_PARTICLE_COUNT: u32 = 8192;
pub const FLUID_PARTICLE_WG: u32 = FLUID_PARTICLE_COUNT / 256;

pub const FLUID_VOICE_COUNT: usize = 16;
pub const FLUID_SCORE_ROWS: usize = 32;
pub const FLUID_RUNG_COUNT: usize = 16;
pub const FLUID_SCORE_LANE_COUNT: usize = FLUID_VOICE_COUNT * FLUID_SCORE_ROWS;
pub const FLUID_SURFACE_Y: f32 = 0.62;

const SPECTRAL_BANDS: usize = FLUID_VOICE_COUNT;

/// 16 strictly non-overlapping perceptual FFT bin ranges from sub-bass (`(1, 3)`) to air (`(410, 512)`).
const BAND_BINS: [(usize, usize); FLUID_VOICE_COUNT] = [
    (1, 3),     // 0: Sub-bass
    (3, 5),     // 1: Deep kick
    (5, 8),     // 2: Bass punch
    (8, 12),    // 3: Warm bass
    (12, 17),   // 4: Low-mid root
    (17, 24),   // 5: Vocal body
    (24, 34),   // 6: Mid warmth
    (34, 47),   // 7: Mid presence
    (47, 65),   // 8: Upper-mid lead
    (65, 90),   // 9: Vocal clarity
    (90, 124),  // 10: Harmonic bite
    (124, 170), // 11: Presence
    (170, 230), // 12: Brilliance low
    (230, 310), // 13: Brilliance high
    (310, 410), // 14: Air low
    (410, 512), // 15: Air sparkle
];

/// Center-out interleaving across the 16 horizontal lanes (`v = 0..15`, left -> right):
/// center lanes (`v = 7, 8`) carry sub-bass/kick, radiating symmetrically outward to high air on wings.
const VOICE_TO_BAND: [usize; FLUID_VOICE_COUNT] =
    [14, 12, 10, 8, 6, 4, 2, 0, 1, 3, 5, 7, 9, 11, 13, 15];

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FluidScoreParams {
    /// `[dt, time_s, aspect_ratio, surface_y]`
    pub sim_info: [f32; 4],
    /// `[bass, mids, treble, overall]`
    pub audio_levels: [f32; 4],
    /// `[scroll_phase, tracker_mode_flag, reset_flag, frame_seed]`
    pub mode_info: [f32; 4],
    /// `[vorticity_strength, dye_decay, vel_decay, buoyancy]`
    pub fluid_cfg: [f32; 4],
    /// 16 surface fluid emitters: `[x_norm, emission_strength, jet_vx, hue_x]`
    pub emitters: [[f32; 4]; FLUID_VOICE_COUNT],
    /// Up to 16 horizontal chord rungs connecting voices: `[x0, x1, y_progress, energy]`
    pub rungs: [[f32; 4]; FLUID_RUNG_COUNT],
}

#[derive(Clone, Debug)]
struct VoiceState {
    cur_x: f32,
    anchor_x: f32,
    env: f32,
    onset: f32,
    swirl_phase: f32,
    hue_x: f32,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self {
            cur_x: 0.5,
            anchor_x: 0.5,
            env: 0.0,
            onset: 0.0,
            swirl_phase: 0.0,
            hue_x: 0.5,
        }
    }
}

#[derive(Clone, Debug)]
struct RungEvent {
    x0: f32,
    x1: f32,
    y_progress: f32,
    energy: f32,
    active: bool,
}

impl Default for RungEvent {
    fn default() -> Self {
        Self {
            x0: 0.0,
            x1: 0.0,
            y_progress: 1.0,
            energy: 0.0,
            active: false,
        }
    }
}

/// CPU-side polyphonic spectral + OpenMPT tracker lookahead driver and fixed-60 Hz
/// substep scheduler for the Harmonic Fluid Score visualizer (ID 33).
#[derive(Clone, Debug)]
pub struct FluidScoreSimState {
    prev_bands: [f32; SPECTRAL_BANDS],
    voices: [VoiceState; FLUID_VOICE_COUNT],
    spectral_rungs: [RungEvent; FLUID_RUNG_COUNT],
    rung_cursor: usize,
    rung_cooldown: f32,
    scroll_phase: f32,
    frame_seq: u32,
    last_tracker_pos: Option<(i32, i32)>,
    rows_per_sec: f32,
    row_subfrac: f32,
    time_since_row: f32,
    bass_env: f32,
    mid_env: f32,
    treble_env: f32,
    overall_env: f32,
}

impl Default for FluidScoreSimState {
    fn default() -> Self {
        let voices = std::array::from_fn(|i| {
            let frac = (i as f32 + 0.5) / FLUID_VOICE_COUNT as f32;
            let x = 0.06 + frac * 0.88;
            VoiceState {
                cur_x: x,
                anchor_x: x,
                env: 0.0,
                onset: 0.0,
                swirl_phase: (i as f32) * 1.17,
                hue_x: x,
            }
        });

        Self {
            prev_bands: [0.0; SPECTRAL_BANDS],
            voices,
            spectral_rungs: std::array::from_fn(|_| RungEvent::default()),
            rung_cursor: 0,
            rung_cooldown: 0.0,
            scroll_phase: 0.0,
            frame_seq: 0,
            last_tracker_pos: None,
            rows_per_sec: 8.0,
            row_subfrac: 0.0,
            time_since_row: 0.0,
            bass_env: 0.0,
            mid_env: 0.0,
            treble_env: 0.0,
            overall_env: 0.0,
        }
    }
}

/// Maps a MIDI note number (`24..=96`, standard tracker octaves `C-2..C-8`) across `[0.06, 0.94]`.
#[inline]
pub fn midi_to_x(midi: u8) -> f32 {
    let t = ((midi as f32) - 24.0) / (96.0 - 24.0);
    0.06 + t.clamp(0.0, 1.0) * 0.88
}

/// Parses an OpenMPT formatted pattern row string (`"C-4 01 .. | F#5 02 .. | === .. .."`)
/// into `(channel_index, Option<midi_note>, is_note_off)` tuples.
pub fn parse_tracker_row_notes(row_str: &str) -> Vec<(usize, Option<u8>, bool)> {
    let mut out = Vec::new();
    for (ch_idx, cell) in row_str.split(" | ").enumerate() {
        let trimmed = cell.trim_start();
        if trimmed.len() < 3 {
            out.push((ch_idx, None, false));
            continue;
        }
        let b = trimmed.as_bytes();
        let token = &trimmed[..3];
        if token == "===" || token == "^^^" || token == "~~~" {
            out.push((ch_idx, None, true));
            continue;
        }
        let base_semi = match b[0].to_ascii_uppercase() {
            b'C' => Some(0u8),
            b'D' => Some(2u8),
            b'E' => Some(4u8),
            b'F' => Some(5u8),
            b'G' => Some(7u8),
            b'A' => Some(9u8),
            b'B' => Some(11u8),
            _ => None,
        };
        let acc_delta: Option<i8> = match b[1] {
            b'-' => Some(0),
            b'#' => Some(1),
            b'b' => Some(-1),
            _ => None,
        };
        let octave = if b[2].is_ascii_digit() {
            Some(b[2] - b'0')
        } else {
            None
        };
        if let (Some(semi), Some(acc), Some(oct)) = (base_semi, acc_delta, octave) {
            let midi = ((oct as i32) * 12 + (semi as i32) + (acc as i32)).clamp(0, 127) as u8;
            out.push((ch_idx, Some(midi), false));
        } else {
            out.push((ch_idx, None, false));
        }
    }
    out
}

#[inline]
fn band_energy(spectrum: &[f32], start: usize, end_exclusive: usize) -> f32 {
    if spectrum.is_empty() || start >= spectrum.len() {
        return 0.0;
    }
    let hi = end_exclusive.min(spectrum.len());
    if hi <= start {
        return 0.0;
    }
    let slice = &spectrum[start..hi];
    let mut peak = 0.0f32;
    let mut sum = 0.0f32;
    for &v in slice {
        let clamped = v.max(0.0);
        peak = peak.max(clamped);
        sum += clamped;
    }
    let avg = sum / slice.len() as f32;
    peak * 0.55 + avg * 0.45
}

fn compute_16_perceptual_bands(spectrum: &[f32]) -> ([f32; SPECTRAL_BANDS], [f32; SPECTRAL_BANDS]) {
    let mut energies = [0.0f32; SPECTRAL_BANDS];
    let mut tilts = [0.0f32; SPECTRAL_BANDS];
    if spectrum.len() < 2 {
        return (energies, tilts);
    }
    for (i, &(b0, b1)) in BAND_BINS.iter().enumerate() {
        let raw = band_energy(spectrum, b0, b1) / 50.0;
        let tilt = 1.0 + 0.28 * (i as f32 / (SPECTRAL_BANDS - 1) as f32);
        let compressed = 1.0 - (-(raw * tilt).max(0.0) * 1.45).exp();
        energies[i] = compressed.clamp(0.0, 1.0);

        // Intra-band centroid offset (-1..+1) from lower vs upper half of this band's bins
        let mid = (b0 + b1) / 2;
        let lo_e = band_energy(spectrum, b0, mid.max(b0 + 1));
        let hi_e = band_energy(spectrum, mid, b1);
        tilts[i] = ((hi_e - lo_e) / (hi_e + lo_e + 1e-3)).clamp(-1.0, 1.0);
    }
    (energies, tilts)
}

/// Samples `channel_vus` along the symmetric RustTracker surround display order (`frac` in `0.0..=1.0`).
/// Center channels (`C/LFE`) sit at `0.5`, flanked symmetrically by `L/R`, `Ls/Rs`, `Lrs/Rrs`, etc.
fn sample_spatial_vu(channel_vus: &[f32], frac: f32) -> f32 {
    let ch_len = channel_vus.len();
    if ch_len == 0 {
        return 0.0;
    }
    if ch_len == 1 {
        return channel_vus[0].clamp(0.0, 1.0);
    }
    let display_order: &[usize] = match ch_len {
        6 => &[4, 0, 2, 3, 1, 5],
        8 => &[6, 4, 0, 2, 3, 1, 5, 7],
        12 => &[10, 8, 4, 0, 2, 3, 1, 5, 9, 11, 6, 7],
        16 => &[14, 12, 10, 8, 6, 4, 0, 2, 3, 1, 5, 7, 9, 11, 13, 15],
        _ => &[0, 1],
    };
    let order_len = display_order.len().min(ch_len);
    if order_len <= 1 {
        return channel_vus[0].clamp(0.0, 1.0);
    }
    let pos = frac.clamp(0.0, 1.0) * (order_len - 1) as f32;
    let idx0 = (pos.floor() as usize).min(order_len - 1);
    let idx1 = (pos.ceil() as usize).min(order_len - 1);
    let blend = pos - idx0 as f32;
    let v0 = channel_vus.get(display_order[idx0]).copied().unwrap_or(0.0);
    let v1 = channel_vus.get(display_order[idx1]).copied().unwrap_or(v0);
    (v0 * (1.0 - blend) + v1 * blend).clamp(0.0, 1.0)
}

fn resolve_future_tracker_row(
    patterns: &[Vec<String>],
    start_order: i32,
    start_row: i32,
    row_offset: usize,
) -> Option<&str> {
    if patterns.is_empty() || start_order < 0 || start_row < 0 {
        return None;
    }
    let mut order = start_order as usize;
    let mut row = start_row as usize + row_offset;
    let mut hops = 0usize;
    while order < patterns.len() && hops < 16 {
        let pat = &patterns[order];
        if pat.is_empty() {
            order += 1;
            hops += 1;
            continue;
        }
        if row < pat.len() {
            return Some(pat[row].as_str());
        }
        row -= pat.len();
        order += 1;
        hops += 1;
    }
    None
}

impl FluidScoreSimState {
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        spectrum: &[f32],
        channel_vus: &[f32],
        tracker_patterns: &[Vec<String>],
        tracker_order: i32,
        tracker_row: i32,
        tracker_channels: Option<i32>,
        frame_dt: f32,
        aspect_ratio: f32,
        is_playing: bool,
        time_s: f32,
        initialized: bool,
    ) -> (FluidScoreParams, [[f32; 4]; FLUID_SCORE_LANE_COUNT], u32) {
        let dt = frame_dt.clamp(0.001, 0.05);
        self.frame_seq = self.frame_seq.wrapping_add(1);

        let substeps = if !initialized {
            1
        } else if is_playing && dt > 0.025 {
            2
        } else {
            1
        };
        let sim_dt = dt / (substeps as f32);

        let (bands, band_tilts) = compute_16_perceptual_bands(spectrum);
        let raw_bass = (band_energy(spectrum, 1, 14) / 60.0).clamp(0.0, 1.2);
        let raw_mids = (band_energy(spectrum, 14, 96) / 48.0).clamp(0.0, 1.2);
        let raw_treble = (band_energy(spectrum, 96, 360) / 34.0).clamp(0.0, 1.2);
        let raw_overall = (raw_bass * 0.42 + raw_mids * 0.36 + raw_treble * 0.22).clamp(0.0, 1.2);

        let smooth_up = 1.0 - (-dt * 22.0).exp();
        let smooth_dn = 1.0 - (-dt * 6.5).exp();
        let track_env = |cur: &mut f32, target: f32| {
            let k = if target > *cur { smooth_up } else { smooth_dn };
            *cur += (target - *cur) * k;
        };
        let active_scale = if is_playing { 1.0 } else { 0.0 };
        track_env(&mut self.bass_env, raw_bass * active_scale);
        track_env(&mut self.mid_env, raw_mids * active_scale);
        track_env(&mut self.treble_env, raw_treble * active_scale);
        track_env(&mut self.overall_env, raw_overall * active_scale);

        let max_vu = channel_vus.iter().copied().fold(0.0f32, f32::max);
        let use_spatial = max_vu > 0.01 && tracker_channels.is_none();

        // Update 16 center-out spectral voices & onset flux
        for (v, voice) in self.voices.iter_mut().enumerate() {
            let b = VOICE_TO_BAND[v];
            let band_e = if is_playing { bands[b] } else { 0.0 };
            let flux = (band_e - self.prev_bands[b]).max(0.0);

            let frac = v as f32 / (FLUID_VOICE_COUNT - 1) as f32;
            let spatial_mod = if use_spatial {
                0.42 + 0.78 * sample_spatial_vu(channel_vus, frac)
            } else {
                1.0
            };
            let zone_e = (band_e * spatial_mod).clamp(0.0, 1.0);

            let centroid_shift = band_tilts[b] * 0.018 * zone_e;
            let target_x = (voice.anchor_x + centroid_shift).clamp(0.05, 0.95);
            let glide_k = 1.0 - (-dt * 12.0).exp();
            voice.cur_x += (target_x - voice.cur_x) * glide_k;
            voice.hue_x = voice.cur_x;

            let env_k = if zone_e > voice.env {
                1.0 - (-dt * 26.0).exp()
            } else {
                1.0 - (-dt * 7.5).exp()
            };
            voice.env += (zone_e - voice.env) * env_k;

            if flux > 0.065 {
                voice.onset = (voice.onset + flux * 2.0).min(1.0);
            } else {
                voice.onset *= (-dt * 6.0).exp();
            }

            voice.swirl_phase = (voice.swirl_phase + dt * (1.8 + voice.env * 3.5)) % TAU;
        }
        self.prev_bands = bands;

        let scroll_speed = if is_playing {
            0.55 + self.overall_env * 0.25
        } else {
            0.0
        };
        self.scroll_phase = (self.scroll_phase + dt * scroll_speed) % 1000.0;

        let has_tracker =
            is_playing && !tracker_patterns.is_empty() && tracker_channels.unwrap_or(0) > 0;

        let mut lanes = [[0.0f32; 4]; FLUID_SCORE_LANE_COUNT];
        let mut emitters = [[0.0f32; 4]; FLUID_VOICE_COUNT];
        let mut rungs = [[0.0f32; 4]; FLUID_RUNG_COUNT];

        if has_tracker {
            let cur_pos = (tracker_order, tracker_row);
            if let Some(prev_pos) = self.last_tracker_pos {
                if prev_pos != cur_pos {
                    if self.time_since_row > 0.02 && self.time_since_row < 0.6 {
                        let inst_rps = (1.0 / self.time_since_row).clamp(2.0, 24.0);
                        self.rows_per_sec = self.rows_per_sec * 0.7 + inst_rps * 0.3;
                    }
                    self.time_since_row = 0.0;
                    self.row_subfrac = 0.0;
                } else {
                    self.time_since_row += dt;
                    self.row_subfrac = (self.time_since_row * self.rows_per_sec).min(0.95);
                }
            } else {
                self.time_since_row = 0.0;
                self.row_subfrac = 0.0;
            }
            self.last_tracker_pos = Some(cur_pos);

            let n_ch = (tracker_channels.unwrap_or(1).max(1) as usize).min(64);
            let mut row_notes =
                vec![vec![(None::<u8>, false); FLUID_VOICE_COUNT]; FLUID_SCORE_ROWS];
            let mut rung_write = 0usize;

            for (r, row_slot) in row_notes.iter_mut().enumerate().take(FLUID_SCORE_ROWS) {
                if let Some(row_str) =
                    resolve_future_tracker_row(tracker_patterns, tracker_order, tracker_row, r)
                {
                    let parsed = parse_tracker_row_notes(row_str);
                    let mut active_xs = Vec::new();
                    for (ch_idx, maybe_midi, note_off) in parsed {
                        if ch_idx >= n_ch {
                            continue;
                        }
                        let v_idx = if n_ch <= FLUID_VOICE_COUNT {
                            ch_idx
                        } else {
                            (ch_idx * FLUID_VOICE_COUNT) / n_ch
                        };
                        if v_idx < FLUID_VOICE_COUNT {
                            if let Some(midi) = maybe_midi {
                                let x = midi_to_x(midi);
                                row_slot[v_idx] = (Some(midi), false);
                                active_xs.push(x);
                            } else if note_off && row_slot[v_idx].0.is_none() {
                                row_slot[v_idx] = (None, true);
                            }
                        }
                    }

                    if active_xs.len() >= 2 && rung_write < FLUID_RUNG_COUNT {
                        let min_x = active_xs.iter().copied().fold(1.0f32, f32::min);
                        let max_x = active_xs.iter().copied().fold(0.0f32, f32::max);
                        let y_prog = ((r as f32 - self.row_subfrac)
                            / (FLUID_SCORE_ROWS as f32 - 1.0))
                            .clamp(0.0, 1.0);
                        if max_x - min_x > 0.015 {
                            rungs[rung_write] = [min_x, max_x, y_prog, 0.85];
                            rung_write += 1;
                        }
                    }
                }
            }

            // Fill voice lanes backward/forward so notes form continuous S-curved rails
            for v in 0..FLUID_VOICE_COUNT {
                let base_idx = v * FLUID_SCORE_ROWS;
                if n_ch <= FLUID_VOICE_COUNT && v >= n_ch {
                    for r in 0..FLUID_SCORE_ROWS {
                        let x = self.voices[v].anchor_x;
                        lanes[base_idx + r] = [x, 0.0, 0.0, x];
                    }
                    emitters[v] = [self.voices[v].anchor_x, 0.0, 0.0, self.voices[v].anchor_x];
                    continue;
                }

                let fallback_x = self.voices[v].cur_x;
                let mut cur_x = fallback_x;
                for row in &row_notes {
                    if let Some(midi) = row[v].0 {
                        cur_x = midi_to_x(midi);
                        break;
                    }
                }

                let ch_vu = if n_ch <= FLUID_VOICE_COUNT {
                    channel_vus.get(1 + v).copied().unwrap_or(0.0)
                } else {
                    let ch_mapped = (v * n_ch) / FLUID_VOICE_COUNT;
                    channel_vus.get(1 + ch_mapped).copied().unwrap_or(0.0)
                };

                let mut last_note_row: Option<usize> = None;
                for (r, row) in row_notes.iter().enumerate() {
                    let (maybe_midi, note_off) = row[v];
                    let mut onset_val = 0.0f32;
                    if let Some(midi) = maybe_midi {
                        cur_x = midi_to_x(midi);
                        last_note_row = Some(r);
                        onset_val = 1.0;
                    } else if note_off {
                        last_note_row = None;
                    } else if let Some(nr) = last_note_row {
                        let age = r.saturating_sub(nr) as f32;
                        onset_val = (1.0 - age * 0.28).max(0.0);
                    }

                    let sustain_e = if last_note_row.is_some() {
                        0.78
                    } else {
                        (ch_vu * 0.45).clamp(0.0, 0.55)
                    };
                    let lane_idx = base_idx + r;
                    lanes[lane_idx] = [cur_x, sustain_e.clamp(0.0, 1.0), onset_val, cur_x];
                }

                // Smooth 3-tap box filter over rows 1..30 so pitch transitions form sleek S-curves
                let orig_x: Vec<f32> = (0..FLUID_SCORE_ROWS)
                    .map(|r| lanes[base_idx + r][0])
                    .collect();
                for r in 1..(FLUID_SCORE_ROWS - 1) {
                    let sx = orig_x[r - 1] * 0.25 + orig_x[r] * 0.50 + orig_x[r + 1] * 0.25;
                    lanes[base_idx + r][0] = sx;
                    lanes[base_idx + r][3] = sx;
                }

                // Pulsed note-onset bursts + spline tangent steering into the fluid chamber
                let surface_x = lanes[base_idx][0];
                let surface_onset = lanes[base_idx][2];
                let spline_slope = (lanes[base_idx][0] - lanes[base_idx + 2][0]) * 14.0;
                let burst = if surface_onset > 0.5 {
                    0.85 + ch_vu * 0.60
                } else {
                    (ch_vu * 0.25 + self.voices[v].env * 0.12).clamp(0.0, 0.35)
                };
                let emit_strength = if ch_vu > 0.03 || surface_onset > 0.1 {
                    burst.clamp(0.0, 1.45)
                } else {
                    0.0
                };
                let alt_sign = if v % 2 == 0 { 0.18 } else { -0.18 };
                let jet_vx =
                    (spline_slope * 0.70 + self.voices[v].swirl_phase.sin() * 0.28 + alt_sign)
                        .clamp(-0.9, 0.9);
                emitters[v] = [surface_x, emit_strength, jet_vx, surface_x];
            }
        } else {
            self.last_tracker_pos = None;

            // Advance upward-scrolling chord rungs
            for rung in &mut self.spectral_rungs {
                if rung.active {
                    rung.y_progress -= dt * (0.48 + self.overall_env * 0.18);
                    rung.energy *= (-dt * 0.35).exp();
                    if rung.y_progress < 0.0 || !is_playing {
                        rung.active = false;
                    }
                }
            }

            self.rung_cooldown = (self.rung_cooldown - dt).max(0.0);
            if is_playing && self.rung_cooldown <= 0.0 {
                let mut active_indices = [0usize; FLUID_VOICE_COUNT];
                let mut active_count = 0usize;
                for (v, voice) in self.voices.iter().enumerate() {
                    if voice.onset > 0.26 || voice.env > 0.32 {
                        active_indices[active_count] = v;
                        active_count += 1;
                    }
                }
                if active_count >= 2 {
                    let span_start = (self.frame_seq as usize) % (active_count - 1);
                    let max_width = active_count - 1 - span_start;
                    let span_width = (1 + (self.frame_seq as usize / 3) % 4).min(max_width);
                    let v0 = active_indices[span_start];
                    let v1 = active_indices[span_start + span_width];
                    let x0 = self.voices[v0].cur_x.min(self.voices[v1].cur_x);
                    let x1 = self.voices[v0].cur_x.max(self.voices[v1].cur_x);
                    if x1 - x0 > 0.03 {
                        let e = ((self.voices[v0].env + self.voices[v1].env) * 0.55
                            + self.overall_env * 0.45)
                            .clamp(0.3, 1.0);
                        self.spectral_rungs[self.rung_cursor] = RungEvent {
                            x0,
                            x1,
                            y_progress: 0.96,
                            energy: e,
                            active: true,
                        };
                        self.rung_cursor = (self.rung_cursor + 1) % FLUID_RUNG_COUNT;
                        self.rung_cooldown = 0.095;
                    }
                }
            }

            // Populate 16 center-out voice spline lanes with balanced prominence
            for v in 0..FLUID_VOICE_COUNT {
                let voice = &self.voices[v];
                let left_e = if v > 0 { self.voices[v - 1].env } else { 0.0 };
                let right_e = if v + 1 < FLUID_VOICE_COUNT {
                    self.voices[v + 1].env
                } else {
                    0.0
                };
                let local_bg = (left_e + right_e) * 0.35;
                let prominence = (voice.env - local_bg * 0.55).max(0.0);
                let active_gate = ((voice.env - 0.14) / 0.28).clamp(0.0, 1.0);
                let energy_mix = voice.env * 0.58 + prominence * 0.62;

                let base_e = if is_playing {
                    ((energy_mix * 0.92 + voice.onset * 0.65) * active_gate).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                // Steer voice from anchor_x into cur_x with organic harmonic bend
                let steer_x = (voice.anchor_x
                    + (voice.swirl_phase * 0.5).sin() * 0.025 * active_gate)
                    .clamp(0.04, 0.96);

                for r in 0..FLUID_SCORE_ROWS {
                    let y_frac = r as f32 / (FLUID_SCORE_ROWS - 1) as f32;
                    let bend_t = ((y_frac - 0.10) / 0.46).clamp(0.0, 1.0);
                    let smooth_bend = bend_t * bend_t * (3.0 - 2.0 * bend_t);
                    let x_pos = voice.cur_x + (steer_x - voice.cur_x) * smooth_bend;

                    let wave = (0.5
                        + 0.5 * ((y_frac * 9.5 + self.scroll_phase * 5.2 + v as f32 * 0.7).sin()))
                    .powf(3.0);
                    let surface_boost = (1.0 - y_frac).powf(2.0) * voice.onset * 0.70;
                    let row_energy = (base_e * (0.45 + 0.55 * wave) + surface_boost * active_gate)
                        .clamp(0.0, 1.0);
                    let row_onset = if is_playing {
                        (voice.onset * active_gate * (0.4 + 0.6 * wave)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };

                    let lane_idx = v * FLUID_SCORE_ROWS + r;
                    lanes[lane_idx] = [x_pos, row_energy, row_onset, voice.hue_x];
                }

                let emit_strength = if is_playing {
                    ((energy_mix * 0.85 + voice.onset * 1.10) * active_gate).clamp(0.0, 1.45)
                } else {
                    0.0
                };
                let spline_slope = (voice.cur_x - steer_x) * 8.0;
                let center_out = if v < FLUID_VOICE_COUNT / 2 {
                    -0.18
                } else {
                    0.18
                };
                let jet_vx = (spline_slope * 0.70
                    + voice.swirl_phase.sin() * (0.20 + emit_strength * 0.18)
                    + center_out)
                    .clamp(-0.9, 0.9);
                emitters[v] = [voice.cur_x, emit_strength, jet_vx, voice.hue_x];
            }

            for (i, rung) in self.spectral_rungs.iter().enumerate() {
                if rung.active {
                    rungs[i] = [rung.x0, rung.x1, rung.y_progress, rung.energy];
                }
            }
        }

        let is_silent = !is_playing || self.overall_env < 0.01;
        let dye_decay = if is_silent { 0.92 } else { 0.996 };
        let vel_decay = if is_silent { 0.94 } else { 0.986 };
        let vorticity = 4.2 + self.bass_env * 2.0;
        let buoyancy = 1.4 + self.overall_env * 0.6;

        let params = FluidScoreParams {
            sim_info: [sim_dt, time_s, aspect_ratio.max(0.35), FLUID_SURFACE_Y],
            audio_levels: [
                self.bass_env,
                self.mid_env,
                self.treble_env,
                self.overall_env,
            ],
            mode_info: [
                self.scroll_phase,
                if has_tracker { 1.0 } else { 0.0 },
                0.0,
                self.frame_seq as f32,
            ],
            fluid_cfg: [vorticity, dye_decay, vel_decay, buoyancy],
            emitters,
            rungs,
        };

        (params, lanes, substeps)
    }
}

/// Operating mode for the shared 2D Stable Fluids pool (`FluidEffectMode`).
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidEffectMode {
    FireSim = 0,
    BiolumOcean = 1,
    SolarPhotosphere = 2,
    StormClouds = 3,
    GlassWaterSubsurface = 4,
}

impl FluidScoreSimState {
    /// Steps the shared 16-band perceptual onset-flux + spatial VU fluid driver for any
    /// effect visualizer reusing the `Fluid2D` buffer pool (`ID 6`, `7`, `16`, `20`, `28`).
    #[allow(clippy::too_many_arguments)]
    pub fn step_effect(
        &mut self,
        mode: FluidEffectMode,
        spectrum: &[f32],
        channel_vus: &[f32],
        frame_dt: f32,
        aspect_ratio: f32,
        is_playing: bool,
        time_s: f32,
        intensity_gate: f32,
        initialized: bool,
    ) -> (FluidScoreParams, u32) {
        let dt = frame_dt.clamp(0.001, 0.05);
        self.frame_seq = self.frame_seq.wrapping_add(1);

        let substeps = if !initialized {
            1
        } else if is_playing && dt > 0.025 {
            2
        } else {
            1
        };
        let sim_dt = dt / (substeps as f32);

        let (bands, band_tilts) = compute_16_perceptual_bands(spectrum);
        let raw_bass = (band_energy(spectrum, 1, 14) / 60.0).clamp(0.0, 1.2);
        let raw_mids = (band_energy(spectrum, 14, 96) / 48.0).clamp(0.0, 1.2);
        let raw_treble = (band_energy(spectrum, 96, 360) / 34.0).clamp(0.0, 1.2);
        let raw_overall = (raw_bass * 0.42 + raw_mids * 0.36 + raw_treble * 0.22).clamp(0.0, 1.2);

        let smooth_up = 1.0 - (-dt * 22.0).exp();
        let smooth_dn = 1.0 - (-dt * 6.5).exp();
        let track_env = |cur: &mut f32, target: f32| {
            let k = if target > *cur { smooth_up } else { smooth_dn };
            *cur += (target - *cur) * k;
        };
        let active_scale = if is_playing {
            intensity_gate.clamp(0.0, 1.0)
        } else {
            0.0
        };
        track_env(&mut self.bass_env, raw_bass * active_scale);
        track_env(&mut self.mid_env, raw_mids * active_scale);
        track_env(&mut self.treble_env, raw_treble * active_scale);
        track_env(&mut self.overall_env, raw_overall * active_scale);

        let max_vu = channel_vus.iter().copied().fold(0.0f32, f32::max);
        let use_spatial = max_vu > 0.01;

        let mut emitters = [[0.0f32; 4]; FLUID_VOICE_COUNT];
        for (v, voice) in self.voices.iter_mut().enumerate() {
            let b = VOICE_TO_BAND[v];
            let band_e = if is_playing { bands[b] } else { 0.0 };
            let flux = (band_e - self.prev_bands[b]).max(0.0);

            let frac = v as f32 / (FLUID_VOICE_COUNT - 1) as f32;
            let spatial_mod = if use_spatial {
                0.45 + 0.75 * sample_spatial_vu(channel_vus, frac)
            } else {
                1.0
            };
            let zone_e = (band_e * spatial_mod * active_scale).clamp(0.0, 1.0);

            let centroid_shift = band_tilts[b] * 0.020 * zone_e;
            let target_x = (voice.anchor_x + centroid_shift).clamp(0.04, 0.96);
            let glide_k = 1.0 - (-dt * 12.0).exp();
            voice.cur_x += (target_x - voice.cur_x) * glide_k;
            voice.hue_x = voice.cur_x;

            let env_k = if zone_e > voice.env {
                1.0 - (-dt * 26.0).exp()
            } else {
                1.0 - (-dt * 7.5).exp()
            };
            voice.env += (zone_e - voice.env) * env_k;

            if flux > 0.055 {
                voice.onset = (voice.onset + flux * 2.2 * active_scale).min(1.0);
            } else {
                voice.onset *= (-dt * 6.0).exp();
            }
            voice.swirl_phase = (voice.swirl_phase + dt * (1.8 + voice.env * 3.5)) % TAU;
        }
        self.prev_bands = bands;

        for (v, voice) in self.voices.iter().enumerate() {
            let left_e = if v > 0 { self.voices[v - 1].env } else { 0.0 };
            let right_e = if v + 1 < FLUID_VOICE_COUNT {
                self.voices[v + 1].env
            } else {
                0.0
            };
            let local_bg = (left_e + right_e) * 0.35;
            let prominence = (voice.env - local_bg * 0.50).max(0.0);
            let emit_str = ((voice.env * 0.65 + prominence * 0.55 + voice.onset * 0.85)
                * active_scale)
                .clamp(0.0, 1.5);
            let jet_vx = (voice.swirl_phase.sin() * (0.28 + emit_str * 0.25)).clamp(-0.9, 0.9);
            emitters[v] = [voice.cur_x, emit_str, jet_vx, voice.onset];
        }

        let scroll_speed = if is_playing {
            0.55 + self.overall_env * 0.25
        } else {
            0.0
        };
        self.scroll_phase = (self.scroll_phase + dt * scroll_speed) % 1000.0;

        let is_silent = !is_playing || intensity_gate < 0.01 || self.overall_env < 0.01;
        let (vorticity, dye_decay, vel_decay, buoyancy) = match mode {
            FluidEffectMode::FireSim => (
                5.4 + self.bass_env * 2.4,
                if is_silent { 0.88 } else { 0.986 },
                if is_silent { 0.92 } else { 0.984 },
                2.2 + self.overall_env * 0.9,
            ),
            FluidEffectMode::BiolumOcean => (
                4.8 + self.bass_env * 2.2,
                if is_silent { 0.965 } else { 0.992 },
                if is_silent { 0.96 } else { 0.988 },
                0.0,
            ),
            FluidEffectMode::SolarPhotosphere => (
                5.2 + self.bass_env * 2.6,
                if is_silent { 0.96 } else { 0.976 },
                if is_silent { 0.95 } else { 0.985 },
                0.6 + self.overall_env * 0.4,
            ),
            FluidEffectMode::StormClouds => (
                4.6 + self.bass_env * 2.5,
                if is_silent { 0.982 } else { 0.993 },
                if is_silent { 0.96 } else { 0.988 },
                0.35 + self.mid_env * 0.35,
            ),
            FluidEffectMode::GlassWaterSubsurface => (
                4.5 + self.bass_env * 2.2,
                if is_silent { 0.94 } else { 0.993 },
                if is_silent { 0.95 } else { 0.986 },
                0.0,
            ),
        };

        let params = FluidScoreParams {
            sim_info: [
                sim_dt,
                time_s,
                aspect_ratio.max(0.35),
                intensity_gate.clamp(0.0, 1.0),
            ],
            audio_levels: [
                self.bass_env,
                self.mid_env,
                self.treble_env,
                self.overall_env,
            ],
            mode_info: [
                self.scroll_phase,
                (mode as u32) as f32,
                intensity_gate.clamp(0.0, 1.0),
                self.frame_seq as f32,
            ],
            fluid_cfg: [vorticity, dye_decay, vel_decay, buoyancy],
            emitters,
            rungs: [[0.0; 4]; FLUID_RUNG_COUNT],
        };

        (params, substeps)
    }
}
