// INCLUDE: common

// Bespoke 16-bit OutRun / Super Scaler arcade pixel-art mode for Visualizer 14
// (`SynthwaveRacerMode::OutRunPixel`). Renders into a virtual 240p pixel grid
// directly in perceptual sRGB space with 4x4 Bayer ordered dithering, row-snapped
// striped sunset, curved scanline road, depth-sorted roadside/rival pixel sprites,
// and a 3-frame steering Ferrari F40 hero sprite.

@group(0) @binding(0) var<uniform> audio: AudioUniforms;
@group(1) @binding(0) var<uniform> camera: CameraUniforms;
@group(2) @binding(0) var<uniform> racer: RacerParams;

struct CameraUniforms {
    view_matrix: mat4x4<f32>,
    proj_matrix: mat4x4<f32>,
}

struct RacerParams {
    audio_bands: vec4<f32>,   // [sub_bass_env, kick_onset, mid_env, treble_env]
    stereo_bpm: vec4<f32>,    // [left_env, right_env, bpm_norm, beat_phase]
    track_motion: vec4<f32>,  // [travel_z (mod 4680.0), speed_mps, curve_at_car, hill_slope_at_car]
    car_pose: vec4<f32>,      // [sway_x, yaw_rad, roll_rad, pitch_rad]
    car_wheels: vec4<f32>,    // [front_spin_rad, rear_spin_rad, front_steer_rad, boost_energy]
    cam_pos: vec4<f32>,       // [eye.x, eye.y, eye.z, fov_deg]
    flags: vec4<f32>,         // [wrapped_time, camera_mode_f32, bloom_intensity, hill_amp]
    rivals: array<vec4<f32>, 6>,
}

const K_PROJ: f32 = 1020.0;
const ROAD_HW_RATIO: f32 = 0.96;
const ROAD_HALF_METERS: f32 = 7.4;
const STATION_STEP_M: f32 = 24.0;
const NUM_STATIONS: i32 = 8;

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

fn hash1_u(n: u32) -> f32 {
    var u = n * 1597334677u;
    u = (u ^ (u >> 16u)) * 2654435769u;
    return f32((u ^ (u >> 16u)) & 0x00FFFFFFu) / f32(0x01000000);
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

// Smooth OutRun highway curve displacement in virtual pixels for scanline distance `dy`
fn road_curve_dx(dy: f32, max_dy: f32, vw: f32, sway_x: f32, curve_k: f32) -> f32 {
    let depth_t = clamp(1.0 - dy / max(max_dy, 1.0), 0.0, 1.0);
    let curve_px = curve_k * depth_t * depth_t * (vw * 0.25);
    let road_hw = max(dy * ROAD_HW_RATIO, 1.0);
    let sway_px = -sway_x * (road_hw / ROAD_HALF_METERS) * 0.55;
    return curve_px + sway_px;
}

// Draw a crisp pixel palm tree anchored at (base_x, base_y) with pixel scale `s`.
fn sample_palm(
    p: vec2<f32>,
    base_x: f32,
    base_y: f32,
    scale: f32,
    side: f32,
    sun_glow: f32,
) -> vec4<f32> {
    let h = max(scale * 58.0, 6.0);
    let w_reach = max(scale * 24.0, 4.0);
    let rel = p - vec2<f32>(base_x, base_y);

    // Quick bounding reject
    if (rel.y > 2.0 || rel.y < -(h + w_reach * 0.65) || abs(rel.x) > w_reach * 1.45) {
        return vec4<f32>(0.0);
    }

    // Trunk (curves gently outward from road toward edge)
    let ty = clamp(-rel.y / h, 0.0, 1.0);
    let trunk_curve_x = side * (ty * ty * scale * 9.0 + sin(ty * 2.5) * scale * 1.4);
    let trunk_hw = max(mix(scale * 2.9, scale * 1.4, ty), 0.65);

    if (rel.y <= 0.0 && rel.y >= -h && abs(rel.x - trunk_curve_x) <= trunk_hw) {
        let ring = (i32(floor(ty * 13.0)) & 1) == 0;
        let on_sun_edge = (rel.x - trunk_curve_x) * (-side) > trunk_hw * 0.35;
        var tc = select(vec3<f32>(0.15, 0.055, 0.21), vec3<f32>(0.24, 0.085, 0.30), ring);
        if (on_sun_edge) {
            tc = mix(tc, vec3<f32>(0.68, 0.16, 0.42), 0.45 + sun_glow * 0.2);
        }
        return vec4<f32>(tc, 1.0);
    }

    // Crown center at top of trunk
    let crown_x = side * (scale * 9.0 + sin(2.5) * scale * 1.4);
    let cp = vec2<f32>(rel.x - crown_x, rel.y + h);
    let cd = length(cp);
    let crown_r = max(scale * 22.0, 3.0);

    if (cd <= crown_r) {
        // 7 discrete arching palm fronds using polar sector shaping
        var hit = false;
        var edge_rim = false;
        var dark_inner = false;
        for (var f = 0; f < 7; f++) {
            var fa = -3.0 + f32(f) * 0.88;
            if (f == 0) { fa = -2.85; }
            if (f == 1) { fa = -2.25; }
            if (f == 2) { fa = -1.60; }
            if (f == 3) { fa = -0.92; }
            if (f == 4) { fa = -0.32; }
            if (f == 5) { fa = 0.22; }
            if (f == 6) { fa = 2.68; }
            let dir = vec2<f32>(cos(fa), sin(fa));
            let u = dot(cp, dir);
            let droop = (u * u) / max(crown_r * 2.1, 1.0);
            let perp = cp.y - dir.y * u - droop * 0.55;
            let lat = dot(cp - vec2<f32>(0.0, droop * 0.52), vec2<f32>(-dir.y, dir.x));
            let flen = crown_r * select(0.95, 0.78, f == 2 || f == 3);
            if (u > -0.5 && u < flen) {
                let ut = u / max(flen, 1.0);
                // Serrated leaflet silhouette on underside of each frond
                let leaf_tooth = select(0.0, scale * 1.1, (i32(floor(ut * 8.0)) & 1) == 0);
                let fw = max((1.0 - ut * 0.82) * scale * 3.8 + leaf_tooth * (1.0 - ut * 0.5), 0.7);
                if (abs(lat) <= fw || (abs(perp) <= fw * 0.65 && abs(lat) <= fw * 1.15)) {
                    hit = true;
                    if (lat * (-dir.y) < -fw * 0.35 || ut > 0.78) {
                        edge_rim = true;
                    }
                    if (ut < 0.30) {
                        dark_inner = true;
                    }
                }
            }
        }
        // Small coconut hub
        if (cd < max(scale * 2.6, 0.9)) {
            return vec4<f32>(0.14, 0.05, 0.19, 1.0);
        }
        if (hit) {
            var fc = vec3<f32>(0.04, 0.44, 0.34);
            if (dark_inner) {
                fc = vec3<f32>(0.02, 0.22, 0.20);
            } else if (edge_rim) {
                fc = mix(vec3<f32>(0.12, 0.72, 0.50), vec3<f32>(0.95, 0.42, 0.35), 0.35 * sun_glow);
            }
            return vec4<f32>(fc, 1.0);
        }
    }
    return vec4<f32>(0.0);
}

// Draw a retro pixel overhead neon highway gantry anchored at road center `cx` and base `base_y`.
fn sample_gantry(
    p: vec2<f32>,
    cx: f32,
    base_y: f32,
    road_hw: f32,
    scale: f32,
    mid_env: f32,
    kick: f32,
) -> vec4<f32> {
    let leg_x = road_hw * 1.24;
    let leg_h = max(scale * 46.0, 5.0);
    let top_y = base_y - leg_h;
    let beam_h = max(scale * 9.0, 2.0);
    let leg_w = max(scale * 3.0, 0.8);

    if (p.y > base_y + 1.0 || p.y < top_y - beam_h * 0.6 || abs(p.x - cx) > leg_x + leg_w + 2.0) {
        return vec4<f32>(0.0);
    }

    let dx = abs(p.x - cx);
    // Support truss legs
    if (p.y >= top_y && p.y <= base_y && abs(dx - leg_x) <= leg_w) {
        let diag = (i32(floor((p.y - top_y) / max(scale * 3.0, 1.0))) & 1) == 0;
        let col = select(vec3<f32>(0.09, 0.06, 0.19), vec3<f32>(0.18, 0.11, 0.32), diag);
        return vec4<f32>(col, 1.0);
    }

    // Overhead banner truss + glowing OutRun cyan/magenta neon strip
    if (p.y >= top_y - beam_h * 0.45 && p.y <= top_y + beam_h * 0.55 && dx <= leg_x + leg_w) {
        let by = (p.y - (top_y - beam_h * 0.45)) / max(beam_h, 1.0);
        // Bright neon top/bottom rails
        if (by < 0.22 || by > 0.78) {
            let cyan = vec3<f32>(0.12, 0.92, 1.0) * (0.85 + 0.15 * mid_env);
            let mag = vec3<f32>(1.0, 0.18, 0.62) * (0.85 + 0.15 * kick);
            let rail = select(mag, cyan, by < 0.5);
            return vec4<f32>(clamp(rail, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        }
        // Center scrolling chevron signs
        let u_norm = dx / max(leg_x, 1.0);
        let chev_phase = floor((u_norm * 8.0 + abs(by - 0.5) * 3.0));
        let is_lit = (i32(chev_phase) & 1) == 0 && u_norm < 0.88;
        if (is_lit) {
            let eq_col = mix(vec3<f32>(0.15, 0.88, 1.0), vec3<f32>(1.0, 0.20, 0.68), u_norm);
            return vec4<f32>(eq_col * (0.72 + 0.28 * max(mid_env, kick)), 1.0);
        }
        return vec4<f32>(0.07, 0.04, 0.16, 1.0);
    }
    return vec4<f32>(0.0);
}

// Draw a scaled pixel rival coupe anchored at (cx, base_y) with palette `pal_id`.
fn sample_rival_car(
    p: vec2<f32>,
    cx: f32,
    base_y: f32,
    scale: f32,
    pal_id: i32,
    dither: f32,
) -> vec4<f32> {
    let cw = max(scale * 28.0, 3.0);
    let ch = max(scale * 13.0, 2.0);
    let lx = p.x - cx;
    let ly = base_y - p.y; // bottom-up from tire base

    if (abs(lx) > cw * 0.62 || ly < -2.0 || ly > ch + 2.0) {
        return vec4<f32>(0.0);
    }

    let ax = abs(lx) / max(cw * 0.5, 0.5);
    let ty = ly / max(ch, 0.5);

    // Flat dithered contact shadow under rival
    if (ly < 0.5 && ly > -max(scale * 2.5, 1.2) && ax < 1.12 && dither > -0.25) {
        return vec4<f32>(0.04, 0.015, 0.08, 1.0);
    }
    if (ly < 0.0) {
        return vec4<f32>(0.0);
    }

    // Distinct synthwave coupe paint palette
    var body_main = vec3<f32>(0.12, 0.78, 0.94);
    var body_hi = vec3<f32>(0.55, 0.96, 1.0);
    var body_lo = vec3<f32>(0.05, 0.34, 0.52);
    let pm = max(pal_id, 0) % 6;
    if (pm == 1) {
        body_main = vec3<f32>(0.90, 0.14, 0.58);
        body_hi = vec3<f32>(1.0, 0.58, 0.84);
        body_lo = vec3<f32>(0.42, 0.05, 0.28);
    } else if (pm == 2) {
        body_main = vec3<f32>(0.96, 0.72, 0.14);
        body_hi = vec3<f32>(1.0, 0.92, 0.55);
        body_lo = vec3<f32>(0.48, 0.28, 0.04);
    } else if (pm == 3) {
        body_main = vec3<f32>(0.72, 0.78, 0.88);
        body_hi = vec3<f32>(0.96, 0.98, 1.0);
        body_lo = vec3<f32>(0.30, 0.34, 0.44);
    } else if (pm == 4) {
        body_main = vec3<f32>(0.10, 0.84, 0.58);
        body_hi = vec3<f32>(0.50, 1.0, 0.82);
        body_lo = vec3<f32>(0.04, 0.36, 0.26);
    } else if (pm == 5) {
        body_main = vec3<f32>(0.56, 0.24, 0.92);
        body_hi = vec3<f32>(0.82, 0.62, 1.0);
        body_lo = vec3<f32>(0.24, 0.08, 0.46);
    }

    // Rear tires
    if (ty < 0.34 && ax > 0.56 && ax < 1.02) {
        return vec4<f32>(0.08, 0.06, 0.13, 1.0);
    }
    // Lower bumper / body shell
    if (ty >= 0.14 && ty < 0.66 && ax < 1.00 - max(ty - 0.48, 0.0) * 0.4) {
        // Twin glowing ruby taillights
        if (ty >= 0.36 && ty <= 0.54 && ax > 0.54 && ax < 0.86) {
            return vec4<f32>(1.0, 0.16, 0.20, 1.0);
        }
        // Rear deck shading
        var c = body_main;
        if (ty < 0.28) {
            c = body_lo;
        } else if (ty > 0.54) {
            c = body_hi;
        }
        return vec4<f32>(c, 1.0);
    }
    // Cabin greenhouse + spoiler
    if (ty >= 0.66 && ty < 0.98) {
        let roof_w = mix(0.76, 0.52, (ty - 0.66) / 0.32);
        if (ax < roof_w) {
            if (ty < 0.86 && ax < roof_w - 0.10) {
                return vec4<f32>(0.10, 0.08, 0.24, 1.0); // rear glass
            }
            return vec4<f32>(body_hi, 1.0);
        }
    }
    // Subtle rear spoiler bar
    if (ty >= 0.72 && ty < 0.82 && ax < 0.98) {
        return vec4<f32>(body_lo, 1.0);
    }
    return vec4<f32>(0.0);
}

// Draw the hero Ferrari F40 pixel sprite (~78x36 virtual px, bottom-up coordinates)
// with 3 discrete steering frames, animated rear tires, quad glowing taillights,
// engine louvers, stepped F40 wing, underglow, and dual cyan->gold exhaust flames.
fn sample_hero_f40(
    p: vec2<f32>,
    cx: f32,
    base_y: f32,
    yaw_rad: f32,
    rear_spin_rad: f32,
    kick: f32,
    sub_bass: f32,
    boost: f32,
    wrapped_t: f32,
    dither: f32,
) -> vec4<f32> {
    // 3 discrete steering frames: -1 left, 0 straight, +1 right
    let steer_dir = select(select(0.0, 1.0, yaw_rad > 0.015), -1.0, yaw_rad < -0.015);
    let lx_raw = p.x - cx;
    let ly = base_y - p.y; // 0 = tire contact row, +up

    if (abs(lx_raw) > 46.0 || ly < -8.0 || ly > 40.0) {
        return vec4<f32>(0.0);
    }

    // Subtle pixel skew across height gives unmistakable arcade steering frame readability
    let h_frac = clamp(ly / 34.0, 0.0, 1.0);
    let skew_x = steer_dir * (h_frac * 3.0);
    let lx = lx_raw - skew_x;
    let ax = abs(lx);

    // 1. Grounded drop shadow + pulsing magenta/cyan pixel underglow beneath chassis
    if (ly < 1.0 && ly >= -6.0) {
        let sh_rx = 39.0 - max(-ly - 1.0, 0.0) * 1.4;
        let sh_d = length(vec2<f32>(lx / sh_rx, (ly + 2.0) / 4.2));
        if (sh_d < 0.92 && ly >= -4.0) {
            return vec4<f32>(0.03, 0.01, 0.06, 1.0);
        }
        if (sh_d < 1.15 && dither > -0.18 + (sh_d - 0.85)) {
            let ug_c = mix(vec3<f32>(0.98, 0.08, 0.56), vec3<f32>(0.08, 0.90, 1.0), clamp(boost * 0.45, 0.0, 0.65));
            return vec4<f32>(ug_c * (0.68 + 0.30 * sub_bass), 1.0);
        }
        return vec4<f32>(0.0);
    }
    if (ly < 0.0) {
        return vec4<f32>(0.0);
    }

    // 2. Twin animated cyan -> gold nitrous exhaust flames shooting below bumper
    let flame_len = 5.0 + clamp(kick * 4.5 + boost * 3.0, 0.0, 6.0);
    let flicker = i32(floor(wrapped_t * 24.0)) & 1;
    let ex_x = abs(ax - 7.5);
    if (ly >= 1.0 && ly <= 7.0 && ex_x < 4.5) {
        let f_row = 7.0 - ly;
        let f_lim = flame_len * (0.72 + f32(flicker) * 0.25) * (1.0 - ex_x / 4.8);
        if (f_row < f_lim && ly < 6.0) {
            let core = ex_x < 1.6 && f_row < f_lim * 0.55;
            let fc = select(
                mix(vec3<f32>(0.08, 0.92, 1.0), vec3<f32>(1.0, 0.24, 0.72), clamp(f_row / max(flame_len, 1.0), 0.0, 1.0)),
                vec3<f32>(1.0, 0.94, 0.45),
                core,
            );
            return vec4<f32>(fc, 1.0);
        }
    }

    // Steering flank offset: show opposite outer tire/side edge slightly when turning
    let turn_shift = steer_dir * 2.0;

    // 3. Rear wide slick tires with animated rotating pixel tread ribs
    let in_tire_l = lx >= -37.0 && lx <= -24.0 && ly >= 0.0 && ly <= 13.0;
    let in_tire_r = lx >= 24.0 && lx <= 37.0 && ly >= 0.0 && ly <= 13.0;
    if (in_tire_l || in_tire_r) {
        let tread_phase = floor(ly * 0.65 + rear_spin_rad * 1.4);
        let rib = (i32(tread_phase) & 1) == 0;
        let is_outer_edge = ax > 35.5 || ly < 1.0 || ly > 12.0;
        if (is_outer_edge) {
            return vec4<f32>(0.06, 0.04, 0.10, 1.0);
        }
        // Subtle drift spark pixels at base when steering + boosting
        if (ly <= 1.5 && abs(steer_dir) > 0.5 && boost > 0.35 && ((i32(p.x + wrapped_t * 30.0) & 3) == 0)) {
            return vec4<f32>(1.0, 0.85, 0.30, 1.0);
        }
        let tc = select(vec3<f32>(0.10, 0.08, 0.16), vec3<f32>(0.21, 0.17, 0.28), rib);
        return vec4<f32>(tc, 1.0);
    }

    // Curated F40 Corsa Red palette (strong red dominance for warm_red_car_px)
    let c_outline = vec3<f32>(0.18, 0.02, 0.05);
    let c_red_dk  = vec3<f32>(0.54, 0.04, 0.08);
    let c_red_mid = vec3<f32>(0.86, 0.09, 0.12);
    let c_red_hi  = vec3<f32>(1.00, 0.24, 0.20);
    let c_red_rim = vec3<f32>(1.00, 0.52, 0.36);

    // 4. Sculpted high F40 rear wing & wide endplates (ly: 21..33)
    if (ly >= 21.0 && ly <= 32.0) {
        let wing_hw = 37.5;
        let in_endplate = abs(ax - (wing_hw - 1.5)) <= 2.2 && ly >= 20.5 && ly <= 32.0;
        let in_blade = ax <= wing_hw && ly >= 27.0 && ly <= 31.5;
        if (in_endplate || in_blade) {
            // Crisp dark outline
            if (ax > wing_hw - 1.0 || ly > 30.8 || (in_blade && ly < 27.6 && ax < wing_hw - 3.5)) {
                return vec4<f32>(c_outline, 1.0);
            }
            if (ly >= 29.8) {
                return vec4<f32>(c_red_rim, 1.0); // sunset top highlight on wing
            }
            if (ly >= 28.4) {
                return vec4<f32>(c_red_hi, 1.0);
            }
            return vec4<f32>(c_red_dk, 1.0);
        }
    }

    // 5. Rear cabin greenhouse & slatted engine deck (ly: 20..34)
    if (ly >= 20.0 && ly <= 34.0) {
        let t_cab = clamp((ly - 20.0) / 14.0, 0.0, 1.0);
        let cab_hw = mix(27.0, 17.0, t_cab);
        if (abs(lx - turn_shift * 0.4) <= cab_hw) {
            let cx_rel = abs(lx - turn_shift * 0.4);
            if (cx_rel > cab_hw - 1.2 || ly > 33.0) {
                return vec4<f32>(c_outline, 1.0);
            }
            // Roof sunset specular band
            if (ly >= 30.5) {
                return vec4<f32>(c_red_hi, 1.0);
            }
            // Recessed slatted dark rear engine window / louver bay
            if (cx_rel < cab_hw - 4.0 && ly >= 21.5 && ly < 29.5) {
                let slat = (i32(floor((ly - 21.5) * 0.9)) & 1) == 0;
                if (slat) {
                    return vec4<f32>(0.08, 0.05, 0.14, 1.0);
                }
                return vec4<f32>(0.24, 0.07, 0.14, 1.0);
            }
            // Red C-pillars flanking louvered bay
            let pc = select(c_red_mid, c_red_hi, cx_rel > cab_hw - 2.6);
            return vec4<f32>(pc, 1.0);
        }
    }

    // 6. Main wide F40 lower rear body, haunches, quad taillights & diffuser (ly: 4..21)
    if (ly >= 4.0 && ly <= 21.0) {
        let t_body = (ly - 4.0) / 17.0;
        let body_hw = mix(36.0, 38.0, smoothstep(0.0, 0.55, t_body)) - max(t_body - 0.72, 0.0) * 14.0;
        if (ax <= body_hw) {
            // Outer silhouette outline
            if (ax > body_hw - 1.3 || ly < 4.9 || ly > 20.3) {
                return vec4<f32>(c_outline, 1.0);
            }
            // Rear diffuser apron (ly: 5..9)
            if (ly < 9.0 && ax < 27.0) {
                let is_fin = (i32(floor(lx + 40.0)) % 7) == 0;
                // Twin exhaust pipe tips
                if (abs(ax - 7.5) < 2.8 && ly >= 5.5 && ly <= 8.2) {
                    return vec4<f32>(0.18, 0.90, 1.0, 1.0);
                }
                return vec4<f32>(select(vec3<f32>(0.09, 0.06, 0.14), vec3<f32>(0.20, 0.14, 0.26), is_fin), 1.0);
            }
            // Dark recessed rear taillight mesh grille strip (ly: 11..18)
            if (ly >= 11.0 && ly <= 17.8 && ax < 33.5) {
                // Quad circular glowing Ferrari taillights
                let tl_c1 = length(vec2<f32>((ax - 17.5) / 1.05, ly - 14.4));
                let tl_c2 = length(vec2<f32>((ax - 27.5) / 1.05, ly - 14.4));
                let tl_r = min(tl_c1, tl_c2);
                if (tl_r < 2.0) {
                    return vec4<f32>(1.0, 0.88, 0.36, 1.0); // hot core
                }
                if (tl_r < 3.4) {
                    return vec4<f32>(1.0, 0.10, 0.14, 1.0); // ruby ring
                }
                // Center retro license plate glow
                if (ax < 7.0 && ly >= 12.2 && ly <= 16.5) {
                    let stripe = (ly > 14.2 && ly < 15.2 && ax < 5.2);
                    return vec4<f32>(select(vec3<f32>(0.14, 0.11, 0.22), vec3<f32>(1.0, 0.72, 0.25), stripe), 1.0);
                }
                // Dark honeycomb rear fascia
                let mesh_dot = ((i32(floor(lx)) + i32(floor(ly))) & 1) == 0;
                return vec4<f32>(select(vec3<f32>(0.10, 0.03, 0.06), vec3<f32>(0.18, 0.05, 0.09), mesh_dot), 1.0);
            }
            // Sculpted red haunches & upper rear deck bevels
            var col = c_red_mid;
            if (ly < 11.0) {
                col = c_red_dk;
            } else if (ly >= 18.8) {
                col = c_red_rim;
            } else if (ly >= 17.6 || (ax > 31.0 && lx * steer_dir < 0.0)) {
                col = c_red_hi;
            }
            // Subtle side cooling vent slot
            if (ax > 30.5 && ax < 34.5 && ly >= 12.0 && ly <= 16.0) {
                col = c_red_dk;
            }
            return vec4<f32>(col, 1.0);
        }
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

    let travel_z = racer.track_motion.x;
    let sway_x = racer.car_pose.x;
    let yaw_rad = racer.car_pose.y;
    let rear_spin_rad = racer.car_wheels.y;
    let boost = clamp(racer.car_wheels.w, 0.0, 1.5);
    let wrapped_t = racer.flags.x;

    // Gentle OutRun curve & hill motion driven by odometer
    let curve_k = sin(travel_z * 0.0085) * 0.62 + cos(travel_z * 0.0041) * 0.34;
    let hill_pitch = sin(travel_z * 0.0068) * 6.5 + kick * 1.5;
    let horizon_y = floor(vh * 0.43 + hill_pitch);
    let max_dy = max(vh - horizon_y, 1.0);

    let sun_cx = floor(vw * 0.50 - curve_k * vw * 0.075);
    let sun_r = min(38.0, horizon_y * 0.54);
    let sun_cy = horizon_y - sun_r * 0.42;

    // =========================================================================
    // 1. DUSK OUTRUN SKY, STARS, STRIPED SUN, MOUNTAINS & CITY SKYLINE
    // =========================================================================
    var col = vec3<f32>(0.045, 0.025, 0.14);

    if (p.y <= horizon_y) {
        let sky_t = clamp(p.y / max(horizon_y, 1.0), 0.0, 1.0);

        // Curated 16-bit OutRun dusk sky stops in perceptual sRGB
        let c_zenith  = vec3<f32>(0.043, 0.027, 0.141); // #0b0724
        let c_indigo  = vec3<f32>(0.110, 0.051, 0.271); // #1c0d45
        let c_violet  = vec3<f32>(0.290, 0.082, 0.431); // #4a156e
        let c_magenta = vec3<f32>(0.612, 0.114, 0.439); // #9c1d70
        let c_rose    = vec3<f32>(0.878, 0.235, 0.408); // #e03c68
        let c_coral   = vec3<f32>(1.000, 0.482, 0.231); // #ff7b3b

        if (sky_t < 0.28) {
            col = mix(c_zenith, c_indigo, sky_t / 0.28);
        } else if (sky_t < 0.56) {
            col = mix(c_indigo, c_violet, (sky_t - 0.28) / 0.28);
        } else if (sky_t < 0.78) {
            col = mix(c_violet, c_magenta, (sky_t - 0.56) / 0.22);
        } else if (sky_t < 0.92) {
            col = mix(c_magenta, c_rose, (sky_t - 0.78) / 0.14);
        } else {
            col = mix(c_rose, c_coral, (sky_t - 0.92) / 0.08);
        }

        // Quantize sky with crisp 4x4 Bayer ordered dithering
        col = quant_srgb(col, 10.0, dither * 0.95);

        // Soft dithered warm solar aura behind the sun disc
        let sd = length(p - vec2<f32>(sun_cx, sun_cy));
        let halo_t = clamp(1.0 - (sd - sun_r) / 48.0, 0.0, 1.0);
        if (sd >= sun_r && halo_t > 0.0 && dither + halo_t * 0.85 > 0.35) {
            col = mix(col, vec3<f32>(1.0, 0.34, 0.42), halo_t * 0.42);
            col = quant_srgb(col, 12.0, dither * 0.5);
        }

        // Sparse 1x1 twinkling stars strictly masked outside sun disc
        if (sky_t < 0.68 && sd > sun_r + 6.0) {
            let sr = hash2_i(i32(p.x), i32(p.y));
            if (sr > 0.992) {
                let tw = sin(wrapped_t * 3.0 + sr * 90.0) * 0.5 + 0.5;
                let sb = 0.45 + 0.55 * tw * (0.65 + treble * 0.45);
                col = mix(col, vec3<f32>(0.90, 0.94, 1.0), sb);
            }
        }

        // Iconic OutRun Striped Pixel Sun (golden-yellow -> fiery orange -> hot magenta)
        if (sd <= sun_r) {
            let rel_y = clamp((p.y - (sun_cy - sun_r)) / (sun_r * 2.0), 0.0, 1.0);
            var is_slit = false;
            if (rel_y > 0.36) {
                let slit_t = (rel_y - 0.36) / 0.64;
                // 7 row-snapped progressively thicker dark horizontal stripes
                let stripe_f = fract(slit_t * 7.0);
                let gap = mix(0.14, 0.56, slit_t);
                is_slit = stripe_f < gap;
            }
            if (!is_slit) {
                let s_top = vec3<f32>(1.00, 0.91, 0.31); // #ffe94f
                let s_mid = vec3<f32>(1.00, 0.48, 0.11); // #ff7b1c
                let s_bot = vec3<f32>(0.91, 0.12, 0.42); // #e81e6b
                var sc = mix(s_top, s_mid, clamp(rel_y * 1.9, 0.0, 1.0));
                sc = mix(sc, s_bot, clamp((rel_y - 0.48) * 2.1, 0.0, 1.0));
                col = quant_srgb(sc, 14.0, dither * 0.55);
            }
        }

        // Far parallax jagged dark-violet mountain ridge
        let mtn_scroll = curve_k * 26.0 + travel_z * 0.015;
        let mx = (p.x + mtn_scroll) * 0.032;
        let m_sun_dx = (p.x - sun_cx) / 48.0;
        let m_h = floor(
            10.0
            + abs(sin(mx * 1.15)) * 18.0
            + abs(sin(mx * 2.7 + 1.3)) * 9.0
            + floor(abs(cos(mx * 5.2)) * 4.0)
        ) * (1.0 - 0.32 * exp(-(m_sun_dx * m_sun_dx)));
        let mtn_top_y = horizon_y - m_h;
        if (p.y >= mtn_top_y) {
            let rim = p.y < mtn_top_y + 1.5;
            col = select(vec3<f32>(0.133, 0.051, 0.220), vec3<f32>(0.84, 0.16, 0.49), rim);
        }

        // Near stepped pixel city skyline silhouette with twinkling neon windows
        let city_scroll = floor(curve_k * 44.0 + travel_z * 0.03);
        let cx_city = i32(p.x + city_scroll) + 1400;
        let b_idx = cx_city / 14;
        let b_local = cx_city - b_idx * 14;
        let b_rnd = hash1_u(u32(b_idx + 1024));
        let b_w = 8 + i32(b_rnd * 5.0);
        let c_sun_dx = (p.x - sun_cx) / 52.0;
        let sun_gap = 1.0 - 0.55 * exp(-(c_sun_dx * c_sun_dx));
        let b_h = floor((4.0 + b_rnd * 22.0) * sun_gap);
        if (b_local < b_w && p.y >= horizon_y - b_h) {
            col = vec3<f32>(0.071, 0.031, 0.157); // #120828
            let wy = i32(horizon_y - p.y);
            if (b_local >= 2 && b_local < b_w - 2 && wy >= 2 && (b_local & 1) == 0 && (wy & 1) == 0) {
                let wr = hash2_i(cx_city, wy + b_idx * 17);
                if (wr > 0.72) {
                    var wc = vec3<f32>(0.15, 0.90, 1.0);
                    if (wr > 0.90) {
                        wc = vec3<f32>(1.0, 0.20, 0.65);
                    } else if (wr > 0.81) {
                        wc = vec3<f32>(1.0, 0.78, 0.28);
                    }
                    col = wc * (0.65 + 0.35 * mid_env);
                }
            }
        }
    } else {
        // =====================================================================
        // 2. TRUE SUPER SCALER SCANLINE ROAD (p.y > horizon_y)
        // =====================================================================
        let dy = max(p.y - horizon_y, 0.5);
        let rz = K_PROJ / dy;
        let road_hw = max(dy * ROAD_HW_RATIO, 1.0);
        let road_cx = vw * 0.5 + road_curve_dx(dy, max_dy, vw, sway_x, curve_k);
        let rx = p.x - road_cx;
        let abs_u = abs(rx) / road_hw;

        let wz = rz + travel_z * 1.15;
        let stripe_idx = i32(floor(wz * 0.18));
        let stripe = (stripe_idx & 1) == 0;
        let fine_stripe = (i32(floor(wz * 0.36)) & 1) == 0;

        if (abs_u < 1.0) {
            // Asphalt alternating bands
            col = select(vec3<f32>(0.118, 0.106, 0.176), vec3<f32>(0.157, 0.137, 0.227), stripe);

            // Subtle wet-road sunset specular reflection down center column
            let sun_dx = abs(p.x - sun_cx) / max(road_hw * 0.55, 4.0);
            if (sun_dx < 1.0) {
                let refl_t = (1.0 - sun_dx) * clamp(1.0 - dy / (max_dy * 0.85), 0.0, 1.0);
                if (refl_t > 0.12 && dither + refl_t * 0.65 > 0.30) {
                    col = mix(col, vec3<f32>(0.92, 0.24, 0.45), refl_t * 0.38);
                }
            }

            // Solid thin shoulder lines
            if (abs(abs_u - 0.90) < 0.024) {
                col = vec3<f32>(0.78, 0.72, 0.92);
            }
            // Dashed ice-white lane dividers
            if (abs(abs_u - 0.35) < 0.022 && stripe) {
                col = vec3<f32>(0.92, 0.94, 1.0);
            }
            // Dashed amber-gold center line
            if (abs_u < 0.028 && !stripe) {
                col = vec3<f32>(1.0, 0.78, 0.18);
            }
        } else if (abs_u < 1.14) {
            // Alternating hot-magenta & electric-cyan rumble curbs
            let c_mag = vec3<f32>(0.94, 0.11, 0.52);
            let c_cyn = vec3<f32>(0.11, 0.91, 1.00);
            col = select(c_cyn, c_mag, fine_stripe);
            if (abs_u > 1.10) {
                col *= 0.65;
            }
        } else {
            // Dark indigo synthwave ground verge with bass-pulsing grid lines
            col = select(vec3<f32>(0.071, 0.031, 0.169), vec3<f32>(0.110, 0.055, 0.251), stripe);
            let gx = fract(abs_u * 0.55);
            let gz = fract(wz * 0.18);
            let on_grid = gx < 0.045 || gz < 0.075;
            if (on_grid) {
                let grid_fade = clamp(1.0 - (abs_u - 1.14) * 0.16, 0.15, 1.0);
                let grid_c = mix(vec3<f32>(0.52, 0.12, 0.56), vec3<f32>(0.96, 0.18, 0.68), clamp(sub_bass * 0.75 + kick * 0.4, 0.0, 1.0));
                col = mix(col, grid_c, grid_fade * 0.62);
            }
        }

        // Smooth Bayer-dithered horizon haze seam
        if (dy < 18.0) {
            let haze_t = clamp(1.0 - dy / 18.0, 0.0, 1.0);
            if (haze_t > 0.0 && dither + haze_t > 0.35) {
                col = mix(col, vec3<f32>(0.78, 0.20, 0.44), haze_t * 0.58);
            }
        }
    }

    // =========================================================================
    // 3. DEPTH-SORTED SCALED PIXEL SPRITES (PALMS, GANTRIES, RIVAL COUPES)
    // =========================================================================
    let station_offset = travel_z % STATION_STEP_M;
    let first_station_idx = i32(floor(travel_z / STATION_STEP_M));

    // Render back-to-front from farthest station bracket down to near camera
    for (var i = NUM_STATIONS; i >= 0; i--) {
        let rz_far = f32(i + 1) * STATION_STEP_M - station_offset + 6.0;
        let rz_near = f32(i) * STATION_STEP_M - station_offset + 6.0;
        let st_idx = first_station_idx + i;

        // First draw any rival coupe sitting inside this depth bracket
        for (var r = 0; r < 6; r++) {
            let rv = racer.rivals[r];
            let rv_rz = rv.y + 8.5;
            if (rv.y > -900.0 && rv_rz > 6.5 && rv_rz <= rz_far && rv_rz > rz_near) {
                let r_dy = K_PROJ / rv_rz;
                let r_by = horizon_y + r_dy;
                let r_hw = max(r_dy * ROAD_HW_RATIO, 1.0);
                let r_cx = vw * 0.5 + road_curve_dx(r_dy, max_dy, vw, sway_x, curve_k)
                    + (rv.x / ROAD_HALF_METERS) * r_hw;
                let r_scale = clamp(r_dy / 58.0, 0.08, 1.55);
                let rc = sample_rival_car(p, r_cx, r_by, r_scale, i32(rv.w), dither);
                if (rc.a > 0.5) {
                    col = rc.rgb;
                }
            }
        }

        // Now draw this station's overhead neon gantry (every 3rd station) & paired palms
        if (rz_near > 7.0 && rz_near < 210.0) {
            let s_dy = K_PROJ / rz_near;
            let s_by = horizon_y + s_dy;
            let s_hw = max(s_dy * ROAD_HW_RATIO, 1.0);
            let s_cx = vw * 0.5 + road_curve_dx(s_dy, max_dy, vw, sway_x, curve_k);
            let s_scale = clamp(s_dy / 100.0, 0.08, 1.45);

            if ((st_idx % 3) == 0) {
                let gc = sample_gantry(p, s_cx, s_by, s_hw, s_scale, mid_env, kick);
                if (gc.a > 0.5) {
                    col = gc.rgb;
                }
            }

            let palm_l = sample_palm(p, s_cx - s_hw * 1.40, s_by, s_scale, -1.0, sub_bass * 0.5 + 0.35);
            if (palm_l.a > 0.5) {
                col = palm_l.rgb;
            }
            let palm_r = sample_palm(p, s_cx + s_hw * 1.40, s_by, s_scale, 1.0, sub_bass * 0.5 + 0.35);
            if (palm_r.a > 0.5) {
                col = palm_r.rgb;
            }
        }
    }

    // =========================================================================
    // 4. HERO PLAYER FERRARI F40 PIXEL SPRITE (3-FRAME STEERING, CENTER-BOTTOM)
    // =========================================================================
    let car_bob = floor(kick * 1.5);
    let car_cx = floor(vw * 0.5 + sway_x * 6.0);
    let car_by = vh - max(round(vh * 0.05), 6.0) - car_bob;
    let hero = sample_hero_f40(
        p,
        car_cx,
        car_by,
        yaw_rad,
        rear_spin_rad,
        kick,
        sub_bass,
        boost,
        wrapped_t,
        dither,
    );
    if (hero.a > 0.5) {
        col = hero.rgb;
    }

    // Subtle alternate virtual-row CRT scanline contrast (~4.5%)
    if ((u32(p.y) & 1u) == 1u) {
        col *= 0.955;
    }

    // Convert perceptual sRGB output -> linear so Rgba8UnormSrgb swapchain displays crisp colors
    return vec4<f32>(srgb_to_linear(col), 1.0);
}
