// INCLUDE: common

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> racer: RacerParams;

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

struct PostOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// Named vs_post so it never collides with _common.wgsl's vs_main
@vertex
fn vs_post(@builtin(vertex_index) vid: u32) -> PostOut {
    var out: PostOut;
    let u = f32((vid << 1u) & 2u);
    let v = f32(vid & 2u);
    out.clip_pos = vec4<f32>(u * 2.0 - 1.0, -(v * 2.0 - 1.0), 0.0, 1.0);
    out.uv = vec2<f32>(u, v);
    return out;
}

fn safe_hdr(col: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        select(0.0, clamp(col.x, 0.0, 16.0), is_finite_f32(col.x)),
        select(0.0, clamp(col.y, 0.0, 16.0), is_finite_f32(col.y)),
        select(0.0, clamp(col.z, 0.0, 16.0), is_finite_f32(col.z)),
    );
}

fn bright_extract(col: vec3<f32>) -> vec3<f32> {
    let c = safe_hdr(col);
    let threshold = 1.28;
    let knee = 0.45;
    let luma = max(max(c.r, c.g), c.b);
    let soft = clamp(luma - threshold + knee, 0.0, 2.0 * knee);
    let soft_term = (soft * soft) / (4.0 * knee + 1e-5);
    let contrib = max(soft_term, luma - threshold) / max(luma, 1e-5);
    return c * max(contrib, 0.0);
}

@fragment
fn fs_bloom_extract_h(in: PostOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    let texel = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
    let dx = vec2<f32>(texel.x * 1.5, 0.0);

    var acc = bright_extract(textureSample(src_tex, linear_sampler, in.uv).rgb) * 0.28;
    acc += bright_extract(textureSample(src_tex, linear_sampler, in.uv + dx).rgb) * 0.24;
    acc += bright_extract(textureSample(src_tex, linear_sampler, in.uv - dx).rgb) * 0.24;
    acc += bright_extract(textureSample(src_tex, linear_sampler, in.uv + dx * 2.0).rgb) * 0.12;
    acc += bright_extract(textureSample(src_tex, linear_sampler, in.uv - dx * 2.0).rgb) * 0.12;
    return vec4<f32>(acc, 1.0);
}

@fragment
fn fs_bloom_v(in: PostOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    let texel = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
    let dy = vec2<f32>(0.0, texel.y * 1.35);

    var acc = safe_hdr(textureSample(src_tex, linear_sampler, in.uv).rgb) * 0.2270;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dy * 1.0).rgb) * 0.1946;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dy * 1.0).rgb) * 0.1946;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dy * 2.0).rgb) * 0.1216;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dy * 2.0).rgb) * 0.1216;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dy * 3.0).rgb) * 0.0541;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dy * 3.0).rgb) * 0.0541;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dy * 4.0).rgb) * 0.0162;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dy * 4.0).rgb) * 0.0162;
    return vec4<f32>(acc, 1.0);
}

@fragment
fn fs_bloom_h2(in: PostOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    let texel = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
    let dx = vec2<f32>(texel.x * 1.6, 0.0);

    var acc = safe_hdr(textureSample(src_tex, linear_sampler, in.uv).rgb) * 0.2270;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dx * 1.0).rgb) * 0.1946;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dx * 1.0).rgb) * 0.1946;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dx * 2.0).rgb) * 0.1216;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dx * 2.0).rgb) * 0.1216;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dx * 3.0).rgb) * 0.0541;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dx * 3.0).rgb) * 0.0541;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv + dx * 4.0).rgb) * 0.0162;
    acc += safe_hdr(textureSample(src_tex, linear_sampler, in.uv - dx * 4.0).rgb) * 0.0162;
    return vec4<f32>(acc, 1.0);
}

@fragment
fn fs_composite(in: PostOut) -> @location(0) vec4<f32> {
    let centered = in.uv - vec2<f32>(0.5);
    let r = length(centered);
    let kick = clamp(racer.audio_bands.y, 0.0, 1.5);
    let boost = clamp(racer.car_wheels.w, 0.0, 1.5);

    // Subtle kick-gated edge-only chromatic offset (strictly zero inside r < 0.35 so car stays razor sharp)
    let edge_mask = smoothstep(0.35, 0.78, r);
    let ca_shift = centered * (edge_mask * (0.0022 * kick + 0.0014 * boost));

    let src_r = safe_hdr(textureSample(src_tex, linear_sampler, in.uv + ca_shift).rgb).r;
    let src_g = safe_hdr(textureSample(src_tex, linear_sampler, in.uv).rgb).g;
    let src_b = safe_hdr(textureSample(src_tex, linear_sampler, in.uv - ca_shift).rgb).b;
    let base_hdr = vec3<f32>(src_r, src_g, src_b);

    let bloom_hdr = safe_hdr(textureSample(bloom_tex, linear_sampler, in.uv).rgb);
    let bloom_gain = max(racer.flags.z, 0.0);

    // Gentle radial speed vignette framing the arcade highway
    let vig_strength = 0.24 + clamp(boost * 0.10, 0.0, 0.14);
    let vig = 1.0 - smoothstep(0.42, 0.96, r) * vig_strength;

    let hdr_col = (base_hdr + bloom_hdr * bloom_gain) * vig;
    let mapped = dither_aces_8bit(hdr_col, in.clip_pos.xy, racer.flags.x);
    return vec4<f32>(mapped, 1.0);
}
