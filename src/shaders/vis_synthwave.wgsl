// INCLUDE: common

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
    flags: vec4<f32>,         // [wrapped_time, terrain_mode (0=Twilight,1=Eclipse,2=Pixel), bloom_intensity, aspect_ratio]
    rivals: array<vec4<f32>, 6>,
}

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
}

struct VertexOutput3D {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_pos: vec3<f32>,
    @location(2) hit_val: f32,
    @location(3) local_z: f32,
}

const ROAD_HALF: f32 = 9.0;

// Precision-safe integer hash (no sin(), zero drift at large cam_z)
fn ihash2(ix: i32, iy: i32) -> f32 {
    var n = u32(ix) * 1597334677u ^ u32(iy) * 3812015801u;
    n = n ^ (n >> 16u);
    n = n * 2654435769u;
    n = n ^ (n >> 16u);
    return f32(n & 0x00FFFFFFu) / f32(0x01000000);
}

fn noise2d(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = ihash2(i.x,     i.y);
    let b = ihash2(i.x + 1, i.y);
    let c = ihash2(i.x,     i.y + 1);
    let d = ihash2(i.x + 1, i.y + 1);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn ridge(p: vec2<f32>) -> f32 {
    return 1.0 - abs(noise2d(p) * 2.0 - 1.0);
}

// Base canyon terrain height (towering jagged alpine mountain ranges flanking flat highway)
fn terrain_h(wx: f32, wz: f32, dist_z: f32) -> f32 {
    let dx = max(abs(wx) - ROAD_HALF, 0.0);
    if (dx <= 0.0 || dist_z >= 262.0) {
        return -1.0;
    }
    let foothill = smoothstep(0.0, 26.0, dx);
    let slope = pow(max(dx, 1e-4), 1.05) * 0.90;
    let r1 = pow(max(ridge(vec2<f32>(wx, wz) * 0.013), 1e-4), 1.45) * 5.2;
    let r2 = pow(max(ridge(vec2<f32>(wx, wz) * 0.036), 1e-4), 1.30) * 2.2;
    let r3 = ridge(vec2<f32>(wx, wz) * 0.080) * 0.7;
    let horizon_fade = smoothstep_r(262.0, 205.0, dist_z);
    return foothill * slope * (r1 + r2 + r3) * 0.115 * horizon_fade - 1.0;
}

@vertex
fn vs_main_3d(in: VertexInput) -> VertexOutput3D {
    var out: VertexOutput3D;

    // Continuous 120×120 terrain & highway grid out to z = 264m (wide ±1300m alpine canyon)
    let cam_z = racer.track_motion.x;
    let norm_x = in.position.x / 60.0;
    let local_x = (norm_x * 340.0) + (norm_x * norm_x * norm_x * 960.0);

    let grid_spacing = 2.2;
    let shift_z = cam_z % grid_spacing;
    let local_z = (in.position.z + 60.0) * grid_spacing - shift_z;
    let world_z_snapped = ((in.position.z + 60.0) * grid_spacing + grid_spacing * floor(cam_z / grid_spacing)) % 6000.0;
    let world_z_smooth = (local_z + cam_z) % 6000.0;

    let world_x = local_x;
    var h = terrain_h(world_x, world_z_snapped, local_z);
    var hit_val = 0.0;

    // Monumental full-valley stereo audio mountains (inner walls = treble/mids, outer peaks = bass)
    let road_mask = smoothstep(11.0, 32.0, abs(world_x));
    if (road_mask > 0.001 && local_z < 256.0) {
        let steps_ago_float = (264.0 - local_z) * 1.6;
        let continuous_heatmap_row = f32(audio.heatmap_row) + audio.step_fraction;
        let center_row = ((continuous_heatmap_row - steps_ago_float) % 1024.0 + 1024.0) % 1024.0;

        let t_x = clamp((abs(world_x) - 12.0) / 380.0, 1e-4, 1.0);
        let log_t = pow(t_x, 0.65);
        let is_left = world_x < 0.0;
        let ch_bin = (1.0 - log_t) * 127.0;
        let freq_bin_float = select(128.0 + ch_bin, ch_bin, is_left);

        let bin1 = i32(floor(freq_bin_float));
        let bin2 = clamp(bin1 + 1, select(128, 0, is_left), select(255, 127, is_left));
        let fract_bin = fract(freq_bin_float);

        let base_row = i32(floor(center_row));
        let fract_row = fract(center_row);

        var acc = 0.0;
        for (var r = 0; r <= 4; r++) {
            let row_idx = i32((base_row - 1 + r + 1024) & 1023);
            let s1 = textureLoad(history_tex, vec2<i32>(bin1, row_idx), 0).x;
            let s2 = textureLoad(history_tex, vec2<i32>(bin2, row_idx), 0).x;
            let sample_bin = mix(s1, s2, fract_bin);
            let row_w = select(1.0, select(1.0 - fract_row, fract_row, r == 4), r == 0 || r == 4);
            acc += sample_bin * row_w;
        }
        let raw_hit = acc * 0.25;
        let horizon_fade = smoothstep_r(256.0, 195.0, local_z);
        let mtn_energy = clamp(racer.car_wheels.z, 0.4, 1.6);
        hit_val = clamp(raw_hit * 0.011, 0.0, 1.0);
        h += hit_val * 32.0 * road_mask * horizon_fade * (0.80 + mtn_energy * 0.30);
    }

    let view_pos = vec3<f32>(local_x, h, local_z);
    out.world_pos = vec3<f32>(world_x, h, world_z_smooth);
    out.uv = in.tex_coords;
    out.hit_val = hit_val;
    out.local_z = local_z;
    out.clip_position = camera.proj_matrix * camera.view_matrix * vec4<f32>(view_pos, 1.0);
    return out;
}

// Anti-aliased grid lines (called in uniform control flow for WebGPU spec safety)
fn grid_line(pos: vec2<f32>, line_width: f32) -> f32 {
    let deriv = fwidth(pos);
    let f = abs(fract(pos - 0.5) - 0.5);
    let edge = max(deriv * line_width, vec2<f32>(1e-6));
    let grid = vec2<f32>(1.0) - smoothstep(vec2<f32>(0.0), edge, f);
    return max(grid.x, grid.y);
}

// Cheap analytical streetlamp ground pool (~10 ALU ops; volumetric cones live in terrain_fx.wgsl)
fn cheap_lamp_pool(world_pos: vec3<f32>, is_eclipse: bool, sub_bass: f32) -> vec3<f32> {
    let L = 60.0;
    let seg_g = i32(floor((world_pos.z + 14.0) / L));
    let z_l = f32(seg_g) * L + ihash2(seg_g, 7) * 38.0;
    let z_r = f32(seg_g) * L + ihash2(seg_g, 42) * 38.0;
    let d_l = length(vec2<f32>(world_pos.x + 8.2, world_pos.z - z_l));
    let d_r = length(vec2<f32>(world_pos.x - 8.2, world_pos.z - z_r));
    let pool = smoothstep_r(6.8, 0.0, d_l) + smoothstep_r(6.8, 0.0, d_r);
    let col = select(vec3<f32>(1.0, 0.46, 0.10), vec3<f32>(0.10, 0.84, 1.0), is_eclipse);
    return col * pool * pool * (0.08 + sub_bass * 0.09) * smoothstep_r(8.0, 0.0, abs(world_pos.y + 1.0));
}

@fragment
fn fs_main(in: VertexOutput3D) -> @location(0) vec4<f32> {
    let sub_bass   = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick       = clamp(racer.audio_bands.y, 0.0, 1.5);
    let mid_env    = clamp(racer.audio_bands.z, 0.0, 1.5);
    let treble     = clamp(racer.audio_bands.w, 0.0, 1.5);
    let stereo_l   = clamp(racer.stereo_bpm.x, 0.0, 1.5);
    let stereo_r   = clamp(racer.stereo_bpm.y, 0.0, 1.5);
    let shockwave  = clamp(racer.track_motion.z, 0.0, 1.0);
    let lightning  = clamp(racer.track_motion.w, 0.0, 1.0);
    let aurora_ph  = racer.car_wheels.x;
    let is_eclipse = racer.flags.y > 0.5;

    // Derivatives computed unconditionally in uniform control flow for strict WGSL validity
    let face_normal = normalize(cross(dpdx(in.world_pos), dpdy(in.world_pos)));
    let road_grid = grid_line(vec2<f32>(in.world_pos.x * 0.25, in.world_pos.z * 0.15), 1.45);
    let mtn_grid  = grid_line(vec2<f32>(in.world_pos.x * 0.10, in.world_pos.z * 0.10), 1.20);
    let dist_from_center = abs(in.world_pos.x);
    let fw_x = max(fwidth(dist_from_center), 0.01);
    let dash_sin = sin(in.world_pos.z * 0.50);
    let dash_aa = max(fwidth(dash_sin), 0.04);

    let sun_dir = normalize(vec3<f32>(0.0, 0.165, 1.0));
    let side_stereo = select(stereo_l, stereo_r, in.world_pos.x >= 0.0);

    var color = vec3<f32>(0.0);

    if (dist_from_center < ROAD_HALF) {
        // =========================================================================
        // LIQUID-MIRROR OBSIDIAN HIGHWAY (Wet Sun/Eclipse Reflection + AA Grid)
        // =========================================================================
        let asphalt_c = select(vec3<f32>(0.008, 0.006, 0.018), vec3<f32>(0.005, 0.006, 0.016), is_eclipse);
        let grid_c = select(
            vec3<f32>(0.02, 0.78, 1.0) * (0.48 + sub_bass * 0.42),
            vec3<f32>(0.06, 0.90, 1.0) * (0.42 + sub_bass * 0.46),
            is_eclipse,
        );
        color = mix(asphalt_c, grid_c, road_grid);

        // Stretched vertical reflection of the sun slits (Twilight) or cyan eclipse corona (Eclipse)
        let refl_x = smoothstep_r(5.8, 0.0, dist_from_center);
        let refl_z = smoothstep(14.0, 235.0, in.local_z);
        let slit_shim = 0.76 + 0.24 * sin(in.local_z * 0.28 + racer.flags.x * 1.4);
        let aur_tint = mix(vec3<f32>(0.04, 0.75, 0.85), vec3<f32>(0.78, 0.12, 0.92), 0.5 + 0.5 * sin(aurora_ph * 0.6));
        let sun_refl_c = select(
            mix(vec3<f32>(0.92, 0.12, 0.42), vec3<f32>(1.05, 0.56, 0.16), refl_z) * slit_shim,
            mix(vec3<f32>(0.08, 0.88, 1.0), vec3<f32>(0.68, 0.16, 1.0), 0.5 + 0.5 * sin(in.local_z * 0.09 - racer.flags.x)),
            is_eclipse,
        );
        color += (sun_refl_c * (0.36 + sub_bass * 0.24) + aur_tint * 0.08) * refl_x * refl_z;

        // Crisp AA dashed centerline
        let is_center = smoothstep_r(0.24 + fw_x, 0.14, dist_from_center);
        let center_dash = smoothstep(0.68 - dash_aa, 0.68 + dash_aa, dash_sin);
        let center_c = select(vec3<f32>(1.0, 0.68, 0.04), vec3<f32>(0.32, 0.96, 1.0), is_eclipse);
        color = mix(color, center_c * (1.45 + treble * 0.95), is_center * center_dash);

        // Alternating neon rumble curbs (stereo L/R pulsed)
        let curb_m = smoothstep(ROAD_HALF - 0.62 - fw_x, ROAD_HALF - 0.45, dist_from_center);
        let curb_seg = (i32(floor(in.world_pos.z * 0.35)) & 1) == 0;
        let curb_a = select(vec3<f32>(1.0, 0.04, 0.62), vec3<f32>(0.62, 0.08, 1.0), is_eclipse) * (1.35 + side_stereo * 0.75);
        let curb_b = vec3<f32>(0.02, 0.88, 1.0) * (1.15 + treble * 0.55);
        color = mix(color, select(curb_b, curb_a, curb_seg), curb_m * 0.88);
    } else {
        // =========================================================================
        // MONUMENTAL STEREO AUDIO MOUNTAINS (Sun Rim + Contours + Shockwave Wave)
        // =========================================================================
        let back_rim = pow(max(dot(face_normal, sun_dir), 0.0), 1.6);
        let up_fill = max(face_normal.y, 0.0) * 0.25;
        let mtn_base = select(
            mix(vec3<f32>(0.010, 0.004, 0.026), vec3<f32>(0.065, 0.012, 0.115), up_fill + in.hit_val * 0.42),
            mix(vec3<f32>(0.006, 0.005, 0.018), vec3<f32>(0.022, 0.018, 0.072), up_fill + in.hit_val * 0.36),
            is_eclipse,
        );
        // Sun-aligned backlit ridge rim + storm lightning facet illumination
        let rim_tint = select(vec3<f32>(1.0, 0.28, 0.36), vec3<f32>(0.16, 0.88, 1.0), is_eclipse);
        let mtn_c = mtn_base + rim_tint * back_rim * (0.20 + in.hit_val * 0.36 + lightning * select(0.18, 0.65, is_eclipse));

        // Glowing peak elevation contours + high-altitude sunset/eclipse ridge rim
        let contour = smoothstep(0.90, 0.985, sin(in.world_pos.y * 1.45)) * smoothstep(2.0, 12.0, in.world_pos.y);
        let peak_glow = smoothstep(14.0, 48.0, in.world_pos.y);

        // Kick-triggered luminous wireframe scanline wave racing horizon (240) → camera (0)
        let wave_z = (1.0 - shockwave) * 240.0;
        let dw = (in.local_z - wave_z) / 14.0;
        let wave_band = exp(-dw * dw) * select(0.0, 1.0 - shockwave * 0.5, shockwave > 0.01);

        let line_a = select(vec3<f32>(1.0, 0.04, 0.60), vec3<f32>(0.42, 0.10, 1.0), is_eclipse);
        let line_b = vec3<f32>(0.02, 0.92, 1.0);
        let line_c = mix(line_a, line_b, clamp(in.hit_val * 0.80 + side_stereo * 0.25, 0.0, 1.0))
            * (0.85 + in.hit_val * 0.85 + mid_env * 0.22);
        let wave_c = select(vec3<f32>(1.0, 0.55, 0.18), vec3<f32>(0.24, 0.98, 1.0), is_eclipse);

        color = mix(mtn_c, line_c, mtn_grid)
            + rim_tint * peak_glow * (0.28 + mtn_grid * 0.55 + in.hit_val * 0.22)
            + line_b * contour * 0.32 * (0.5 + in.hit_val)
            + wave_c * wave_band * (0.45 + mtn_grid * 1.65) * (0.55 + kick * 0.55);
    }

    // Cheap ground light pool from nearest left/right streetlamp
    if (dist_from_center < 22.0 && in.local_z < 235.0) {
        color += cheap_lamp_pool(in.world_pos, is_eclipse, sub_bass);
    }

    // Seamless horizon fog blending into deep twilight / obsidian eclipse sky
    let dist = length(vec3<f32>(in.world_pos.x, in.world_pos.y * 0.35, in.local_z));
    let fog_f = smoothstep(85.0, 256.0, dist);
    let fog_c = select(vec3<f32>(0.08, 0.014, 0.095), vec3<f32>(0.014, 0.010, 0.048), is_eclipse);
    let final_color = mix(color, fog_c, fog_f);

    return vec4<f32>(final_color, 1.0);
}

@vertex
fn vs_lamp(in: VertexInput, @builtin(instance_index) inst_idx: u32) -> VertexOutput3D {
    var out: VertexOutput3D;
    let cam_z = racer.track_motion.x;

    let seg_offset = i32(inst_idx) / 2;
    let is_right = (inst_idx % 2u) == 1u;
    let current_seg = i32(floor(cam_z / 60.0)) - 1 + seg_offset;

    let z_left = f32(current_seg) * 60.0 + ihash2(current_seg, 7) * 38.0;
    let z_right = f32(current_seg) * 60.0 + ihash2(current_seg, 42) * 38.0;
    let world_z = select(z_left, z_right, is_right);
    let world_x = select(-ROAD_HALF - 1.2, ROAD_HALF + 1.2, is_right);
    let terrain_y = terrain_h(world_x, world_z, 100.0);

    var pos = in.position;
    if (is_right) {
        pos.x = -pos.x;
    }

    let world_pos = vec3<f32>(pos.x + world_x, pos.y + terrain_y, pos.z + world_z);
    let view_pos = vec3<f32>(world_pos.x, world_pos.y, world_pos.z - cam_z);

    out.world_pos = world_pos;
    out.uv = in.tex_coords;
    out.hit_val = in.tex_coords.x; // color_flag: 0.0 pole, 1.0 bulb, 2.0 housing
    out.local_z = view_pos.z;
    out.clip_position = camera.proj_matrix * camera.view_matrix * vec4<f32>(view_pos, 1.0);
    return out;
}

@fragment
fn fs_lamp(in: VertexOutput3D) -> @location(0) vec4<f32> {
    let sub_bass   = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick       = clamp(racer.audio_bands.y, 0.0, 1.5);
    let treble     = clamp(racer.audio_bands.w, 0.0, 1.5);
    let is_eclipse = racer.flags.y > 0.5;
    let color_flag = in.hit_val;

    let lamp_main = select(vec3<f32>(1.0, 0.46, 0.08), vec3<f32>(0.10, 0.88, 1.0), is_eclipse);
    let lamp_core = select(vec3<f32>(1.0, 0.90, 0.66), vec3<f32>(0.76, 0.96, 1.0), is_eclipse);
    let neon_mag  = select(vec3<f32>(1.0, 0.05, 0.65), vec3<f32>(0.62, 0.14, 1.0), is_eclipse);
    let neon_cyan = vec3<f32>(0.02, 0.90, 1.0);

    var color = vec3<f32>(0.0);
    if (color_flag > 1.5) {
        let local_y = in.uv.y;
        let under_glow = 1.0 - smoothstep(0.95, 0.995, local_y);
        let refl = lamp_main * (1.0 + sub_bass * 1.4) * under_glow
            + neon_cyan * (0.28 + treble * 0.42) * smoothstep(0.96, 1.0, local_y);
        color = vec3<f32>(0.06, 0.04, 0.11) + refl;
    } else if (color_flag > 0.5) {
        let intensity = 1.65 + sub_bass * 1.25 + kick * 0.85;
        color = mix(lamp_main, lamp_core, 0.45) * intensity;
    } else {
        let h_g = in.uv.y;
        let pole_base = vec3<f32>(0.012, 0.008, 0.032);
        let pole_top = vec3<f32>(0.12, 0.04, 0.24) * (1.0 + sub_bass * 0.75);
        let stripe = smoothstep(0.90, 0.98, sin(in.uv.y * 35.0));
        let ridge_glow = mix(neon_mag, neon_cyan, h_g) * stripe * (0.42 + treble * 0.48);
        let head_bloom = lamp_main * smoothstep(0.82, 1.0, h_g) * (0.65 + sub_bass * 0.95);
        color = mix(pole_base, pole_top, h_g) + ridge_glow + head_bloom;
    }

    let fog_f = smoothstep(85.0, 256.0, in.local_z);
    let fog_c = select(vec3<f32>(0.08, 0.014, 0.095), vec3<f32>(0.014, 0.010, 0.048), is_eclipse);
    return vec4<f32>(mix(color, fog_c, fog_f), 1.0);
}
