// INCLUDE: common

// Bespoke 16-bit Retro Pixel-Art mode for Synthwave Terrain (Visualizer 13,
// `SynthwaveTerrainMode::RetroPixel`). Renders a driverless endless synthwave
// canyon highway on a virtual 240p grid in perceptual sRGB space with 4x4 Bayer
// dithering, dancing pixel aurora ribbons, shooting stars, striped OutRun sun
// with radial EQ corona, history_tex-driven stereo wireframe mountains, a
// liquid-mirror sun reflection road, and depth-sorted sodium streetlamps.

@group(0) @binding(0) var<uniform> audio: AudioUniforms;
@group(0) @binding(2) var history_tex: texture_2d<f32>;
@group(1) @binding(0) var<uniform> camera: CameraUniforms;
@group(2) @binding(0) var<uniform> racer: RacerParams;

struct CameraUniforms {
    view_matrix: mat4x4<f32>,
    proj_matrix: mat4x4<f32>,
}

struct RacerParams {
    audio_bands: vec4<f32>,   // [sub_bass_env, kick_onset, mid_env, treble_env]
    stereo_bpm: vec4<f32>,    // [left_env, right_env, bpm_norm, beat_phase]
    track_motion: vec4<f32>,  // [cam_z (mod 6000.0), scroll_speed, shockwave_phase, lightning_flash]
    car_pose: vec4<f32>,      // [cam_sway_x, cam_hover_y, cam_roll_rad, meteor_seed]
    car_wheels: vec4<f32>,    // [aurora_phase, godray_energy, mountain_energy, boost_energy]
    cam_pos: vec4<f32>,       // [eye.x, eye.y, eye.z, fov_deg]
    flags: vec4<f32>,         // [wrapped_time, terrain_mode, bloom_intensity, aspect_ratio]
    rivals: array<vec4<f32>, 6>, // Shooting stars: [start_az, start_elev, age_01 (<0=off), dir_sign]
}

const K_PROJ: f32 = 1040.0;
const ROAD_HW_RATIO: f32 = 0.88;
const LAMP_STEP_M: f32 = 28.0;
const NUM_LAMPS: i32 = 6;
const NUM_MTN_SLICES: i32 = 11;
const MTN_STEP_M: f32 = 16.0;

fn bayer4(px: vec2<f32>) -> f32 {
    let x = u32(max(px.x, 0.0)) & 3u;
    let y = u32(max(px.y, 0.0)) & 3u;
    let x0 = x & 1u;
    let y0 = y & 1u;
    let x1 = (x >> 1u) & 1u;
    let y1 = (y >> 1u) & 1u;
    let v = ((x0 ^ y0) << 3u) | (y0 << 2u) | ((x1 ^ y1) << 1u) | y1;
    return (f32(v) + 0.5) / 16.0 - 0.5;
}

fn hash2_i(ix: i32, iy: i32) -> f32 {
    var u = bitcast<u32>(ix) * 1597334677u ^ bitcast<u32>(iy) * 3812015801u;
    u = (u ^ (u >> 16u)) * 2654435769u;
    return f32((u ^ (u >> 16u)) & 0x00FFFFFFu) / f32(0x01000000);
}

fn quant_srgb(col: vec3<f32>, levels: f32, dither: f32) -> vec3<f32> {
    let d = col + vec3<f32>(dither / levels);
    return clamp(floor(d * levels + vec3<f32>(0.5)) / levels, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn srgb_chan_to_linear(c: f32) -> f32 {
    let s = clamp(c, 0.0, 1.0);
    return select(pow((s + 0.055) / 1.055, 2.4), s / 12.92, s <= 0.04045);
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        srgb_chan_to_linear(c.r),
        srgb_chan_to_linear(c.g),
        srgb_chan_to_linear(c.b),
    );
}

// Safely sample spectrum magnitude unpacked from AudioUniforms.spectrum[vec4]
fn spectrum_bin(bin_idx: i32) -> f32 {
    let bi = u32(clamp(bin_idx, 0, 255));
    return clamp(audio.spectrum[bi / 4u][bi % 4u] / 72.0, 0.0, 1.5);
}

// Safely sample stereo mountain elevation from history_tex for left/right canyon walls.
fn sample_history_stereo(is_left: bool, t_x: f32, steps_ago: i32) -> f32 {
    let base_row = i32(audio.heatmap_row);
    let row0 = (base_row - steps_ago + 1024) & 1023;
    let row1 = (base_row - steps_ago - 1 + 1024) & 1023;
    // Log-biased frequency mapping: inner walls = mids/treble, outer peaks = bass
    let t_safe = clamp(t_x, 0.0, 1.0);
    let f_curve = pow(max(t_safe, 1e-4), 0.68);
    let bin_offset = clamp(i32(floor((1.0 - f_curve) * 96.0)), 0, 126);
    let base_bin = select(128, 0, is_left) + bin_offset;
    let b0 = clamp(base_bin, 0, 255);
    let b1 = clamp(base_bin + 1, 0, 255);
    let s0 = textureLoad(history_tex, vec2<i32>(b0, row0), 0).x;
    let s1 = textureLoad(history_tex, vec2<i32>(b1, row0), 0).x;
    let s2 = textureLoad(history_tex, vec2<i32>(b0, row1), 0).x;
    return clamp((s0 * 0.45 + s1 * 0.30 + s2 * 0.25) * 0.011, 0.0, 1.25);
}

// Procedural base jagged synthwave canyon ridge height (keeps valley monumental even in silence)
fn base_ridge(wx: f32, wz: f32) -> f32 {
    let a = abs(sin(wx * 0.095 + wz * 0.025));
    let b = abs(cos(wx * 0.21 - wz * 0.041 + 1.2));
    let c = abs(sin(wx * 0.43 + wz * 0.07));
    return a * 0.55 + b * 0.30 + c * 0.15;
}

// Draw a pixel sodium streetlamp anchored at (base_x, base_y) with scale `s`.
fn sample_streetlamp(
    p: vec2<f32>,
    base_x: f32,
    base_y: f32,
    scale: f32,
    side: f32,
    sub_bass: f32,
    dither: f32,
) -> vec4<f32> {
    let h = max(scale * 54.0, 5.0);
    let arm = max(scale * 11.0, 2.0);
    let pole_hw = max(scale * 1.4, 0.65);
    let rel = p - vec2<f32>(base_x, base_y);

    let bulb_x = -side * arm;
    let bulb_y = -h;
    let bulb_d = length(rel - vec2<f32>(bulb_x, bulb_y + scale * 1.5));
    let halo_r = max(scale * 13.0, 2.5);

    if (rel.y > 2.0 || rel.y < -(h + halo_r) || abs(rel.x) > arm + halo_r) {
        return vec4<f32>(0.0);
    }

    // Soft dithered warm amber bulb halo
    if (bulb_d < halo_r) {
        if (bulb_d < max(scale * 2.4, 1.0)) {
            return vec4<f32>(1.0, 0.94, 0.62, 1.0);
        }
        let ht = 1.0 - bulb_d / halo_r;
        if (dither + ht * 0.85 > 0.32) {
            return vec4<f32>(1.0, 0.62, 0.24, 0.45 * ht * (0.85 + sub_bass * 0.25));
        }
    }

    // Vertical dark metallic pole
    if (rel.y <= 0.0 && rel.y >= -h && abs(rel.x) <= pole_hw) {
        let hi = rel.x * (-side) > pole_hw * 0.25;
        return vec4<f32>(select(vec3<f32>(0.10, 0.05, 0.19), vec3<f32>(0.24, 0.11, 0.36), hi), 1.0);
    }

    // Horizontal gooseneck arm reaching inward over road curb
    let in_arm_x = (rel.x * (-side) >= 0.0) && (abs(rel.x) <= arm + pole_hw);
    if (in_arm_x && abs(rel.y + h) <= pole_hw) {
        return vec4<f32>(0.18, 0.09, 0.28, 1.0);
    }

    return vec4<f32>(0.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let aspect = clamp(audio.aspect_ratio, 0.40, 5.0);
    let vh = clamp(round(sqrt(92160.0 / aspect)), 148.0, 360.0);
    let vw = max(round(vh * aspect), 120.0);
    let p = floor(in.uv * vec2<f32>(vw, vh));
    let dither = bayer4(p);

    let sub_bass = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick = clamp(racer.audio_bands.y, 0.0, 1.5);
    let mid_env = clamp(racer.audio_bands.z, 0.0, 1.5);
    let treble = clamp(racer.audio_bands.w, 0.0, 1.5);
    let left_env = clamp(racer.stereo_bpm.x, 0.0, 1.5);
    let right_env = clamp(racer.stereo_bpm.y, 0.0, 1.5);

    let cam_z = racer.track_motion.x;
    let shock_phase = clamp(racer.track_motion.z, 0.0, 1.0);
    let cam_sway_x = racer.car_pose.x;
    let cam_hover_y = racer.car_pose.y;
    let aurora_phase = racer.car_wheels.x;
    let godray_energy = clamp(racer.car_wheels.y, 0.0, 1.5);
    let mtn_energy = clamp(racer.car_wheels.z, 0.0, 1.5);
    let wrapped_t = racer.flags.x;

    // Gentle meditative hover shifts horizon by +-2 virtual pixels
    let horizon_y = floor(vh * 0.45 + (cam_hover_y - 1.65) * 6.0);
    let sway_px = floor(-cam_sway_x * 11.0);
    let road_cx = floor(vw * 0.5 + sway_px);
    let sun_cx = floor(vw * 0.5 + sway_px * 0.35);
    let sun_r = min(40.0, horizon_y * 0.54);
    let sun_cy = horizon_y - sun_r * 0.60;

    // =========================================================================
    // 1. DUSK SKY, AURORA, STARS, CLOUDS, SHOOTING STARS & STRIPED SUN
    // =========================================================================
    var col = vec3<f32>(0.043, 0.024, 0.133);

    if (p.y <= horizon_y) {
        let sky_t = clamp(p.y / max(horizon_y, 1.0), 0.0, 1.0);

        let c_zenith  = vec3<f32>(0.035, 0.020, 0.125); // deep midnight navy
        let c_indigo  = vec3<f32>(0.102, 0.043, 0.265); // deep indigo
        let c_violet  = vec3<f32>(0.294, 0.078, 0.440); // royal violet
        let c_magenta = vec3<f32>(0.620, 0.114, 0.451); // synth magenta
        let c_rose    = vec3<f32>(0.878, 0.240, 0.420); // sunset rose
        let c_coral   = vec3<f32>(1.000, 0.495, 0.235); // warm coral horizon

        if (sky_t < 0.26) {
            col = mix(c_zenith, c_indigo, sky_t / 0.26);
        } else if (sky_t < 0.54) {
            col = mix(c_indigo, c_violet, (sky_t - 0.26) / 0.28);
        } else if (sky_t < 0.76) {
            col = mix(c_violet, c_magenta, (sky_t - 0.54) / 0.22);
        } else if (sky_t < 0.90) {
            col = mix(c_magenta, c_rose, (sky_t - 0.76) / 0.14);
        } else {
            col = mix(c_rose, c_coral, (sky_t - 0.90) / 0.10);
        }
        col = quant_srgb(col, 11.0, dither * 0.95);

        let sd_vec = p - vec2<f32>(sun_cx, sun_cy);
        let sd = length(sd_vec);

        // Twinkling 1x1 stars strictly masked outside sun disc
        if (sky_t < 0.68 && sd > sun_r + 6.0) {
            let sr = hash2_i(i32(p.x), i32(p.y));
            if (sr > 0.990) {
                let tw = sin(wrapped_t * 3.4 + sr * 110.0) * 0.5 + 0.5;
                let sb = 0.45 + 0.55 * tw * (0.65 + treble * 0.45);
                col = mix(col, vec3<f32>(0.90, 0.95, 1.0), sb);
            }
        }

        // Dancing stereo pixel aurora ribbons across upper sky
        if (sky_t > 0.04 && sky_t < 0.64 && sd > sun_r + 4.0) {
            let ax = p.x / max(vw, 1.0);
            let stereo_w = select(right_env, left_env, p.x < sun_cx);
            let wave1 = sin(ax * 9.5 + aurora_phase * 0.85) * 0.08 + cos(ax * 19.0 - aurora_phase * 0.55) * 0.035;
            let wave2 = sin(ax * 13.0 - aurora_phase * 0.72 + 2.1) * 0.07;
            let band1 = clamp(1.0 - abs(sky_t - (0.28 + wave1)) / 0.12, 0.0, 1.0);
            let band2 = clamp(1.0 - abs(sky_t - (0.38 + wave2)) / 0.10, 0.0, 1.0);
            let curtain = (band1 * 0.7 + band2 * 0.55) * (0.55 + stereo_w * 0.55 + mid_env * 0.3);
            let ray_stripe = 0.65 + 0.35 * f32((i32(p.x + aurora_phase * 14.0) & 3) == 0);
            let aur_amt = curtain * ray_stripe;
            if (aur_amt > 0.18 && dither + aur_amt * 0.85 > 0.30) {
                let aur_col = mix(
                    vec3<f32>(0.10, 0.92, 0.78),
                    vec3<f32>(0.85, 0.22, 0.96),
                    clamp(ax + sin(aurora_phase * 0.4) * 0.25, 0.0, 1.0),
                );
                col = mix(col, aur_col, clamp(aur_amt * 0.62, 0.0, 0.65));
                col = quant_srgb(col, 14.0, dither * 0.45);
            }
        }

        // Pixel radial EQ corona behind the OutRun sun
        if (sd >= sun_r && sd < sun_r + 44.0) {
            let ang = atan2(sd_vec.y, sd_vec.x); // [-pi, pi]
            let sector = max(i32(floor((ang + 3.14159265) / 6.2831853 * 36.0)), 0);
            let eq_amp = spectrum_bin((sector % 18) * 3 + 2);
            let ray_len = 8.0 + eq_amp * 24.0 + godray_energy * 12.0;
            let ray_mask = (sector & 1) == 0;
            let r_t = clamp(1.0 - (sd - sun_r) / ray_len, 0.0, 1.0);
            if (r_t > 0.0 && dither + r_t * 0.9 > 0.32) {
                let corona_c = mix(vec3<f32>(1.0, 0.24, 0.56), vec3<f32>(1.0, 0.72, 0.24), r_t);
                let gain = select(0.28, 0.52, ray_mask);
                col = mix(col, corona_c, r_t * gain);
            }
        }

        // 2-layer gently drifting multi-lobe stepped retro pixel clouds
        if (sky_t > 0.20 && sky_t < 0.86) {
            let c_scroll = floor(wrapped_t * 3.5);
            let cy_band1 = floor(horizon_y * 0.42);
            let cy_band2 = floor(horizon_y * 0.64);
            for (var cl = 0; cl < 2; cl++) {
                let cy_c = select(cy_band2, cy_band1, cl == 0);
                let spd = select(1.0, 0.55, cl == 0);
                let cx_cloud = i32(p.x + floor(c_scroll * spd)) + 1600;
                let cell = cx_cloud / 72;
                let lx = f32(cx_cloud - cell * 72) - 36.0;
                let ly = p.y - cy_c;
                let crnd = hash2_i(cell, cl * 31 + 7);
                if (crnd > 0.28 && abs(ly) < 9.0) {
                    // Organic stepped multi-lobe puff silhouette instead of flat-bottomed pills
                    let p0 = length(vec2<f32>(lx / (14.0 + crnd * 6.0), (ly + 0.5) / 5.5));
                    let p1 = length(vec2<f32>((lx + 10.0) / 10.0, (ly - 1.5) / 4.2));
                    let p2 = length(vec2<f32>((lx - 11.0) / 11.0, (ly - 0.8) / 4.6));
                    let puff = min(p0, min(p1, p2));
                    if (puff < 1.0 && sd > sun_r + 1.5) {
                        let underside = ly > 1.4;
                        let cloud_c = select(
                            vec3<f32>(0.22, 0.08, 0.36),
                            vec3<f32>(0.92, 0.36, 0.48),
                            underside,
                        );
                        col = mix(col, cloud_c, select(0.55, 0.72, cl == 1));
                    }
                }
            }
        }

        // Bold striped golden -> orange -> magenta pixel OutRun sun (7 slits)
        if (sd <= sun_r) {
            let rel_y = clamp((p.y - (sun_cy - sun_r)) / (sun_r * 2.0), 0.0, 1.0);
            var is_slit = false;
            if (rel_y > 0.36) {
                let slit_t = (rel_y - 0.36) / 0.64;
                let stripe_f = fract(slit_t * 7.0);
                let gap = mix(0.14, 0.58, slit_t);
                is_slit = stripe_f < gap;
            }
            if (!is_slit) {
                let s_top = vec3<f32>(1.00, 0.91, 0.31); // #ffe94f
                let s_mid = vec3<f32>(1.00, 0.48, 0.11); // #ff7b1c
                let s_bot = vec3<f32>(0.91, 0.12, 0.42); // #e81e6b
                var sc = mix(s_top, s_mid, clamp(rel_y * 1.9, 0.0, 1.0));
                sc = mix(sc, s_bot, clamp((rel_y - 0.46) * 2.1, 0.0, 1.0));
                col = quant_srgb(sc, 14.0, dither * 0.5);
            }
        }

        // 6 CPU-triggered diagonal pixel shooting stars (`racer.rivals[0..6]`)
        for (var m = 0; m < 6; m++) {
            let mv = racer.rivals[m];
            let age = mv.z;
            if (age >= 0.0 && age <= 1.0) {
                let start_x = sun_cx + mv.x * (vw * 0.38);
                let start_y = horizon_y * (1.0 - clamp(mv.y, 0.16, 0.85));
                let dir = vec2<f32>(select(-1.0, 1.0, mv.w >= 0.0) * 0.92, 0.38);
                let head = vec2<f32>(start_x, start_y) + dir * (age * 92.0);
                let to_p = p - head;
                let proj = dot(to_p, -dir);
                let perp = abs(dot(to_p, vec2<f32>(-dir.y, dir.x)));
                let tail_len = 26.0;
                if (proj >= 0.0 && proj <= tail_len && perp <= 0.9) {
                    let tt = 1.0 - proj / tail_len;
                    let fade = sin(age * 3.14159265);
                    let mc = mix(vec3<f32>(1.0, 0.32, 0.72), vec3<f32>(0.88, 0.98, 1.0), tt * tt);
                    col = mix(col, mc, tt * fade);
                }
            }
        }
    } else {
        // =====================================================================
        // 2. ENDLESS LIQUID-MIRROR PIXEL HIGHWAY (p.y > horizon_y)
        // =====================================================================
        let dy = max(p.y - horizon_y, 0.5);
        let rz = K_PROJ / dy;
        let road_hw = max(dy * ROAD_HW_RATIO, 1.0);
        let rx = p.x - road_cx;
        let abs_u = abs(rx) / road_hw;
        let wz = rz + cam_z * 2.2;
        let stripe = (i32(floor(wz * 0.16)) & 1) == 0;
        let fine_stripe = (i32(floor(wz * 0.32)) & 1) == 0;

        if (abs_u < 1.0) {
            // Sleek dark obsidian wet asphalt with subtle band contrast
            col = select(vec3<f32>(0.068, 0.052, 0.118), vec3<f32>(0.095, 0.072, 0.162), stripe);

            // Liquid-mirror pixel sun reflection down the center (rippled horizontal slits)
            let sun_dx = abs(p.x - sun_cx) / max(road_hw * 0.52, 4.0);
            if (sun_dx < 1.0) {
                let rip = sin(wz * 0.75 + wrapped_t * 2.2) * 0.08;
                let rf_t = clamp((1.0 - sun_dx + rip) * (1.0 - dy / max(vh - horizon_y, 1.0) * 0.65), 0.0, 1.0);
                let slit_ref = (i32(floor(wz * 0.55)) & 1) == 0;
                if (rf_t > 0.14 && slit_ref && dither + rf_t * 0.75 > 0.28) {
                    let ref_c = mix(vec3<f32>(0.94, 0.16, 0.48), vec3<f32>(1.0, 0.68, 0.22), rf_t);
                    col = mix(col, ref_c, rf_t * 0.58);
                }
            }

            // Crisp cyan perspective road grid lines pulsing gently on bass/kicks
            let gx = fract(abs_u * 4.0);
            let gz = fract(wz * 0.16);
            if (gx < 0.032 || gz < 0.055) {
                let shock_d = abs(fract(rz * 0.012 + shock_phase) - 0.5);
                let shock_boost = clamp(1.0 - shock_d * 10.0, 0.0, 1.0) * kick;
                let gc = mix(vec3<f32>(0.08, 0.62, 0.82), vec3<f32>(0.25, 0.98, 1.0), clamp(sub_bass * 0.4 + shock_boost, 0.0, 1.0));
                col = mix(col, gc, 0.26 + shock_boost * 0.45);
            }

            // Dashed amber-gold centerline
            if (abs_u < 0.028 && !stripe) {
                col = vec3<f32>(1.0, 0.78, 0.18);
            }
            // Thin crisp outer lane edge lines
            if (abs(abs_u - 0.90) < 0.022) {
                col = vec3<f32>(0.16, 0.90, 1.0);
            }
        } else if (abs_u < 1.15) {
            // Alternating hot-magenta & electric-cyan rumble curbs
            let c_mag = vec3<f32>(0.95, 0.12, 0.54);
            let c_cyn = vec3<f32>(0.12, 0.92, 1.00);
            col = select(c_cyn, c_mag, fine_stripe);
            if (abs_u > 1.11) {
                col *= 0.62;
            }
        } else {
            // Dark violet canyon floor grid flanking highway
            col = select(vec3<f32>(0.055, 0.022, 0.135), vec3<f32>(0.082, 0.035, 0.195), stripe);
            let gx = fract(abs_u * 0.55);
            let gz = fract(wz * 0.16);
            if (gx < 0.045 || gz < 0.075) {
                let grid_c = mix(vec3<f32>(0.55, 0.10, 0.56), vec3<f32>(0.98, 0.20, 0.68), clamp(sub_bass * 0.7 + kick * 0.35, 0.0, 1.0));
                col = mix(col, grid_c, 0.55);
            }
        }

        // Subtle warm Bayer-dithered horizon haze
        if (dy < 16.0) {
            let ht = 1.0 - dy / 16.0;
            if (dither + ht > 0.35) {
                col = mix(col, vec3<f32>(0.78, 0.22, 0.45), ht * 0.55);
            }
        }
    }

    // =========================================================================
    // 3. HISTORY_TEX-DRIVEN STEREO WIREFRAME MOUNTAIN CANYON (BACK-TO-FRONT)
    // =========================================================================
    let mtn_scroll = cam_z % MTN_STEP_M;
    let first_mtn_idx = i32(floor(cam_z / MTN_STEP_M));
    let shock_rz = (1.0 - shock_phase) * 195.0;

    for (var s = NUM_MTN_SLICES; s >= 0; s--) {
        let rz_s = f32(s) * MTN_STEP_M - mtn_scroll + 14.0;
        if (rz_s < 10.0 || rz_s > 210.0) {
            continue;
        }
        let s_dy = K_PROJ / rz_s;
        let by = horizon_y + s_dy;
        // Skip slices completely below this pixel row
        if (p.y > by + 1.0) {
            continue;
        }
        let gap_hw = max(s_dy * ROAD_HW_RATIO * 1.15, 2.0);
        let dx_edge = abs(p.x - road_cx) - gap_hw;
        if (dx_edge < 0.0) {
            continue;
        }

        let is_left = p.x < road_cx;
        let t_x = clamp(dx_edge / max(vw * 0.42, 20.0), 0.0, 1.0);
        let steps_ago = s * 3;
        let audio_h = sample_history_stereo(is_left, t_x, steps_ago);
        let slice_world_z = f32(first_mtn_idx + s) * MTN_STEP_M;
        let ridge_pos = dx_edge / max(s_dy * 0.28 + 18.0, 18.0);
        let tri_1 = 1.0 - abs(fract(ridge_pos * 0.55 + slice_world_z * 0.021) * 2.0 - 1.0);
        let tri_2 = 1.0 - abs(fract(ridge_pos * 1.15 - slice_world_z * 0.037) * 2.0 - 1.0);
        let ridge_b = base_ridge(ridge_pos * 3.8, slice_world_z * 0.14) * 0.45 + tri_1 * 0.38 + tri_2 * 0.17;

        // Tall jagged alpine canyon walls framing the striped sun in a crisp V-valley
        let depth_t = f32(s) / f32(NUM_MTN_SLICES);
        let scale_h = mix(0.95, 1.35, depth_t) * clamp(s_dy / 34.0 + 0.42, 0.52, 1.38);
        let v_shape = pow(clamp(t_x * 1.12, 0.0, 1.0), 0.78);
        let peak_h = floor((ridge_b * 34.0 + audio_h * (28.0 + mtn_energy * 16.0)) * v_shape * scale_h);
        let top_y = by - min(peak_h, 64.0);

        if (p.y >= top_y) {
            let shock_hit = clamp(1.0 - abs(rz_s - shock_rz) / 26.0, 0.0, 1.0) * kick;
            let on_top_wire = p.y < top_y + 1.5;
            let on_vert_wire = abs(fract(dx_edge / max(s_dy * 0.18, 3.0)) - 0.5) < 0.06;
            let on_horiz_wire = (i32(by - p.y) & 3) == 0 && (p.y - top_y) < 16.0;

            let edge_col = mix(
                vec3<f32>(0.16, 0.92, 1.0), // electric cyan inner canyon walls
                vec3<f32>(0.98, 0.16, 0.62), // hot magenta outer towering peaks
                t_x,
            );
            let wire_bright = 0.72 + 0.28 * clamp(f32(NUM_MTN_SLICES - s) / f32(NUM_MTN_SLICES), 0.0, 1.0);
            let fill_c = mix(vec3<f32>(0.08, 0.025, 0.17), vec3<f32>(0.13, 0.04, 0.26), t_x * 0.5);

            if (on_top_wire) {
                col = clamp(edge_col * (wire_bright + shock_hit * 0.45), vec3<f32>(0.0), vec3<f32>(1.0));
            } else if (on_vert_wire || on_horiz_wire) {
                let w_amt = select(0.32, 0.58, on_vert_wire) + shock_hit * 0.35;
                col = mix(fill_c, edge_col, clamp(w_amt, 0.0, 1.0));
            } else {
                col = fill_c;
            }
        }
    }

    // =========================================================================
    // 4. DEPTH-SORTED PIXEL SODIUM STREETLAMPS & WARM GLOW POOLS
    // =========================================================================
    let lamp_offset = (cam_z * 2.2) % LAMP_STEP_M;
    for (var l = NUM_LAMPS; l >= 0; l--) {
        let rz_l = f32(l) * LAMP_STEP_M - lamp_offset + 10.0;
        if (rz_l > 8.0 && rz_l < 195.0) {
            let l_dy = K_PROJ / rz_l;
            let l_by = horizon_y + l_dy;
            let l_hw = max(l_dy * ROAD_HW_RATIO, 1.0);
            let l_scale = clamp(l_dy / 96.0, 0.08, 1.45);

            // Ground glow pool on dark asphalt directly beneath lamp head
            if (p.y > horizon_y && abs(p.y - l_by) < max(l_scale * 11.0, 2.0)) {
                let pool_l = length(vec2<f32>((p.x - (road_cx - l_hw * 0.85)) / max(l_scale * 18.0, 3.0), (p.y - l_by) / max(l_scale * 6.0, 1.5)));
                let pool_r = length(vec2<f32>((p.x - (road_cx + l_hw * 0.85)) / max(l_scale * 18.0, 3.0), (p.y - l_by) / max(l_scale * 6.0, 1.5)));
                let pd = min(pool_l, pool_r);
                if (pd < 1.0 && dither + (1.0 - pd) * 0.7 > 0.35) {
                    col = mix(col, vec3<f32>(1.0, 0.68, 0.28), (1.0 - pd) * 0.36);
                }
            }

            let lc_l = sample_streetlamp(p, road_cx - l_hw * 1.18, l_by, l_scale, -1.0, sub_bass, dither);
            if (lc_l.a > 0.0) {
                col = mix(col, lc_l.rgb, lc_l.a);
            }
            let lc_r = sample_streetlamp(p, road_cx + l_hw * 1.18, l_by, l_scale, 1.0, sub_bass, dither);
            if (lc_r.a > 0.0) {
                col = mix(col, lc_r.rgb, lc_r.a);
            }
        }
    }

    // Subtle alternate virtual-row CRT scanline contrast (~4%)
    if ((u32(p.y) & 1u) == 1u) {
        col *= 0.96;
    }

    return vec4<f32>(srgb_to_linear(col), 1.0);
}
