// INCLUDE: common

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
    rivals: array<vec4<f32>, 6>, // [lane_x, rel_z, speed_rel_mps, palette_id]
}

struct FxOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) kind: f32, // 0=headlight, 1=exhaust, 2=lamp_halo, 3=speed_line, 4=spark
}

// Locked Stage 2 spatial constants (matched in meshes.rs, racer.rs & 3d.wgsl)
const LAMP_BULB_X: f32   = 7.0;
const LAMP_BULB_Y: f32   = 8.03;
const PROP_LOOP_LEN: f32 = 520.0; // 20 stations * 26.0m
const CURVE_FREQ_1: f32  = 0.0134256096;
const CURVE_FREQ_2: f32  = 0.0067128048;
const HILL_FREQ_1: f32   = 0.0053702438;
const HILL_FREQ_2: f32   = 0.0093979267;

fn fx_road_curve(z: f32, travel_z: f32) -> f32 {
    let onset = smoothstep(8.0, 110.0, abs(z - 5.2));
    let sz = z + travel_z;
    return onset * (sin(sz * CURVE_FREQ_1) * 9.2 + cos(sz * CURVE_FREQ_2) * 4.1);
}

fn fx_road_height(z: f32, travel_z: f32, hill_amp: f32) -> f32 {
    let onset = smoothstep(12.0, 120.0, abs(z - 5.2));
    let sz = z + travel_z;
    let wave = (sin(sz * HILL_FREQ_1) * 0.5 + 0.5) * 3.0 + (cos(sz * HILL_FREQ_2) * 0.5 + 0.5) * 1.4;
    return onset * hill_amp * wave;
}

fn quad_corner(vid: u32) -> vec2<f32> {
    switch vid {
        case 0u: { return vec2<f32>(-1.0, 0.0); }
        case 1u: { return vec2<f32>( 1.0, 0.0); }
        case 2u: { return vec2<f32>( 1.0, 1.0); }
        case 3u: { return vec2<f32>(-1.0, 0.0); }
        case 4u: { return vec2<f32>( 1.0, 1.0); }
        default: { return vec2<f32>(-1.0, 1.0); }
    }
}

fn rotate_car_offset(local: vec3<f32>, yaw: f32, sway: f32) -> vec3<f32> {
    let cy = cos(yaw);
    let sy = sin(yaw);
    return vec3<f32>(
        sway + local.x * cy + local.z * sy,
        0.375 + local.y,
        5.2 - local.x * sy + local.z * cy,
    );
}

@vertex
fn vs_fx(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> FxOut {
    var out: FxOut;
    let c = quad_corner(vid);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, c.y);

    let sub_bass  = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick      = clamp(racer.audio_bands.y, 0.0, 1.5);
    let treble    = clamp(racer.audio_bands.w, 0.0, 1.5);
    let travel_z  = racer.track_motion.x;
    let speed_mps = racer.track_motion.y;
    let sway      = racer.car_pose.x;
    let yaw       = racer.car_pose.y;
    let roll      = racer.car_pose.z;
    let boost     = clamp(racer.car_wheels.w, 0.0, 1.5);
    let t         = racer.flags.x;
    let cam_mode  = racer.flags.y;
    let hill_amp  = racer.flags.w;
    let cam_pos   = racer.cam_pos.xyz;

    let vm = camera.view_matrix;
    let cam_right = vec3<f32>(vm[0].x, vm[1].x, vm[2].x);
    let cam_up    = vec3<f32>(vm[0].y, vm[1].y, vm[2].y);

    var world_pos = vec3<f32>(0.0, -50.0, 0.0);
    var fx_col = vec3<f32>(0.0);
    var kind = 0.0;

    if (iid < 2u) {
        // 0..2: Subtle twin volumetric headlight beam cones projected ahead along +Z
        kind = 0.0;
        let side = select(-1.0, 1.0, iid == 1u);
        let cone_len = 22.0;
        let z_off = c.y * cone_len;
        let half_w = mix(0.12, 1.45, c.y);
        let local = vec3<f32>(side * 0.62 + c.x * half_w, 0.018 - c.y * 0.24, 2.14 + z_off);
        world_pos = rotate_car_offset(local, yaw, sway);
        world_pos.x += fx_road_curve(world_pos.z, travel_z);
        world_pos.y += fx_road_height(world_pos.z, travel_z, hill_amp);
        fx_col = vec3<f32>(1.0, 0.92, 0.74) * (0.12 + kick * 0.05);
    } else if (iid < 4u) {
        // 2..4: Sleek tapered electric-cyan → hot-violet nitrous afterburner plumes
        kind = 1.0;
        let side = select(-1.0, 1.0, iid == 3u);
        let flicker = 0.88 + 0.12 * sin(t * 72.0 + side * 2.1);
        let plume_len = (0.72 + boost * 1.15 + kick * 0.55) * flicker;
        let half_w = mix(0.058, 0.012, c.y) * (1.0 + boost * 0.30);
        let local = vec3<f32>(side * 0.19 + c.x * half_w, -0.085, -1.965 - c.y * plume_len);
        world_pos = rotate_car_offset(local, yaw, sway);
        let plasma = mix(vec3<f32>(0.0, 0.86, 1.0), vec3<f32>(0.68, 0.12, 1.0), clamp(c.y * 0.85 + boost * 0.22, 0.0, 1.0));
        fx_col = plasma * (1.15 + boost * 0.85 + kick * 0.65);
    } else if (iid < 24u) {
        // 4..24: All 20 billboarded cobra streetlamp volumetric glow halos synced to 520m loop
        kind = 2.0;
        let lamp_idx = iid - 4u;
        let anchor_z = -140.0 + f32(lamp_idx) * 26.0;
        let phase = fract((anchor_z + 140.0 - travel_z) / PROP_LOOP_LEN);
        let looped_z = -140.0 + phase * PROP_LOOP_LEN;
        let side = select(-1.0, 1.0, (lamp_idx & 1u) == 0u);
        let center = vec3<f32>(
            side * LAMP_BULB_X + fx_road_curve(looped_z, travel_z),
            LAMP_BULB_Y + fx_road_height(looped_z, travel_z, hill_amp),
            looped_z,
        );
        let radius = 2.15 + sub_bass * 0.35;
        world_pos = center + cam_right * (c.x * radius) + cam_up * ((c.y - 0.5) * 2.0 * radius);
        fx_col = vec3<f32>(1.0, 0.86, 0.58) * (0.30 + sub_bass * 0.10);
    } else if (iid < 54u) {
        // 24..54: 30 wide soft peripheral wind-streak ribbons (Chase & Hood cameras ONLY)
        kind = 3.0;
        let show_speed_lines = (cam_mode < 0.5) || (abs(cam_mode - 3.0) < 0.5);
        if (!show_speed_lines) {
            world_pos = vec3<f32>(0.0, -50.0, 0.0);
            fx_col = vec3<f32>(0.0);
        } else {
            let s_idx = iid - 24u;
            let seed = f32(s_idx);
            let side = select(-1.0, 1.0, (s_idx & 1u) == 0u);
            let r1 = hash11_common(seed * 13.7 + 1.1);
            let r2 = hash11_common(seed * 29.3 + 4.7);
            let r3 = hash11_common(seed * 41.9 + 8.3);

            // Pushed outward to peripheral tunnel edges (|x| > 5.0m)
            let lane_x = side * (5.2 + r1 * 5.8);
            let y_pos = 0.85 + r2 * 3.6;
            let z_loop = 88.0;
            let z_speed = speed_mps * (1.30 + r3 * 0.45);
            let z_head = -6.0 + fract(r3 - (t * z_speed) / z_loop) * z_loop;
            let streak_len = 5.5 + (speed_mps * 0.065) + treble * 2.6;
            let world_z = z_head + c.y * streak_len;

            // Wider soft tapered ribbon so streaks never alias into 1px white scratches
            let half_w = 0.095 + treble * 0.035;
            world_pos = vec3<f32>(
                lane_x + fx_road_curve(world_z, travel_z),
                y_pos + fx_road_height(world_z, travel_z, hill_amp),
                world_z,
            ) + cam_right * (c.x * half_w);

            let speed_vis = clamp((speed_mps - 45.0) / 55.0, 0.30, 1.0);
            let streak_col = mix(vec3<f32>(0.04, 0.82, 1.0), vec3<f32>(0.92, 0.12, 0.68), r2);
            fx_col = streak_col * (0.14 + treble * 0.22) * speed_vis;
        }
    } else {
        // 54..64: 10 Rear-Tire Drift / Nitrous Spark Streaks (gated by roll & kick)
        kind = 4.0;
        let k_idx = iid - 54u;
        let seed = f32(k_idx);
        let side = select(-1.0, 1.0, (k_idx & 1u) == 0u);
        let r1 = hash11_common(seed * 19.3 + 2.7);
        let r2 = hash11_common(seed * 31.1 + 5.3);

        let spark_energy = clamp(abs(roll) * 16.0 + kick * 0.85 + boost * 0.45, 0.0, 1.4);
        let life = fract(t * (2.8 + r1 * 1.8) + r2);
        let trail_z = -1.05 - life * (1.6 + spark_energy * 2.0);
        let spread_x = side * (0.94 + life * (0.20 + r1 * 0.24) * side);
        let arc_y = -0.34 + life * (0.12 + r2 * 0.22) - life * life * 0.26;
        let spark_len = 0.22 + spark_energy * 0.26;
        let local = vec3<f32>(spread_x + c.x * 0.018, max(arc_y, -0.35), trail_z - c.y * spark_len);
        world_pos = rotate_car_offset(local, yaw, sway);
        let fade = (1.0 - life) * clamp(spark_energy - 0.22, 0.0, 1.0);
        fx_col = mix(vec3<f32>(1.0, 0.62, 0.12), vec3<f32>(1.0, 0.20, 0.06), life) * fade * 2.2;
    }

    if (length(world_pos - cam_pos) < 0.35) {
        fx_col = vec3<f32>(0.0);
    }

    out.clip_pos = camera.proj_matrix * camera.view_matrix * vec4<f32>(world_pos, 1.0);
    out.uv = uv;
    out.color = fx_col;
    out.kind = kind;
    return out;
}

@fragment
fn fs_fx(in: FxOut) -> @location(0) vec4<f32> {
    let x = abs(in.uv.x * 2.0 - 1.0);
    let y = in.uv.y;
    var alpha = 0.0;
    var col = in.color;

    if (in.kind < 0.5) {
        let radial = smoothstep_r(1.0, 0.14, x);
        let fwd = smoothstep(0.0, 0.10, y) * smoothstep_r(1.0, 0.22, y);
        alpha = radial * fwd;
    } else if (in.kind < 1.5) {
        // Translucent electric-cyan → hot-violet shock-diamond exhaust jet (no white blowout)
        let core = smoothstep_r(1.0, 0.05, x);
        let taper = smoothstep(0.0, 0.08, y) * smoothstep_r(1.0, 0.18, y);
        let diamond = 0.55 + 0.50 * pow(max(sin(y * 16.0 - racer.flags.x * 46.0), 0.0), 4.0);
        let inner = smoothstep_r(0.42, 0.0, x) * smoothstep_r(0.50, 0.05, y);
        col = mix(col, vec3<f32>(0.35, 0.96, 1.0) * 1.9, inner * 0.45) * diamond;
        alpha = core * core * taper;
    } else if (in.kind < 2.5) {
        let d = length(vec2<f32>(x, (y - 0.5) * 2.0));
        alpha = exp(-d * d * 5.8) * smoothstep_r(1.0, 0.55, d);
    } else if (in.kind < 3.5) {
        // Soft Gaussian-like wind ribbon (smooth radial + axial fade)
        let w = smoothstep_r(1.0, 0.0, x);
        let tip = smoothstep(0.0, 0.28, y) * smoothstep_r(1.0, 0.30, y);
        alpha = w * w * tip;
    } else {
        let w = smoothstep_r(1.0, 0.0, x);
        let tip = smoothstep(0.0, 0.14, y) * smoothstep_r(1.0, 0.08, y);
        alpha = w * tip;
    }

    return vec4<f32>(col * alpha, 1.0);
}
