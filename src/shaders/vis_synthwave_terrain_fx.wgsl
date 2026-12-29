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
    track_motion: vec4<f32>,  // [cam_z (mod 6000.0), scroll_speed, shockwave_phase, lightning_flash]
    car_pose: vec4<f32>,      // [cam_sway_x, cam_hover_y, cam_roll_rad, meteor_seed]
    car_wheels: vec4<f32>,    // [aurora_phase, godray_energy, mountain_energy, boost_energy]
    cam_pos: vec4<f32>,       // [eye.x, eye.y, eye.z, fov_deg]
    flags: vec4<f32>,         // [wrapped_time, terrain_mode (0=Twilight,1=Eclipse,2=Pixel), bloom_intensity, aspect_ratio]
    rivals: array<vec4<f32>, 6>,
}

struct FxOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) kind: f32, // 0=lamp_cone_halo, 1=godray_shaft, 2=ember_mote
}

fn ihash2(ix: i32, iy: i32) -> f32 {
    var n = u32(ix) * 1597334677u ^ u32(iy) * 3812015801u;
    n = n ^ (n >> 16u);
    n = n * 2654435769u;
    n = n ^ (n >> 16u);
    return f32(n & 0x00FFFFFFu) / f32(0x01000000);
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

@vertex
fn vs_fx(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> FxOut {
    var out: FxOut;
    let c = quad_corner(vid);
    let uv = vec2<f32>(c.x * 0.5 + 0.5, c.y);

    let sub_bass   = clamp(racer.audio_bands.x, 0.0, 1.5);
    let mid_env    = clamp(racer.audio_bands.z, 0.0, 1.5);
    let treble     = clamp(racer.audio_bands.w, 0.0, 1.5);
    let cam_z      = racer.track_motion.x;
    let lightning  = clamp(racer.track_motion.w, 0.0, 1.0);
    let godray_e   = clamp(racer.car_wheels.y, 0.0, 1.5);
    let t          = racer.flags.x;
    let is_eclipse = racer.flags.y > 0.5;
    let cam_pos    = racer.cam_pos.xyz;

    let vm = camera.view_matrix;
    let cam_right = vec3<f32>(vm[0].x, vm[1].x, vm[2].x);
    let cam_up    = vec3<f32>(vm[0].y, vm[1].y, vm[2].y);

    var view_pos = vec3<f32>(0.0, -50.0, 0.0);
    var fx_col = vec3<f32>(0.0);
    var kind = 0.0;

    if (iid < 16u) {
        // 0..16: Volumetric downward light cones + bulb halos aligned exactly with vs_lamp
        kind = 0.0;
        let seg_offset = i32(iid) / 2;
        let is_right = (iid % 2u) == 1u;
        let seg = i32(floor(cam_z / 60.0)) - 1 + seg_offset;
        let world_z = f32(seg) * 60.0 + ihash2(seg, select(7, 42, is_right)) * 38.0;
        let light_x = select(-8.2, 8.2, is_right);
        let bulb_y = 9.65;
        let local_z = world_z - cam_z;

        let fog_f = smoothstep_r(240.0, 50.0, local_z) * smoothstep(-2.0, 6.0, local_z);
        // Billboarded vertical cone spanning from bulb_y down to road (y = -1.0), widest at bottom
        let half_w = mix(1.45, 3.8, c.y);
        let top_y = bulb_y + 1.8;
        let bot_y = -1.0;
        view_pos = vec3<f32>(light_x, mix(top_y, bot_y, c.y), local_z) + cam_right * (c.x * half_w);
        let lamp_c = select(vec3<f32>(1.0, 0.54, 0.12), vec3<f32>(0.10, 0.84, 1.0), is_eclipse);
        fx_col = lamp_c * (0.24 + sub_bass * 0.14) * fog_f;
    } else if (iid < 32u) {
        // 16..32: 16 radial crepuscular god-ray shafts strictly OUTSIDE the sun/eclipse disc (r > 46m)
        kind = 1.0;
        let r_idx = iid - 16u;
        let seed = f32(r_idx);
        let frac_r = (seed + 0.5) / 16.0;
        let base_ang = mix(-1.28, 1.28, frac_r) + sin(t * 0.22 + seed * 1.3) * 0.06;
        let dir = vec2<f32>(sin(base_ang), cos(base_ang) * 0.82 + 0.12);
        let dir_n = normalize(dir);
        let side = vec2<f32>(-dir_n.y, dir_n.x);
        // At z=248 (dist ~250), sun_radius=0.175 projects to ~43.75m — start at 47.0m to NEVER overlap disc!
        let r_start = 47.0;
        let shaft_len = 56.0 + hash11_common(seed * 17.3 + 2.1) * 44.0;
        let origin = vec3<f32>(0.0, 42.9, 248.0);
        let w = mix(3.2, 13.5, c.y);
        let offset = dir_n * (r_start + c.y * shaft_len) + side * (c.x * w);
        view_pos = origin + vec3<f32>(offset.x, offset.y, 0.0);

        let ray_c = select(
            mix(vec3<f32>(1.0, 0.44, 0.14), vec3<f32>(0.92, 0.10, 0.48), frac_r),
            mix(vec3<f32>(0.08, 0.88, 1.0), vec3<f32>(0.58, 0.14, 1.0), frac_r),
            is_eclipse,
        );
        let twinkle = 0.65 + 0.35 * sin(t * 0.8 + seed * 2.4);
        fx_col = ray_c * (0.032 + godray_e * 0.040 + mid_env * 0.018) * twinkle;
    } else {
        // 32..48: 16 drifting atmospheric canyon embers / plasma motes
        kind = 2.0;
        let e_idx = iid - 32u;
        let seed = f32(e_idx);
        let r1 = hash11_common(seed * 11.9 + 1.3);
        let r2 = hash11_common(seed * 23.7 + 4.9);
        let r3 = hash11_common(seed * 37.3 + 7.1);

        let side_s = select(-1.0, 1.0, (e_idx & 1u) == 0u);
        let ex = side_s * (4.0 + r1 * 38.0) + sin(t * 0.6 + seed) * 2.5;
        let ey = 0.8 + r2 * 16.0 + cos(t * 0.45 + seed * 1.7) * 1.6;
        let ez = 6.0 + fract(r3 - (t * (14.0 + r1 * 10.0)) / 180.0) * 180.0;
        let rad = 0.55 + r2 * 0.65 + lightning * 0.35;
        view_pos = vec3<f32>(ex, ey, ez) + cam_right * (c.x * rad) + cam_up * ((c.y - 0.5) * 2.0 * rad);

        let mote_c = select(
            mix(vec3<f32>(1.0, 0.42, 0.56), vec3<f32>(1.0, 0.78, 0.24), r2),
            mix(vec3<f32>(0.24, 0.94, 1.0), vec3<f32>(0.76, 0.28, 1.0), r2),
            is_eclipse,
        );
        fx_col = mote_c * (0.28 + treble * 0.55 + lightning * 0.45) * smoothstep_r(180.0, 35.0, ez);
    }

    if (length(view_pos - cam_pos) < 0.6) {
        fx_col = vec3<f32>(0.0);
    }

    out.clip_pos = camera.proj_matrix * camera.view_matrix * vec4<f32>(view_pos, 1.0);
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

    if (in.kind < 0.5) {
        // Combined downward volumetric light cone + radiant bulb halo at y ≈ 0.16
        let cone_x = smoothstep_r(1.0, 0.05, x);
        let cone_y = smoothstep(0.08, 0.22, y) * smoothstep_r(1.0, 0.18, y);
        let d_bulb = length(vec2<f32>(x * 1.4, (y - 0.16) * 5.2));
        let halo = exp(-d_bulb * d_bulb * 3.8) * 1.45;
        alpha = cone_x * cone_y * 0.20 + halo * 0.82;
    } else if (in.kind < 1.5) {
        // Soft crepuscular god-ray beam
        let w = smoothstep_r(1.0, 0.0, x);
        let l = smoothstep(0.0, 0.16, y) * smoothstep_r(1.0, 0.12, y);
        alpha = w * w * l;
    } else {
        // Soft glowing ember / plasma mote
        let d = length(vec2<f32>(x, (y - 0.5) * 2.0));
        alpha = exp(-d * d * 4.5) * smoothstep_r(1.0, 0.55, d);
    }

    return vec4<f32>(in.color * alpha, 1.0);
}
