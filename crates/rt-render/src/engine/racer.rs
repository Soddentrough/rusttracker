use crate::state::{SynthwaveRacerCamera, SynthwaveTerrainMode};
use std::f32::consts::TAU;

pub const RACER_RIVAL_COUNT: usize = 6;
pub const RACER_FX_INSTANCE_COUNT: u32 = 64;
pub const TERRAIN_FX_INSTANCE_COUNT: u32 = 48;
pub const RACER_FX_VERTICES_PER_QUAD: u32 = 6;
pub const RACER_TRAVEL_LOOP_LEN: f32 = 4680.0;

const FRONT_WHEEL_RADIUS: f32 = 0.315;
const REAR_WHEEL_RADIUS: f32 = 0.335;
const BASE_SPEED_MPS: f32 = 75.0;
const BOOST_SPEED_ADD_MPS: f32 = 42.0;

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RacerParams {
    /// [sub_bass_env, kick_onset, mid_env, treble_env]
    pub audio_bands: [f32; 4],
    /// [left_env, right_env, bpm_norm, beat_phase]
    pub stereo_bpm: [f32; 4],
    /// [travel_z (mod 4680.0), speed_mps, curve_at_car, hill_slope_at_car]
    pub track_motion: [f32; 4],
    /// [sway_x, yaw_rad, roll_rad, pitch_rad]
    pub car_pose: [f32; 4],
    /// [front_spin_rad, rear_spin_rad, front_steer_rad, boost_energy]
    pub car_wheels: [f32; 4],
    /// [eye.x, eye.y, eye.z, fov_deg]
    pub cam_pos: [f32; 4],
    /// [wrapped_time, camera_mode_f32, bloom_intensity, hill_amp]
    pub flags: [f32; 4],
    /// Up to 6 rival coupes: [lane_x, rel_z, speed_rel_mps, palette_id]
    /// (rel_z <= -900.0 means inactive)
    pub rivals: [[f32; 4]; RACER_RIVAL_COUNT],
}

impl Default for RacerParams {
    fn default() -> Self {
        Self::for_static_time(
            0.0,
            glam::Vec3::new(0.0, 1.5, 0.6),
            48.0,
            SynthwaveRacerCamera::Chase,
            0.0,
            0.0,
            0.0,
        )
    }
}

impl RacerParams {
    /// Deterministic `RacerParams` builder for static snapshot rendering and GPU tests.
    pub fn for_static_time(
        smooth_time: f32,
        eye: glam::Vec3,
        fov_deg: f32,
        cam_mode: SynthwaveRacerCamera,
        bass_pulse: f32,
        mid_pulse: f32,
        treble_pulse: f32,
    ) -> Self {
        let t = if smooth_time.is_finite() {
            smooth_time
        } else {
            0.0
        };
        let bass = bass_pulse.clamp(0.0, 1.5);
        let mid = mid_pulse.clamp(0.0, 1.5);
        let treble = treble_pulse.clamp(0.0, 1.5);

        let sway_phase = t * 0.45;
        let sway_x = sway_phase.sin() * 0.35 + (sway_phase * 0.5).sin() * 0.15;
        let sway_vel = sway_phase.cos() * 0.35 * 0.45 + (sway_phase * 0.5).cos() * 0.15 * 0.225;
        let yaw_rad = (sway_vel * 0.22).clamp(-0.055, 0.055);
        let roll_rad = (-sway_phase.cos() * 0.036).clamp(-0.036, 0.036);
        let pitch_rad = (-bass * 0.015).clamp(-0.018, 0.0);

        let travel_z = (t * BASE_SPEED_MPS).rem_euclid(RACER_TRAVEL_LOOP_LEN);
        let rear_spin_rad = (travel_z / REAR_WHEEL_RADIUS).rem_euclid(TAU * 1000.0);
        let front_spin_rad = (travel_z / FRONT_WHEEL_RADIUS).rem_euclid(TAU * 1000.0);
        let front_steer_rad = (yaw_rad * 2.2).clamp(-0.18, 0.18);
        let boost_energy = (bass * 0.65).clamp(0.0, 1.2);
        let speed_mps = BASE_SPEED_MPS + boost_energy * 24.0;
        let kick_onset = (bass * 0.45).clamp(0.0, 1.0);
        let bpm = 120.0_f32;
        let beat_phase = (t * (bpm / 60.0)).rem_euclid(1.0);

        let rivals: [[f32; 4]; RACER_RIVAL_COUNT] = [
            [-4.1, 28.0, -14.0, 0.0],
            [4.2, 52.0, -18.0, 1.0],
            [-4.9, 96.0, -11.0, 2.0],
            [4.8, 138.0, -22.0, 3.0],
            [-4.3, 195.0, -16.0, 4.0],
            [5.0, -28.0, -12.0, 5.0],
        ];

        Self {
            audio_bands: [bass, kick_onset, mid, treble],
            stereo_bpm: [bass * 0.8, bass * 0.8, bpm / 140.0, beat_phase],
            track_motion: [travel_z, speed_mps, 0.0, 0.0],
            car_pose: [sway_x, yaw_rad, roll_rad, pitch_rad],
            car_wheels: [front_spin_rad, rear_spin_rad, front_steer_rad, boost_energy],
            cam_pos: [eye.x, eye.y, eye.z, fov_deg],
            flags: [t, cam_mode as u32 as f32, 0.32, 1.0],
            rivals,
        }
    }

    /// Deterministic `RacerParams` builder for Visualizer 13 (`Synthwave Terrain`) static snapshots & tests.
    #[allow(clippy::too_many_arguments)]
    pub fn for_terrain_static(
        cam_z: f32,
        smooth_time: f32,
        eye: glam::Vec3,
        fov_deg: f32,
        mode: SynthwaveTerrainMode,
        aspect: f32,
        bass_pulse: f32,
        mid_pulse: f32,
        treble_pulse: f32,
    ) -> Self {
        let t = if smooth_time.is_finite() {
            smooth_time
        } else {
            0.0
        };
        let cz = if cam_z.is_finite() {
            cam_z.rem_euclid(6000.0)
        } else {
            0.0
        };
        let asp = if aspect.is_finite() && aspect > 0.0 {
            aspect.clamp(0.25, 6.0)
        } else {
            16.0 / 9.0
        };
        let bass = bass_pulse.clamp(0.0, 1.5);
        let mid = mid_pulse.clamp(0.0, 1.5);
        let treble = treble_pulse.clamp(0.0, 1.5);

        let is_eclipse = mode == SynthwaveTerrainMode::SolarEclipse;
        let bloom_intensity = if is_eclipse { 0.44 } else { 0.36 };
        let kick_onset = (bass * 0.65).clamp(0.0, 1.0);
        let bpm = 124.0_f32;
        let beat_phase = (t * (bpm / 60.0)).rem_euclid(1.0);
        let shockwave_phase = (t * 0.65).rem_euclid(1.0);
        let lightning_flash = if is_eclipse { 0.55 } else { 0.14 };

        let cam_sway_x = (t * 0.17).sin() * 0.55;
        let cam_hover_y = 1.65 + (t * 0.28).sin() * 0.22;
        let cam_roll_rad = (t * 0.13).sin() * 0.015;
        let meteor_seed = 0.37;

        let aurora_phase = t * 0.22;
        let godray_energy = (0.35 + mid * 0.65 + bass * 0.25).clamp(0.0, 1.5);
        let mountain_energy = (0.35 + bass * 0.55 + mid * 0.35).clamp(0.0, 1.5);
        let boost_energy = (bass * 0.70 + kick_onset * 0.30).clamp(0.0, 1.5);

        // 4 visible shooting stars + 2 inactive slots for clean deterministic sky showcase
        let meteors: [[f32; 4]; RACER_RIVAL_COUNT] = [
            [-0.78, 0.54, 0.32, 1.0],
            [0.64, 0.48, 0.58, -1.0],
            [-0.32, 0.61, 0.18, 1.0],
            [0.92, 0.36, 0.44, -1.0],
            [0.10, 0.52, -1.0, 1.0],
            [-0.55, 0.40, -1.0, -1.0],
        ];

        Self {
            audio_bands: [bass, kick_onset, mid, treble],
            stereo_bpm: [bass * 0.85, bass * 0.80, bpm / 140.0, beat_phase],
            track_motion: [cz, 38.0, shockwave_phase, lightning_flash],
            car_pose: [cam_sway_x, cam_hover_y, cam_roll_rad, meteor_seed],
            car_wheels: [aurora_phase, godray_energy, mountain_energy, boost_energy],
            cam_pos: [eye.x, eye.y, eye.z, fov_deg],
            flags: [t, mode as u32 as f32, bloom_intensity, asp],
            rivals: meteors,
        }
    }
}

#[derive(Clone, Debug)]
struct RivalState {
    lane_x: f32,
    rel_z: f32,
    speed_rel_mps: f32,
    palette_id: f32,
}

/// CPU-side simulation state for Visualizer 14 (`Synthwave 3D Racer`).
///
/// Tracks smoothed audio envelopes, kick onset detection, BPM phase, integrated
/// odometer (`travel_z`), ratio-matched wheel spin, player car body dynamics,
/// and 6 non-colliding rival coupes in the outer lanes.
#[derive(Clone, Debug)]
pub struct RacerSimState {
    sub_bass_env: f32,
    sub_bass_slow: f32,
    kick_onset: f32,
    kick_cooldown: f32,
    mid_env: f32,
    treble_env: f32,
    left_env: f32,
    right_env: f32,
    boost_energy: f32,
    beat_phase: f32,
    travel_z: f32,
    speed_mps: f32,
    front_spin_rad: f32,
    rear_spin_rad: f32,
    roll_rad: f32,
    pitch_rad: f32,
    rivals: [RivalState; RACER_RIVAL_COUNT],
    // Terrain-specific simulation state (reuses audio envelopes above)
    shockwave_phase: f32,
    lightning_flash: f32,
    lightning_cooldown: f32,
    aurora_phase: f32,
    meteor_cooldown: f32,
    meteor_seq: u32,
    meteors: [[f32; 4]; RACER_RIVAL_COUNT],
}

impl Default for RacerSimState {
    fn default() -> Self {
        Self {
            sub_bass_env: 0.0,
            sub_bass_slow: 0.0,
            kick_onset: 0.0,
            kick_cooldown: 0.0,
            mid_env: 0.0,
            treble_env: 0.0,
            left_env: 0.0,
            right_env: 0.0,
            boost_energy: 0.0,
            beat_phase: 0.0,
            travel_z: 0.0,
            speed_mps: BASE_SPEED_MPS,
            front_spin_rad: 0.0,
            rear_spin_rad: 0.0,
            roll_rad: 0.0,
            pitch_rad: 0.0,
            rivals: [
                RivalState {
                    lane_x: -4.1,
                    rel_z: 28.0,
                    speed_rel_mps: -14.0,
                    palette_id: 0.0,
                },
                RivalState {
                    lane_x: 4.2,
                    rel_z: 56.0,
                    speed_rel_mps: -18.0,
                    palette_id: 1.0,
                },
                RivalState {
                    lane_x: -4.9,
                    rel_z: 108.0,
                    speed_rel_mps: -11.5,
                    palette_id: 2.0,
                },
                RivalState {
                    lane_x: 4.8,
                    rel_z: 152.0,
                    speed_rel_mps: -21.0,
                    palette_id: 3.0,
                },
                RivalState {
                    lane_x: -4.3,
                    rel_z: 204.0,
                    speed_rel_mps: -16.0,
                    palette_id: 4.0,
                },
                RivalState {
                    lane_x: 5.0,
                    rel_z: -24.0,
                    speed_rel_mps: -12.5,
                    palette_id: 5.0,
                },
            ],
            shockwave_phase: 1.0,
            lightning_flash: 0.0,
            lightning_cooldown: 0.0,
            aurora_phase: 0.0,
            meteor_cooldown: 0.0,
            meteor_seq: 1,
            meteors: [[0.0, 0.45, -1.0, 1.0]; RACER_RIVAL_COUNT],
        }
    }
}

impl RacerSimState {
    #[inline]
    fn band_energy(spectrum: &[f32], start: usize, end: usize, scale: f32) -> f32 {
        if spectrum.is_empty() || start >= spectrum.len() {
            return 0.0;
        }
        let hi = end.min(spectrum.len());
        if hi <= start {
            return 0.0;
        }
        let mut sum = 0.0_f32;
        let mut peak = 0.0_f32;
        for &v in &spectrum[start..hi] {
            let s = if v.is_finite() && v > 0.0 { v } else { 0.0 };
            sum += s;
            if s > peak {
                peak = s;
            }
        }
        let avg = sum / (hi - start) as f32;
        ((avg * 0.55 + peak * 0.45) / scale).clamp(0.0, 1.5)
    }

    #[inline]
    fn smooth_env(current: f32, target: f32, attack_rate: f32, release_rate: f32, dt: f32) -> f32 {
        let rate = if target > current {
            attack_rate
        } else {
            release_rate
        };
        let alpha = (1.0 - (-rate * dt).exp()).clamp(0.0, 1.0);
        current + (target - current) * alpha
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        spectrum: &[f32],
        stereo_lr: [f32; 2],
        bpm: i32,
        dt: f32,
        is_playing: bool,
        wrapped_time: f32,
        cam_mode: SynthwaveRacerCamera,
        eye: glam::Vec3,
        fov_deg: f32,
    ) -> RacerParams {
        let dt_clamped = if dt.is_finite() {
            dt.clamp(0.0, 0.05)
        } else {
            0.0
        };

        let sub_raw = Self::band_energy(spectrum, 1, 6, 72.0);
        let mid_raw = Self::band_energy(spectrum, 18, 48, 56.0);
        let treble_raw = Self::band_energy(spectrum, 64, 160, 48.0);
        let left_raw = if stereo_lr[0].is_finite() {
            stereo_lr[0].clamp(0.0, 1.5)
        } else {
            0.0
        };
        let right_raw = if stereo_lr[1].is_finite() {
            stereo_lr[1].clamp(0.0, 1.5)
        } else {
            0.0
        };

        if dt_clamped > 0.0 {
            self.sub_bass_env = Self::smooth_env(self.sub_bass_env, sub_raw, 18.0, 6.5, dt_clamped);
            self.sub_bass_slow =
                Self::smooth_env(self.sub_bass_slow, sub_raw, 3.2, 2.4, dt_clamped);
            self.mid_env = Self::smooth_env(self.mid_env, mid_raw, 14.0, 5.5, dt_clamped);
            self.treble_env = Self::smooth_env(self.treble_env, treble_raw, 20.0, 8.0, dt_clamped);
            self.left_env = Self::smooth_env(self.left_env, left_raw, 16.0, 6.0, dt_clamped);
            self.right_env = Self::smooth_env(self.right_env, right_raw, 16.0, 6.0, dt_clamped);

            self.kick_cooldown = (self.kick_cooldown - dt_clamped).max(0.0);
            let transient = sub_raw - self.sub_bass_slow;
            if is_playing && transient > 0.14 && sub_raw > 0.25 && self.kick_cooldown <= 0.0 {
                self.kick_onset = (transient * 2.4).clamp(0.45, 1.0);
                self.kick_cooldown = 0.16;
            } else {
                self.kick_onset = (self.kick_onset * (-8.5 * dt_clamped).exp()).clamp(0.0, 1.0);
            }

            let boost_target = if is_playing {
                (self.sub_bass_env * 0.55 + self.kick_onset * 0.65).clamp(0.0, 1.35)
            } else {
                0.0
            };
            self.boost_energy =
                Self::smooth_env(self.boost_energy, boost_target, 9.0, 3.2, dt_clamped);
        }

        let effective_bpm = if (40..=260).contains(&bpm) {
            bpm as f32
        } else {
            120.0
        };
        let bpm_norm = (effective_bpm / 140.0).clamp(0.0, 2.0);

        let target_speed = if is_playing {
            BASE_SPEED_MPS + self.boost_energy * BOOST_SPEED_ADD_MPS
        } else {
            0.0
        };
        if dt_clamped > 0.0 {
            self.speed_mps = Self::smooth_env(self.speed_mps, target_speed, 4.5, 2.5, dt_clamped);
            if is_playing {
                self.beat_phase =
                    (self.beat_phase + (effective_bpm / 60.0) * dt_clamped).rem_euclid(1.0);
                let ds = self.speed_mps * dt_clamped;
                self.travel_z = (self.travel_z + ds).rem_euclid(RACER_TRAVEL_LOOP_LEN);
                self.rear_spin_rad =
                    (self.rear_spin_rad + ds / REAR_WHEEL_RADIUS).rem_euclid(TAU * 1000.0);
                self.front_spin_rad =
                    (self.front_spin_rad + ds / FRONT_WHEEL_RADIUS).rem_euclid(TAU * 1000.0);

                for rival in &mut self.rivals {
                    rival.rel_z += rival.speed_rel_mps * dt_clamped;
                    if rival.rel_z < -58.0 {
                        rival.rel_z += 318.0;
                    } else if rival.rel_z > 260.0 {
                        rival.rel_z -= 318.0;
                    }
                }
            }
        }

        let t = if wrapped_time.is_finite() {
            wrapped_time
        } else {
            0.0
        };
        let sway_phase = t * 0.45;
        let sway_x = sway_phase.sin() * 0.35 + (sway_phase * 0.5).sin() * 0.15;
        let sway_vel = sway_phase.cos() * 0.35 * 0.45 + (sway_phase * 0.5).cos() * 0.15 * 0.225;
        let yaw_rad = (sway_vel * 0.22).clamp(-0.055, 0.055);
        // Capped outward body roll & bass squat pitch so fenders stay clear of tires in LowWheel
        let target_roll = (-sway_phase.cos() * 0.036).clamp(-0.036, 0.036);
        let target_pitch = -(self.sub_bass_env * 0.012 + self.kick_onset * 0.010).clamp(0.0, 0.018);

        if dt_clamped > 0.0 {
            self.roll_rad = Self::smooth_env(self.roll_rad, target_roll, 10.0, 10.0, dt_clamped);
            self.pitch_rad = Self::smooth_env(self.pitch_rad, target_pitch, 14.0, 6.0, dt_clamped);
        }

        let front_steer_rad = (yaw_rad * 2.2).clamp(-0.18, 0.18);
        let curve_at_car = 0.0;
        let hill_slope_at_car = 0.0;

        let mut rivals_packed = [[0.0_f32; 4]; RACER_RIVAL_COUNT];
        for (dst, r) in rivals_packed.iter_mut().zip(self.rivals.iter()) {
            *dst = [r.lane_x, r.rel_z, r.speed_rel_mps, r.palette_id];
        }

        RacerParams {
            audio_bands: [
                self.sub_bass_env,
                self.kick_onset,
                self.mid_env,
                self.treble_env,
            ],
            stereo_bpm: [self.left_env, self.right_env, bpm_norm, self.beat_phase],
            track_motion: [
                self.travel_z,
                self.speed_mps,
                curve_at_car,
                hill_slope_at_car,
            ],
            car_pose: [sway_x, yaw_rad, self.roll_rad, self.pitch_rad],
            car_wheels: [
                self.front_spin_rad,
                self.rear_spin_rad,
                front_steer_rad,
                self.boost_energy,
            ],
            cam_pos: [eye.x, eye.y, eye.z, fov_deg],
            flags: [t, cam_mode as u32 as f32, 0.32, 1.0],
            rivals: rivals_packed,
        }
    }

    #[inline]
    fn terrain_hash01(seed: u32) -> f32 {
        let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
        x = (x >> 22) ^ x;
        (x & 0x00FF_FFFF) as f32 / 16_777_216.0
    }

    /// Steps audio-reactive simulation state for Visualizer 13 (`Synthwave Terrain`),
    /// reusing the 208-byte `RacerParams` uniform contract.
    #[allow(clippy::too_many_arguments)]
    pub fn step_terrain(
        &mut self,
        spectrum: &[f32],
        stereo_lr: [f32; 2],
        bpm: i32,
        dt: f32,
        is_playing: bool,
        cam_z: f32,
        wrapped_time: f32,
        mode: SynthwaveTerrainMode,
        aspect: f32,
        eye: glam::Vec3,
        fov_deg: f32,
    ) -> RacerParams {
        let dt_clamped = if dt.is_finite() {
            dt.clamp(0.0, 0.05)
        } else {
            0.0
        };
        let t = if wrapped_time.is_finite() {
            wrapped_time
        } else {
            0.0
        };
        let cz = if cam_z.is_finite() {
            cam_z.rem_euclid(6000.0)
        } else {
            0.0
        };
        let asp = if aspect.is_finite() && aspect > 0.0 {
            aspect.clamp(0.25, 6.0)
        } else {
            16.0 / 9.0
        };

        let sub_raw = Self::band_energy(spectrum, 1, 6, 72.0);
        let mid_raw = Self::band_energy(spectrum, 18, 48, 56.0);
        let treble_raw = Self::band_energy(spectrum, 64, 160, 48.0);
        let left_raw = if stereo_lr[0].is_finite() {
            stereo_lr[0].clamp(0.0, 1.5)
        } else {
            0.0
        };
        let right_raw = if stereo_lr[1].is_finite() {
            stereo_lr[1].clamp(0.0, 1.5)
        } else {
            0.0
        };

        let mut kick_triggered = false;
        if dt_clamped > 0.0 {
            self.sub_bass_env = Self::smooth_env(self.sub_bass_env, sub_raw, 18.0, 6.0, dt_clamped);
            self.sub_bass_slow =
                Self::smooth_env(self.sub_bass_slow, sub_raw, 3.2, 2.4, dt_clamped);
            self.mid_env = Self::smooth_env(self.mid_env, mid_raw, 14.0, 5.2, dt_clamped);
            self.treble_env = Self::smooth_env(self.treble_env, treble_raw, 20.0, 7.5, dt_clamped);
            self.left_env = Self::smooth_env(self.left_env, left_raw, 16.0, 6.0, dt_clamped);
            self.right_env = Self::smooth_env(self.right_env, right_raw, 16.0, 6.0, dt_clamped);

            self.kick_cooldown = (self.kick_cooldown - dt_clamped).max(0.0);
            let transient = sub_raw - self.sub_bass_slow;
            if is_playing && transient > 0.14 && sub_raw > 0.25 && self.kick_cooldown <= 0.0 {
                self.kick_onset = (transient * 2.4).clamp(0.45, 1.0);
                self.kick_cooldown = 0.18;
                kick_triggered = true;
            } else {
                self.kick_onset = (self.kick_onset * (-7.5 * dt_clamped).exp()).clamp(0.0, 1.0);
            }

            let boost_target = if is_playing {
                (self.sub_bass_env * 0.55 + self.kick_onset * 0.65).clamp(0.0, 1.35)
            } else {
                0.0
            };
            self.boost_energy =
                Self::smooth_env(self.boost_energy, boost_target, 9.0, 3.2, dt_clamped);
        }

        let effective_bpm = if (40..=260).contains(&bpm) {
            bpm as f32
        } else {
            120.0
        };
        let bpm_norm = (effective_bpm / 140.0).clamp(0.0, 2.0);
        let is_eclipse = mode == SynthwaveTerrainMode::SolarEclipse;

        if dt_clamped > 0.0 {
            if is_playing {
                self.beat_phase =
                    (self.beat_phase + (effective_bpm / 60.0) * dt_clamped).rem_euclid(1.0);
                self.aurora_phase = (self.aurora_phase
                    + dt_clamped * (0.18 + self.mid_env * 0.26 + self.treble_env * 0.14))
                    .rem_euclid(TAU * 100.0);
            }

            // Expanding kick shockwave halo / terrain scanline wave (0..1)
            if kick_triggered {
                self.shockwave_phase = 0.0;
            } else if self.shockwave_phase < 1.0 {
                self.shockwave_phase = (self.shockwave_phase + dt_clamped * 0.92).min(1.0);
            }

            // Sheet lightning flashes (intense in SolarEclipse, subtle atmospheric pulse in Twilight)
            self.lightning_cooldown = (self.lightning_cooldown - dt_clamped).max(0.0);
            if is_playing && kick_triggered && self.lightning_cooldown <= 0.0 {
                let threshold = if is_eclipse { 0.42 } else { 0.68 };
                if self.kick_onset >= threshold || self.treble_env > 0.45 {
                    self.lightning_flash = if is_eclipse { 0.95 } else { 0.38 };
                    self.lightning_cooldown = if is_eclipse { 0.45 } else { 1.4 };
                }
            } else {
                let decay = if is_eclipse { 5.2 } else { 6.5 };
                self.lightning_flash =
                    (self.lightning_flash * (-decay * dt_clamped).exp()).clamp(0.0, 1.0);
            }

            // Advance active shooting stars / meteors and spawn on treble energy
            self.meteor_cooldown = (self.meteor_cooldown - dt_clamped).max(0.0);
            for m in &mut self.meteors {
                if m[2] >= 0.0 {
                    m[2] += dt_clamped * 0.85;
                    if m[2] > 1.0 {
                        m[2] = -1.0;
                    }
                }
            }
            if is_playing && self.meteor_cooldown <= 0.0 {
                let spawn_rate = self.treble_env > 0.24 || self.mid_env > 0.50;
                if spawn_rate && let Some(slot) = self.meteors.iter_mut().find(|m| m[2] < 0.0) {
                    let s0 = Self::terrain_hash01(self.meteor_seq.wrapping_mul(3).wrapping_add(1));
                    let s1 = Self::terrain_hash01(self.meteor_seq.wrapping_mul(3).wrapping_add(2));
                    let s2 = Self::terrain_hash01(self.meteor_seq.wrapping_mul(3).wrapping_add(3));
                    self.meteor_seq = self.meteor_seq.wrapping_add(1);
                    let start_az = -1.2 + s0 * 2.4;
                    let start_elev = 0.22 + s1 * 0.46;
                    let dir_sign = if s2 < 0.5 { -1.0 } else { 1.0 };
                    *slot = [start_az, start_elev, 0.0, dir_sign];
                    self.meteor_cooldown = if self.treble_env > 0.55 { 0.42 } else { 1.15 };
                }
            }
        }

        let scroll_speed = if is_playing {
            28.0 + self.boost_energy * 22.0
        } else {
            0.0
        };
        let cam_sway_x = (t * 0.17).sin() * 0.55;
        let cam_hover_y = 1.65 + (t * 0.28).sin() * 0.22;
        let cam_roll_rad = (t * 0.13).sin() * 0.015;
        let meteor_seed = Self::terrain_hash01(self.meteor_seq);

        let godray_energy = (0.30 + self.mid_env * 0.65 + self.kick_onset * 0.35).clamp(0.0, 1.5);
        let mountain_energy =
            (0.32 + self.sub_bass_env * 0.55 + self.mid_env * 0.35).clamp(0.0, 1.5);
        let bloom_intensity = if is_eclipse { 0.44 } else { 0.36 };

        RacerParams {
            audio_bands: [
                self.sub_bass_env,
                self.kick_onset,
                self.mid_env,
                self.treble_env,
            ],
            stereo_bpm: [self.left_env, self.right_env, bpm_norm, self.beat_phase],
            track_motion: [cz, scroll_speed, self.shockwave_phase, self.lightning_flash],
            car_pose: [cam_sway_x, cam_hover_y, cam_roll_rad, meteor_seed],
            car_wheels: [
                self.aurora_phase,
                godray_energy,
                mountain_energy,
                self.boost_energy,
            ],
            cam_pos: [eye.x, eye.y, eye.z, fov_deg],
            flags: [t, mode as u32 as f32, bloom_intensity, asp],
            rivals: self.meteors,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_racer_params_layout_and_alignment() {
        assert_eq!(std::mem::size_of::<RacerParams>(), 208);
        assert_eq!(std::mem::align_of::<RacerParams>(), 4);
        assert_eq!(std::mem::size_of::<RacerParams>() % 16, 0);
    }

    #[test]
    fn test_racer_params_for_static_time_deterministic_and_clear_lanes() {
        let eye = glam::Vec3::new(0.2, 1.5, 0.6);
        let a = RacerParams::for_static_time(
            2.6,
            eye,
            48.0,
            SynthwaveRacerCamera::Chase,
            0.7,
            0.5,
            0.4,
        );
        let b = RacerParams::for_static_time(
            2.6,
            eye,
            48.0,
            SynthwaveRacerCamera::Chase,
            0.7,
            0.5,
            0.4,
        );
        assert_eq!(bytemuck::bytes_of(&a), bytemuck::bytes_of(&b));

        for f in bytemuck::cast_slice::<RacerParams, f32>(std::slice::from_ref(&a)) {
            assert!(f.is_finite(), "Non-finite value in RacerParams: {f}");
        }
        for (idx, rival) in a.rivals.iter().enumerate() {
            assert!(
                (3.8..=5.1).contains(&rival[0].abs()),
                "Rival {idx} lane_x={} outside narrowed outer lanes [3.8, 5.1]",
                rival[0]
            );
            assert_eq!(rival[3], idx as f32);
        }
        assert!(a.car_pose[2].abs() <= 0.036 + 1e-5);
        assert!(a.car_pose[3] >= -0.018 - 1e-5 && a.car_pose[3] <= 0.0);
        assert_eq!(a.flags[2], 0.32);
        assert_eq!(a.flags[3], 1.0);
        assert!(a.car_wheels[0] > a.car_wheels[1]);
    }

    #[test]
    fn test_racer_sim_state_step_finite_and_wheel_ratio() {
        let mut sim = RacerSimState::default();
        let mut spec = vec![0.0_f32; 1024];
        for bin in spec.iter_mut().take(12) {
            *bin = 80.0;
        }
        for bin in spec.iter_mut().skip(20).take(24) {
            *bin = 50.0;
        }
        for bin in spec.iter_mut().skip(70).take(32) {
            *bin = 40.0;
        }

        let mut last = RacerParams::default();
        for i in 0..30 {
            last = sim.step(
                &spec,
                [0.65, 0.55],
                128,
                1.0 / 60.0,
                true,
                (i as f32) * (1.0 / 60.0),
                SynthwaveRacerCamera::Chase,
                glam::Vec3::new(0.0, 1.5, 0.6),
                48.0,
            );
        }

        for f in bytemuck::cast_slice::<RacerParams, f32>(std::slice::from_ref(&last)) {
            assert!(f.is_finite(), "Non-finite sim value: {f}");
        }
        assert!(last.track_motion[0] > 0.0 && last.track_motion[0] < RACER_TRAVEL_LOOP_LEN);
        assert!(last.track_motion[1] > BASE_SPEED_MPS);
        let ratio = last.car_wheels[0] / last.car_wheels[1].max(1e-6);
        let expected_ratio = REAR_WHEEL_RADIUS / FRONT_WHEEL_RADIUS;
        assert!(
            (ratio - expected_ratio).abs() < 0.01,
            "Wheel spin ratio mismatch: got {ratio}, expected {expected_ratio}"
        );
        for (idx, rival) in last.rivals.iter().enumerate() {
            assert!(
                (3.8..=5.1).contains(&rival[0].abs()),
                "Rival {idx} lane_x={} outside narrowed outer lanes [3.8, 5.1]",
                rival[0]
            );
        }
        assert!(last.car_pose[2].abs() <= 0.036 + 1e-5);
        assert!(last.car_pose[3] >= -0.018 - 1e-5 && last.car_pose[3] <= 0.0);
        assert_eq!(last.flags[2], 0.32);
        assert_eq!(last.flags[3], 1.0);
    }

    #[test]
    fn test_terrain_static_and_step_contract() {
        let eye = glam::Vec3::new(0.1, 1.7, -2.0);
        let tw = RacerParams::for_terrain_static(
            123.5,
            2.4,
            eye,
            49.5,
            SynthwaveTerrainMode::OutRunTwilight,
            16.0 / 9.0,
            0.7,
            0.5,
            0.4,
        );
        let tw_b = RacerParams::for_terrain_static(
            123.5,
            2.4,
            eye,
            49.5,
            SynthwaveTerrainMode::OutRunTwilight,
            16.0 / 9.0,
            0.7,
            0.5,
            0.4,
        );
        assert_eq!(bytemuck::bytes_of(&tw), bytemuck::bytes_of(&tw_b));
        assert_eq!(tw.flags[1], 0.0);
        assert_eq!(tw.flags[2], 0.36);

        let ec = RacerParams::for_terrain_static(
            123.5,
            2.4,
            eye,
            49.5,
            SynthwaveTerrainMode::SolarEclipse,
            16.0 / 9.0,
            0.7,
            0.5,
            0.4,
        );
        assert_eq!(ec.flags[1], 1.0);
        assert_eq!(ec.flags[2], 0.44);

        let mut sim = RacerSimState::default();
        let mut spec = vec![0.0_f32; 1024];
        for b in spec.iter_mut().take(10) {
            *b = 90.0;
        }
        for b in spec.iter_mut().skip(20).take(24) {
            *b = 55.0;
        }
        for b in spec.iter_mut().skip(70).take(48) {
            *b = 48.0;
        }
        let mut out = RacerParams::default();
        for i in 0..45 {
            out = sim.step_terrain(
                &spec,
                [0.7, 0.6],
                128,
                1.0 / 60.0,
                true,
                (i as f32) * 0.5,
                (i as f32) * (1.0 / 60.0),
                SynthwaveTerrainMode::SolarEclipse,
                16.0 / 9.0,
                eye,
                49.5,
            );
        }
        for f in bytemuck::cast_slice::<RacerParams, f32>(std::slice::from_ref(&out)) {
            assert!(f.is_finite(), "Non-finite terrain sim value: {f}");
        }
        assert!(out.track_motion[0] >= 0.0 && out.track_motion[0] < 6000.0);
        assert!((0.0..=1.0).contains(&out.track_motion[2]));
        assert!((0.0..=1.0).contains(&out.track_motion[3]));
        assert!(
            out.rivals.iter().any(|m| m[2] >= 0.0),
            "Expected treble-triggered meteor"
        );
    }
}
