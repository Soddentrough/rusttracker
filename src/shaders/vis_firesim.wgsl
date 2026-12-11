// =====================================================
// RustTracker — Fire Simulation Fragment Shader (ID 6)
// Volumetric thermo-fluid blackbody flames + Beer-Lambert soot curls
// + fluid-advected incandescent embers + SMPTE/channel hearth labels.
// =====================================================

// INCLUDE: common
// INCLUDE: glyph_font

struct FluidScoreParams {
    sim_info: vec4<f32>,
    audio_levels: vec4<f32>,
    mode_info: vec4<f32>,
    fluid_cfg: vec4<f32>,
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

fn sample_thermo(p: vec2<f32>) -> vec4<f32> {
    let cx = clamp(p.x, 0.5, f32(DYE_W) - 1.5);
    let cy = clamp(p.y, 0.5, f32(DYE_H) - 1.5);
    let x0 = i32(floor(cx));
    let y0 = i32(floor(cy));
    let fx = cx - f32(x0);
    let fy = cy - f32(y0);

    let d00 = dye_grid[u32(y0) * DYE_W + u32(x0)];
    let d10 = dye_grid[u32(y0) * DYE_W + u32(x0 + 1)];
    let d01 = dye_grid[u32(y0 + 1) * DYE_W + u32(x0)];
    let d11 = dye_grid[u32(y0 + 1) * DYE_W + u32(x0 + 1)];

    return mix(mix(d00, d10, fx), mix(d01, d11, fx), fy);
}

fn blackbody_fire(temperature: f32) -> vec3<f32> {
    let t = clamp(temperature, 0.0, 1.35);
    let c0 = vec3<f32>(0.0, 0.0, 0.0);
    let c1 = vec3<f32>(0.45, 0.03, 0.005);
    let c2 = vec3<f32>(0.98, 0.24, 0.01);
    let c3 = vec3<f32>(1.18, 0.62, 0.05);
    let c4 = vec3<f32>(1.45, 1.05, 0.34);
    let c5 = vec3<f32>(1.80, 1.65, 1.15);

    var color = c0;
    color = mix(color, c1, smoothstep(0.02, 0.16, t));
    color = mix(color, c2, smoothstep(0.16, 0.36, t));
    color = mix(color, c3, smoothstep(0.36, 0.62, t));
    color = mix(color, c4, smoothstep(0.62, 0.92, t));
    color = mix(color, c5, smoothstep(0.92, 1.30, t));
    return color;
}

fn sample_embers(p_dye: vec2<f32>) -> vec3<f32> {
    let cx = i32(floor(p_dye.x));
    let cy = i32(floor(p_dye.y));
    var acc = vec3<f32>(0.0);

    for (var oy = -1; oy <= 1; oy = oy + 1) {
        for (var ox = -1; ox <= 1; ox = ox + 1) {
            let sx = cx + ox;
            let sy = cy + oy;
            if (sx >= 0 && sx < i32(DYE_W) && sy >= 0 && sy < i32(DYE_H)) {
                let packed = sparkle_grid[u32(sy) * DYE_W + u32(sx)];
                if (packed > 0u) {
                    let bright = f32(packed >> 16u) / 65535.0;
                    let heat = f32((packed >> 8u) & 0xFFu) / 255.0;
                    let center = vec2<f32>(f32(sx) + 0.5, f32(sy) + 0.5);
                    let d = p_dye - center;
                    let r2 = dot(d, d);
                    let core = exp(-r2 * 13.0);
                    let halo = exp(-r2 * 4.0) * 0.16;
                    let ember_col = mix(
                        vec3<f32>(1.0, 0.28, 0.04),
                        vec3<f32>(1.0, 0.92, 0.55),
                        heat
                    );
                    acc += ember_col * bright * (core * 2.4 + halo);
                }
            }
        }
    }
    return acc;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let aspect = max(audio.aspect_ratio, 0.25);
    let time_s = params.sim_info.y;
    let bass = params.audio_levels.x;
    let highs = params.audio_levels.z;
    let _lanes_len = arrayLength(&score_lanes);

    // Flip Y so uv.y = 1.0 (bottom hearth) maps to fluid y = 0
    let p_dye = vec2<f32>(
        uv.x * f32(DYE_W - 1u),
        (1.0 - uv.y) * f32(DYE_H - 1u)
    );

    let t_c = sample_thermo(p_dye);
    let t_l = sample_thermo(p_dye - vec2<f32>(1.0, 0.0));
    let t_r = sample_thermo(p_dye + vec2<f32>(1.0, 0.0));
    let t_d = sample_thermo(p_dye - vec2<f32>(0.0, 1.0));
    let t_u = sample_thermo(p_dye + vec2<f32>(0.0, 1.0));

    let temp = t_c.x;
    let fuel = t_c.y;
    let soot = t_c.z;
    let blue_rad = t_c.w;

    // Sculptural density gradients reveal rolling Kelvin-Helmholtz flame & smoke curls
    let grad_temp = length(vec2<f32>(t_r.x - t_l.x, t_u.x - t_d.x));
    let grad_soot = length(vec2<f32>(t_r.z - t_l.z, t_u.z - t_d.z));

    // Warm obsidian-charcoal ambient hearth backdrop
    var col = vec3<f32>(0.004, 0.002, 0.002);
    let hearth_ambient = exp(-(1.0 - uv.y) * 14.0) * (0.04 + bass * 0.06) * clamp(params.mode_info.z, 0.0, 1.0);
    col += vec3<f32>(0.45, 0.08, 0.01) * hearth_ambient;

    // 1. Billowing Beer-Lambert soot illuminated from below by the fire core
    let soot_trans = exp(-soot * 1.85);
    let lower_warmth = exp(-(1.0 - uv.y) * 3.2) * (0.35 + temp * 0.85 + bass * 0.35);
    let soot_scatter = mix(vec3<f32>(0.025, 0.028, 0.036), vec3<f32>(0.92, 0.28, 0.06), clamp(lower_warmth, 0.0, 1.0));
    let soot_rim = min(grad_soot * 0.85, 0.65) * vec3<f32>(0.85, 0.32, 0.08) * (0.25 + lower_warmth);
    col = col * soot_trans + soot_scatter * (1.0 - soot_trans) * 0.95 + soot_rim;

    // 2. Sculptural multi-stop blackbody combustion flames (soft shoulder keeps core structured)
    let temp_sculpt = temp / (1.0 + temp * 0.28);
    let base_flicker = 0.84 + 0.16 * sin(uv.x * 84.0 + time_s * 9.0) * cos(uv.y * 42.0 - time_s * 11.0);
    let flame_drive = (temp_sculpt * (0.80 + min(grad_temp * 0.52, 0.42)) + fuel * 0.18) * mix(1.0, base_flicker, smoothstep(0.75, 0.98, uv.y));
    let flame_col = blackbody_fire(flame_drive);
    let halation = vec3<f32>(1.0, 0.16, 0.02) * smoothstep(0.18, 0.78, temp_sculpt) * 0.22;
    let blue_fringe = vec3<f32>(0.08, 0.34, 1.25) * clamp(blue_rad * 0.85, 0.0, 0.85) * smoothstep(0.84, 0.99, uv.y);

    col += flame_col + halation + blue_fringe;

    // 3. Vortex-advected glowing incandescent embers
    let embers = sample_embers(p_dye);
    col += embers * (1.35 + highs * 0.65);

    var final_color = dither_aces_8bit(col, in.clip_position.xy, time_s);

    // 4. Preserve SMPTE / channel hearth labels cleanly along the bottom border
    let uv_c = vec2<f32>(uv.x * aspect, uv.y);
    let n_ch = max(1u, audio.num_channels);
    var lfe_idx = 999u;
    if (n_ch == 6u || n_ch == 8u || n_ch == 16u) && audio.num_spatial_channels == n_ch {
        lfe_idx = 3u;
    }
    var n_spatial_ch = n_ch;
    if lfe_idx < n_ch {
        n_spatial_ch = n_ch - 1u;
    }
    let hover_spatial_idx = min(u32(uv.x * f32(n_spatial_ch)), n_spatial_ch - 1u);

    var hover_display_idx = hover_spatial_idx;
    if lfe_idx < n_ch {
        var spatial_idx = 0u;
        for (var i = 0u; i < n_ch; i = i + 1u) {
            if i == lfe_idx {
                continue;
            }
            if spatial_idx == hover_spatial_idx {
                hover_display_idx = i;
                break;
            }
            spatial_idx = spatial_idx + 1u;
        }
    }
    let safe_hover_disp = min(hover_display_idx, 15u);
    let raw_ch = select(
        hover_display_idx,
        audio.display_order[safe_hover_disp / 4u][safe_hover_disp % 4u],
        hover_display_idx < 16u
    );

    let label_y = select(0.97, 0.925, aspect < 1.15);
    if (uv.y > label_y - 0.025) {
        let channel_width = 1.0 / f32(max(n_spatial_ch, 1u));
        let center_x = (f32(hover_spatial_idx) + 0.5) * channel_width;
        let center_xc = center_x * aspect;

        var lbl = array<u32, 3>(19u, 19u, 19u);
        var lbl_len = 1u;

        if audio.num_spatial_channels < n_ch {
            let ch_num = raw_ch + 1u;
            if ch_num < 10u {
                lbl[0] = ch_num;
                lbl_len = 1u;
            } else {
                lbl[0] = ch_num / 10u;
                lbl[1] = ch_num % 10u;
                lbl_len = 2u;
            }
        } else {
            let smpte = get_smpte_channel_label(raw_ch);
            lbl[0] = smpte.x;
            lbl[1] = smpte.y;
            lbl[2] = smpte.z;
            lbl_len = smpte.w;
        }

        let px_size = 0.003;
        let char_w = px_size * 4.0;
        let total_w = char_w * f32(lbl_len) - px_size;
        let label_origin = vec2<f32>(center_xc - total_w * 0.5, label_y);

        let box_w = total_w + 0.01;
        let box_h = px_size * 5.0 + 0.01;
        let dx = abs(uv_c.x - center_xc);
        let dy = abs(uv_c.y - (label_y + px_size * 2.5));

        if (dx < box_w * 0.5 && dy < box_h * 0.5) {
            final_color = vec3<f32>(0.0);
            var text_alpha = 0.0;
            for (var c_idx = 0u; c_idx < lbl_len; c_idx = c_idx + 1u) {
                let char_origin = label_origin + vec2<f32>(char_w * f32(c_idx), 0.0);
                text_alpha = max(text_alpha, draw_label_char(lbl[c_idx], uv_c, char_origin, px_size));
            }
            if (text_alpha > 0.0) {
                final_color = vec3<f32>(1.0);
            }
        }
    }

    return vec4<f32>(final_color, 1.0);
}
