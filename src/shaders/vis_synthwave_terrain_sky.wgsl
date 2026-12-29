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
    rivals: array<vec4<f32>, 6>, // Shooting stars: [start_az (-1.2..1.2), start_elev (0.22..0.68), age_01 (<0=inactive), dir_sign]
}

const TAU: f32 = 6.28318530718;

fn ihash2(ix: i32, iy: i32) -> f32 {
    var n = u32(ix) * 1597334677u ^ u32(iy) * 3812015801u;
    n = n ^ (n >> 16u);
    n = n * 2654435769u;
    n = n ^ (n >> 16u);
    return f32(n & 0x00FFFFFFu) / f32(0x01000000);
}

fn s_noise2d(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = ihash2(i.x,     i.y);
    let b = ihash2(i.x + 1, i.y);
    let c = ihash2(i.x,     i.y + 1);
    let d = ihash2(i.x + 1, i.y + 1);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sample_spec_bin(bin_idx: u32) -> f32 {
    let b = min(bin_idx, 1023u);
    return clamp(audio.spectrum[b / 4u][b % 4u] / 100.0, 0.0, 1.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Reconstruct 3D world ray per pixel from active CameraUniforms (supports hover & roll)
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

    let sub_bass   = clamp(racer.audio_bands.x, 0.0, 1.5);
    let kick       = clamp(racer.audio_bands.y, 0.0, 1.5);
    let mid_env    = clamp(racer.audio_bands.z, 0.0, 1.5);
    let treble     = clamp(racer.audio_bands.w, 0.0, 1.5);
    let stereo_l   = clamp(racer.stereo_bpm.x, 0.0, 1.5);
    let stereo_r   = clamp(racer.stereo_bpm.y, 0.0, 1.5);
    let cam_z      = racer.track_motion.x;
    let shockwave  = clamp(racer.track_motion.z, 0.0, 1.0);
    let lightning  = clamp(racer.track_motion.w, 0.0, 1.0);
    let aurora_ph  = racer.car_wheels.x;
    let godray_e   = clamp(racer.car_wheels.y, 0.0, 1.5);
    let t          = racer.flags.x;
    let is_eclipse = racer.flags.y > 0.5;

    let elev = rd.y;
    let az = atan2(rd.x, rd.z);
    let horiz_dir = normalize(vec2<f32>(rd.x, rd.z) + vec2<f32>(0.0, 1e-5));
    let forward_align = clamp(horiz_dir.y * 0.5 + 0.5, 0.0, 1.0);

    // Centerpiece sun / eclipse anchored above the highway vanishing point (+Z)
    let sun_dir = normalize(vec3<f32>(0.0, 0.165, 1.0));
    let sun_radius = 0.175;
    let sun_dist = length(rd - sun_dir);
    let in_front_hemi = dot(rd, sun_dir) > 0.0;
    let inside_disc = in_front_hemi && (sun_dist < sun_radius);

    // =========================================================================
    // 1. LIVING TWILIGHT / ECLIPSE SKY GRADIENT (Linear HDR)
    // =========================================================================
    let zenith_col = select(
        vec3<f32>(0.005, 0.003, 0.022), // Deep twilight midnight indigo
        vec3<f32>(0.002, 0.002, 0.012), // Deep eclipse obsidian void
        is_eclipse,
    );
    let mid_col = select(
        vec3<f32>(0.036, 0.007, 0.082), // Deep royal violet
        vec3<f32>(0.009, 0.008, 0.038), // Deep storm indigo
        is_eclipse,
    );
    let horizon_col = select(
        mix(vec3<f32>(0.038, 0.010, 0.072), vec3<f32>(0.24, 0.042, 0.14), pow(forward_align, 1.8)),
        mix(vec3<f32>(0.009, 0.007, 0.028), vec3<f32>(0.032, 0.018, 0.095), pow(forward_align, 1.8)),
        is_eclipse,
    );

    var sky_col = mix(horizon_col, mid_col, smoothstep(0.0, 0.22, max(elev, 0.0)));
    sky_col = mix(sky_col, zenith_col, smoothstep(0.16, 0.54, max(elev, 0.0)));

    // Warm horizon glow lip in OutRunTwilight (tightly contained)
    if (!is_eclipse) {
        let lip = exp(-pow(max(elev + 0.005, 0.0) / 0.055, 2.0));
        sky_col += vec3<f32>(0.28, 0.065, 0.10) * lip * pow(forward_align, 2.4) * (0.55 + sub_bass * 0.14);
    }

    // Subtle below-horizon match to distant highway fog
    if (elev < -0.02) {
        let sub_c = mix(horizon_col * 0.65, zenith_col, smoothstep_r(-0.02, -0.22, elev));
        sky_col = mix(sky_col, sub_c, smoothstep_r(-0.02, -0.07, elev));
    }

    // =========================================================================
    // 2. SPHERICAL STARFIELD (Masked Strictly Outside Sun / Eclipse Disc)
    // =========================================================================
    if (elev > 0.04 && !inside_disc) {
        let az_u = az / TAU + 0.5;
        let star_uv = vec2<f32>(az_u * 360.0, elev * 140.0);
        let cell = vec2<i32>(floor(star_uv));
        let rnd = ihash2(cell.x, cell.y);
        if (rnd > 0.945) {
            let local = fract(star_uv) - vec2<f32>(0.5);
            let off = vec2<f32>(ihash2(cell.x + 19, cell.y - 7), ihash2(cell.x - 13, cell.y + 31)) - 0.5;
            let d = length(local - off * 0.55);
            let twinkle = 0.55 + 0.45 * sin(t * 3.4 + rnd * 48.0);
            let mask = smoothstep_r(0.18, 0.0, d) * smoothstep(0.04, 0.18, elev) * smoothstep_r(0.90, 0.55, abs(elev));
            let tint = select(
                mix(vec3<f32>(0.82, 0.92, 1.0), vec3<f32>(1.0, 0.72, 0.94), fract(rnd * 23.1)),
                mix(vec3<f32>(0.55, 0.95, 1.0), vec3<f32>(0.78, 0.58, 1.0), fract(rnd * 23.1)),
                is_eclipse,
            );
            sky_col += tint * mask * twinkle * (0.65 + treble * 1.10);
        }
    }

    // =========================================================================
    // 3. AUDIO-REACTIVE STEREO AURORA CURTAINS (Upper Sky)
    // =========================================================================
    if (elev > 0.10 && elev < 0.62) {
        let aur_env = smoothstep(0.10, 0.24, elev) * smoothstep_r(0.62, 0.34, elev);
        let side_stereo = select(stereo_l, stereo_r, rd.x > 0.0);
        let wave1 = sin(az * 3.6 + aurora_ph * 0.55 + s_noise2d(vec2<f32>(az * 2.2, aurora_ph * 0.15)) * 2.8);
        let wave2 = sin(az * 5.8 - aurora_ph * 0.42 + s_noise2d(vec2<f32>(az * 3.4 + 4.0, aurora_ph * 0.12)) * 2.2);
        let band_y1 = 0.28 + wave1 * 0.065;
        let band_y2 = 0.34 + wave2 * 0.055;
        let dy1 = (elev - band_y1) / 0.048;
        let dy2 = (elev - band_y2) / 0.058;
        let curtain1 = exp(-dy1 * dy1) * (0.6 + 0.4 * sin(az * 16.0 - aurora_ph * 0.8));
        let curtain2 = exp(-dy2 * dy2) * (0.6 + 0.4 * cos(az * 12.0 + aurora_ph * 0.6));
        let aur_c1 = select(vec3<f32>(0.04, 0.88, 0.86), vec3<f32>(0.04, 0.94, 1.0), is_eclipse);
        let aur_c2 = select(vec3<f32>(0.86, 0.12, 0.72), vec3<f32>(0.58, 0.12, 1.0), is_eclipse);
        let aur_gain = (0.08 + mid_env * 0.11 + treble * 0.08 + side_stereo * 0.09) * select(1.0, 1.15, is_eclipse);
        sky_col += (aur_c1 * curtain1 + aur_c2 * curtain2) * aur_env * aur_gain;
    }

    // =========================================================================
    // 4. 3D PERSPECTIVE SCROLLING CLOUD DECK + SHEET LIGHTNING
    // =========================================================================
    if (elev > 0.03) {
        let plane_t = 34.0 / max(elev, 0.035);
        let hit_p = rd.xz * min(plane_t, 520.0);
        let cloud_uv = vec2<f32>(hit_p.x * 0.014, (hit_p.y + cam_z * 0.42) * 0.012);
        let c1 = s_noise2d(cloud_uv);
        let c2 = s_noise2d(cloud_uv * 2.15 + vec2<f32>(3.7, -2.1));
        let c3 = s_noise2d(cloud_uv * 4.30 + vec2<f32>(-1.9, 5.3));
        let cloud_d = c1 * 0.56 + c2 * 0.30 + c3 * 0.14;
        let cloud_fade = smoothstep(0.03, 0.13, elev) * smoothstep_r(0.75, 0.26, elev);
        let cloud_alpha = smoothstep(0.46, 0.74, cloud_d) * cloud_fade;

        let cloud_body = select(vec3<f32>(0.016, 0.006, 0.036), vec3<f32>(0.006, 0.005, 0.018), is_eclipse);
        let sun_scatter = exp(-sun_dist * 3.4) * smoothstep_r(0.68, 0.40, cloud_d);
        let under_lit = select(
            vec3<f32>(0.42, 0.10, 0.18) * sun_scatter * (0.38 + sub_bass * 0.14),
            vec3<f32>(0.05, 0.22, 0.48) * sun_scatter * (0.28 + sub_bass * 0.14),
            is_eclipse,
        );
        // Sheet lightning illumination inside clouds (bold in Eclipse, subtle accent in Twilight)
        let bolt_cell = smoothstep(0.58, 0.86, s_noise2d(cloud_uv * 1.6 + vec2<f32>(t * 0.3, 0.0)));
        let flash_col = select(vec3<f32>(0.78, 0.32, 0.96), vec3<f32>(0.18, 0.72, 1.0), is_eclipse);
        let flash_gain = select(0.16, 0.55, is_eclipse) * lightning * bolt_cell;

        sky_col = mix(sky_col, cloud_body, cloud_alpha * 0.82);
        sky_col += (under_lit + flash_col * flash_gain) * cloud_fade;
    }

    // =========================================================================
    // 5. RADIAL EQ SOLAR CORONA + SHOCKWAVE HALO RING
    // =========================================================================
    let sun_local = rd - sun_dir;
    let ang = atan2(sun_local.y, sun_local.x);
    let eq_norm = abs(ang) / 3.14159265;
    let eq_bin = u32(clamp(eq_norm * 191.0, 0.0, 191.0));
    let eq_val = sample_spec_bin(eq_bin);
    let outside_disc = smoothstep(sun_radius * 0.92, sun_radius * 1.02, sun_dist);

    if (in_front_hemi && sun_dist < 0.62) {
        let ray_len = sun_radius + 0.04 + eq_val * 0.14 + godray_e * 0.04;
        let ray_pattern = 0.55 + 0.45 * sin(ang * 24.0 + t * select(0.18, 0.45, is_eclipse));
        let corona_spike = smoothstep_r(ray_len, sun_radius, sun_dist) * outside_disc * ray_pattern;
        let corona_c = select(
            mix(vec3<f32>(1.0, 0.42, 0.12), vec3<f32>(0.98, 0.08, 0.52), eq_norm),
            mix(vec3<f32>(0.08, 0.92, 1.0), vec3<f32>(0.72, 0.12, 1.0), eq_norm),
            is_eclipse,
        );
        sky_col += corona_c * corona_spike * (0.18 + eq_val * 0.28 + sub_bass * 0.12);

        // Expanding translucent shockwave ring on kicks (restrained HDR)
        if (shockwave > 0.005 && shockwave < 0.995) {
            let ring_r = sun_radius + shockwave * 0.34;
            let ring_w = 0.009 + shockwave * 0.012;
            let dr = (sun_dist - ring_r) / ring_w;
            let ring_m = exp(-dr * dr) * (1.0 - shockwave);
            let ring_c = select(vec3<f32>(1.0, 0.20, 0.62), vec3<f32>(0.12, 0.90, 1.0), is_eclipse);
            sky_col += ring_c * ring_m * 0.38;
        }
    }

    // =========================================================================
    // 6. CENTERPIECE: OUTRUN STRIPED SUN  vs.  SOLAR ECLIPSE DIAMOND RING
    // =========================================================================
    if (inside_disc) {
        let rel_y = clamp((elev - (sun_dir.y - sun_radius)) / (sun_radius * 2.0), 0.0, 1.0);
        let disc_edge = smoothstep_r(sun_radius, sun_radius - 0.006, sun_dist);
        if (!is_eclipse) {
            // Bold 7 dark twilight scanline slits across lower 62% of sun
            let stripe_phase = fract(rel_y * 11.5);
            let blind_gap = mix(0.62, 0.14, smoothstep(0.05, 0.60, rel_y)) * (1.0 - kick * 0.04);
            let slit_mask = select(1.0, smoothstep(blind_gap - 0.042, blind_gap + 0.042, stripe_phase), rel_y < 0.62);

            let col_bot = vec3<f32>(1.18, 0.04, 0.36);
            let col_mid = vec3<f32>(1.38, 0.30, 0.06);
            let col_top = vec3<f32>(1.50, 0.92, 0.14);
            let sun_c = mix(mix(col_bot, col_mid, smoothstep(0.08, 0.48, rel_y)), col_top, smoothstep(0.46, 0.90, rel_y));
            let slit_bg = mix(vec3<f32>(0.018, 0.005, 0.042), horizon_col * 0.25, 0.30);
            let disc_col = mix(slit_bg, sun_c * (1.0 + sub_bass * 0.08 + kick * 0.06), slit_mask);
            sky_col = mix(sky_col, disc_col, disc_edge);
        } else {
            // Pitch-black eclipsed moon core with blazing thin inner rim
            let core_col = vec3<f32>(0.002, 0.002, 0.008);
            let inner_rim = smoothstep(sun_radius - 0.016, sun_radius - 0.002, sun_dist);
            let rim_col = vec3<f32>(0.18, 1.35, 1.85) * (1.0 + kick * 0.45);
            sky_col = mix(sky_col, core_col + rim_col * inner_rim, disc_edge);
        }
    }

    // Eclipse razor-sharp plasma ring & iconic upper-right diamond-ring flare
    if (is_eclipse && in_front_hemi) {
        let ring_d = abs(sun_dist - sun_radius);
        let plasma_ring = exp(-ring_d * 68.0);
        let swirl = 0.65 + 0.35 * sin(ang * 9.0 - t * 1.4 + sin(ang * 5.0 + t * 0.7) * 1.8);
        let corona_tight = exp(-max(sun_dist - sun_radius, 0.0) * 15.0) * outside_disc * swirl;
        sky_col += mix(vec3<f32>(0.08, 0.88, 1.35), vec3<f32>(0.72, 0.12, 1.25), 0.5 + 0.5 * sin(ang * 2.0 + t * 0.3)) * (plasma_ring * 0.95 + corona_tight * 0.32) * (1.0 + sub_bass * 0.22 + kick * 0.16);

        let diamond_dir = normalize(sun_dir + vec3<f32>(0.124, 0.124, 0.0));
        let dd = length(rd - diamond_dir);
        let diamond_core = exp(-dd * dd * 1400.0) * (1.85 + kick * 0.75);
        let diamond_cross = exp(-abs(rd.y - diamond_dir.y) * 120.0) * exp(-abs(rd.x - diamond_dir.x) * 11.0) * 0.48;
        sky_col += vec3<f32>(0.72, 0.94, 1.0) * (diamond_core + diamond_cross);
    } else if (!is_eclipse && in_front_hemi) {
        // Soft restrained outer sunset halo around Twilight sun
        let corona_w = exp(-sun_dist * 4.5) * outside_disc;
        sky_col += vec3<f32>(0.55, 0.08, 0.26) * corona_w * (0.14 + sub_bass * 0.09) * smoothstep(-0.02, 0.06, elev);
    }

    // =========================================================================
    // 7. 6 CPU-TRIGGERED SHOOTING STARS / COMETS (racer.rivals[0..6])
    // =========================================================================
    for (var i = 0; i < 6; i++) {
        let m = racer.rivals[i];
        let age = m.z;
        if (age >= 0.0 && age <= 1.0) {
            let dir_s = select(-1.0, 1.0, m.w >= 0.0);
            let head = vec2<f32>(m.x + dir_s * age * 0.65, m.y - age * 0.28);
            let tail = head - vec2<f32>(dir_s * 0.16, -0.068);
            let p_sky = vec2<f32>(az, elev);
            let seg = tail - head;
            let proj = clamp(dot(p_sky - head, seg) / max(dot(seg, seg), 1e-6), 0.0, 1.0);
            let closest = head + seg * proj;
            let d_m = length(p_sky - closest);
            let fade_age = sin(age * 3.14159265);
            let width = mix(0.0042, 0.0009, proj);
            let streak = smoothstep_r(width, 0.0, d_m) * (1.0 - proj) * fade_age;
            let m_col = select(vec3<f32>(1.0, 0.84, 0.96), vec3<f32>(0.45, 0.98, 1.0), is_eclipse);
            sky_col += m_col * streak * 2.8;
        }
    }

    return vec4<f32>(sky_col, 1.0);
}
