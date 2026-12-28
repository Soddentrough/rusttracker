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
    track_motion: vec4<f32>,  // [travel_z (mod 4680.0), speed_mps, curve_at_car, hill_slope_at_car]
    car_pose: vec4<f32>,      // [sway_x, yaw_rad, roll_rad, pitch_rad]
    car_wheels: vec4<f32>,    // [front_spin_rad, rear_spin_rad, front_steer_rad, boost_energy]
    cam_pos: vec4<f32>,       // [eye.x, eye.y, eye.z, fov_deg]
    flags: vec4<f32>,         // [wrapped_time, camera_mode_f32, bloom_intensity, hill_amp]
    rivals: array<vec4<f32>, 6>, // [lane_x, rel_z, speed_rel_mps, palette_id] (rel_z <= -900.0 = inactive)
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
    @location(6) rival_tint: f32,
}

// Locked Stage 2 spatial constants (matched in meshes.rs, racer.rs & fx.wgsl)
const ROAD_HALF_W: f32   = 7.4;
const LAMP_BULB_X: f32   = 7.0;
const LAMP_BULB_Y: f32   = 8.03;
const PROP_LOOP_LEN: f32 = 520.0; // 20 stations * 26.0m (4680.0 / 520.0 = 9.0 exact)

// Wrap-exact frequencies over travel_z mod 4680.0 so curves, hills & lane dashes loop seamlessly
const TAU: f32          = 6.28318530718;
const CURVE_FREQ_1: f32 = 0.0134256096;  // TAU * 10 / 4680.0
const CURVE_FREQ_2: f32 = 0.0067128048;  // TAU * 5  / 4680.0
const HILL_FREQ_1: f32  = 0.0053702438;  // TAU * 4  / 4680.0
const HILL_FREQ_2: f32  = 0.0093979267;  // TAU * 7  / 4680.0
const DASH_FREQ: f32    = 0.6497926;     // TAU * 484 / 4680.0

// Symmetric OutRun highway S-curve scrolling toward -Z in exact lockstep with travel_z
fn road_curve_offset(z: f32, travel_z: f32) -> f32 {
    let onset = smoothstep(8.0, 110.0, abs(z - 5.2));
    let sz = z + travel_z;
    return onset * (sin(sz * CURVE_FREQ_1) * 9.2 + cos(sz * CURVE_FREQ_2) * 4.1);
}

fn road_curve_slope(z: f32, travel_z: f32) -> f32 {
    let dz = 0.5;
    return (road_curve_offset(z + dz, travel_z) - road_curve_offset(z - dz, travel_z)) / (2.0 * dz);
}

// Rolling OutRun elevation crests (strictly flat near z = 5.2 and non-negative so road never dips underwater)
fn road_height_offset(z: f32, travel_z: f32, hill_amp: f32) -> f32 {
    let onset = smoothstep(12.0, 120.0, abs(z - 5.2));
    let sz = z + travel_z;
    let wave = (sin(sz * HILL_FREQ_1) * 0.5 + 0.5) * 3.0 + (cos(sz * HILL_FREQ_2) * 0.5 + 0.5) * 1.4;
    return onset * hill_amp * wave;
}

fn road_height_slope(z: f32, travel_z: f32, hill_amp: f32) -> f32 {
    let dz = 0.5;
    return (road_height_offset(z + dz, travel_z, hill_amp) - road_height_offset(z - dz, travel_z, hill_amp)) / (2.0 * dz);
}

fn aa_step(edge: f32, x: f32, fw: f32) -> f32 {
    let w = max(fw, 1e-4);
    return smoothstep(edge - w, edge + w, x);
}

fn aa_pulse_band(phase01: f32, width: f32, fw: f32) -> f32 {
    let w = max(fw, 1e-4);
    let d = abs(phase01 - 0.5);
    let lo = max(width - w, 0.0);
    return 1.0 - smoothstep(lo, width + w, d);
}

// GGX normal distribution for sharp automotive clearcoat highlights
fn ggx_d(ndh: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let denom = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(3.14159265 * denom * denom, 1e-5);
}

fn rival_palette_color(palette_id: f32) -> vec3<f32> {
    let idx = i32(clamp(floor(palette_id + 0.5), 0.0, 5.0));
    switch idx {
        case 0: { return vec3<f32>(0.02, 0.54, 0.80); }  // Electric cyan
        case 1: { return vec3<f32>(0.68, 0.03, 0.46); }  // Hot magenta
        case 2: { return vec3<f32>(0.84, 0.40, 0.02); }  // Solar amber
        case 3: { return vec3<f32>(0.32, 0.06, 0.78); }  // Ultraviolet
        case 4: { return vec3<f32>(0.02, 0.64, 0.42); }  // Synth teal
        default: { return vec3<f32>(0.56, 0.62, 0.76); } // Chrome ice-silver
    }
}

// Moody twilight synthwave environment reflection for clearcoat paint, glass & chrome rims
fn synthwave_env_reflect(r: vec3<f32>, sun_dir: vec3<f32>, sub_bass: f32, travel_z: f32) -> vec3<f32> {
    let dir = normalize(r);
    let dh = normalize(vec2<f32>(dir.x, dir.z) + vec2<f32>(0.0, 1e-4));
    let sh = normalize(vec2<f32>(sun_dir.x, sun_dir.z));
    let sun_align = pow(max(dot(dh, sh), 0.0), 4.0);
    let horizon_band = exp(-abs(dir.y) * 11.0);
    let sky_t = clamp(dir.y * 2.4, 0.0, 1.0);
    let sky_c = mix(vec3<f32>(0.18, 0.028, 0.22), vec3<f32>(0.012, 0.005, 0.055), sky_t);
    let ground_c = mix(vec3<f32>(0.045, 0.010, 0.075), vec3<f32>(0.008, 0.007, 0.018), clamp(-dir.y * 3.0, 0.0, 1.0));
    var env = select(ground_c, sky_c, dir.y >= 0.0);

    let horizon_col = mix(vec3<f32>(0.52, 0.06, 0.30), vec3<f32>(0.96, 0.42, 0.16), sun_align);
    env += horizon_col * horizon_band * (0.48 + sun_align * 0.55 + sub_bass * 0.14);

    // Subtle reflected neon curb strips & overhead streetlamps passing across lacquer
    let side_strip = exp(-abs(abs(dir.x) - 0.58) * 16.0) * smoothstep_r(0.05, -0.18, dir.y);
    let strip_col = select(vec3<f32>(0.0, 0.80, 0.96), vec3<f32>(0.92, 0.06, 0.52), dir.x < 0.0);
    env += strip_col * side_strip * 0.22;

    let lamp_pass = smoothstep(0.90, 0.995, sin(dir.z * 9.0 + travel_z * 0.14))
        * smoothstep(0.10, 0.34, dir.y) * smoothstep_r(0.82, 0.38, dir.y);
    env += vec3<f32>(1.0, 0.86, 0.66) * lamp_pass * 0.34;

    // Sharp solar disc reflection streak
    env += vec3<f32>(1.0, 0.78, 0.45) * pow(max(dot(dir, sun_dir), 0.0), 72.0) * 1.35;
    return env;
}

// Alternating dual-side cobra-head streetlamps aligned to bulb_x = ±7.0m (zero wrap pop)
fn eval_streetlamp_lights(
    world_pos: vec3<f32>,
    n: vec3<f32>,
    v: vec3<f32>,
    road_curve_x: f32,
    road_height_y: f32,
    travel_z: f32,
    spec_pow: f32,
) -> vec3<f32> {
    let period = 52.0;
    let rel_z_pos = (fract((world_pos.z + travel_z + 10.0) / period) - 0.5) * period;
    let rel_z_neg = (fract((world_pos.z + travel_z + 36.0) / period) - 0.5) * period;

    var acc = vec3<f32>(0.0);
    let lamp_col = vec3<f32>(1.0, 0.88, 0.68);

    for (var side = 0; side < 2; side++) {
        let rz = select(rel_z_pos, rel_z_neg, side == 1);
        let lp = select(
            vec3<f32>(road_curve_x + LAMP_BULB_X, road_height_y + LAMP_BULB_Y, world_pos.z - rz),
            vec3<f32>(road_curve_x - LAMP_BULB_X, road_height_y + LAMP_BULB_Y, world_pos.z - rz),
            side == 1,
        );
        let to_l = lp - world_pos;
        let d2 = dot(to_l, to_l);
        let atten = 1.0 / (1.0 + d2 * 0.015);
        let l_dir = to_l * inverseSqrt(max(d2, 1e-4));
        let cone = smoothstep(0.22, 0.72, l_dir.y);
        let wrap_fade = smoothstep_r(25.5, 16.0, abs(rz));
        let ndl = max(dot(n, l_dir), 0.0);
        let h = normalize(l_dir + v);
        let spec = pow(max(dot(n, h), 0.0), spec_pow) * 0.95;
        acc += lamp_col * (ndl * 0.42 + spec) * atten * cone * wrap_fade * 2.2;
    }
    return acc;
}

// Shared yaw-aware headlight cone illuminating road, curbs, K-rails & roadside props
fn eval_headlight_illumination(
    world_pos: vec3<f32>,
    road_x: f32,
    travel_z: f32,
    car_sway: f32,
    car_yaw: f32,
) -> f32 {
    let rel_z = world_pos.z - 5.2;
    if (rel_z <= 1.7 || rel_z >= 68.0) {
        return 0.0;
    }
    let fwd_z = rel_z - 1.7;
    let yaw_shift = sin(car_yaw) * min(fwd_z, 32.0);
    let curve_car = road_curve_offset(5.2, travel_z);
    let beam_x = (road_x - curve_car) - (car_sway + yaw_shift);
    let beam_w = 0.78 + fwd_z * 0.10;
    let twin_hl = max(
        smoothstep_r(beam_w, 0.0, abs(beam_x - 0.62)),
        smoothstep_r(beam_w, 0.0, abs(beam_x + 0.62)),
    );
    let center_fill = smoothstep_r(beam_w * 1.2, 0.0, abs(beam_x)) * 0.42;
    return max(twin_hl, center_fill) * smoothstep(0.0, 2.0, fwd_z) * smoothstep_r(68.0, 3.0, fwd_z);
}

@vertex
fn vs_main_3d(in: VertexInput) -> VertexOutput3D {
    var out: VertexOutput3D;

    let travel_z = racer.track_motion.x;
    let hill_amp = racer.flags.w;
    let mat_id = in.tex_coords.x;

    var pos = in.position;
    var norm = in.normal;
    var uv_out = in.tex_coords;
    var car_local_pos = vec3<f32>(0.0);

    // Player supercar: driven by RacerSimState car_pose & car_wheels
    if (mat_id >= 2.5 && mat_id <= 9.5) {
        car_local_pos = in.position - vec3<f32>(0.0, 0.375, 5.2);
        let is_wheel = mat_id >= 6.8 && mat_id <= 7.8;

        // Lock wheel-well carbon brake rotors (mat_id == 8.0) to wheel hubs so they never detach on roll/pitch
        let d_f = length(vec2<f32>(car_local_pos.y + 0.06, car_local_pos.z - 1.15));
        let d_r = length(vec2<f32>(car_local_pos.y + 0.04, car_local_pos.z + 1.05));
        let is_rotor = mat_id >= 7.85 && mat_id <= 8.5
            && abs(car_local_pos.x) > 0.76
            && ((car_local_pos.y < 0.25 && d_f < 0.28) || (car_local_pos.y < 0.28 && d_r < 0.30));
        let is_unsprung = is_wheel || is_rotor;

        // Spin & steer front/rear wheels (and steer front rotors) around grounded hub axles
        if (is_unsprung) {
            let is_front = pos.z > 5.2;
            let y_axle = select(0.335, 0.315, is_front);
            let z_axle = select(4.15, 6.35, is_front);
            let x_axle = select(select(-0.94, 0.94, pos.x >= 0.0), select(-0.92, 0.92, pos.x >= 0.0), is_front);

            var wx = pos.x - x_axle;
            var wy = pos.y - y_axle;
            var wz = pos.z - z_axle;
            var rot_nx = norm.x;
            var rot_ny = norm.y;
            var rot_nz = norm.z;

            if (is_wheel) {
                let wheel_angle = select(racer.car_wheels.y, racer.car_wheels.x, is_front);
                let cw = cos(wheel_angle);
                let sw = sin(wheel_angle);
                let r_wy = wy * cw - wz * sw;
                let r_wz = wy * sw + wz * cw;
                wy = r_wy;
                wz = r_wz;
                let wheel_r = select(0.335, 0.315, is_front);
                uv_out = vec2<f32>(wy, wz) / wheel_r;

                let r_ny = rot_ny * cw - rot_nz * sw;
                let r_nz = rot_ny * sw + rot_nz * cw;
                rot_ny = r_ny;
                rot_nz = r_nz;
            }

            if (is_front) {
                let st = racer.car_wheels.z;
                let cs = cos(st);
                let ss = sin(st);
                let sx = wx * cs + wz * ss;
                wz = -wx * ss + wz * cs;
                wx = sx;

                let snx = rot_nx * cs + rot_nz * ss;
                rot_nz = -rot_nx * ss + rot_nz * cs;
                rot_nx = snx;
            }

            pos.x = x_axle + wx;
            pos.y = y_axle + wy;
            pos.z = z_axle + wz;
            norm = vec3<f32>(rot_nx, rot_ny, rot_nz);
        }

        let sway = racer.car_pose.x;
        let yaw  = racer.car_pose.y;
        // Outward roll & bass-squat pitch apply to sprung body only — tires & rotors stay grounded!
        let roll  = select(racer.car_pose.z, 0.0, is_unsprung);
        let pitch = select(racer.car_pose.w, 0.0, is_unsprung);

        let cos_r = cos(roll);
        let sin_r = sin(roll);
        let rel_xy = vec2<f32>(pos.x, pos.y - 0.375);
        let rot_x = rel_xy.x * cos_r - rel_xy.y * sin_r;
        var rot_y = rel_xy.x * sin_r + rel_xy.y * cos_r;

        let n_rx = norm.x * cos_r - norm.y * sin_r;
        var n_ry = norm.x * sin_r + norm.y * cos_r;

        let cos_p = cos(pitch);
        let sin_p = sin(pitch);
        let rel_yz = vec2<f32>(rot_y, pos.z - 5.2);
        rot_y = rel_yz.x * cos_p - rel_yz.y * sin_p;
        var rot_z = rel_yz.x * sin_p + rel_yz.y * cos_p;

        var n_rz = n_ry * sin_p + norm.z * cos_p;
        n_ry = n_ry * cos_p - norm.z * sin_p;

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

    // Streaming Roadside Palms, Streetlamps (9.8..11.8) + Overhead Neon Gantries & Bollards (12.8..13.8)
    // Skyscrapers (12.0..12.6) remain fixed on the distant horizon!
    let is_streaming_prop = (mat_id >= 9.8 && mat_id <= 11.8) || (mat_id >= 12.8 && mat_id <= 13.8);
    if (is_streaming_prop) {
        let anchor_z = in.tex_coords.y;
        let offset_z = pos.z - anchor_z;

        let phase = fract((anchor_z + 140.0 - travel_z) / PROP_LOOP_LEN);
        let looped_anchor_z = -140.0 + phase * PROP_LOOP_LEN;

        let cx = road_curve_offset(looped_anchor_z, travel_z);
        let cy = road_height_offset(looped_anchor_z, travel_z, hill_amp);
        let slope_x = road_curve_slope(looped_anchor_z, travel_z);
        let pyaw = atan2(slope_x, 1.0);
        let cp = cos(pyaw);
        let sp = sin(pyaw);

        // Rotate prop & normal around Y by local curve tangent so gantries stay square to highway
        let rx = pos.x * cp + offset_z * sp;
        let rz = -pos.x * sp + offset_z * cp;
        pos.x = cx + rx;
        pos.y += cy;
        pos.z = looped_anchor_z + rz;

        let nx = norm.x * cp + norm.z * sp;
        let nz = -norm.x * sp + norm.z * cp;
        norm = normalize(vec3<f32>(nx, norm.y, nz));
    }

    // Apply OutRun highway S-curve + rolling hills to roadbed, curbs, verge & K-rails
    if (mat_id < 2.2 && abs(mat_id - 0.5) > 0.2) {
        let cz = pos.z;
        let cx = road_curve_offset(cz, travel_z);
        let cy = road_height_offset(cz, travel_z, hill_amp);
        let slope_x = road_curve_slope(cz, travel_z);
        let slope_y = road_height_slope(cz, travel_z, hill_amp);

        pos.x += cx;
        pos.y += cy;

        // Rotate surface normal by local curve yaw and hill slope pitch
        let pyaw = atan2(slope_x, 1.0);
        let cp = cos(pyaw);
        let sp = sin(pyaw);
        let nx = norm.x * cp + norm.z * sp;
        let nz = -norm.x * sp + norm.z * cp;

        let ppitch = atan2(slope_y, 1.0);
        let cpi = cos(ppitch);
        let spi = sin(ppitch);
        let ny2 = norm.y * cpi - nz * spi;
        let nz2 = norm.y * spi + nz * cpi;
        norm = normalize(vec3<f32>(nx, ny2, nz2));
    }

    out.world_pos = pos;
    out.normal = norm;
    out.uv = uv_out;
    out.mat = mat_id;
    out.local_z = pos.z;
    out.local_pos = car_local_pos;
    out.rival_tint = -1.0;

    out.clip_position = camera.proj_matrix * camera.view_matrix * vec4<f32>(pos, 1.0);
    return out;
}

// Instanced rival supercars (mesh centered at (0.0, 0.375, 0.0), matching mat IDs 3.0..9.0)
@vertex
fn vs_main_rival(in: VertexInput, @builtin(instance_index) inst_idx: u32) -> VertexOutput3D {
    var out: VertexOutput3D;
    let rv = racer.rivals[inst_idx];
    if (rv.y <= -900.0) {
        out.clip_position = vec4<f32>(0.0, 0.0, -2.0, 1.0);
        out.uv = vec2<f32>(0.0);
        out.world_pos = vec3<f32>(0.0, -100.0, 0.0);
        out.normal = vec3<f32>(0.0, 1.0, 0.0);
        out.mat = 3.0;
        out.local_z = 0.0;
        out.local_pos = vec3<f32>(0.0);
        out.rival_tint = rv.w;
        return out;
    }

    let travel_z = racer.track_motion.x;
    let hill_amp = racer.flags.w;
    let mat_id = in.tex_coords.x;

    var pos = in.position;
    var norm = in.normal;
    var uv_out = in.tex_coords;
    let car_local_pos = in.position - vec3<f32>(0.0, 0.375, 0.0);

    // Spin rival wheels around grounded hub axles relative to (0.0, 0.375, 0.0)
    if (mat_id >= 6.8 && mat_id <= 7.8) {
        let is_front = pos.z > 0.0;
        let y_axle = select(0.335, 0.315, is_front);
        let z_axle = select(-1.05, 1.15, is_front);
        let wheel_r = select(0.335, 0.315, is_front);
        let spin = select(racer.car_wheels.y, racer.car_wheels.x, is_front) * 0.88 + f32(inst_idx) * 1.1;
        let cw = cos(spin);
        let sw = sin(spin);

        let wy = pos.y - y_axle;
        let wz = pos.z - z_axle;
        let rot_wy = wy * cw - wz * sw;
        let rot_wz = wy * sw + wz * cw;
        pos.y = y_axle + rot_wy;
        pos.z = z_axle + rot_wz;
        uv_out = vec2<f32>(rot_wy, rot_wz) / wheel_r;

        let ny = norm.y;
        let nz = norm.z;
        norm.y = ny * cw - nz * sw;
        norm.z = ny * sw + nz * cw;
    }

    let rz = 5.2 + rv.y;
    let rx = rv.x + road_curve_offset(rz, travel_z);
    let ry = road_height_offset(rz, travel_z, hill_amp);
    let slope_x = road_curve_slope(rz, travel_z);
    let slope_y = road_height_slope(rz, travel_z, hill_amp);

    // Align rival car yaw to curve tangent & pitch gently to hill slope
    let yaw = atan2(slope_x, 1.0);
    let cy = cos(yaw);
    let sy = sin(yaw);
    let pit = -atan2(slope_y, 1.0);
    let cp = cos(pit);
    let sp = sin(pit);

    let p_y = (pos.y - 0.375) * cp - pos.z * sp + 0.375;
    let p_z = (pos.y - 0.375) * sp + pos.z * cp;
    let rot_x = pos.x * cy + p_z * sy;
    let rot_z = -pos.x * sy + p_z * cy;

    let pn_y = norm.y * cp - norm.z * sp;
    let pn_z = norm.y * sp + norm.z * cp;
    let n_x = norm.x * cy + pn_z * sy;
    let n_z = -norm.x * sy + pn_z * cy;

    let world_pos = vec3<f32>(rx + rot_x, ry + p_y, rz + rot_z);
    out.world_pos = world_pos;
    out.normal = normalize(vec3<f32>(n_x, pn_y, n_z));
    out.uv = uv_out;
    out.mat = mat_id;
    out.local_z = world_pos.z;
    out.local_pos = car_local_pos;
    out.rival_tint = rv.w;

    out.clip_position = camera.proj_matrix * camera.view_matrix * vec4<f32>(world_pos, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput3D) -> @location(0) vec4<f32> {
    let sub_bass = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick     = clamp(racer.audio_bands.y, 0.0, 1.5);
    let mid_env  = clamp(racer.audio_bands.z, 0.0, 1.5);
    let treble   = clamp(racer.audio_bands.w, 0.0, 1.5);
    let stereo_l = clamp(racer.stereo_bpm.x, 0.0, 1.5);
    let stereo_r = clamp(racer.stereo_bpm.y, 0.0, 1.5);
    let boost    = clamp(racer.car_wheels.w, 0.0, 1.5);
    let t        = racer.flags.x;
    let travel_z_global = racer.track_motion.x;
    let hill_amp = racer.flags.w;
    let car_sway = racer.car_pose.x;
    let car_yaw  = racer.car_pose.y;
    let mat_id   = in.mat;

    let cam_pos = racer.cam_pos.xyz;
    let view_vec = cam_pos - in.world_pos;
    let cam_dist = length(view_vec);
    let v = view_vec / max(cam_dist, 1e-4);
    let n_raw = normalize(in.normal);
    let n = select(-n_raw, n_raw, dot(n_raw, v) >= 0.0);
    // Shared sun_dir matched identically in vis_synthwave_racer_sky.wgsl
    let sun_dir = normalize(vec3<f32>(0.0, 0.145, 1.0));

    let curve_x_global = road_curve_offset(in.world_pos.z, travel_z_global);
    let height_y_global = road_height_offset(in.world_pos.z, travel_z_global, hill_amp);
    let road_x_global = in.world_pos.x - curve_x_global;

    var color = vec3<f32>(0.0);

    if (mat_id < 0.2) {
        // =========================================================================
        // 0.0: DARK GLOSSY OBSIDIAN WET ASPHALT (Stretched Reflections + Deep AO)
        // =========================================================================
        let road_x = road_x_global;
        let dx = abs(road_x);
        let speed_z = in.world_pos.z + travel_z_global;

        // Fine Z-stretched asphalt grain (no blotchy low-frequency camo patches)
        let n_grain = value_noise2d(vec2<f32>(road_x * 18.0, speed_z * 2.2));
        let n_streak = value_noise2d(vec2<f32>(road_x * 5.0, speed_z * 0.28));
        let sheen = mix(0.86, 1.14, n_streak);
        let curb_edge_ao = smoothstep_r(ROAD_HALF_W, ROAD_HALF_W - 0.75, dx);
        let curb_ao_mul = 1.0 - (1.0 - curb_edge_ao) * 0.52;
        var asphalt = vec3<f32>(0.010, 0.008, 0.018) + vec3<f32>(n_grain * 0.006 + n_streak * 0.004);

        // Perspective-safe AA lane markings for narrowed 7.4m half-width road
        let dash_phase = sin(speed_z * DASH_FREQ);
        let dash_aa = clamp(cam_dist * 0.0045, 0.04, 0.35);
        let is_dash = smoothstep(0.55 - dash_aa, 0.55 + dash_aa, dash_phase);

        let fw_dx = clamp(cam_dist * 0.0025, 0.015, 0.16);
        let is_center = smoothstep_r(0.19 + fw_dx, 0.11, dx);
        let yellow_line = vec3<f32>(0.98, 0.70, 0.05) * is_center * is_dash * (1.15 + treble * 0.55);

        let is_lane = smoothstep_r(0.11 + fw_dx, 0.045, abs(dx - 3.65));
        let white_line = vec3<f32>(0.82, 0.86, 0.96) * is_lane * is_dash * 0.78;

        let is_edge = smoothstep_r(0.10 + fw_dx, 0.035, abs(dx - 6.90));
        let side_stereo = select(stereo_l, stereo_r, road_x > 0.0);
        let edge_col = select(vec3<f32>(0.88, 0.08, 0.52), vec3<f32>(0.03, 0.82, 0.98), road_x > 0.0);
        let shoulder_line = edge_col * is_edge * (0.72 + side_stereo * 0.48);

        // Clean anisotropically stretched vertical sun reflection ribbon with subtle slit shimmer
        let n_road = normalize(vec3<f32>((n_grain - 0.5) * 0.022, 1.0, (n_streak - 0.5) * 0.014));
        let r_road = reflect(-v, n_road);
        let slit_shimmer = 0.78 + 0.22 * sin(in.world_pos.z * 0.18 + t * 1.2);
        let sun_aniso = pow(max(dot(normalize(vec3<f32>(r_road.x * 2.8, r_road.y, r_road.z)), sun_dir), 0.0), 26.0);
        let sun_dist_x = smoothstep_r(5.8, 0.0, dx);
        let sun_refl_z = smoothstep(18.0, 220.0, in.world_pos.z);
        let refl_tint = mix(vec3<f32>(0.55, 0.06, 0.28), vec3<f32>(0.92, 0.34, 0.14), sun_refl_z);
        let sun_refl_c = refl_tint * sun_dist_x * (sun_aniso * 0.58 + sun_refl_z * 0.14) * slit_shimmer * (0.75 + sub_bass * 0.18) * sheen;

        // Flanking neon curb bounce across damp outer asphalt edges
        let curb_bounce_m = smoothstep(ROAD_HALF_W - 2.2, ROAD_HALF_W, dx);
        let curb_bounce = edge_col * curb_bounce_m * (0.09 + side_stereo * 0.05) * sheen;

        // 1. Deep pitch-black contact AO under PLAYER car (car feels heavy & planted!)
        let rel_car_x = in.world_pos.x - car_sway;
        let rel_car_z = in.world_pos.z - 5.2;
        let cy_inv = cos(-car_yaw);
        let sy_inv = sin(-car_yaw);
        let car_lx = rel_car_x * cy_inv + rel_car_z * sy_inv;
        let car_lz = -rel_car_x * sy_inv + rel_car_z * cy_inv;

        let z_sh = car_lz + 0.22;
        let chassis_occ = smoothstep_r(1.18, 0.86, abs(car_lx)) * smoothstep_r(2.22, 1.72, abs(z_sh));
        let tf_l = smoothstep_r(1.0, 0.26, length(vec2<f32>((car_lx + 0.92) / 0.28, (car_lz - 1.15) / 0.42)));
        let tf_r = smoothstep_r(1.0, 0.26, length(vec2<f32>((car_lx - 0.92) / 0.28, (car_lz - 1.15) / 0.42)));
        let tr_l = smoothstep_r(1.0, 0.26, length(vec2<f32>((car_lx + 0.94) / 0.32, (car_lz + 1.05) / 0.46)));
        let tr_r = smoothstep_r(1.0, 0.26, length(vec2<f32>((car_lx - 0.94) / 0.32, (car_lz + 1.05) / 0.46)));
        let tire_ao = max(max(tf_l, tf_r), max(tr_l, tr_r));
        var shadow_mul = (1.0 - chassis_occ * 0.90) * (1.0 - tire_ao * 0.95) * curb_ao_mul;

        // 2. Deep contact AO shadows under all active RIVAL cars
        for (var i = 0; i < 6; i++) {
            let rv = racer.rivals[i];
            if (rv.y > -900.0) {
                let rz = 5.2 + rv.y;
                let r_dx = in.world_pos.x - (rv.x + road_curve_offset(rz, travel_z_global));
                let r_dz = in.world_pos.z - rz;
                let r_occ = smoothstep_r(1.22, 0.85, abs(r_dx)) * smoothstep_r(2.26, 1.72, abs(r_dz));
                shadow_mul *= (1.0 - r_occ * 0.84);
            }
        }

        // Tight, restrained neon underglow strictly OUTSIDE the dark contact shadow (~0.22x Stage 1)
        let ug_ring = smoothstep_r(1.75, 1.08, length(vec2<f32>(car_lx * 1.12, car_lz * 0.48)))
            * (1.0 - chassis_occ * 0.95) * (1.0 - tire_ao * 0.98);
        let underglow_c = mix(vec3<f32>(0.0, 0.86, 1.0), vec3<f32>(0.96, 0.05, 0.56), clamp(sub_bass * 0.55 + kick * 0.35, 0.0, 1.0));
        let underglow = underglow_c * ug_ring * (0.20 + kick * 0.16) * sheen;

        // Short, subtle glossy wet-asphalt quad-taillight & exhaust reflections tucked behind diffuser
        let rear_dist = max(-car_lz - 1.75, 0.0);
        let rear_start_fade = smoothstep_r(-1.55, -2.25, car_lz);
        let nitrous_pool = vec3<f32>(0.0, 0.88, 1.0)
            * exp(-rear_dist * (0.95 - boost * 0.14))
            * smoothstep_r(0.48, 0.0, abs(car_lx))
            * rear_start_fade
            * (0.10 + boost * 0.12 + kick * 0.10)
            * sheen;

        let ax_lx = abs(car_lx);
        let tl_quad = max(
            smoothstep_r(0.13, 0.0, abs(ax_lx - 0.48)),
            smoothstep_r(0.13, 0.0, abs(ax_lx - 0.74)),
        );
        let taillight_streak = vec3<f32>(0.98, 0.03, 0.04)
            * exp(-rear_dist * 0.34)
            * tl_quad
            * rear_start_fade
            * (0.13 + kick * 0.10)
            * sheen;

        // Curved, yaw-aware twin headlight projection
        let hl_beam = eval_headlight_illumination(in.world_pos, road_x, travel_z_global, car_sway, car_yaw);
        let headlight_cone = vec3<f32>(1.0, 0.92, 0.76) * hl_beam * 0.22 * sheen;

        // Alternating streetlamp anisotropic pools aligned precisely under bulbs (±7.0m)
        let lamp_period = 52.0;
        let lamp_rz_pos = (fract((in.world_pos.z + travel_z_global + 10.0) / lamp_period) - 0.5) * lamp_period;
        let lamp_rz_neg = (fract((in.world_pos.z + travel_z_global + 36.0) / lamp_period) - 0.5) * lamp_period;
        let d_lp = length(vec2<f32>((road_x - LAMP_BULB_X) * 1.35, lamp_rz_pos * 0.52));
        let d_ln = length(vec2<f32>((road_x + LAMP_BULB_X) * 1.35, lamp_rz_neg * 0.52));
        let lamp_spot = (smoothstep_r(5.8, 0.0, d_lp) + smoothstep_r(5.8, 0.0, d_ln))
            * vec3<f32>(1.0, 0.88, 0.68) * (0.28 + mid_env * 0.12) * sheen;

        color = (asphalt + yellow_line + white_line + shoulder_line + sun_refl_c + curb_bounce + headlight_cone + lamp_spot) * shadow_mul
            + underglow + nitrous_pool + taillight_streak;
    } else if (mat_id < 0.8) {
        // =========================================================================
        // 0.5: 360° MIDNIGHT-INDIGO OCEAN (Smooth Distance-Attenuated, Zero Dotted Aliasing)
        // =========================================================================
        let dist_xz = length(in.world_pos.xz - vec2<f32>(0.0, 5.2));
        let dir_xz = normalize(in.world_pos.xz - vec2<f32>(0.0, 5.2) + vec2<f32>(0.0, 1e-5));
        let forward_align = clamp(dir_xz.y * 0.5 + 0.5, 0.0, 1.0);
        let ocean_dark = vec3<f32>(0.008, 0.004, 0.020);
        let ocean_far = mix(vec3<f32>(0.055, 0.014, 0.105), vec3<f32>(0.30, 0.055, 0.20), pow(forward_align, 1.6));
        let ground_base = mix(ocean_dark, ocean_far, smoothstep(18.0, 320.0, dist_xz));

        let wave_atten = smoothstep_r(180.0, 20.0, cam_dist);
        let water_z = in.world_pos.z + t * 12.0;
        let w1 = sin(in.world_pos.x * 0.065 + t * 0.7) * cos(water_z * 0.045);
        let w2 = sin(in.world_pos.x * 0.13 - water_z * 0.075 + t * 1.1);
        let wave_h = (w1 * 0.65 + w2 * 0.35) * wave_atten;

        let n_w = normalize(vec3<f32>(cos(in.world_pos.x * 0.065 + t * 0.7) * 0.04 * wave_atten, 1.0, sin(water_z * 0.075) * 0.03 * wave_atten));
        let fres = 0.04 + 0.96 * pow(1.0 - max(dot(n_w, v), 0.0), 4.5);
        let env_w = synthwave_env_reflect(reflect(-v, n_w), sun_dir, sub_bass, travel_z_global);

        let refl_falloff = smoothstep_r(120.0, 8.0, abs(in.world_pos.x));
        let forward_sheen = smoothstep(-40.0, 240.0, in.world_pos.z);
        let sunset_spec = mix(vec3<f32>(0.28, 0.04, 0.22), vec3<f32>(0.82, 0.30, 0.16), forward_sheen);
        let ocean_sheen = sunset_spec * (0.04 + 0.14 * smoothstep(-0.3, 0.8, wave_h)) * refl_falloff * (0.78 + sub_bass * 0.22) * wave_atten;

        color = ground_base + env_w * fres * 0.18 + ocean_sheen;
    } else if (mat_id < 1.35) {
        // 1.0: Elevated Bevel Curbs (7.4..8.2m, AA alternating neon + stereo L/R)
        let road_x = road_x_global;
        let speed_z = in.world_pos.z + travel_z_global;
        let curb_p = fract(speed_z * 0.225);
        let curb_aa = clamp(cam_dist * 0.0022, 0.015, 0.22);
        let curb_seg = aa_pulse_band(curb_p, 0.25, curb_aa);
        let side_stereo = select(stereo_l, stereo_r, road_x > 0.0);
        let c1 = vec3<f32>(0.86, 0.03, 0.44) * (0.88 + side_stereo * 0.48);
        let c2 = vec3<f32>(0.02, 0.78, 0.92) * (0.76 + mid_env * 0.35);
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        let seam_ao = smoothstep_r(8.2, 7.8, abs(road_x));
        let curb_spec = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 22.0) * 0.22;
        let hl = eval_headlight_illumination(in.world_pos, road_x, travel_z_global, car_sway, car_yaw);
        color = mix(c1, c2, curb_seg) * (0.50 + hemi * 0.30 + key_d * 0.24) * (0.55 + seam_ao * 0.45)
            + vec3<f32>(1.0, 0.84, 0.92) * curb_spec
            + vec3<f32>(1.0, 0.93, 0.78) * hl * 0.22;
    } else if (mat_id < 1.85) {
        // 1.6: Coastal Highway Causeway Verge / Seawall (8.8..13.8m)
        let road_x = road_x_global;
        let speed_z = in.world_pos.z + travel_z_global;
        let verge_n = value_noise2d(vec2<f32>(road_x * 2.4, speed_z * 0.9));
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        var verge_c = vec3<f32>(0.028, 0.018, 0.044) * (0.68 + verge_n * 0.48) * (0.50 + hemi * 0.42 + key_d * 0.38);
        let rail_ao = smoothstep(8.75, 9.65, abs(road_x));
        verge_c *= mix(0.38, 1.0, rail_ao);
        // Pole/palm shadows cast backward from 26m stations aligned to poles (±10.0m) & palms (±11.4m)
        let st_z = (fract((speed_z + 140.0 + 13.0) / 26.0) - 0.5) * 26.0;
        let prop_sh = smoothstep_r(1.35, 0.20, abs(abs(road_x) - 10.6)) * smoothstep_r(0.4, -0.4, st_z) * smoothstep_r(-5.2, -0.6, st_z);
        verge_c *= (1.0 - prop_sh * 0.58);
        // Warm lamp spill aligned precisely with bulb overhangs (±7.0m)
        let lp_z = (fract((speed_z + 10.0) / 52.0) - 0.5) * 52.0;
        let ln_z = (fract((speed_z + 36.0) / 52.0) - 0.5) * 52.0;
        let spill = smoothstep_r(7.2, 0.0, length(vec2<f32>(road_x - LAMP_BULB_X, lp_z)))
            + smoothstep_r(7.2, 0.0, length(vec2<f32>(road_x + LAMP_BULB_X, ln_z)));
        verge_c += vec3<f32>(1.0, 0.86, 0.66) * spill * 0.16;
        let seawall_edge = smoothstep_r(0.24, 0.0, abs(abs(road_x) - 12.8)) * vec3<f32>(0.42, 0.12, 0.36) * 0.28;
        color = verge_c + seawall_edge;
    } else if (mat_id < 2.5) {
        // 2.0: Tapered Concrete Jersey K-Rail Barriers (8.2..8.8m)
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        let concrete = vec3<f32>(0.032, 0.022, 0.056) * (0.42 + hemi * 0.54 + key_d * 0.44);
        let bevel_rim = vec3<f32>(0.36, 0.06, 0.24) * pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.28;
        let side_stereo = select(stereo_l, stereo_r, road_x_global > 0.0);
        let local_y = in.world_pos.y - height_y_global;
        let neon_strip = smoothstep_r(0.075, 0.0, abs(local_y - 0.71)) * vec3<f32>(0.0, 0.88, 1.0) * (1.28 + mid_env * 0.48 + side_stereo * 0.28);
        let base_ao = smoothstep(0.0, 0.22, local_y);
        let hl = eval_headlight_illumination(in.world_pos, road_x_global, travel_z_global, car_sway, car_yaw);
        color = (concrete + bevel_rim) * (0.55 + base_ao * 0.45) + neon_strip + vec3<f32>(1.0, 0.92, 0.78) * hl * 0.18;
    } else if (mat_id < 3.5) {
        // =========================================================================
        // 3.0: DEEP GLOSSY CORSA RED CLEARCOAT (Dual-Lobe GGX + Cool Silhouette Rim)
        // =========================================================================
        let key_diff = max(dot(n, sun_dir), 0.0);
        let sky_fill = max(dot(n, normalize(vec3<f32>(-0.45, 0.72, -0.52))), 0.0);
        let up_hemi = n.y * 0.5 + 0.5;
        let ndv = max(dot(n, v), 0.0);

        let refl_vec = reflect(-v, n);
        let env_refl = synthwave_env_reflect(refl_vec, sun_dir, sub_bass, travel_z_global);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, height_y_global, travel_z_global, 84.0);

        // Soft analytical rear wing shadow + grounded rocker AO
        let wing_z = smoothstep(-2.06, -1.96, in.local_pos.z) * smoothstep_r(-1.46, -1.58, in.local_pos.z);
        let wing_y = smoothstep_r(0.58, 0.46, in.local_pos.y) * smoothstep(0.22, 0.34, n.y);
        let wing_shadow = 1.0 - wing_z * wing_y * 0.52;
        let height_ao = mix(0.46, 1.0, smoothstep(0.10, 0.42, in.world_pos.y - height_y_global));

        // Subtle shutlines, beltline groove & softer side-intake transition (no flat cutout in LowWheel)
        var panel_ao = 1.0;
        if (abs(in.local_pos.x) > 0.92 && abs(n.x) > 0.45) {
            let shut_f = smoothstep_r(0.018, 0.004, abs(in.local_pos.z - 0.72));
            let shut_r = smoothstep_r(0.018, 0.004, abs(in.local_pos.z + 0.60));
            let belt_g = select(
                0.0,
                smoothstep_r(0.016, 0.004, abs(in.local_pos.y - 0.16)),
                in.local_pos.z > -0.60 && in.local_pos.z < 0.72,
            );
            panel_ao = 1.0 - max(max(shut_f, shut_r) * 0.48, belt_g * 0.36);
        }

        // Deep rich Ferrari Corsa Red (guaranteed glossy crimson, never salmon-coral!)
        let is_rival = in.rival_tint >= 0.0;
        let body_base = select(vec3<f32>(0.46, 0.008, 0.010), rival_palette_color(in.rival_tint), is_rival);

        // Dual-lobe GGX clearcoat: sharp lacquer (roughness 0.065) + subtle metallic base (0.24)
        let h_sun = normalize(sun_dir + v);
        let ndh = max(dot(n, h_sun), 0.0);
        let ndl = max(dot(n, sun_dir), 0.0);
        let lobe_coat = ggx_d(ndh, 0.065) * ndl * 0.028;
        let lobe_base = ggx_d(ndh, 0.24) * ndl * 0.14;
        let fresnel = 0.04 + 0.88 * pow(1.0 - ndv, 4.0);

        let diffuse_term = body_base * (0.26 + up_hemi * 0.24 + key_diff * 0.56 + sky_fill * 0.07) * wing_shadow * height_ao * panel_ao;
        let coat_refl = env_refl * mix(body_base * 0.35 + vec3<f32>(0.65), vec3<f32>(1.0), 0.55) * fresnel * 0.26 * height_ao;
        let spec_highlight = (vec3<f32>(1.0, 0.90, 0.82) * lobe_coat + body_base * lobe_base) * wing_shadow;

        // Crisp cool-cyan / royal-violet Fresnel silhouette rim
        let rim_f = pow(1.0 - ndv, 4.0) * smoothstep(-0.1, 0.55, n.y + 0.25);
        let rim_col = select(vec3<f32>(0.55, 0.10, 0.88), vec3<f32>(0.03, 0.82, 1.0), n.x > 0.0);
        let silhouette_rim = rim_col * rim_f * 0.20 * height_ao;

        let under_bounce = smoothstep_r(0.28, 0.06, in.world_pos.y - height_y_global)
            * mix(vec3<f32>(0.0, 0.72, 0.90), vec3<f32>(0.85, 0.05, 0.52), clamp(sub_bass * 0.55, 0.0, 1.0)) * 0.055;

        color = diffuse_term + coat_refl + spec_highlight + silhouette_rim + lamp_light * 0.14 * wing_shadow + under_bounce;
    } else if (mat_id < 4.5) {
        // 4.0: Deep Smoked Canopy Glass
        let fresnel = 0.14 + 0.82 * pow(1.0 - max(dot(n, v), 0.0), 3.4);
        let env_refl = synthwave_env_reflect(reflect(-v, n), sun_dir, sub_bass, travel_z_global);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, height_y_global, travel_z_global, 110.0);
        let tint = vec3<f32>(0.008, 0.012, 0.028);
        let cyan_sweep = smoothstep(0.94, 0.995, sin(in.world_pos.z * 2.8 + travel_z_global * 0.18)) * vec3<f32>(0.05, 0.80, 1.0) * 0.14 * fresnel;
        color = tint + env_refl * fresnel * 0.78 + lamp_light * 0.32 + cyan_sweep;
    } else if (mat_id < 5.25) {
        // 5.0: Twin Upper Front Xenon Headlights (clean HDR core for restrained bloom)
        let pulse = 2.0 + kick * 0.65;
        let core = 0.78 + 0.22 * max(dot(n, v), 0.0);
        color = vec3<f32>(1.0, 0.94, 0.82) * pulse * core;
    } else if (mat_id < 5.8) {
        // 5.5: Lower Classic 80s Amber Fog / Turn Markers
        let pulse = 1.8 + mid_env * 0.55;
        color = vec3<f32>(1.0, 0.48, 0.05) * pulse;
    } else if (mat_id < 6.5) {
        // 6.0: Quad Circular Glowing Ferrari Taillights (Dark Bezel + Ruby Ring + Hot Core)
        let ax = abs(in.local_pos.x);
        let cx = select(0.48, 0.74, ax > 0.61);
        let r_tl = length(vec2<f32>(ax - cx, in.local_pos.y - 0.145));
        let pulse = 1.0 + kick * 0.55 + sub_bass * 0.20;
        let bezel = vec3<f32>(0.04, 0.006, 0.008);
        let ruby_ring = vec3<f32>(1.0, 0.020, 0.016) * (2.2 * pulse);
        let hot_core = vec3<f32>(1.0, 0.28, 0.04) * (3.1 * pulse);
        let is_ring = smoothstep_r(0.076, 0.066, r_tl);
        let is_core = smoothstep_r(0.042, 0.022, r_tl);
        color = mix(bezel, mix(ruby_ring, hot_core, is_core), is_ring);
    } else if (mat_id < 7.2) {
        // 7.0: Real Dark Rubber Tires (5x reduced cyan bounce!)
        let tread_sheen = max(dot(n, normalize(vec3<f32>(0.25, 0.75, 0.35))), 0.0) * 0.028;
        let rim_s = pow(1.0 - max(dot(n, v), 0.0), 3.2) * 0.036;
        let under_bounce = smoothstep_r(0.24, 0.03, in.world_pos.y - height_y_global) * vec3<f32>(0.0, 0.42, 0.56) * 0.028;
        color = vec3<f32>(0.010, 0.010, 0.014) + vec3<f32>(tread_sheen + rim_s) + under_bounce;
    } else if (mat_id < 7.8) {
        // 7.5: Metallic Deep-Dish 5-Spoke Wheel Rim with Crisp Thin Neon Lip
        let r_len = length(in.uv);
        let thin_lip = smoothstep(0.64, 0.675, r_len) * smoothstep_r(0.735, 0.70, r_len);
        let hub_accent = smoothstep_r(0.145, 0.075, r_len);
        let env_refl = synthwave_env_reflect(reflect(-v, n), sun_dir, sub_bass, travel_z_global);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, height_y_global, travel_z_global, 58.0);
        let spoke_chrome = vec3<f32>(0.20, 0.23, 0.29) * (0.42 + max(dot(n, sun_dir), 0.0) * 0.52)
            + env_refl * 0.42 + lamp_light * 0.22;
        let neon_accent = mix(vec3<f32>(0.0, 0.92, 1.0), vec3<f32>(1.0, 0.14, 0.70), clamp(0.22 + kick * 0.42, 0.0, 1.0));
        let edge_glow = max(thin_lip, hub_accent * 0.72);
        color = spoke_chrome + neon_accent * edge_glow * (1.28 + treble * 0.65);
    } else if (mat_id < 8.5) {
        // 8.0: Fastback Engine Deck Louvers, Carbon Trim & Softened Intake/Brake Rotors
        let is_rear_deck = n.y > 0.35 && in.local_pos.z < -0.15 && in.local_pos.y > 0.12;
        let louver_aa = clamp(cam_dist * 0.015, 0.03, 0.22);
        let louver = select(0.0, aa_pulse_band(fract(in.local_pos.z * 18.0), 0.28, louver_aa), is_rear_deck);
        let wing_z = smoothstep(-2.06, -1.96, in.local_pos.z) * smoothstep_r(-1.46, -1.58, in.local_pos.z);
        let wing_shadow = 1.0 - select(0.0, wing_z * 0.52, is_rear_deck);
        let lamp_light = eval_streetlamp_lights(in.world_pos, n, v, curve_x_global, height_y_global, travel_z_global, 36.0);
        // Subtle cool interior rim softens dark side-intake pockets in LowWheel
        let intake_rim = pow(1.0 - max(dot(n, v), 0.0), 2.8) * vec3<f32>(0.08, 0.05, 0.14) * 0.45;
        let base_c = vec3<f32>(0.024, 0.022, 0.032);
        let slot_c = vec3<f32>(0.008, 0.007, 0.012);
        let spec_c = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 32.0) * 0.18;
        color = (mix(base_c, slot_c, louver) + vec3<f32>(spec_c) + lamp_light * 0.10 + intake_rim) * wing_shadow;
    } else if (mat_id < 9.5) {
        // 9.0: Dual Nitrous Exhaust Core (sleek cyan-violet plasma, fixed non-collapsing crackle)
        let flame = sin(t * 65.0) * 0.18 + 0.82;
        let crackle = hash11_common(floor(t * 60.0) * 1.37 + in.local_pos.x * 19.0 + in.local_pos.y * 13.0) * 0.35;
        let plasma_col = mix(vec3<f32>(0.0, 0.88, 1.0), vec3<f32>(0.78, 0.16, 1.0), clamp(boost * 0.50 + kick * 0.40, 0.0, 0.78));
        color = plasma_col * (1.75 + boost * 1.0 + kick * 0.75 + crackle) * flame;
    } else if (mat_id < 10.8) {
        // 10.0 / 10.5: Roadside Palm Trees (Deep Twilight Emerald-Teal + Subtle Sunset Rim)
        let is_crown = mat_id > 10.2;
        let key_d = max(dot(n, sun_dir), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        let hl = eval_headlight_illumination(in.world_pos, road_x_global, travel_z_global, car_sway, car_yaw);
        if (is_crown) {
            let shade = 0.34 + hemi * 0.28 + key_d * 0.22;
            let base_c = vec3<f32>(0.006, 0.062, 0.056);
            let tip_c  = vec3<f32>(0.014, 0.145, 0.115);
            let frond_h = clamp((in.world_pos.y - height_y_global - 4.8) / 2.8, 0.0, 1.0);
            let sun_rim = pow(max(dot(-v, sun_dir), 0.0), 5.0) * vec3<f32>(0.82, 0.20, 0.36) * 0.28;
            color = mix(base_c, tip_c, frond_h) * shade * (0.94 + mid_env * 0.22) + sun_rim + vec3<f32>(1.0, 0.92, 0.76) * hl * 0.05;
        } else {
            let trunk_shade = 0.48 + key_d * 0.45 + max(dot(n, normalize(vec3<f32>(1.0, 0.2, 0.0))), 0.0) * 0.18;
            let ring_glow = smoothstep(0.88, 0.97, sin((in.world_pos.y - height_y_global) * 9.5)) * vec3<f32>(0.78, 0.06, 0.46) * (0.14 + sub_bass * 0.18);
            color = vec3<f32>(0.055, 0.022, 0.105) * trunk_shade + ring_glow + vec3<f32>(1.0, 0.92, 0.76) * hl * 0.18;
        }
    } else if (mat_id < 11.8) {
        // 11.0 / 11.5: Cobra-Head Highway Streetlamps
        let is_lamp_glow = mat_id > 11.2;
        if (is_lamp_glow) {
            color = vec3<f32>(1.0, 0.90, 0.70) * (2.6 + sub_bass * 0.6);
        } else {
            let key_d = max(dot(n, sun_dir), 0.0);
            let spec = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 28.0) * 0.28;
            let metal = vec3<f32>(0.055, 0.036, 0.095) * (0.50 + key_d * 0.55) + vec3<f32>(0.62, 0.24, 0.48) * spec;
            let warm_bounce = smoothstep(7.2, 8.2, in.world_pos.y - height_y_global) * max(-n.y, 0.0) * vec3<f32>(0.98, 0.80, 0.55) * 0.28;
            color = metal + warm_bounce;
        }
    } else if (mat_id < 12.8) {
        // 12.0 / 12.5: Distant Horizon Skyscrapers (Deep Midnight-Indigo Silhouettes + Crisp Neon Windows)
        let is_spire = mat_id > 12.2;
        if (is_spire) {
            let blink = aa_step(0.55, sin(t * 3.0 + hash11_common(floor(in.world_pos.x * 0.1)) * TAU), 0.06);
            color = vec3<f32>(1.0, 0.12, 0.08) * blink * (2.2 + treble * 0.9);
        } else {
            let is_wall = step(abs(n.y), 0.5);
            let nh = normalize(vec2<f32>(n.x, n.z) + vec2<f32>(1e-5, 0.0));
            let wall_u = dot(in.world_pos.xz, vec2<f32>(-nh.y, nh.x));
            let win_u = fract(wall_u * 0.22);
            let win_v = fract(in.world_pos.y * 0.14);
            let bldg_cell = vec2<f32>(floor(wall_u * 0.22), floor(in.world_pos.y * 0.14));
            let rnd_win = hash21_crt(bldg_cell);

            let win_aa = clamp(cam_dist * 0.00035, 0.03, 0.18);
            let win_shape = aa_pulse_band(win_u, 0.26, win_aa) * aa_pulse_band(win_v, 0.24, win_aa);

            let eq_bin = u32(clamp(abs(in.world_pos.x) * 1.45, 0.0, 319.0));
            let eq_amp = clamp(audio.spectrum[eq_bin / 4u][eq_bin % 4u] / 72.0, 0.0, 1.0);
            let norm_bldg_y = clamp((in.world_pos.y + 2.0) / 76.0, 0.0, 1.0);
            let is_eq_active = smoothstep(norm_bldg_y - 0.04, norm_bldg_y + 0.04, eq_amp * 0.90);

            let is_lit = max(step(0.56, rnd_win), is_eq_active) * is_wall;

            let col_warm = vec3<f32>(0.98, 0.80, 0.42);
            let col_cyan = vec3<f32>(0.08, 0.86, 0.98);
            let col_mag  = vec3<f32>(0.96, 0.14, 0.64);

            var win_col = mix(col_warm, col_cyan, step(0.68, rnd_win));
            win_col = mix(win_col, col_mag, step(0.86, rnd_win));
            let eq_col = mix(vec3<f32>(0.0, 0.88, 1.0), vec3<f32>(0.98, 0.08, 0.62), norm_bldg_y);
            win_col = mix(win_col, eq_col * 1.35, is_eq_active * 0.85);

            let gentle_glow = 0.48 + 0.10 * sin(t * 1.2 + rnd_win * 10.0) + is_eq_active * 0.52;
            let facade_shade = 0.55 + max(dot(n, sun_dir), 0.0) * 0.48 + max(n.y, 0.0) * 0.25;
            let bldg_base = vec3<f32>(0.014, 0.011, 0.040) * facade_shade;
            let cornice = smoothstep(0.95, 0.99, fract(in.world_pos.y * 0.08)) * smoothstep(28.0, 56.0, in.world_pos.y) * is_wall;
            let cornice_col = mix(vec3<f32>(0.0, 0.88, 1.0), vec3<f32>(0.98, 0.08, 0.62), step(0.5, fract(in.world_pos.x * 0.03))) * cornice * 0.95;
            let rim = vec3<f32>(0.42, 0.08, 0.36) * pow(1.0 - max(dot(n, v), 0.0), 3.4) * 0.22;

            color = bldg_base + rim + cornice_col + win_col * win_shape * is_lit * gentle_glow;
        }
    } else {
        // =========================================================================
        // 13.0 / 13.5: OVERHEAD NEON HIGHWAY GANTRIES & ROADSIDE REFLECTOR BOLLARDS
        // =========================================================================
        let is_neon = mat_id > 13.25;
        if (is_neon) {
            let phase_stripe = fract((in.world_pos.x + in.world_pos.z) * 0.18 - t * 0.8);
            let neon_col = mix(vec3<f32>(0.02, 0.92, 1.0), vec3<f32>(1.0, 0.08, 0.62), step(0.5, phase_stripe));
            color = neon_col * (2.0 + mid_env * 0.65 + kick * 0.35);
        } else {
            let key_d = max(dot(n, sun_dir), 0.0);
            let spec = pow(max(dot(n, normalize(sun_dir + v)), 0.0), 42.0) * 0.38;
            let rim = pow(1.0 - max(dot(n, v), 0.0), 3.2) * vec3<f32>(0.55, 0.12, 0.58) * 0.22;
            let gunmetal = vec3<f32>(0.024, 0.020, 0.044) * (0.45 + key_d * 0.55) + vec3<f32>(0.72, 0.78, 0.92) * spec + rim;
            color = gunmetal;
        }
    }

    // 360° Moody Twilight Violet-Magenta Horizon Fog (never turns skyscrapers dusty brown!)
    let radial_dist = length(in.world_pos.xz - vec2<f32>(0.0, 5.2));
    if (radial_dist > 110.0) {
        let dir_xz = normalize(in.world_pos.xz - vec2<f32>(0.0, 5.2));
        let forward_align = clamp(dir_xz.y * 0.5 + 0.5, 0.0, 1.0);
        let fog_col = mix(
            vec3<f32>(0.06, 0.015, 0.11),
            vec3<f32>(0.28, 0.05, 0.22),
            pow(forward_align, 1.6),
        );
        let height_mist = exp(-max(in.world_pos.y - height_y_global, 0.0) * 0.032);
        let dist_f = smoothstep(110.0, 410.0, radial_dist);
        let fog_f = clamp(dist_f * (0.36 + 0.44 * height_mist), 0.0, 0.72);
        color = mix(color, fog_col, fog_f);
    }

    return vec4<f32>(color, 1.0);
}
