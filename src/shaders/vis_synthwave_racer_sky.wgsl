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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Reconstruct 3D world ray per pixel from active CameraUniforms so sun, stars & 360°
    // mountains remain world-locked when cycling chase, front, low-wheel, hood & orbit cameras.
    let ndc_x = in.uv.x * 2.0 - 1.0;
    let ndc_y = 1.0 - in.uv.y * 2.0;
    let rd_view = normalize(vec3<f32>(
        ndc_x / max(camera.proj_matrix[0][0], 0.05),
        ndc_y / max(camera.proj_matrix[1][1], 0.05),
        -1.0,
    ));
    let rd = normalize(vec3<f32>(
        dot(camera.view_matrix[0].xyz, rd_view),
        dot(camera.view_matrix[1].xyz, rd_view),
        dot(camera.view_matrix[2].xyz, rd_view),
    ));

    let sub_bass = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick     = clamp(racer.audio_bands.y, 0.0, 1.5);
    let mid_env  = clamp(racer.audio_bands.z, 0.0, 1.5);
    let treble   = clamp(racer.audio_bands.w, 0.0, 1.5);
    let t        = racer.flags.x;

    let elev = rd.y;
    let az = atan2(rd.x, rd.z); // [-pi, pi], 0 = ahead (+Z)
    // Shared sun_dir matched identically in vis_synthwave_racer_3d.wgsl
    let sun_dir = normalize(vec3<f32>(0.0, 0.145, 1.0));
    let horiz_dir = normalize(vec2<f32>(rd.x, rd.z) + vec2<f32>(0.0, 1e-5));
    let forward_align = clamp(horiz_dir.y * 0.5 + 0.5, 0.0, 1.0);

    // Rich moody twilight violet-magenta horizon band (tightly matched to 3D atmospheric fog)
    let col_horizon = mix(
        vec3<f32>(0.06, 0.015, 0.11),
        vec3<f32>(0.42, 0.065, 0.24),
        pow(forward_align, 1.6),
    );
    let col_sunset_lip = mix(
        vec3<f32>(0.16, 0.025, 0.18),
        vec3<f32>(0.78, 0.24, 0.18),
        pow(forward_align, 2.8),
    );

    // Smooth sub-horizon twilight ocean fallback (zero hard dark band)
    if (elev < -0.03) {
        let sub_edge = mix(vec3<f32>(0.045, 0.012, 0.085), col_horizon * 0.72, pow(forward_align, 1.8));
        let sub_col = mix(sub_edge, vec3<f32>(0.008, 0.003, 0.018), smoothstep_r(-0.03, -0.22, elev));
        return vec4<f32>(sub_col, 1.0);
    }

    // =========================================================================
    // 1. DEEP MIDNIGHT-INDIGO TO ROYAL-VIOLET SUNSET GRADIENT (Linear HDR)
    // =========================================================================
    let col_deep_space = vec3<f32>(0.008, 0.004, 0.032);
    let col_purple     = vec3<f32>(0.080, 0.012, 0.140);

    // Restrict warm coral-amber-magenta glow tightly to elev in [-0.01, 0.15]
    let lip_band = exp(-pow(max(elev + 0.005, 0.0) / 0.065, 2.0));
    var sky_col = mix(col_horizon, col_purple, smoothstep(0.02, 0.22, elev));
    sky_col = mix(sky_col, col_deep_space, smoothstep(0.20, 0.56, elev));
    sky_col = mix(sky_col, col_sunset_lip, lip_band * 0.58 * pow(forward_align, 1.8));

    // Smooth seam blend down into sub-horizon ocean edge
    let horizon_seam = smoothstep(-0.03, 0.008, elev);
    let sub_match = mix(vec3<f32>(0.045, 0.012, 0.085), col_horizon * 0.72, pow(forward_align, 1.8));
    sky_col = mix(sub_match, sky_col, horizon_seam);

    let sun_radius = 0.23;
    let sun_dist = length(rd - sun_dir);
    let in_front_hemi = dot(rd, sun_dir) > 0.0;
    let inside_sun_disc = in_front_hemi && (sun_dist < sun_radius);

    // Crisp spherical starfield (strictly outside sun disc)
    if (elev > 0.06 && !inside_sun_disc) {
        let az_u = az / 6.28318530718 + 0.5;
        let star_coord = vec2<f32>(az_u * 384.0, elev * 150.0);
        let star_cell = floor(star_coord);
        let star_local = fract(star_coord) - vec2<f32>(0.5);
        let star_rnd = hash21_crt(star_cell);
        if (star_rnd > 0.935) {
            let star_offset = (hash22_common(star_cell + vec2<f32>(17.3, 41.9)) - 0.5) * 0.6;
            let d = length(star_local - star_offset);
            let zenith_fade = smoothstep_r(0.88, 0.55, abs(elev));
            let elev_fade = smoothstep(0.06, 0.20, elev);
            let star_point = smoothstep_r(0.16, 0.0, d) * zenith_fade * elev_fade;
            let star_twinkle = sin(t * 3.2 + star_rnd * 40.0) * 0.35 + 0.65;
            let star_tint = mix(vec3<f32>(0.80, 0.92, 1.0), vec3<f32>(1.0, 0.72, 0.95), hash11_common(star_rnd * 91.7));
            sky_col += star_tint * star_point * star_twinkle * (0.55 + treble * 0.95);
        }
    }

    // Subtle dark-violet sunset cirrus wisps (never washing out deep sky)
    if (elev > 0.04) {
        let cloud_uv = vec2<f32>(az * 2.5 + t * 0.008, elev * 16.0);
        let cloud_n = value_noise2d(cloud_uv) * 0.65 + value_noise2d(cloud_uv * 2.3 + vec2<f32>(3.1, -1.7)) * 0.35;
        let cloud_band = smoothstep(0.04, 0.12, elev) * smoothstep_r(0.36, 0.14, elev);
        let cloud_mask = smoothstep(0.58, 0.86, cloud_n) * cloud_band;
        let cloud_col = mix(vec3<f32>(0.09, 0.018, 0.14), vec3<f32>(0.54, 0.11, 0.24), pow(forward_align, 2.2));
        sky_col = mix(sky_col, cloud_col * (0.85 + mid_env * 0.12), cloud_mask * 0.28);
    }

    // =========================================================================
    // 2. OUTRUN SYNTHWAVE SUN (Rich Amber→Tangerine→Magenta + Bold Dark Slits)
    // =========================================================================
    if (inside_sun_disc && elev > -0.01) {
        let rel_y = clamp((elev - (sun_dir.y - sun_radius)) / (sun_radius * 2.0), 0.0, 1.0);
        // 7 bold progressively thicker horizontal dark twilight stripes across lower 60%
        let stripe_phase = fract(rel_y * 11.5);
        let blind_gap = mix(0.62, 0.14, smoothstep(0.05, 0.60, rel_y)) * (1.0 - kick * 0.04);
        let slit_aa = 0.042;
        let slit_mask = select(1.0, smoothstep(blind_gap - slit_aa, blind_gap + slit_aa, stripe_phase), rel_y < 0.62);

        // Rich saturated OutRun gradient tuned for ACES (no cream-white washout)
        let col_bot = vec3<f32>(1.18, 0.04, 0.36);
        let col_mid = vec3<f32>(1.38, 0.30, 0.06);
        let col_top = vec3<f32>(1.50, 0.92, 0.14);
        let grad_lo = mix(col_bot, col_mid, smoothstep(0.08, 0.48, rel_y));
        let sun_c = mix(grad_lo, col_top, smoothstep(0.46, 0.90, rel_y));

        let sun_edge = smoothstep_r(sun_radius, sun_radius - 0.006, sun_dist);
        let sun_gain = 1.0 + sub_bass * 0.08 + kick * 0.06;
        // Bold dark twilight cutouts behind the lower stripes
        let slit_bg = mix(vec3<f32>(0.018, 0.005, 0.042), col_horizon * 0.24, 0.30);
        let disc_col = mix(slit_bg, sun_c * sun_gain, slit_mask);
        sky_col = mix(sky_col, disc_col, sun_edge);
    }

    // Restrained sunset rim halo strictly outside the disc so dark stripes stay razor crisp
    let outside_sun = smoothstep(sun_radius * 0.94, sun_radius * 1.04, sun_dist);
    let corona_wide = exp(-sun_dist * 3.8) * outside_sun;
    let corona_rim = exp(-pow((sun_dist - sun_radius * 1.01) / 0.085, 2.0)) * outside_sun;
    sky_col += vec3<f32>(0.68, 0.09, 0.30) * corona_wide * (0.28 + sub_bass * 0.16) * smoothstep(-0.02, 0.06, elev);
    sky_col += vec3<f32>(1.00, 0.34, 0.14) * corona_rim * (0.30 + kick * 0.18) * smoothstep(-0.02, 0.05, elev);

    // =========================================================================
    // 3. DEEP MIDNIGHT BACKLIT OUTRUN MOUNTAIN SILHOUETTES (Thin Rim Only)
    // =========================================================================
    let pass_dip = 1.0 - 0.38 * exp(-az * az * 7.5);
    let r_f1 = 1.0 - abs(sin(az * 3.0 + 0.25));
    let r_f2 = 1.0 - abs(sin(az * 7.0 + 1.10));
    let r_f3 = 1.0 - abs(sin(az * 15.0 + 0.40));
    let mtn_far_h = (0.042 + r_f1 * 0.058 + r_f2 * 0.024 + r_f3 * 0.010) * pass_dip;

    let far_mask = smoothstep_r(mtn_far_h + 0.0020, mtn_far_h - 0.0020, elev) * smoothstep(-0.03, -0.012, elev);
    if (far_mask > 0.001) {
        let mtn_body = vec3<f32>(0.012, 0.005, 0.028);
        let rim_dist = max(mtn_far_h - elev, 0.0);
        let rim_tint = mix(vec3<f32>(0.58, 0.08, 0.46), vec3<f32>(1.0, 0.22, 0.46), pow(forward_align, 2.0));
        let rim_glow = smoothstep_r(0.0038, 0.0, rim_dist) * rim_tint * (0.78 + mid_env * 0.36);
        let haze_far = mix(col_horizon * 0.50, mtn_body + rim_glow, smoothstep(-0.012, 0.045, elev));
        sky_col = mix(sky_col, haze_far, far_mask);
    }

    let r_n1 = 1.0 - abs(sin(az * 5.0 + 1.9));
    let r_n2 = 1.0 - abs(sin(az * 11.0 + 0.6));
    let mtn_near_h = (0.022 + r_n1 * 0.030 + r_n2 * 0.012) * pass_dip;

    let near_mask = smoothstep_r(mtn_near_h + 0.0016, mtn_near_h - 0.0016, elev) * smoothstep(-0.03, -0.012, elev);
    if (near_mask > 0.001) {
        let mtn_body = vec3<f32>(0.008, 0.003, 0.020);
        let rim_dist = max(mtn_near_h - elev, 0.0);
        let rim_glow = smoothstep_r(0.0032, 0.0, rim_dist) * vec3<f32>(0.76, 0.08, 0.52) * (0.62 + treble * 0.30);
        sky_col = mix(sky_col, mtn_body + rim_glow, near_mask);
    }

    return vec4<f32>(sky_col, 1.0);
}
