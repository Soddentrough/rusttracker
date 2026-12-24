// INCLUDE: common

@group(0) @binding(0) var<uniform> audio: AudioUniforms;
@group(0) @binding(2) var history_tex: texture_2d<f32>;
@group(1) @binding(0) var<uniform> camera: CameraUniforms;

struct CameraUniforms {
    view_matrix: mat4x4<f32>,
    proj_matrix: mat4x4<f32>,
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
    @location(2) normal: vec3<f32>,
    @location(3) mat: f32,
    @location(4) local_z: f32,
    @location(5) local_pos: vec3<f32>,
}

fn hash1(n: f32) -> f32 {
    var u = bitcast<u32>(floor(n) + 0.0) * 1597334677u;
    u = (u ^ (u >> 16u)) * 2654435769u;
    return f32((u ^ (u >> 16u)) & 0x00FFFFFFu) / f32(0x01000000);
}
fn hash2(p: vec2<f32>) -> f32 {
    let q = floor(p) + vec2<f32>(0.0);
    var u = bitcast<u32>(q.x) * 1597334677u ^ bitcast<u32>(q.y) * 3812015801u;
    u = (u ^ (u >> 16u)) * 2654435769u;
    return f32((u ^ (u >> 16u)) & 0x00FFFFFFu) / f32(0x01000000);
}

// Symmetric OutRun highway S-curve ahead and behind the car (straight near car at z = 5.2)
fn road_curve_offset(z: f32, t: f32) -> f32 {
    let onset = smoothstep(8.0, 110.0, abs(z - 5.2));
    return onset * (sin(z * 0.013 - t * 0.75) * 5.5 + cos(z * 0.007 - t * 0.42) * 2.5);
}

// Analytical synthwave horizon cubemap for clearcoat paint, glass & chrome rims
fn synthwave_env_reflect(r: vec3<f32>, sun_dir: vec3<f32>, bass_pulse: f32) -> vec3<f32> {
    let dir = normalize(r);
    let sun_align = pow(max(dot(normalize(vec3<f32>(dir.x, 0.0, dir.z) + vec3<f32>(0.0, 0.0, 1e-4)), normalize(vec3<f32>(sun_dir.x, 0.0, sun_dir.z))), 0.0), 4.0);
    let horizon_band = exp(-abs(dir.y) * 9.0);
    let sky_t = clamp(dir.y * 2.2, 0.0, 1.0);
    let sky_c = mix(vec3<f32>(0.42, 0.05, 0.36), vec3<f32>(0.05, 0.01, 0.14), sky_t);
    let ground_c = mix(vec3<f32>(0.12, 0.02, 0.14), vec3<f32>(0.015, 0.012, 0.025), clamp(-dir.y * 3.0, 0.0, 1.0));
    var env = select(ground_c, sky_c, dir.y >= 0.0);
    let horizon_col = mix(vec3<f32>(0.98, 0.08, 0.50), vec3<f32>(1.0, 0.68, 0.20), sun_align);
    env += horizon_col * horizon_band * (0.65 + sun_align * 0.65 + bass_pulse * 0.22);
    // Crisp solar disc specular streak
    env += vec3<f32>(1.0, 0.85, 0.55) * pow(max(dot(dir, sun_dir), 0.0), 48.0) * 1.4;
    return env;
}

// Alternating dual-side streetlamp light contribution (nearest +X and nearest -X lamp)
fn eval_streetlamp_lights(
    world_pos: vec3<f32>,
    n: vec3<f32>,
    v: vec3<f32>,
    road_curve_x: f32,
    travel_z: f32,
    spec_pow: f32,
) -> vec3<f32> {
    let period = 52.0;
    let rel_z_pos = (fract((world_pos.z + travel_z + 10.0) / period) - 0.5) * period;
    let rel_z_neg = (fract((world_pos.z + travel_z + 36.0) / period) - 0.5) * period;

    var acc = vec3<f32>(0.0);
    let lamp_col = vec3<f32>(1.0, 0.90, 0.72);

    for (var side = 0; side < 2; side++) {
        let lp = select(
            vec3<f32>(road_curve_x + 8.4, 8.03, world_pos.z - rel_z_pos),
            vec3<f32>(road_curve_x - 8.4, 8.03, world_pos.z - rel_z_neg),
            side == 1,
        );
        let to_l = lp - world_pos;
        let d2 = dot(to_l, to_l);
        let atten = 1.0 / (1.0 + d2 * 0.011);
        let l_dir = to_l * inverseSqrt(max(d2, 1e-4));
        let ndl = max(dot(n, l_dir), 0.0);
        let h = normalize(l_dir + v);
        let spec = pow(max(dot(n, h), 0.0), spec_pow) * 0.95;
        acc += lamp_col * (ndl * 0.55 + spec) * atten * 2.4;
    }
    return acc;
}

@vertex
fn vs_main_3d(in: VertexInput) -> VertexOutput3D {
    var out: VertexOutput3D;

    let bass_pulse = clamp((audio.spectrum[1].x + audio.spectrum[2].x + audio.spectrum[3].x) / 180.0, 0.0, 1.2);
    let mat_id = in.tex_coords.x;

    var pos = in.position;
    var norm = in.normal;
    var uv_out = in.tex_coords;
    var car_local_pos = vec3<f32>(0.0);

    // Smooth lane steering sway with steering yaw, roll banking, pitch squat & spinning wheels
    if (mat_id >= 2.5 && mat_id <= 9.5) {
        car_local_pos = in.position - vec3<f32>(0.0, 0.375, 5.2);

        // Spin front & rear wheels (7.0 = tire tread, 7.5 = 5-spoke rim) around grounded hub axles
        if (mat_id >= 6.8 && mat_id <= 7.8) {
            let is_front = pos.z > 5.2;
            let y_axle = select(0.335, 0.315, is_front);
            let z_axle = select(4.15, 6.35, is_front);
            let wheel_angle = audio.smooth_time * 24.0;
            let cw = cos(wheel_angle);
            let sw = sin(wheel_angle);

            let wy = pos.y - y_axle;
            let wz = pos.z - z_axle;
            let rot_wy = wy * cw - wz * sw;
            let rot_wz = wy * sw + wz * cw;
            pos.y = y_axle + rot_wy;
            pos.z = z_axle + rot_wz;
            // Export normalized wheel-plane coords ([-1, 1]) matching both front & rear wheel radii
            let wheel_r = select(0.335, 0.315, is_front);
            uv_out = vec2<f32>(rot_wy, rot_wz) / wheel_r;

            let ny = norm.y;
            let nz = norm.z;
            norm.y = ny * cw - nz * sw;
            norm.z = ny * sw + nz * cw;
        }

        let sway_phase = audio.smooth_time * 0.45;
        let sway = sin(sway_phase) * 0.35 + sin(sway_phase * 0.5) * 0.15;
        let sway_vel = cos(sway_phase) * 0.35 * 0.45 + cos(sway_phase * 0.5) * 0.15 * 0.225;
        let yaw = clamp(sway_vel * 0.22, -0.055, 0.055);

        // Roll banking & pitch squat apply to sprung body/cabin only — keep tires firmly planted on y=0.0!
        let is_wheel = mat_id >= 6.8 && mat_id <= 7.8;
        let roll = select(-cos(sway_phase) * 0.065, 0.0, is_wheel);
        let cos_r = cos(roll);
        let sin_r = sin(roll);
        let rel_xy = vec2<f32>(pos.x, pos.y - 0.375);
        let rot_x = rel_xy.x * cos_r - rel_xy.y * sin_r;
        var rot_y = rel_xy.x * sin_r + rel_xy.y * cos_r;

        let n_rx = norm.x * cos_r - norm.y * sin_r;
        var n_ry = norm.x * sin_r + norm.y * cos_r;

        // Pitch squat (front lifts/rear squats on bass acceleration — sprung body only)
        let pitch = select(-bass_pulse * 0.024, 0.0, is_wheel);
        let cos_p = cos(pitch);
        let sin_p = sin(pitch);
        let rel_yz = vec2<f32>(rot_y, pos.z - 5.2);
        rot_y = rel_yz.x * cos_p - rel_yz.y * sin_p;
        var rot_z = rel_yz.x * sin_p + rel_yz.y * cos_p;

        var n_rz = n_ry * sin_p + norm.z * cos_p;
        n_ry = n_ry * cos_p - norm.z * sin_p;

        // Subtle steering yaw proportional to lateral velocity so car points into lane weaves
        let cos_y = cos(yaw);
        let sin_y = sin(yaw);
        let yaw_x = rot_x * cos_y + rot_z * sin_y;
        rot_z = -rot_x * sin_y + rot_z * cos_y;
        let n_yx = n_rx * cos_y + n_rz * sin_y;
        n_rz = -n_rx * sin_y + n_rz * cos_y;

        pos.x = sway + yaw_x;
        pos.y = 0.375 + rot_y;
        pos.z = 5.2 + rot_z;
        norm = normalize(vec3<f32>(n_yx, n_ry, n_rz));
    }

    // Roadside Palm Trees & Streetlamps Streaming Continuously Across [-140, +328] Loop
    if (mat_id >= 9.8 && mat_id <= 11.8) {
        let anchor_z = in.tex_coords.y;
        let loop_len = 468.0; // 18 props * 26.0 spacing
        let offset_from_anchor = pos.z - anchor_z;

        let travel_z = (audio.smooth_time * 75.0) % 4680.0;
        let phase = fract((anchor_z + 140.0 - travel_z) / loop_len);
        let looped_anchor_z = -140.0 + phase * loop_len;

        pos.z = looped_anchor_z + offset_from_anchor;
        pos.x += road_curve_offset(looped_anchor_z, audio.smooth_time);
    }

    // Apply OutRun highway S-curve to roadbed, curbs, causeway verge, and concrete barriers
    if (mat_id < 2.2 && abs(mat_id - 0.5) > 0.2) {
        pos.x += road_curve_offset(pos.z, audio.smooth_time);
    }

    out.world_pos = pos;
    out.normal = norm;
    out.uv = uv_out;
    out.mat = mat_id;
    out.local_z = pos.z;
    out.local_pos = car_local_pos;

    out.clip_position = camera.proj_matrix * camera.view_matrix * vec4<f32>(pos, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput3D) -> @location(0) vec4<f32> {
    let bass_pulse = clamp((audio.spectrum[1].x + audio.spectrum[2].x + audio.spectrum[3].x) / 180.0, 0.0, 1.2);
    let mid_pulse = clamp((audio.spectrum[20].x + audio.spectrum[28].x) / 130.0, 0.0, 1.2);
    let treble_pulse = clamp((audio.spectrum[70].x + audio.spectrum[85].x) / 120.0, 0.0, 1.2);
    let mat_id = in.mat;

    // Derive actual 3D camera world position from view_matrix so speculars, Fresnel & fog match every angle
    let vm = camera.view_matrix;
    let cam_pos = -vec3<f32>(
        dot(vm[0].xyz, vm[3].xyz),
        dot(vm[1].xyz, vm[3].xyz),
        dot(vm[2].xyz, vm[3].xyz),
    );
    let view_vec = cam_pos - in.world_pos;
    let cam_dist = length(view_vec);
    let v = view_vec / max(cam_dist, 1e-4);
    let n_raw = normalize(in.normal);
    // Double-sided safety: ensure surface normal always faces toward active camera
    let n = select(-n_raw, n_raw, dot(n_raw, v) >= 0.0);
    let sun_dir = normalize(vec3<f32>(0.0, 0.19, 0.98));

    let travel_z_global = (audio.smooth_time * 75.0) % 4680.0;
    let curve_x_global = road_curve_offset(in.world_pos.z, audio.smooth_time);

    var color = vec3<f32>(0.0);

    if (mat_id < 0.2) {
        let road_x = in.world_pos.x - curve_x_global;
        let dx = abs(road_x);
        // =========================================================================
        // 0.0: SMOOTH WET SPECULAR ASPHALT HIGHWAY (Grounded Shadows + Dual Lamps)
        // =========================================================================
        let speed_z = in.world_pos.z + travel_z_global;

        // Multi-scale smooth noise stretched slightly along Z (no blocky checkerboard squares)
        let n_coarse = value_noise2d(vec2<f32>(road_x * 3.5, speed_z * 0.85));
        let n_fine = value_noise2d(vec2<f32>(road_x * 14.0, speed_z * 3.2));
        let wetness = mix(0.68, 1.08, smoothstep(0.28, 0.78, n_coarse));
        let curb_edge_ao = smoothstep_r(9.0, 8.2, dx);
        let curb_ao_mul = 1.0 - (1.0 - curb_edge_ao) * 0.48;
        var asphalt = vec3<f32>(0.011, 0.009, 0.019) + vec3<f32>(n_fine * 0.012 + n_coarse * 0.006);

        let is_center = smoothstep_r(0.22, 0.0, dx);
        let is_center_dash = smoothstep(0.45, 0.85, sin(speed_z * 0.65));
        let yellow_line = vec3<f32>(1.0, 0.75, 0.05) * is_center * is_center_dash * (1.7 + treble_pulse * 0.75);

        let is_lane_l = smoothstep_r(0.13, 0.0, abs(dx - 4.5));
        let is_lane_dash = smoothstep(0.45, 0.85, sin(speed_z * 0.65));
        let white_line = vec3<f32>(0.95, 0.95, 1.0) * is_lane_l * is_lane_dash * 1.15;

        // View-dependent specular sunset mirror sheen along wet asphalt
        let refl_horiz = normalize(vec2<f32>(-v.x, -v.z));
        let view_sun_align = pow(max(refl_horiz.y, 0.0), 6.0);
        let sun_refl_x = smoothstep_r(7.4, 0.0, abs(road_x * 0.72));
        let sun_refl_z = smoothstep(14.0, 210.0, in.world_pos.z);
        let refl_tint = mix(vec3<f32>(0.82, 0.12, 0.40), vec3<f32>(1.0, 0.45, 0.25), sun_refl_z);
        let sun_refl_c = refl_tint * sun_refl_x * max(sun_refl_z * 0.40, view_sun_align * 0.26) * (0.62 + bass_pulse * 0.32) * wetness;

        let sway_phase = audio.smooth_time * 0.45;
        let car_sway = sin(sway_phase) * 0.35 + sin(sway_phase * 0.5) * 0.15;
        let sway_vel = cos(sway_phase) * 0.35 * 0.45 + cos(sway_phase * 0.5) * 0.15 * 0.225;
        let yaw = clamp(sway_vel * 0.22, -0.055, 0.055);
        let rel_car_x = in.world_pos.x - car_sway;
        let rel_car_z = in.world_pos.z - 5.2;

        // Inverse-yaw transform so chassis shadow & 4 tire contact AO patches stay locked under wheels
        let cy_inv = cos(-yaw);
        let sy_inv = sin(-yaw);
        let car_lx = rel_car_x * cy_inv + rel_car_z * sy_inv;
        let car_lz = -rel_car_x * sy_inv + rel_car_z * cy_inv;

        // Analytical grounded car drop-shadow (shifted subtly toward -Z away from sunset)
        let z_sh = car_lz + 0.26;
        let sx_occ = smoothstep_r(1.22, 0.88, abs(car_lx));
        let sz_occ = smoothstep_r(2.26, 1.72, abs(z_sh));
        let chassis_occ = sx_occ * sz_occ;

        // 4 tight dark tire contact-AO ellipses directly beneath wheel patches (yaw-aligned)
        let tf_l = smoothstep_r(1.0, 0.28, length(vec2<f32>((car_lx + 0.92) / 0.26, (car_lz - 1.15) / 0.40)));
        let tf_r = smoothstep_r(1.0, 0.28, length(vec2<f32>((car_lx - 0.92) / 0.26, (car_lz - 1.15) / 0.40)));
        let tr_l = smoothstep_r(1.0, 0.28, length(vec2<f32>((car_lx + 0.94) / 0.30, (car_lz + 1.05) / 0.44)));
        let tr_r = smoothstep_r(1.0, 0.28, length(vec2<f32>((car_lx - 0.94) / 0.30, (car_lz + 1.05) / 0.44)));
        let tire_ao = max(max(tf_l, tf_r), max(tr_l, tr_r));
        let shadow_mul = (1.0 - chassis_occ * 0.82) * (1.0 - tire_ao * 0.92) * curb_ao_mul;

        // Dynamic Neon Chassis Underglow spilling out around rockers (suppressed directly under tires & belly)
        let underglow_mask = smoothstep_r(2.00, 0.44, length(vec2<f32>(car_lx * 1.12, car_lz * 0.44)));
        let underglow_c = mix(vec3<f32>(0.0, 0.90, 1.0), vec3<f32>(1.0, 0.04, 0.62), clamp(bass_pulse * 0.85, 0.0, 1.0)) * (1.02 + bass_pulse * 0.72);
        let underglow = underglow_c * underglow_mask * (1.0 - chassis_occ * 0.72) * (1.0 - tire_ao * 0.95) * wetness;

        // Smoothly faded nitrous exhaust glow & twin red taillight trails (wet-modulated)
        let rear_dist = max(-rel_car_z - 1.5, 0.0);
        let rear_start_fade = smoothstep(-1.4, -2.5, rel_car_z);
        let nitrous_pool = vec3<f32>(0.0, 0.88, 1.0)
            * exp(-rear_dist * 0.42)
            * smoothstep_r(0.88, 0.0, abs(rel_car_x))
            * rear_start_fade
            * (0.52 + bass_pulse * 0.65)
            * wetness;

        let lamp_twin_x = smoothstep_r(0.56, 0.0, abs(abs(rel_car_x) - 0.56));
        let taillight_streak = vec3<f32>(0.95, 0.03, 0.05)
            * exp(-rear_dist * 0.14)
            * lamp_twin_x
            * rear_start_fade
            * (0.50 + bass_pulse * 0.30)
            * wetness;

        // Curved, softly blended twin headlight beams following the S-curve ahead
        var headlight_cone = vec3<f32>(0.0);
        if (rel_car_z > 1.7 && rel_car_z < 60.0) {
            let fwd_z = rel_car_z - 1.7;
            let beam_x = road_x - car_sway;
            let beam_w = 0.85 + fwd_z * 0.095;
            let twin_hl = max(
                smoothstep_r(beam_w, 0.0, abs(beam_x - 0.58)),
                smoothstep_r(beam_w, 0.0, abs(beam_x + 0.58)),
            );
            let center_fill = smoothstep_r(beam_w * 1.15, 0.0, abs(beam_x)) * 0.45;
            let beam_f = max(twin_hl, center_fill) * smoothstep(0.0, 2.2, fwd_z) * smoothstep_r(60.0, 2.5, fwd_z);
            headlight_cone = vec3<f32>(1.0, 0.93, 0.76) * beam_f * 0.24 * wetness;
        }

        // Dual-side alternating streetlamp pools (52 m period per side, staggered 26 m)
        let lamp_period = 52.0;
        let lamp_rel_z_pos = (fract((in.world_pos.z + travel_z_global + 10.0) / lamp_period) - 0.5) * lamp_period;
        let lamp_rel_z_neg = (fract((in.world_pos.z + travel_z_global + 36.0) / lamp_period) - 0.5) * lamp_period;
        let d_lp = length(vec2<f32>(road_x - 8.3, lamp_rel_z_pos));
        let d_ln = length(vec2<f32>(road_x + 8.3, lamp_rel_z_neg));
        let lamp_spot = (smoothstep_r(7.2, 0.0, d_lp) + smoothstep_r(7.2, 0.0, d_ln))
            * vec3<f32>(1.0, 0.91, 0.74) * (0.42 + bass_pulse * 0.20) * wetness;

        color = (asphalt + yellow_line + white_line + sun_refl_c + headlight_cone + lamp_spot) * shadow_mul
            + underglow + nitrous_pool + taillight_streak;
    } else if (mat_id < 0.8) {
        // =========================================================================
        // 0.5: 360° SYNTHWAVE OCEAN EXPANSE (Symmetric Parallax & Sun Reflections)
        // =========================================================================
        let dist_xz = length(in.world_pos.xz - vec2<f32>(0.0, 5.2));
        let ground_dark = vec3<f32>(0.012, 0.004, 0.024);
        let ground_horizon = vec3<f32>(0.16, 0.025, 0.17);
        let ground_base = mix(ground_dark, ground_horizon, smoothstep(14.0, 340.0, dist_xz));

        let water_z = in.world_pos.z + audio.smooth_time * 15.0;
        let wave1 = sin(in.world_pos.x * 0.08 + audio.smooth_time * 1.0) * cos(water_z * 0.06);
        let wave2 = sin(in.world_pos.x * 0.20 - water_z * 0.12 + audio.smooth_time * 1.6);
        let wave_h = wave1 * 0.6 + wave2 * 0.4;

        let refl_falloff = smoothstep_r(120.0, 9.0, abs(in.world_pos.x));
        let forward_sheen = smoothstep(-40.0, 220.0, in.world_pos.z);
        let sunset_spec = mix(vec3<f32>(0.72, 0.06, 0.42), vec3<f32>(1.0, 0.65, 0.15), forward_sheen);
        let ocean_sheen = sunset_spec * (0.10 + 0.34 * smoothstep(-0.2, 0.8, wave_h)) * refl_falloff * (0.75 + bass_pulse * 0.65);

        let crest_fade = smoothstep_r(250.0, 15.0, dist_xz);
        let crest = smoothstep(0.60, 0.95, wave_h) * vec3<f32>(0.98, 0.02, 0.52) * 0.62 * crest_fade;

        color = ground_base + ocean_sheen + crest;
    } else if (mat_id < 1.35) {
        // 1.0: Elevated Bevel Curbs with directional shading, bevel specular & seam AO
        let road_x = in.world_pos.x - curve_x_global;
        let speed_z = in.world_pos.z + travel_z_global;
        let curb_seg = fract(speed_z * 0.225) < 0.5;
        let c1 = vec3<f32>(0.98, 0.03, 0.52) * (1.25 + bass_pulse * 0.75);
        let c2 = vec3<f32>(0.0, 0.88, 0.98) * (1.15 + treble_pulse * 0.50);
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        let seam_ao = smoothstep_r(9.90, 9.45, abs(road_x));
        let curb_spec = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 18.0) * 0.28;
        color = select(c1, c2, curb_seg) * (0.62 + hemi * 0.35 + key_d * 0.28) * (0.58 + seam_ao * 0.42) + vec3<f32>(1.0, 0.82, 0.92) * curb_spec;
    } else if (mat_id < 1.85) {
        // 1.6: Coastal Highway Causeway Verge / Seawall (grounds poles & palm trees)
        let road_x = in.world_pos.x - curve_x_global;
        let speed_z = in.world_pos.z + travel_z_global;
        let verge_n = value_noise2d(vec2<f32>(road_x * 2.4, speed_z * 0.9));
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        var verge_c = vec3<f32>(0.055, 0.038, 0.075) * (0.68 + verge_n * 0.52) * (0.55 + hemi * 0.50 + key_d * 0.45);
        // Contact AO along outer base of K-rail barrier
        let rail_ao = smoothstep(10.35, 11.20, abs(road_x));
        verge_c *= mix(0.42, 1.0, rail_ao);
        // Soft analytical pole/palm shadows cast backward (-Z) from 26 m stations
        let st_z = (fract((speed_z + 140.0 + 13.0) / 26.0) - 0.5) * 26.0;
        let prop_sh = smoothstep_r(1.15, 0.15, abs(abs(road_x) - 12.1)) * smoothstep(0.4, -0.4, st_z) * smoothstep_r(-5.2, -0.6, st_z);
        verge_c *= (1.0 - prop_sh * 0.55);
        // Warm overhead lamp spill on shoulder
        let lp_z = (fract((speed_z + 10.0) / 52.0) - 0.5) * 52.0;
        let ln_z = (fract((speed_z + 36.0) / 52.0) - 0.5) * 52.0;
        let spill = smoothstep_r(5.8, 0.0, length(vec2<f32>(road_x - 11.2, lp_z)))
            + smoothstep_r(5.8, 0.0, length(vec2<f32>(road_x + 11.2, ln_z)));
        verge_c += vec3<f32>(1.0, 0.88, 0.70) * spill * 0.22;
        // Subtle concrete lip & sunset rim along outer seawall edge
        let seawall_edge = smoothstep_r(0.22, 0.0, abs(abs(road_x) - 14.35)) * vec3<f32>(0.55, 0.20, 0.45) * 0.35;
        let seawall_rim = smoothstep(14.35, 15.2, abs(road_x)) * vec3<f32>(0.42, 0.06, 0.28) * 0.25;
        color = verge_c + seawall_edge + seawall_rim;
    } else if (mat_id < 2.5) {
        // 2.0: Tapered Concrete Jersey K-Rail Barriers with stronger contrast & cyan neon strip
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        let concrete = vec3<f32>(0.052, 0.038, 0.082) * (0.42 + hemi * 0.62 + key_d * 0.52);
        let bevel_rim = vec3<f32>(0.42, 0.08, 0.28) * pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.35;
        let neon_strip = smoothstep_r(0.08, 0.0, abs(in.world_pos.y - 0.71)) * vec3<f32>(0.0, 0.92, 1.0) * (1.45 + mid_pulse * 0.65);
        let base_ao = smoothstep(0.0, 0.22, in.world_pos.y);
        color = (concrete + bevel_rim) * (0.58 + base_ao * 0.42) + neon_strip;
    } else if (mat_id < 3.5) {
        // =========================================================================
        // 3.0: SUPERCAR CORSA RED CLEARCOAT PAINT (Horizon Reflections + Sweeping Lamps + AO)
        // =========================================================================
        let key_diff = max(dot(n, sun_dir), 0.0);
        let sky_fill = max(dot(n, normalize(vec3<f32>(-0.45, 0.72, -0.52))), 0.0);
        let up_hemi = n.y * 0.5 + 0.5;

        let refl_vec = reflect(-v, n);
        let env_refl = synthwave_env_reflect(refl_vec, sun_dir, bass_pulse);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, travel_z_global, 56.0);

        // Analytical rear wing cast shadow + height/rocker AO
        let wing_shadow = select(
            1.0,
            0.52,
            in.local_pos.z < -1.50 && in.local_pos.z > -2.02 && in.local_pos.y < 0.56 && n.y > 0.25,
        );
        let height_ao = mix(0.54, 1.0, smoothstep(0.12, 0.42, in.world_pos.y));

        // Crisp subtle door panel shutlines & F40 side beltline groove on outer flanks
        var panel_ao = 1.0;
        if (abs(in.local_pos.x) > 0.94 && abs(n.x) > 0.5) {
            let shut_f = smoothstep_r(0.018, 0.004, abs(in.local_pos.z - 0.72));
            let shut_r = smoothstep_r(0.018, 0.004, abs(in.local_pos.z + 0.60));
            let belt_g = select(
                0.0,
                smoothstep_r(0.016, 0.004, abs(in.local_pos.y - 0.16)),
                in.local_pos.z > -0.60 && in.local_pos.z < 0.72,
            );
            panel_ao = 1.0 - max(max(shut_f, shut_r) * 0.52, belt_g * 0.42);
        }

        let h_sun = normalize(sun_dir + v);
        let spec_clear = pow(max(dot(n, h_sun), 0.0), 108.0) * 1.15;
        let fresnel = 0.04 + 0.76 * pow(1.0 - max(dot(n, v), 0.0), 4.6);

        let body_base = vec3<f32>(0.84, 0.010, 0.010);
        let diffuse_term = body_base * (0.20 + up_hemi * 0.22 + key_diff * 0.45 + sky_fill * 0.20) * wing_shadow * height_ao * panel_ao;
        let coat_refl = env_refl * mix(vec3<f32>(1.0, 0.35, 0.32), vec3<f32>(1.0), 0.45) * fresnel * 0.30 * height_ao;
        let spec_highlight = vec3<f32>(1.0, 0.90, 0.84) * spec_clear * wing_shadow;
        let under_bounce = smoothstep_r(0.34, 0.10, in.world_pos.y)
            * mix(vec3<f32>(0.0, 0.88, 1.0), vec3<f32>(1.0, 0.08, 0.62), bass_pulse * 0.75) * 0.16;
        color = diffuse_term + coat_refl + spec_highlight + lamp_light * 0.14 * wing_shadow + under_bounce;
    } else if (mat_id < 4.5) {
        // 4.0: Cockpit Canopy Glass with Analytical Horizon Reflection & Sweeping Lamps
        let fresnel = 0.16 + 0.80 * pow(1.0 - max(dot(n, v), 0.0), 3.0);
        let env_refl = synthwave_env_reflect(reflect(-v, n), sun_dir, bass_pulse);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, travel_z_global, 84.0);
        let glass_base = vec3<f32>(0.014, 0.020, 0.040) + env_refl * fresnel * 0.88 + lamp_light * 0.35;
        let hud_lines = smoothstep(0.88, 0.98, sin(in.world_pos.y * 42.0 - audio.smooth_time * 4.0)) * vec3<f32>(0.0, 1.0, 0.50) * (0.95 + treble_pulse * 0.65);
        color = glass_base + hud_lines;
    } else if (mat_id < 5.25) {
        // 5.0: Twin Upper Front Xenon Headlights (warm-white core with soft rim falloff)
        let pulse = 2.2 + bass_pulse * 0.8;
        let core = 0.75 + 0.25 * max(dot(n, v), 0.0);
        color = vec3<f32>(1.0, 0.95, 0.84) * pulse * core;
    } else if (mat_id < 5.8) {
        // 5.5: Lower Classic 80s Amber Fog / Turn Markers
        let pulse = 2.0 + mid_pulse * 0.75;
        color = vec3<f32>(1.0, 0.52, 0.06) * pulse;
    } else if (mat_id < 6.5) {
        // 6.0: Quad Circular Glowing Ferrari Taillights (Dark Bezel + Ruby Ring + Hot Core)
        let ax = abs(in.local_pos.x);
        let cx = select(0.48, 0.74, ax > 0.61);
        let r_tl = length(vec2<f32>(ax - cx, in.local_pos.y - 0.145));
        let pulse = 1.0 + bass_pulse * 0.65;
        let bezel = vec3<f32>(0.06, 0.008, 0.012);
        let ruby_ring = vec3<f32>(1.0, 0.018, 0.018) * (1.85 * pulse);
        let hot_core = vec3<f32>(1.0, 0.26, 0.04) * (2.6 * pulse);
        let is_ring = smoothstep_r(0.076, 0.066, r_tl);
        let is_core = smoothstep_r(0.042, 0.022, r_tl);
        color = mix(bezel, mix(ruby_ring, hot_core, is_core), is_ring);
    } else if (mat_id < 7.2) {
        // 7.0: Dark Rubber Tire Treads & Contoured Sidewalls with Shoulder Specular Sheen
        let tread_sheen = max(dot(n, normalize(vec3<f32>(0.25, 0.75, 0.35))), 0.0) * 0.045;
        let rim_s = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.055;
        let under_bounce = smoothstep_r(0.28, 0.04, in.world_pos.y) * vec3<f32>(0.0, 0.45, 0.58) * 0.14;
        color = vec3<f32>(0.014, 0.014, 0.018) + vec3<f32>(tread_sheen + rim_s) + under_bounce;
    } else if (mat_id < 7.8) {
        // 7.5: Metallic 3D Deep-Dish 5-Spoke Wheel Rim with Crisp Thin Neon Lip Accent
        let r_len = length(in.uv);
        let thin_lip = smoothstep(0.64, 0.675, r_len) * smoothstep_r(0.735, 0.70, r_len);
        let hub_accent = smoothstep_r(0.145, 0.075, r_len);
        let env_refl = synthwave_env_reflect(reflect(-v, n), sun_dir, bass_pulse);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, travel_z_global, 48.0);
        let spoke_chrome = vec3<f32>(0.22, 0.25, 0.30) * (0.45 + max(dot(n, sun_dir), 0.0) * 0.55)
            + env_refl * 0.48 + lamp_light * 0.24;
        let neon_accent = mix(vec3<f32>(0.0, 0.92, 1.0), vec3<f32>(1.0, 0.16, 0.74), clamp(0.25 + bass_pulse * 0.35, 0.0, 1.0));
        let edge_glow = max(thin_lip, hub_accent * 0.80);
        color = spoke_chrome + neon_accent * edge_glow * (1.25 + treble_pulse * 0.75);
    } else if (mat_id < 8.5) {
        // 8.0: Fastback Engine Deck Louvers (with Wing Cast Shadow) + Satin Carbon Aero Trim
        let is_rear_deck = n.y > 0.35 && in.world_pos.z < 5.05 && in.world_pos.y > 0.50;
        let louver = select(0.0, step(0.45, fract(in.world_pos.z * 18.0)), is_rear_deck);
        let wing_shadow = select(
            1.0,
            0.52,
            in.local_pos.z < -1.50 && in.local_pos.z > -2.02 && is_rear_deck,
        );
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, travel_z_global, 36.0);
        let base_c = vec3<f32>(0.028, 0.028, 0.036);
        let slot_c = vec3<f32>(0.008, 0.008, 0.012);
        let spec_c = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 26.0) * 0.18;
        color = (mix(base_c, slot_c, louver) + vec3<f32>(spec_c) + lamp_light * 0.10) * wing_shadow;
    } else if (mat_id < 9.5) {
        // =========================================================================
        // 9.0: DUAL NITROUS EXHAUST TIPS & CYAN PLASMA FLAME BLAST
        // =========================================================================
        let flame = sin(audio.smooth_time * 65.0) * 0.25 + 0.75;
        let crackle = hash1(fract(audio.smooth_time * 120.0) + in.world_pos.y) * 0.3;
        let plasma_col = mix(vec3<f32>(0.0, 0.95, 1.0), vec3<f32>(1.0, 0.25, 0.85), clamp(bass_pulse - 0.5, 0.0, 0.6));
        color = plasma_col * (2.0 + bass_pulse * 3.0 + crackle) * flame;
    } else if (mat_id < 10.8) {
        // 10.0 / 10.5: Roadside Palm Trees (Normal-Shaded Curved Trunk + 3D V-Folded Fronds)
        let is_crown = mat_id > 10.2;
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        if (is_crown) {
            let shade = 0.42 + hemi * 0.48 + key_d * 0.50;
            let base_c = vec3<f32>(0.0, 0.52, 0.36);
            let tip_c = vec3<f32>(0.0, 1.0, 0.62);
            let frond_h = clamp((in.world_pos.y - 5.2) / 2.6, 0.0, 1.0);
            color = mix(base_c, tip_c, frond_h) * shade * (1.05 + bass_pulse * 0.70);
        } else {
            let trunk_shade = 0.55 + key_d * 0.55 + max(dot(n, normalize(vec3<f32>(1.0, 0.2, 0.0))), 0.0) * 0.25;
            let ring_glow = smoothstep(0.84, 0.97, sin(in.world_pos.y * 9.5)) * vec3<f32>(0.95, 0.08, 0.58) * (0.28 + bass_pulse * 0.35);
            color = vec3<f32>(0.14, 0.05, 0.24) * trunk_shade + ring_glow;
        }
    } else if (mat_id < 11.8) {
        // 11.0 / 11.5: Cobra-Head Highway Streetlamps (Dark Metallic Pole/Cowl + Recessed Lens)
        let is_lamp_glow = mat_id > 11.2;
        if (is_lamp_glow) {
            color = vec3<f32>(0.99, 0.95, 0.85) * (3.0 + bass_pulse * 1.5);
        } else {
            let key_d = max(dot(n, sun_dir), 0.0);
            let spec = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 26.0) * 0.35;
            let metal = vec3<f32>(0.12, 0.075, 0.19) * (0.55 + key_d * 0.65) + vec3<f32>(0.75, 0.35, 0.60) * spec;
            let warm_bounce = smoothstep(7.2, 8.2, in.world_pos.y) * max(-n.y, 0.0) * vec3<f32>(0.98, 0.82, 0.58) * 0.32;
            color = metal + warm_bounce;
        }
    } else if (mat_id < 13.0) {
        // 12.0 / 12.5: Distant Horizon Skyscrapers (Façade-Aligned Windows + Roof Masking)
        let is_spire = mat_id > 12.2;
        if (is_spire) {
            let blink = step(0.55, sin(audio.smooth_time * 3.0 + hash1(floor(in.world_pos.x * 0.1)) * 6.0));
            color = vec3<f32>(1.0, 0.15, 0.08) * blink * (1.8 + treble_pulse * 1.2);
        } else {
            let is_wall = step(abs(n.y), 0.5);
            let nh = normalize(vec2<f32>(n.x, n.z) + vec2<f32>(1e-5, 0.0));
            let wall_u = dot(in.world_pos.xz, vec2<f32>(-nh.y, nh.x));
            let win_u = fract(wall_u * 0.22);
            let win_v = fract(in.world_pos.y * 0.14);
            let bldg_cell = vec2<f32>(floor(wall_u * 0.22), floor(in.world_pos.y * 0.14));
            let rnd_win = hash2(bldg_cell);

            let win_shape = smoothstep(0.18, 0.28, win_u) * smoothstep_r(0.82, 0.72, win_u)
                          * smoothstep(0.20, 0.32, win_v) * smoothstep_r(0.82, 0.70, win_v);

            let eq_bin = u32(clamp(abs(bldg_cell.x) * 2.5, 0.0, 95.0));
            let eq_amp = clamp(audio.spectrum[eq_bin / 4u][eq_bin % 4u] / 72.0, 0.0, 1.0);
            let norm_bldg_y = clamp((in.world_pos.y + 2.0) / 76.0, 0.0, 1.0);
            let is_eq_active = step(norm_bldg_y, eq_amp * 0.92);

            let is_lit = max(step(0.46, rnd_win), is_eq_active) * is_wall;

            let col_warm = vec3<f32>(1.00, 0.86, 0.55);
            let col_cyan = vec3<f32>(0.40, 0.88, 0.96);
            let col_rose = vec3<f32>(0.96, 0.50, 0.72);

            var win_col = mix(col_warm, col_cyan, step(0.65, rnd_win));
            win_col = mix(win_col, col_rose, step(0.85, rnd_win));
            let eq_col = mix(vec3<f32>(0.0, 0.92, 1.0), vec3<f32>(1.0, 0.05, 0.62), norm_bldg_y);
            win_col = mix(win_col, eq_col * 1.55, is_eq_active * 0.85);

            let gentle_glow = 0.55 + 0.15 * sin(audio.smooth_time * 1.2 + rnd_win * 10.0) + is_eq_active * 0.65;
            let facade_shade = 0.32 + max(dot(n, sun_dir), 0.0) * 0.92 + max(n.y, 0.0) * 0.38;
            let bldg_base = vec3<f32>(0.022, 0.011, 0.044) * facade_shade;
            let cornice = smoothstep(0.95, 0.99, fract(in.world_pos.y * 0.08)) * smoothstep(28.0, 56.0, in.world_pos.y) * is_wall;
            let cornice_col = mix(vec3<f32>(0.0, 0.90, 1.0), vec3<f32>(1.0, 0.08, 0.62), step(0.5, fract(in.world_pos.x * 0.03))) * cornice * 0.55;
            let rim = vec3<f32>(0.72, 0.14, 0.45) * pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.22;

            color = bldg_base + rim + cornice_col + win_col * win_shape * is_lit * gentle_glow;
        }
    } else {
        color = vec3<f32>(0.1, 0.1, 0.1);
    }

    // 360° Radial Horizon Fog (capped at 0.76 so skyline towers retain crisp 3D depth)
    let radial_dist = length(in.world_pos.xz - vec2<f32>(0.0, 5.2));
    if (radial_dist > 115.0) {
        let fog_f = smoothstep(115.0, 400.0, radial_dist) * 0.76;
        let dir_xz = normalize(in.world_pos.xz - vec2<f32>(0.0, 5.2));
        let sun_align = pow(max(dir_xz.y, 0.0), 3.0);
        let fog_c = mix(vec3<f32>(0.20, 0.025, 0.28), vec3<f32>(0.76, 0.20, 0.30), sun_align * 0.75);
        color = mix(color, fog_c, fog_f);
    }

    let tonemapped = aces_tonemap(color);
    return vec4<f32>(tonemapped, 1.0);
}
