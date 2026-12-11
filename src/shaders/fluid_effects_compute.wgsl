// =====================================================
// RustTracker — Shared 2D Stable Fluids Effects Compute
// Reuses the 256x144 vel/press + 512x288 RK2 bicubic dye + 8192 particle pool:
//   Mode 1: Bioluminescent Waves (ID 20) — periodic ocean eddy & plankton wakes
//   Mode 2: Solar Flare (ID 7) — equatorial shear & magnetic sunspot convection
//   Mode 3: Midnight Storm (ID 16) — supercell wind shear & shockwave cloud churning
//   Mode 4: Acoustic Glass Water Chamber (ID 28) — subsurface cymatic ink & motes
// =====================================================

// INCLUDE: common

struct FluidScoreParams {
    sim_info: vec4<f32>,     // (dt, time_s, aspect_ratio, intensity_gate)
    audio_levels: vec4<f32>, // (bass, mids, treble, overall)
    mode_info: vec4<f32>,    // (scroll_phase, mode, intensity_gate, frame_seed)
    fluid_cfg: vec4<f32>,    // (vorticity, dye_decay, vel_decay, buoyancy)
    emitters: array<vec4<f32>, 16>,
    rungs: array<vec4<f32>, 16>,
}

struct FluidParticle {
    pos_life: vec4<f32>, // (x, y, life, max_life)
    col_meta: vec4<f32>, // (hue, energy, seed, active)
}

@group(0) @binding(0) var<uniform> params: FluidScoreParams;
@group(0) @binding(1) var<storage, read> vel_in: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> vel_out: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> press_in: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> press_out: array<vec4<f32>>;

@group(1) @binding(0) var<storage, read> dye_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> dye_out: array<vec4<f32>>;
@group(1) @binding(2) var<storage, read_write> particles: array<FluidParticle>;
@group(1) @binding(3) var<storage, read_write> sparkle_grid: array<atomic<u32>>;

const SIM_W: u32 = 256u;
const SIM_H: u32 = 144u;
const DYE_W: u32 = 512u;
const DYE_H: u32 = 288u;
const PARTICLE_COUNT: u32 = 8192u;
const TAU_F: f32 = 6.28318530;

// Shared 5-wave Gerstner spectrum for Mode 1 (Bioluminescent Waves)
const WAVE_KINEMATICS: array<vec4<f32>, 5> = array<vec4<f32>, 5>(
    vec4<f32>( 0.220000, -0.975500, 0.330694, 0.48),
    vec4<f32>(-0.420000, -0.907524, 0.502655, 0.64),
    vec4<f32>( 0.640000, -0.768375, 0.849079, 0.86),
    vec4<f32>(-0.760000, -0.649923, 1.365910, 1.12),
    vec4<f32>( 0.350000, -0.936750, 2.327106, 1.44)
);

const WAVE_AMPS: array<vec2<f32>, 5> = array<vec2<f32>, 5>(
    vec2<f32>(0.54, 0.72),
    vec2<f32>(0.34, 0.38),
    vec2<f32>(0.18, 0.16),
    vec2<f32>(0.095, 0.062),
    vec2<f32>(0.048, 0.020)
);

fn effect_mode() -> u32 {
    return u32(round(params.mode_info.y));
}

fn wrap_coord(v: i32, size: i32) -> i32 {
    let m = v % size;
    return select(m, m + size, m < 0);
}

fn sim_idx(x: i32, y: i32, mode: u32) -> u32 {
    let cx = select(clamp(x, 0, i32(SIM_W) - 1), wrap_coord(x, i32(SIM_W)), mode <= 3u);
    let cy = select(clamp(y, 0, i32(SIM_H) - 1), wrap_coord(y, i32(SIM_H)), mode == 1u);
    return u32(cy) * SIM_W + u32(cx);
}

fn sample_vel_bilinear(p: vec2<f32>, mode: u32) -> vec2<f32> {
    var cx = p.x - 0.5;
    var cy = p.y - 0.5;
    if (mode > 3u) {
        cx = clamp(cx, 0.0, f32(SIM_W) - 1.001);
    }
    if (mode != 1u) {
        cy = clamp(cy, 0.0, f32(SIM_H) - 1.001);
    }
    let x0 = i32(floor(cx));
    let y0 = i32(floor(cy));
    let fx = cx - f32(x0);
    let fy = cy - f32(y0);

    let v00 = vel_in[sim_idx(x0, y0, mode)].xy;
    let v10 = vel_in[sim_idx(x0 + 1, y0, mode)].xy;
    let v01 = vel_in[sim_idx(x0, y0 + 1, mode)].xy;
    let v11 = vel_in[sim_idx(x0 + 1, y0 + 1, mode)].xy;

    return mix(mix(v00, v10, fx), mix(v01, v11, fx), fy);
}

fn dye_at(x: i32, y: i32, mode: u32) -> vec4<f32> {
    let cx = select(clamp(x, 0, i32(DYE_W) - 1), wrap_coord(x, i32(DYE_W)), mode <= 3u);
    let cy = select(clamp(y, 0, i32(DYE_H) - 1), wrap_coord(y, i32(DYE_H)), mode == 1u);
    return dye_in[u32(cy) * DYE_W + u32(cx)];
}

fn eval_dye_row(ix: i32, iy: i32, wx: vec4<f32>, mode: u32) -> vec4<f32> {
    return dye_at(ix - 1, iy, mode) * wx.x
        + dye_at(ix, iy, mode) * wx.y
        + dye_at(ix + 1, iy, mode) * wx.z
        + dye_at(ix + 2, iy, mode) * wx.w;
}

fn sample_dye_bicubic_clamped(p: vec2<f32>, mode: u32) -> vec4<f32> {
    var cx = p.x - 0.5;
    var cy = p.y - 0.5;
    if (mode > 3u) {
        cx = clamp(cx, 0.0, f32(DYE_W) - 1.001);
    }
    if (mode != 1u) {
        cy = clamp(cy, 0.0, f32(DYE_H) - 1.001);
    }
    let ix = i32(floor(cx));
    let iy = i32(floor(cy));
    let fx = cx - f32(ix);
    let fy = cy - f32(iy);

    let wx = catmull_rom_w(fx);
    let wy = catmull_rom_w(fy);

    let sum = eval_dye_row(ix, iy - 1, wx, mode) * wy.x
        + eval_dye_row(ix, iy, wx, mode) * wy.y
        + eval_dye_row(ix, iy + 1, wx, mode) * wy.z
        + eval_dye_row(ix, iy + 2, wx, mode) * wy.w;

    let d00 = dye_at(ix, iy, mode);
    let d10 = dye_at(ix + 1, iy, mode);
    let d01 = dye_at(ix, iy + 1, mode);
    let d11 = dye_at(ix + 1, iy + 1, mode);
    let d_min = min(min(d00, d10), min(d01, d11));
    let d_max = max(max(d00, d10), max(d01, d11));
    return clamp(sum, d_min, d_max);
}

fn eval_gerstner_folding(xz_world: vec2<f32>, time: f32, amp_scale: f32, qa_scale: f32) -> vec3<f32> {
    var disp_xz = vec2<f32>(0.0);
    for (var i = 0u; i < 5u; i = i + 1u) {
        let kin = WAVE_KINEMATICS[i];
        let amp = WAVE_AMPS[i];
        let theta = kin.z * dot(kin.xy, xz_world) - kin.w * time;
        disp_xz += kin.xy * (amp.y * qa_scale * cos(theta));
    }
    let x0 = xz_world - disp_xz;
    var tx = 1.0;
    var tz = 0.0;
    var bz = 1.0;
    var vel_xz = vec2<f32>(0.0);
    for (var i = 0u; i < 5u; i = i + 1u) {
        let kin = WAVE_KINEMATICS[i];
        let amp = WAVE_AMPS[i];
        let dir = kin.xy;
        let k = kin.z;
        let w = kin.w;
        let theta = k * dot(dir, x0) - w * time;
        let sin_t = sin(theta);
        let qa = amp.y * qa_scale;
        let k_qa = k * qa;
        tx -= k_qa * dir.x * dir.x * sin_t;
        tz -= k_qa * dir.x * dir.y * sin_t;
        bz -= k_qa * dir.y * dir.y * sin_t;
        vel_xz += dir * (qa * w * 2.88 * sin_t);
    }
    let jacobian = tx * bz - tz * tz;
    let folding = clamp((1.0 - jacobian) * 1.15, 0.0, 1.0);
    return vec3<f32>(vel_xz.x, vel_xz.y, folding);
}

fn cymatic_ink_color(t_in: f32) -> vec3<f32> {
    let t = clamp(t_in, 0.0, 1.0);
    let c0 = vec3<f32>(0.04, 0.86, 1.05);
    let c1 = vec3<f32>(0.10, 0.48, 1.18);
    let c2 = vec3<f32>(0.48, 0.28, 1.15);
    let c3 = vec3<f32>(1.05, 0.72, 0.24);
    if (t < 0.33) {
        return mix(c0, c1, t / 0.33);
    } else if (t < 0.66) {
        return mix(c1, c2, (t - 0.33) / 0.33);
    }
    return mix(c2, c3, (t - 0.66) / 0.34);
}

@compute @workgroup_size(16, 16, 1)
fn cs_advect_vel_forces(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    let mode = effect_mode();
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;

    let dt = clamp(params.sim_info.x, 0.004, 0.025);
    let decay_exp = dt * 60.0;
    let time_s = params.sim_info.y;
    let bass = params.audio_levels.x;
    let mids = params.audio_levels.y;
    let treble = params.audio_levels.z;
    let overall = params.audio_levels.w;

    let pos = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
    let uv = pos / vec2<f32>(f32(SIM_W), f32(SIM_H));

    let v0 = sample_vel_bilinear(pos, mode);
    let mid = pos - 0.5 * dt * v0;
    let v_mid = sample_vel_bilinear(mid, mode);
    var v = sample_vel_bilinear(pos - dt * v_mid, mode) * pow(params.fluid_cfg.z, decay_exp);

    // Vorticity confinement shared across all effect modes
    let c_c = vel_in[idx].z;
    let c_l = vel_in[sim_idx(ix - 1, iy, mode)].z;
    let c_r = vel_in[sim_idx(ix + 1, iy, mode)].z;
    let c_d = vel_in[sim_idx(ix, iy - 1, mode)].z;
    let c_u = vel_in[sim_idx(ix, iy + 1, mode)].z;
    let grad = vec2<f32>(abs(c_r) - abs(c_l), abs(c_u) - abs(c_d)) * 0.5;
    let grad_len = length(grad);
    if (grad_len > 1e-4) {
        let n = grad / grad_len;
        var vort_force = vec2<f32>(n.y * c_c, -n.x * c_c) * params.fluid_cfg.x * 26.0;
        let vf_len = length(vort_force);
        if (vf_len > 185.0) {
            vort_force = vort_force * (185.0 / vf_len);
        }
        v += vort_force * dt;
    }

    if (mode == 1u) {
        // Mode 1: Bioluminescent Ocean Surface Eddies (world x in [-24, 24], z in [-11, 46])
        let world_x = (uv.x * 2.0 - 1.0) * 24.0;
        let world_z = mix(-11.0, 46.0, uv.y);
        let amp_scale = min(1.0 + bass * 0.28 + mids * 0.08, 1.42);
        let qa_scale = min(1.0 + bass * 0.16, 1.20);
        let surf = eval_gerstner_folding(vec2<f32>(world_x, world_z), time_s, amp_scale, qa_scale);

        // Breaking crests inject tangential shear & counter-rotating vortex currents
        let shear_ang = world_x * 0.35 - world_z * 0.25 + time_s * 0.9;
        let crest_swirl = vec2<f32>(cos(shear_ang), sin(shear_ang)) * (surf.z * 26.0 + 4.0);
        v += (vec2<f32>(surf.x * 2.8, surf.y * 2.8) + crest_swirl) * dt;

        // 16 spatial audio onset jets stir rotating surface wakes
        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.05) {
                let cx = em.x * f32(SIM_W);
                let cy = fract(f32(i) * 0.3819 + 0.17) * f32(SIM_H);
                var dx = pos.x - cx;
                if (dx > f32(SIM_W) * 0.5) { dx -= f32(SIM_W); }
                if (dx < -f32(SIM_W) * 0.5) { dx += f32(SIM_W); }
                var dy = pos.y - cy;
                if (dy > f32(SIM_H) * 0.5) { dy -= f32(SIM_H); }
                if (dy < -f32(SIM_H) * 0.5) { dy += f32(SIM_H); }
                let d2 = dx * dx + dy * dy;
                if (d2 < 240.0) {
                    let w = exp(-d2 / 55.0);
                    let spin = select(-1.0, 1.0, (i & 1u) == 0u);
                    let tang = vec2<f32>(-dy, dx) * spin * 0.35;
                    v += (tang + vec2<f32>(em.z * 16.0, -14.0)) * w * (em.y + em.w) * dt * 8.5;
                }
            }
        }
    } else if (mode == 2u) {
        // Mode 2: Solar Photosphere — equatorial differential rotation + magnetic convection
        let lat = (uv.y - 0.5) * 3.14159265;
        let lon = uv.x * TAU_F;
        let cos_lat = cos(lat);
        let diff_rot = (cos_lat * cos_lat - 0.32) * 42.0;
        let conv_cell = vec2<f32>(
            sin(lon * 6.0 + time_s * 0.9) * cos(lat * 5.0) + 0.55 * sin(lon * 13.0 - time_s * 1.4) * sin(lat * 9.0),
            cos(lon * 5.0 - time_s * 0.7) * sin(lat * 6.0) + 0.55 * cos(lon * 11.0 + time_s * 1.2) * cos(lat * 10.0)
        ) * (22.0 + overall * 22.0);
        v += (vec2<f32>(diff_rot, 0.0) + conv_cell) * dt;

        // Magnetic active-region eddies along mid-latitude solar belts
        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.03) {
                let cx = fract(em.x + time_s * 0.045) * f32(SIM_W);
                let belt_sign = select(-1.0, 1.0, (i & 1u) == 0u);
                let cy = (0.5 + belt_sign * (0.04 + 0.24 * fract(f32(i) * 0.618))) * f32(SIM_H);
                var dx = pos.x - cx;
                if (dx > f32(SIM_W) * 0.5) { dx -= f32(SIM_W); }
                if (dx < -f32(SIM_W) * 0.5) { dx += f32(SIM_W); }
                let dy = pos.y - cy;
                let d2 = dx * dx + dy * dy;
                if (d2 < 260.0) {
                    let w = exp(-d2 / 48.0);
                    let tang = vec2<f32>(-dy, dx) * belt_sign * 0.45;
                    let shear_jet = vec2<f32>(em.z * 26.0, belt_sign * 12.0);
                    v += (tang * 14.0 + shear_jet) * w * (0.6 + em.y + em.w) * dt;
                }
            }
        }
        if (gid.y == 0u || gid.y == SIM_H - 1u) {
            v.y = 0.0;
        }
    } else if (mode == 3u) {
        // Mode 3: Midnight Storm Cumulonimbus — supercell wind shear + thunderhead shockwaves
        let jet_shear = 12.0 + 18.0 * uv.y + bass * 8.0;
        let updraft = sin(uv.x * TAU_F * 3.0 + time_s * 0.45) * 6.5;
        v += vec2<f32>(jet_shear, updraft) * dt;

        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.04) {
                let cx = em.x * f32(SIM_W);
                let cy = (0.28 + 0.48 * fract(f32(i) * 0.371)) * f32(SIM_H);
                var dx = pos.x - cx;
                if (dx > f32(SIM_W) * 0.5) { dx -= f32(SIM_W); }
                if (dx < -f32(SIM_W) * 0.5) { dx += f32(SIM_W); }
                let dy = pos.y - cy;
                let d2 = dx * dx + dy * dy;
                if (d2 < 320.0) {
                    let w = exp(-d2 / 64.0);
                    let r_len = max(sqrt(d2), 1.0);
                    let radial = vec2<f32>(dx, dy) / r_len;
                    let spin = select(-1.0, 1.0, (i & 1u) == 0u);
                    let swirl = vec2<f32>(-dy, dx) * spin * 0.32;
                    let shock = radial * (em.w * 28.0 + em.y * 8.0);
                    v += (shock + swirl * (0.6 + em.y)) * w * dt * 8.5;
                }
            }
        }
        if (gid.y == 0u || gid.y == SIM_H - 1u) {
            v.y = 0.0;
        }
    } else {
        // Mode 4: Acoustic Glass Water Subsurface — cymatic radial fountain & harmonic vortices
        let p_world = (uv * 2.0 - 1.0) * 6.4;
        let r2 = dot(p_world, p_world);
        let r = sqrt(max(r2, 1e-4));
        let dir = p_world / r;
        let tang = vec2<f32>(-dir.y, dir.x);
        let cym_ang = atan2(p_world.y, p_world.x);
        let cym_wave = cos(cym_ang * 4.0 + time_s * 1.6) * (0.8 + mids * 1.4)
                     + sin(cym_ang * 6.0 - time_s * 2.2) * (0.4 + treble * 1.1);
        let radial_jet = dir * ((10.0 + bass * 28.0) * exp(-r2 * 0.25) + cym_wave * 6.0 * exp(-r2 * 0.08));
        let swirl_jet = tang * (12.0 + bass * 16.0) * exp(-r2 * 0.14);
        v += (radial_jet + swirl_jet) * dt;

        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.04) {
                let ang = (f32(i) / 16.0) * TAU_F + time_s * 0.18;
                let ring_r = 0.22 + 0.16 * (em.y * 0.6);
                let cx = (0.5 + cos(ang) * ring_r) * f32(SIM_W);
                let cy = (0.5 + sin(ang) * ring_r) * f32(SIM_H);
                let dx = pos.x - cx;
                let dy = pos.y - cy;
                let d2 = dx * dx + dy * dy;
                if (d2 < 200.0) {
                    let w = exp(-d2 / 42.0);
                    let spin = select(-1.0, 1.0, (i & 1u) == 0u);
                    v += (vec2<f32>(-dy, dx) * spin * 0.45 + vec2<f32>(cos(ang), sin(ang)) * 12.0) * w * (em.y + em.w) * dt * 8.0;
                }
            }
        }
        if (gid.x == 0u || gid.x == SIM_W - 1u) { v.x = 0.0; }
        if (gid.y == 0u || gid.y == SIM_H - 1u) { v.y = 0.0; }
    }

    vel_out[idx] = safe_vec4(vec4<f32>(v.x, v.y, c_c, length(v)), 110.0);
}

@compute @workgroup_size(16, 16, 1)
fn cs_divergence(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    let mode = effect_mode();
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;

    let v_c = vel_in[idx].xy;
    var v_l = vel_in[sim_idx(ix - 1, iy, mode)].xy;
    var v_r = vel_in[sim_idx(ix + 1, iy, mode)].xy;
    var v_d = vel_in[sim_idx(ix, iy - 1, mode)].xy;
    var v_u = vel_in[sim_idx(ix, iy + 1, mode)].xy;

    if (mode > 3u) {
        if (gid.x == 0u) { v_l.x = -v_c.x; }
        else if (gid.x == SIM_W - 1u) { v_r.x = -v_c.x; }
    }
    if (mode != 1u) {
        if (gid.y == 0u) { v_d.y = -v_c.y; }
        else if (gid.y == SIM_H - 1u) { v_u.y = -v_c.y; }
    }

    let div = 0.5 * ((v_r.x - v_l.x) + (v_u.y - v_d.y));
    let p_warm = press_out[idx].x * 0.72;
    press_out[idx] = vec4<f32>(safe_f32(p_warm, 80.0), safe_f32(div, 80.0), 0.0, 0.0);
}

fn pressure_sor_step(gid: vec3<u32>, parity: u32) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    if (((gid.x + gid.y) & 1u) != parity) {
        return;
    }
    let mode = effect_mode();
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;
    let cur = press_out[idx];

    let p_l = press_out[sim_idx(ix - 1, iy, mode)].x;
    let p_r = press_out[sim_idx(ix + 1, iy, mode)].x;
    let p_d = press_out[sim_idx(ix, iy - 1, mode)].x;
    let p_u = press_out[sim_idx(ix, iy + 1, mode)].x;

    let p_gs = 0.25 * (p_l + p_r + p_d + p_u - cur.y);
    let p_new = mix(cur.x, p_gs, 1.62);
    press_out[idx] = vec4<f32>(safe_f32(p_new, 80.0), cur.y, 0.0, 0.0);
}

@compute @workgroup_size(16, 16, 1)
fn cs_pressure_red(@builtin(global_invocation_id) gid: vec3<u32>) {
    pressure_sor_step(gid, 0u);
}

@compute @workgroup_size(16, 16, 1)
fn cs_pressure_black(@builtin(global_invocation_id) gid: vec3<u32>) {
    pressure_sor_step(gid, 1u);
}

@compute @workgroup_size(16, 16, 1)
fn cs_project_and_curl(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    let mode = effect_mode();
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;

    var v = vel_in[idx].xy;
    let p_l = press_in[sim_idx(ix - 1, iy, mode)].x;
    let p_r = press_in[sim_idx(ix + 1, iy, mode)].x;
    let p_d = press_in[sim_idx(ix, iy - 1, mode)].x;
    let p_u = press_in[sim_idx(ix, iy + 1, mode)].x;

    v.x -= 0.5 * (p_r - p_l);
    v.y -= 0.5 * (p_u - p_d);

    if (mode > 3u && (gid.x == 0u || gid.x == SIM_W - 1u)) {
        v.x = 0.0;
    }
    if (mode != 1u && (gid.y == 0u || gid.y == SIM_H - 1u)) {
        v.y = 0.0;
    }

    let vl_y = vel_in[sim_idx(ix - 1, iy, mode)].y;
    let vr_y = vel_in[sim_idx(ix + 1, iy, mode)].y;
    let vd_x = vel_in[sim_idx(ix, iy - 1, mode)].x;
    let vu_x = vel_in[sim_idx(ix, iy + 1, mode)].x;
    let curl = 0.5 * ((vr_y - vl_y) - (vu_x - vd_x));

    vel_out[idx] = safe_vec4(vec4<f32>(v.x, v.y, curl, length(v)), 110.0);
}

@compute @workgroup_size(16, 16, 1)
fn cs_advect_dye(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= DYE_W || gid.y >= DYE_H) {
        return;
    }
    let mode = effect_mode();
    let idx = gid.y * DYE_W + gid.x;
    atomicStore(&sparkle_grid[idx], 0u);

    let dt = clamp(params.sim_info.x, 0.004, 0.025);
    let decay_exp = dt * 60.0;
    let time_s = params.sim_info.y;
    let bass = params.audio_levels.x;
    let mids = params.audio_levels.y;

    let pos_dye = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
    let pos_vel = pos_dye * 0.5;
    let uv = pos_dye / vec2<f32>(f32(DYE_W), f32(DYE_H));

    let v0 = sample_vel_bilinear(pos_vel, mode) * 2.0;
    let mid_dye = pos_dye - 0.5 * dt * v0;
    let v_mid = sample_vel_bilinear(mid_dye * 0.5, mode) * 2.0;
    let back_dye = pos_dye - dt * v_mid;

    var dye = max(sample_dye_bicubic_clamped(back_dye, mode), vec4<f32>(0.0));
    dye *= pow(params.fluid_cfg.y, decay_exp);

    if (mode == 1u) {
        // Mode 1: Bioluminescent Dinoflagellate Wakes (glow, foam, cyan_shift, density)
        let world_x = (uv.x * 2.0 - 1.0) * 24.0;
        let world_z = mix(-11.0, 46.0, uv.y);
        let amp_scale = min(1.0 + bass * 0.28 + mids * 0.08, 1.42);
        let qa_scale = min(1.0 + bass * 0.16, 1.20);
        let surf = eval_gerstner_folding(vec2<f32>(world_x, world_z), time_s, amp_scale, qa_scale);
        let fold = surf.z;
        if (fold > 0.20) {
            let add_g = (fold - 0.20) * (0.16 + bass * 0.24) * decay_exp;
            dye.x = min(dye.x + add_g, 1.8);
            dye.y = min(dye.y + add_g * 0.85, 1.6);
            dye.w = min(dye.w + add_g, 1.8);
        }
        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.06) {
                let cx = em.x * f32(DYE_W);
                let cy = fract(f32(i) * 0.3819 + 0.17) * f32(DYE_H);
                var dx = pos_dye.x - cx;
                if (dx > f32(DYE_W) * 0.5) { dx -= f32(DYE_W); }
                if (dx < -f32(DYE_W) * 0.5) { dx += f32(DYE_W); }
                var dy = pos_dye.y - cy;
                if (dy > f32(DYE_H) * 0.5) { dy -= f32(DYE_H); }
                if (dy < -f32(DYE_H) * 0.5) { dy += f32(DYE_H); }
                let d2 = dx * dx + dy * dy;
                if (d2 < 320.0) {
                    let w = exp(-d2 / 65.0);
                    let add_e = (em.y * 0.06 + em.w * 0.16) * w * decay_exp;
                    dye.x = min(dye.x + add_e, 1.8);
                    dye.z = min(dye.z + add_e * 0.9, 1.4);
                    dye.w = min(dye.w + add_e, 1.8);
                }
            }
        }
    } else if (mode == 2u) {
        // Mode 2: Solar Photosphere Convection (plasma_heat, sunspot_flux, flare_ridge, granulation)
        let lat = (uv.y - 0.5) * 3.14159265;
        let lon = uv.x * TAU_F;
        let gran = 0.5 + 0.5 * sin(lon * 14.0 + sin(lat * 10.0 + time_s * 0.8)) * cos(lat * 12.0 - time_s * 0.6);
        let ambient_heat = (0.34 + 0.22 * gran) * cos(lat) * cos(lat);
        dye.x = mix(dye.x, max(dye.x, ambient_heat), 0.12 * decay_exp);
        dye.w = mix(dye.w, gran, 0.25 * decay_exp);

        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.03) {
                let cx = fract(em.x + time_s * 0.045) * f32(DYE_W);
                let belt_sign = select(-1.0, 1.0, (i & 1u) == 0u);
                let cy = (0.5 + belt_sign * (0.04 + 0.24 * fract(f32(i) * 0.618))) * f32(DYE_H);
                var dx = pos_dye.x - cx;
                if (dx > f32(DYE_W) * 0.5) { dx -= f32(DYE_W); }
                if (dx < -f32(DYE_W) * 0.5) { dx += f32(DYE_W); }
                let dy = pos_dye.y - cy;
                let d2 = dx * dx + dy * dy;
                if (d2 < 180.0) {
                    let w = exp(-d2 / 26.0);
                    let ring = exp(-pow(sqrt(d2) - 6.0, 2.0) / 8.5);
                    dye.x = min(dye.x + (em.y * 0.036 + em.w * 0.068) * ring * decay_exp, 1.15);
                    dye.y = min(dye.y + em.y * 0.045 * exp(-d2 / 14.0) * decay_exp, 1.05);
                    dye.z = min(dye.z + (em.y * 0.025 + em.w * 0.055) * w * decay_exp, 0.95);
                }
            }
        }
    } else if (mode == 3u) {
        // Mode 3: Midnight Storm Cumulonimbus (cloud_density, anvil_dome, charge_glow, turbulence)
        let billow = 0.5 + 0.5 * sin(uv.x * TAU_F * 5.0 + sin(uv.y * 9.0 + time_s * 0.25)) * cos(uv.y * 8.0 - time_s * 0.18);
        let base_deck = 0.36 + 0.24 * billow;
        dye.x = mix(dye.x, max(dye.x, base_deck), 0.10 * decay_exp);
        dye.w = mix(dye.w, billow, 0.18 * decay_exp);

        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.04) {
                let cx = em.x * f32(DYE_W);
                let cy = (0.28 + 0.48 * fract(f32(i) * 0.371)) * f32(DYE_H);
                var dx = pos_dye.x - cx;
                if (dx > f32(DYE_W) * 0.5) { dx -= f32(DYE_W); }
                if (dx < -f32(DYE_W) * 0.5) { dx += f32(DYE_W); }
                let dy = pos_dye.y - cy;
                let d2 = dx * dx + dy * dy;
                if (d2 < 480.0) {
                    let w = exp(-d2 / 95.0);
                    dye.x = min(dye.x + em.y * 0.08 * w * decay_exp, 1.4);
                    dye.y = min(dye.y + (em.y * 0.10 + em.w * 0.16) * w * decay_exp, 1.5);
                    dye.z = min(dye.z + em.w * 0.26 * w * decay_exp, 1.6);
                }
            }
        }
    } else {
        // Mode 4: Acoustic Glass Water Subsurface (rgb cymatic ink + alpha density)
        let p_world = (uv * 2.0 - 1.0) * 6.4;
        let r2 = dot(p_world, p_world);
        if (r2 < 2.2) {
            let w_core = exp(-r2 * 2.6);
            let add_d = (0.04 + bass * 0.14) * w_core * decay_exp;
            let col = cymatic_ink_color(0.15 + 0.25 * sin(time_s * 0.8));
            let new_d = min(dye.a + add_d, 1.7);
            let cur_col = select(col, dye.rgb / max(dye.a, 1e-4), dye.a > 0.002);
            let blended = mix(cur_col, col, clamp(add_d / max(new_d, 1e-4), 0.0, 1.0));
            dye = vec4<f32>(blended * new_d, new_d);
        }
        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.04) {
                let ang = (f32(i) / 16.0) * TAU_F + time_s * 0.18;
                let ring_r = 0.22 + 0.16 * (em.y * 0.6);
                let cx = (0.5 + cos(ang) * ring_r) * f32(DYE_W);
                let cy = (0.5 + sin(ang) * ring_r) * f32(DYE_H);
                let dx = pos_dye.x - cx;
                let dy = pos_dye.y - cy;
                let d2 = dx * dx + dy * dy;
                if (d2 < 280.0) {
                    let w = exp(-d2 / 55.0);
                    let add_d = (em.y * 0.08 + em.w * 0.16) * w * decay_exp;
                    let col = cymatic_ink_color(f32(i) / 15.0);
                    let new_d = min(dye.a + add_d, 1.7);
                    let cur_col = select(col, dye.rgb / max(dye.a, 1e-4), dye.a > 0.002);
                    let blended = mix(cur_col, col, clamp(add_d / max(new_d, 1e-4), 0.0, 1.0));
                    dye = vec4<f32>(blended * new_d, new_d);
                }
            }
        }
    }

    dye_out[idx] = safe_vec4(max(dye, vec4<f32>(0.0)), 2.0);
}

@compute @workgroup_size(256, 1, 1)
fn cs_step_particles(@builtin(global_invocation_id) gid: vec3<u32>) {
    let pid = gid.x;
    if (pid >= PARTICLE_COUNT) {
        return;
    }

    let mode = effect_mode();
    let dt = clamp(params.sim_info.x, 0.004, 0.025);
    let decay_exp = dt * 60.0;
    let time_s = params.sim_info.y;
    let frame_seed = u32(params.mode_info.w);
    var p = particles[pid];

    var pos = p.pos_life.xy;
    var life = p.pos_life.z;
    var max_life = max(p.pos_life.w, 0.1);
    var hue = p.col_meta.x;
    var energy = p.col_meta.y;
    let seed = p.col_meta.z;

    let out_of_bounds = pos.x < 0.0 || pos.x >= f32(DYE_W) || pos.y < 0.0 || pos.y >= f32(DYE_H);
    if (life <= 0.0 || out_of_bounds) {
        let h0 = pcg_hash_common(pid ^ (frame_seed * 1664525u + 1013904223u));
        let h1 = pcg_hash_common(h0 + 0x9E3779B9u);
        let h2 = pcg_hash_common(h1 + 0x85EBCA6Bu);
        let r0 = f32(h0 & 0x00FFFFFFu) / f32(0x01000000);
        let r1 = f32(h1 & 0x00FFFFFFu) / f32(0x01000000);
        let r2 = f32(h2 & 0x00FFFFFFu) / f32(0x01000000);

        let em_idx = h0 % 16u;
        let em = params.emitters[em_idx];
        if (em.y > 0.04 && r0 < clamp((em.y * 0.10 + em.w * 0.15) * decay_exp, 0.005, 0.22)) {
            if (mode == 2u) {
                let belt_sign = select(-1.0, 1.0, (em_idx & 1u) == 0u);
                pos = vec2<f32>(
                    fract(em.x + (r1 - 0.5) * 0.06) * f32(DYE_W),
                    clamp((0.5 + belt_sign * (0.14 + 0.10 * fract(f32(em_idx) * 0.618)) + (r2 - 0.5) * 0.08) * f32(DYE_H), 4.0, f32(DYE_H) - 5.0)
                );
            } else if (mode == 4u) {
                let ang = (f32(em_idx) / 16.0) * TAU_F + time_s * 0.18;
                let ring_r = 0.20 + r1 * 0.18;
                pos = vec2<f32>(
                    clamp((0.5 + cos(ang) * ring_r) * f32(DYE_W), 4.0, f32(DYE_W) - 5.0),
                    clamp((0.5 + sin(ang) * ring_r) * f32(DYE_H), 4.0, f32(DYE_H) - 5.0)
                );
            } else {
                pos = vec2<f32>(
                    fract(em.x + (r1 - 0.5) * 0.08) * f32(DYE_W),
                    clamp((0.15 + r2 * 0.70) * f32(DYE_H), 2.0, f32(DYE_H) - 3.0)
                );
            }
            max_life = 2.4 + r1 * 3.2;
            life = max_life;
            hue = f32(em_idx) / 15.0;
            energy = clamp(0.55 + em.y * 0.55 + em.w * 0.35, 0.0, 1.35);
        } else {
            p.pos_life = vec4<f32>(0.0, 0.0, 0.0, 1.0);
            particles[pid] = p;
            return;
        }
    } else {
        let v0 = sample_vel_bilinear(pos * 0.5, mode) * 2.0;
        let mid = pos + 0.5 * dt * v0;
        let v_mid = sample_vel_bilinear(mid * 0.5, mode) * 2.0;
        pos += v_mid * dt;
        if (mode <= 3u) {
            pos.x = fract(pos.x / f32(DYE_W)) * f32(DYE_W);
        }
        if (mode == 1u) {
            pos.y = fract(pos.y / f32(DYE_H)) * f32(DYE_H);
        }
        life -= dt;
    }

    p.pos_life = safe_vec4(vec4<f32>(pos.x, pos.y, max(life, 0.0), max_life), 1024.0);
    p.col_meta = vec4<f32>(hue, energy, seed, select(0.0, 1.0, life > 0.0));
    particles[pid] = p;

    if (life > 0.0 && pos.x >= 0.0 && pos.x < f32(DYE_W) && pos.y >= 0.0 && pos.y < f32(DYE_H)) {
        let age = 1.0 - clamp(life / max_life, 0.0, 1.0);
        let env = smoothstep(0.0, 0.15, age) * smoothstep_r(1.0, 0.14, age);
        let twinkle = 0.40 + 0.60 * (0.5 + 0.5 * sin(time_s * (8.0 + seed * 7.0) + seed * 43.0));
        let bright = clamp(env * twinkle * energy, 0.0, 1.0);

        let bright_u16 = clamp(u32(bright * 65535.0), 1u, 65535u);
        let hue_u8 = clamp(u32(clamp(hue, 0.0, 1.0) * 255.0), 0u, 255u);
        let packed = (bright_u16 << 16u) | (hue_u8 << 8u) | 255u;

        let ix = clamp(u32(pos.x), 0u, DYE_W - 1u);
        let iy = clamp(u32(pos.y), 0u, DYE_H - 1u);
        atomicMax(&sparkle_grid[iy * DYE_W + ix], packed);
    }
}
