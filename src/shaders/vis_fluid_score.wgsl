// =====================================================
// RustTracker — Harmonic Fluid Score Fragment Shader (ID 33)
// Lower 38%: scrolling glowing pitch-spline music sheet & chord rungs.
// Surface (uv.y = 0.62): incandescent emission nodes & anamorphic lens flare.
// Upper 62%: swirling Stable Fluids dye plumes with fluid-driven silky sheen.
// =====================================================

// INCLUDE: common

struct FluidScoreParams {
    sim_info: vec4<f32>,     // (dt, time_s, aspect_ratio, surface_y)
    audio_levels: vec4<f32>, // (bass, mids, treble, overall)
    mode_info: vec4<f32>,    // (scroll_phase, tracker_mode, reset_flag, frame_seed)
    fluid_cfg: vec4<f32>,    // (vorticity, dye_decay, vel_decay, buoyancy)
    emitters: array<vec4<f32>, 16>,
    rungs: array<vec4<f32>, 16>,
}

@group(0) @binding(0) var<uniform> audio: AudioUniforms;
@group(1) @binding(0) var<uniform> params: FluidScoreParams;
@group(1) @binding(1) var<storage, read> dye_grid: array<vec4<f32>>;
@group(1) @binding(2) var<storage, read> sparkle_grid: array<u32>;
@group(1) @binding(3) var<storage, read> score_lanes: array<vec4<f32>>;

const DYE_W: u32 = 512u;
const DYE_H: u32 = 288u;
const VOICE_COUNT: u32 = 16u;
const SCORE_ROWS: u32 = 32u;

fn pitch_spectrum_color(t_in: f32) -> vec3<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let c0 = vec3<f32>(0.96, 0.07, 0.14); // Crimson Red
    let c1 = vec3<f32>(1.00, 0.36, 0.04); // Fiery Orange
    let c2 = vec3<f32>(1.00, 0.78, 0.08); // Warm Gold
    let c3 = vec3<f32>(0.16, 0.96, 0.24); // Neon Emerald Green
    let c4 = vec3<f32>(0.04, 0.92, 0.96); // Electric Cyan
    let c5 = vec3<f32>(0.08, 0.42, 1.00); // Cobalt Blue
    let c6 = vec3<f32>(0.24, 0.16, 0.95); // Deep Indigo

    if (t < 0.20) {
        return mix(c0, c1, t / 0.20);
    } else if (t < 0.38) {
        return mix(c1, c2, (t - 0.20) / 0.18);
    } else if (t < 0.56) {
        return mix(c2, c3, (t - 0.38) / 0.18);
    } else if (t < 0.72) {
        return mix(c3, c4, (t - 0.56) / 0.16);
    } else if (t < 0.88) {
        return mix(c4, c5, (t - 0.72) / 0.16);
    } else {
        return mix(c5, c6, (t - 0.88) / 0.12);
    }
}

struct DyeRowEval {
    dye: vec4<f32>,
    h: f32,
    dh_dx: f32,
    c1: vec4<f32>,
    c2: vec4<f32>,
}

struct DyeSample {
    dye: vec4<f32>,
    grad: vec2<f32>,
}

fn catmull_rom_dw(t: f32) -> vec4<f32> {
    let t2 = t * t;
    return vec4<f32>(
        -0.5 + 2.0 * t - 1.5 * t2,
        -5.0 * t + 4.5 * t2,
        0.5 + 4.0 * t - 4.5 * t2,
        -t + 1.5 * t2
    );
}

fn dye_at(x: i32, y: i32) -> vec4<f32> {
    let cx = clamp(x, 0, i32(DYE_W) - 1);
    let cy = clamp(y, 0, i32(DYE_H) - 1);
    return dye_grid[u32(cy) * DYE_W + u32(cx)];
}

fn dye_height(c: vec4<f32>) -> f32 {
    return c.a + 0.35 * dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
}

fn eval_dye_row(ix: i32, sy: i32, wx: vec4<f32>, dwx: vec4<f32>) -> DyeRowEval {
    let c0 = dye_at(ix - 1, sy);
    let c1 = dye_at(ix, sy);
    let c2 = dye_at(ix + 1, sy);
    let c3 = dye_at(ix + 2, sy);

    let dye = c0 * wx.x + c1 * wx.y + c2 * wx.z + c3 * wx.w;
    let h0 = dye_height(c0);
    let h1 = dye_height(c1);
    let h2 = dye_height(c2);
    let h3 = dye_height(c3);
    let h = h0 * wx.x + h1 * wx.y + h2 * wx.z + h3 * wx.w;
    let dh_dx = h0 * dwx.x + h1 * dwx.y + h2 * dwx.z + h3 * dwx.w;

    var out: DyeRowEval;
    out.dye = dye;
    out.h = h;
    out.dh_dx = dh_dx;
    out.c1 = c1;
    out.c2 = c2;
    return out;
}

fn sample_dye_field(p: vec2<f32>) -> DyeSample {
    let cx = clamp(p.x, 0.0, f32(DYE_W) - 1.001);
    let cy = clamp(p.y, 0.0, f32(DYE_H) - 1.001);
    let ix = i32(floor(cx));
    let iy = i32(floor(cy));
    let fx = cx - f32(ix);
    let fy = cy - f32(iy);

    let wx = catmull_rom_w(fx);
    let wy = catmull_rom_w(fy);
    let dwx = catmull_rom_dw(fx);
    let dwy = catmull_rom_dw(fy);

    let r0 = eval_dye_row(ix, iy - 1, wx, dwx);
    let r1 = eval_dye_row(ix, iy, wx, dwx);
    let r2 = eval_dye_row(ix, iy + 1, wx, dwx);
    let r3 = eval_dye_row(ix, iy + 2, wx, dwx);

    let dye_sum = r0.dye * wy.x + r1.dye * wy.y + r2.dye * wy.z + r3.dye * wy.w;
    let d_min = min(min(r1.c1, r1.c2), min(r2.c1, r2.c2));
    let d_max = max(max(r1.c1, r1.c2), max(r2.c1, r2.c2));

    let dh_dx = r0.dh_dx * wy.x + r1.dh_dx * wy.y + r2.dh_dx * wy.z + r3.dh_dx * wy.w;
    let dh_dy = r0.h * dwy.x + r1.h * dwy.y + r2.h * dwy.z + r3.h * dwy.w;

    var out: DyeSample;
    out.dye = clamp(dye_sum, d_min, d_max);
    out.grad = vec2<f32>(dh_dx, dh_dy);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let surface_y = params.sim_info.w;
    let aspect = max(params.sim_info.z, 0.35);
    let time_s = params.sim_info.y;
    let scroll_phase = params.mode_info.x;

    // 1. Deep midnight obsidian backdrop with subtle horizon radial depth
    let bg_top = vec3<f32>(0.002, 0.004, 0.010);
    let bg_mid = vec3<f32>(0.004, 0.008, 0.018);
    let bg_bot = vec3<f32>(0.002, 0.003, 0.008);
    var col = mix(bg_top, bg_mid, smoothstep(0.0, surface_y, uv.y));
    col = mix(col, bg_bot, smoothstep(surface_y, 1.0, uv.y));

    let vig = 1.0 - 0.32 * dot(uv - vec2<f32>(0.5, 0.55), uv - vec2<f32>(0.5, 0.55));
    col *= clamp(vig, 0.55, 1.0);

    // 2. Upper fluid chamber (uv.y <= surface_y)
    if (uv.y <= surface_y + 0.012) {
        // Flip Y: uv.y == surface_y maps to fluid grid y = 0; uv.y == 0 maps to y = DYE_H - 1
        let chamber_v = clamp((surface_y - uv.y) / surface_y, 0.0, 1.0);
        let p_dye = vec2<f32>(
            uv.x * f32(DYE_W - 1u),
            chamber_v * f32(DYE_H - 1u)
        );

        let sample = sample_dye_field(p_dye);
        let dye_c = sample.dye;
        let grad_h = sample.grad;
        let grad_mag = length(grad_h);

        // Sculptural translucent ink-in-water shading: velvety saturated cores + smooth bicubic folds
        let d = dye_c.a;
        let chroma = dye_c.rgb / max(d, 0.001);
        let ink_alpha = 1.0 - exp(-d * 0.95);
        let depth_shade = mix(1.00, 0.68, smoothstep(0.30, 1.45, d)) + min(grad_mag * 0.24, 0.22);
        let plume_rgb = chroma * ink_alpha * depth_shade * 0.78;

        // Fluid-driven silky & iridescent sheen from continuous C1 dye-surface normals
        let n = normalize(vec3<f32>(-grad_h.x * 2.6, -grad_h.y * 2.6, 1.0));
        let v_dir = vec3<f32>(0.0, 0.0, 1.0);
        let l_top = normalize(vec3<f32>(0.25, 0.85, 0.46));
        let h_top = normalize(l_top + v_dir);
        let l_bot = normalize(vec3<f32>(0.0, -0.86, 0.51));
        let h_bot = normalize(l_bot + v_dir);

        let sheen_mask = ink_alpha * smoothstep(0.025, 0.18, d);
        let slope_mask = smoothstep(0.025, 0.26, grad_mag);
        let treble_shimmer = 0.85 + 0.35 * clamp(params.audio_levels.z, 0.0, 1.0);

        let ndh_top = max(dot(n, h_top), 0.0);
        let spec_silk = pow(ndh_top, 12.0) * (0.25 + 0.75 * slope_mask) * 0.18;
        let spec_wet = pow(ndh_top, 36.0) * slope_mask * 0.38;

        let ndh_bot = max(dot(n, h_bot), 0.0);
        let horizon_falloff = exp(-chamber_v * 1.45);
        let under_rim = pow(ndh_bot, 14.0) * slope_mask * horizon_falloff * 0.26;

        let fresnel = pow(1.0 - clamp(n.z, 0.0, 1.0), 2.1);

        let irid = iridescence_cos(dot(n.xy, vec2<f32>(0.65, 0.45)) * 0.45 + d * 0.30 + time_s * 0.04);
        let pearl_col = mix(chroma, mix(vec3<f32>(1.0, 0.98, 0.96), irid, 0.40), 0.52);
        let wet_col = mix(chroma, vec3<f32>(1.0, 0.99, 0.97), 0.68);
        let under_col = mix(chroma, vec3<f32>(0.72, 0.88, 1.0), 0.32);

        let sheen_rgb = (
            pearl_col * (spec_silk + fresnel * 0.28)
            + wet_col * spec_wet
            + under_col * under_rim
        ) * sheen_mask * treble_shimmer;

        // Soft fade right across the membrane line for clean boundary integration
        let above_mask = smoothstep_r(surface_y + 0.008, surface_y - 0.004, uv.y);
        col += (plume_rgb + sheen_rgb) * above_mask;
    }

    // 3. Surface membrane horizon + active emitter nodes + downward light spill
    let d_surf = abs(uv.y - surface_y);
    let base_line = exp(-d_surf * 950.0) * 0.34;
    let base_glow = exp(-d_surf * 130.0) * 0.04;
    col += vec3<f32>(0.38, 0.62, 0.85) * (base_line + base_glow);

    for (var i = 0u; i < VOICE_COUNT; i = i + 1u) {
        let em = params.emitters[i];
        if (em.y > 0.015) {
            let ex = em.x;
            let e_str = em.y;
            let e_col = pitch_spectrum_color(em.w);

            let dx_aspect = (uv.x - ex) * aspect;
            let dy = uv.y - surface_y;
            let r = sqrt(dx_aspect * dx_aspect + dy * dy);

            // Compact incandescent breaking point at surface
            let core_node = exp(-r * 95.0) * e_str * 1.15;
            let colored_halo = exp(-r * 32.0) * e_str * 0.48;

            // Tight horizontal anamorphic flare stretched along the surface membrane
            let flare_x = exp(-abs(uv.x - ex) * 24.0);
            let flare_y = exp(-d_surf * 700.0);
            let mem_flare = flare_x * flare_y * e_str * 0.95;

            col += mix(e_col, vec3<f32>(1.0, 0.99, 0.96), 0.64) * (core_node + mem_flare);
            col += e_col * colored_halo;

            // Soft downward reflection spill just beneath the surface
            if (uv.y > surface_y) {
                let spill_y = exp(-(uv.y - surface_y) * 22.0);
                let spill_x = exp(-abs(dx_aspect) * 16.0);
                col += e_col * spill_y * spill_x * e_str * 0.22;
            }
        }
    }

    // 4. Lower music sheet / scrolling synth spline piano-roll (uv.y > surface_y)
    if (uv.y > surface_y - 0.006) {
        let sheet_t = clamp((uv.y - surface_y) / (1.0 - surface_y), 0.0, 1.0);
        let sheet_mask = smoothstep(surface_y - 0.002, surface_y + 0.012, uv.y);

        // Very faint scrolling background matrix dots (piano-roll ticks)
        let grid_x = uv.x * 56.0;
        let grid_y = (sheet_t + scroll_phase * 0.25) * 24.0;
        let cell_f = fract(vec2<f32>(grid_x, grid_y)) - vec2<f32>(0.5);
        let dot_d = length(cell_f);
        let dot_mask = exp(-dot_d * dot_d * 42.0) * 0.008;
        let dot_col = pitch_spectrum_color(uv.x);
        col += dot_col * dot_mask * sheet_mask * (0.35 + 0.65 * (1.0 - sheet_t));

        // 16 Voice Spline Lanes (razor-thin laser traces scrolling up into the surface)
        let row_f = sheet_t * f32(SCORE_ROWS - 1u);
        let r0 = min(u32(floor(row_f)), SCORE_ROWS - 1u);
        let r1 = min(r0 + 1u, SCORE_ROWS - 1u);
        let frac = row_f - f32(r0);
        let s_frac = frac * frac * (3.0 - 2.0 * frac);

        let inv_row_h = f32(SCORE_ROWS - 1u) / (1.0 - surface_y);

        for (var v = 0u; v < VOICE_COUNT; v = v + 1u) {
            let base_idx = v * SCORE_ROWS;
            let l0 = score_lanes[base_idx + r0];
            let l1 = score_lanes[base_idx + r1];

            let lane_e = mix(l0.y, l1.y, frac);
            let lane_onset = mix(l0.z, l1.z, frac);
            if (lane_e + lane_onset < 0.03) {
                continue;
            }

            let lane_x = mix(l0.x, l1.x, s_frac);
            let lane_hue = mix(l0.w, l1.w, s_frac);

            // Analytic slope-compensated perpendicular distance for uniform razor-thin width
            let d_sfrac = 6.0 * frac * (1.0 - frac);
            let dx_dy = (l1.x - l0.x) * d_sfrac * inv_row_h / aspect;
            let dx_phys = (uv.x - lane_x) * aspect;
            let perp_dist = abs(dx_phys) / sqrt(1.0 + dx_dy * dx_dy);

            let line_core = exp(-perp_dist * 1150.0);
            let line_bloom = exp(-perp_dist * 240.0) * 0.28;
            let energy_vis = lane_e * 1.15 + lane_onset * 0.60;

            let v_col = pitch_spectrum_color(lane_hue);
            let core_tint = mix(v_col, vec3<f32>(1.0, 0.96, 0.90), 0.32 + 0.42 * lane_onset);

            col += (core_tint * line_core * 1.25 + v_col * line_bloom) * energy_vis * sheet_mask;
        }

        // Razor-thin horizontal chord rungs connecting simultaneous note columns
        let p_asp = vec2<f32>(uv.x * aspect, uv.y);
        for (var r_idx = 0u; r_idx < 16u; r_idx = r_idx + 1u) {
            let rg = params.rungs[r_idx];
            if (rg.w > 0.02) {
                let ry = surface_y + rg.z * (1.0 - surface_y);
                let a = vec2<f32>(rg.x * aspect, ry);
                let b = vec2<f32>(rg.y * aspect, ry);
                let d_seg = sd_line_segment(p_asp, a, b);

                let rung_core = exp(-d_seg * 1150.0);
                let rung_bloom = exp(-d_seg * 240.0) * 0.30;
                let r_col = pitch_spectrum_color(uv.x);
                let r_tint = mix(r_col, vec3<f32>(1.0, 0.96, 0.88), 0.30);

                col += (r_tint * rung_core * 1.20 + r_col * rung_bloom) * rg.w * sheet_mask;
            }
        }
    }

    // 5. ACES tonemapping + subtle 1/255 dither to prevent dark-gradient banding
    var out_col = aces_tonemap(col);
    let dither = (hash21_crt(in.clip_position.xy + fract(time_s) * 137.0) - 0.5) / 255.0;
    out_col = clamp(out_col + vec3<f32>(dither), vec3<f32>(0.0), vec3<f32>(1.0));

    return vec4<f32>(out_col, 1.0);
}
