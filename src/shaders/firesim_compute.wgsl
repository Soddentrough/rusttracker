// =====================================================
// RustTracker — Fire Simulation Compute (ID 6)
// 256x144 Stable Fluids Navier-Stokes velocity/pressure solver
// (thermal buoyancy, vorticity confinement, open-top p=0, IEEE-754 guards)
// + 512x288 RK2 bicubic thermo-fluid (temperature, fuel, soot, blue radical)
// + 8192 atomicMax vortex-advected incandescent embers.
// =====================================================

// INCLUDE: common

struct FluidScoreParams {
    sim_info: vec4<f32>,     // (dt, time_s, aspect_ratio, intensity_gate)
    audio_levels: vec4<f32>, // (bass, mids, treble, overall)
    mode_info: vec4<f32>,    // (scroll_phase, mode, intensity_gate, frame_seed)
    fluid_cfg: vec4<f32>,    // (vorticity, dye_decay, vel_decay, buoyancy)
    emitters: array<vec4<f32>, 16>, // (x_norm, emit_str, jet_vx, onset)
    rungs: array<vec4<f32>, 16>,
}

struct FluidParticle {
    pos_life: vec4<f32>, // (x, y, life, max_life)
    col_meta: vec4<f32>, // (heat, energy, seed, active)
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

fn sim_idx(x: i32, y: i32) -> u32 {
    let cx = clamp(x, 0, i32(SIM_W) - 1);
    let cy = clamp(y, 0, i32(SIM_H) - 1);
    return u32(cy) * SIM_W + u32(cx);
}

fn sample_vel_bilinear(p: vec2<f32>) -> vec2<f32> {
    let cx = clamp(p.x - 0.5, 0.0, f32(SIM_W) - 1.001);
    let cy = clamp(p.y - 0.5, 0.0, f32(SIM_H) - 1.001);
    let x0 = i32(floor(cx));
    let y0 = i32(floor(cy));
    let fx = cx - f32(x0);
    let fy = cy - f32(y0);

    let v00 = vel_in[sim_idx(x0, y0)].xy;
    let v10 = vel_in[sim_idx(x0 + 1, y0)].xy;
    let v01 = vel_in[sim_idx(x0, y0 + 1)].xy;
    let v11 = vel_in[sim_idx(x0 + 1, y0 + 1)].xy;

    return mix(mix(v00, v10, fx), mix(v01, v11, fx), fy);
}

fn dye_at(x: i32, y: i32) -> vec4<f32> {
    let cx = clamp(x, 0, i32(DYE_W) - 1);
    let cy = clamp(y, 0, i32(DYE_H) - 1);
    return dye_in[u32(cy) * DYE_W + u32(cx)];
}

fn eval_dye_row(ix: i32, iy: i32, wx: vec4<f32>) -> vec4<f32> {
    return dye_at(ix - 1, iy) * wx.x
        + dye_at(ix, iy) * wx.y
        + dye_at(ix + 1, iy) * wx.z
        + dye_at(ix + 2, iy) * wx.w;
}

fn sample_dye_bicubic_clamped(p: vec2<f32>) -> vec4<f32> {
    let cx = clamp(p.x - 0.5, 0.0, f32(DYE_W) - 1.001);
    let cy = clamp(p.y - 0.5, 0.0, f32(DYE_H) - 1.001);
    let ix = i32(floor(cx));
    let iy = i32(floor(cy));
    let fx = cx - f32(ix);
    let fy = cy - f32(iy);

    let wx = catmull_rom_w(fx);
    let wy = catmull_rom_w(fy);

    let sum = eval_dye_row(ix, iy - 1, wx) * wy.x
        + eval_dye_row(ix, iy, wx) * wy.y
        + eval_dye_row(ix, iy + 1, wx) * wy.z
        + eval_dye_row(ix, iy + 2, wx) * wy.w;

    let d00 = dye_at(ix, iy);
    let d10 = dye_at(ix + 1, iy);
    let d01 = dye_at(ix, iy + 1);
    let d11 = dye_at(ix + 1, iy + 1);
    let d_min = min(min(d00, d10), min(d01, d11));
    let d_max = max(max(d00, d10), max(d01, d11));
    return clamp(sum, d_min, d_max);
}

@compute @workgroup_size(16, 16, 1)
fn cs_advect_vel_forces(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;

    let dt = clamp(params.sim_info.x, 0.004, 0.025);
    let decay_exp = dt * 60.0;
    let pos = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);

    // RK2 midpoint semi-Lagrangian velocity advection
    let v0 = sample_vel_bilinear(pos);
    let mid = pos - 0.5 * dt * v0;
    let v_mid = sample_vel_bilinear(mid);
    var v = sample_vel_bilinear(pos - dt * v_mid) * pow(params.fluid_cfg.z, decay_exp);

    // Thermal buoyancy from live flame temperature (R) and hot soot plume (B)
    let dye_idx = min(gid.y * 2u, DYE_H - 1u) * DYE_W + min(gid.x * 2u, DYE_W - 1u);
    let thermo = dye_in[dye_idx];
    let temp = clamp(thermo.x, 0.0, 2.2);
    let soot = clamp(thermo.z, 0.0, 2.0);
    let time_s = params.sim_info.y;
    v.y += (temp * 30.0 + soot * 6.5) * params.fluid_cfg.w * dt;

    // Gentle thermal draft sway on rising flame tips
    let alt_t = f32(gid.y) / f32(SIM_H);
    v.x += sin(time_s * 1.6 + alt_t * 5.2 + pos.x * 0.05) * (temp + soot * 0.5) * 8.0 * dt;

    // Shear-driven vorticity confinement rolls flame tongues into authentic mushroom eddies
    let c_c = vel_in[idx].z;
    let c_l = vel_in[sim_idx(ix - 1, iy)].z;
    let c_r = vel_in[sim_idx(ix + 1, iy)].z;
    let c_d = vel_in[sim_idx(ix, iy - 1)].z;
    let c_u = vel_in[sim_idx(ix, iy + 1)].z;
    let grad = vec2<f32>(abs(c_r) - abs(c_l), abs(c_u) - abs(c_d)) * 0.5;
    let grad_len = length(grad);
    if (grad_len > 1e-4) {
        let n = grad / grad_len;
        var vort_force = vec2<f32>(n.y * c_c, -n.x * c_c) * params.fluid_cfg.x * 28.0;
        let vf_len = length(vort_force);
        if (vf_len > 195.0) {
            vort_force = vort_force * (195.0 / vf_len);
        }
        v += vort_force * dt;
    }

    // 16 spatial hearth thermal jets along the bottom (gid.y < 14)
    if (gid.y < 14u) {
        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.02) {
                let ex = em.x * f32(SIM_W);
                let dx = pos.x - ex;
                let dy = pos.y - 2.0;
                let dist2 = (dx * dx) / 9.0 + (dy * dy) / 10.0;
                if (dist2 < 6.0) {
                    let w = exp(-dist2);
                    let flicker = sin(time_s * 5.2 + f32(i) * 3.1 + pos.y * 0.55) * 26.0;
                    let jet_x = em.z * 48.0 + flicker * em.y;
                    let jet_y = 64.0 * (0.28 + em.y * 0.90 + em.w * 0.65);
                    v += vec2<f32>(jet_x, jet_y) * w * dt * 10.0;
                }
            }
        }
    }

    if (gid.x == 0u) {
        v.x = -vel_in[sim_idx(1, iy)].x;
        v.y *= 0.85;
    } else if (gid.x == SIM_W - 1u) {
        v.x = -vel_in[sim_idx(i32(SIM_W) - 2, iy)].x;
        v.y *= 0.85;
    }
    if (gid.y == 0u || gid.y == SIM_H - 1u) {
        v.y = max(v.y, 0.0);
    }

    vel_out[idx] = safe_vec4(vec4<f32>(v.x, v.y, c_c, length(v)), 120.0);
}

@compute @workgroup_size(16, 16, 1)
fn cs_divergence(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;

    let v_c = vel_in[idx].xy;
    var v_l = vel_in[sim_idx(ix - 1, iy)].xy;
    var v_r = vel_in[sim_idx(ix + 1, iy)].xy;
    var v_d = vel_in[sim_idx(ix, iy - 1)].xy;
    var v_u = vel_in[sim_idx(ix, iy + 1)].xy;

    if (gid.x == 0u) {
        v_l.x = -v_c.x;
    } else if (gid.x == SIM_W - 1u) {
        v_r.x = -v_c.x;
    }
    if (gid.y == 0u) {
        v_d.y = select(-v_c.y, v_c.y, v_c.y > 0.0);
    } else if (gid.y == SIM_H - 1u) {
        v_u = v_c;
    }

    let div = 0.5 * ((v_r.x - v_l.x) + (v_u.y - v_d.y));
    let p_warm = select(press_out[idx].x * 0.72, 0.0, gid.y == SIM_H - 1u);
    press_out[idx] = vec4<f32>(safe_f32(p_warm, 80.0), safe_f32(div, 80.0), 0.0, 0.0);
}

fn pressure_sor_step(gid: vec3<u32>, parity: u32) {
    if (gid.x >= SIM_W || gid.y >= SIM_H) {
        return;
    }
    if (((gid.x + gid.y) & 1u) != parity) {
        return;
    }
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;
    let cur = press_out[idx];

    if (gid.y == SIM_H - 1u) {
        press_out[idx] = vec4<f32>(0.0, cur.y, 0.0, 0.0);
        return;
    }

    let p_l = press_out[sim_idx(ix - 1, iy)].x;
    let p_r = press_out[sim_idx(ix + 1, iy)].x;
    let p_d = press_out[sim_idx(ix, iy - 1)].x;
    let p_u = select(press_out[sim_idx(ix, iy + 1)].x, 0.0, gid.y + 1u >= SIM_H - 1u);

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
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let idx = gid.y * SIM_W + gid.x;

    var v = vel_in[idx].xy;
    let p_l = press_in[sim_idx(ix - 1, iy)].x;
    let p_r = press_in[sim_idx(ix + 1, iy)].x;
    let p_d = press_in[sim_idx(ix, iy - 1)].x;
    let p_u = select(press_in[sim_idx(ix, iy + 1)].x, 0.0, gid.y >= SIM_H - 1u);

    v.x -= 0.5 * (p_r - p_l);
    v.y -= 0.5 * (p_u - p_d);

    if (gid.x == 0u || gid.x == SIM_W - 1u) {
        v.x = 0.0;
        v.y *= 0.85;
    }
    if (gid.y == 0u || gid.y == SIM_H - 1u) {
        v.y = max(v.y, 0.0);
    }

    let vl_y = vel_in[sim_idx(ix - 1, iy)].y;
    let vr_y = vel_in[sim_idx(ix + 1, iy)].y;
    let vd_x = vel_in[sim_idx(ix, iy - 1)].x;
    let vu_x = vel_in[sim_idx(ix, iy + 1)].x;
    let curl = 0.5 * ((vr_y - vl_y) - (vu_x - vd_x));

    vel_out[idx] = safe_vec4(vec4<f32>(v.x, v.y, curl, length(v)), 120.0);
}

@compute @workgroup_size(16, 16, 1)
fn cs_advect_dye(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= DYE_W || gid.y >= DYE_H) {
        return;
    }
    let idx = gid.y * DYE_W + gid.x;
    atomicStore(&sparkle_grid[idx], 0u);

    let dt = clamp(params.sim_info.x, 0.004, 0.025);
    let decay_exp = dt * 60.0;
    let gate = clamp(params.mode_info.z, 0.0, 1.0);
    let pos_dye = vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5);
    let pos_vel = pos_dye * 0.5;

    // RK2 advection of thermo-fluid vec4(temperature, fuel, soot, blue_radical)
    let v0 = sample_vel_bilinear(pos_vel) * 2.0;
    let mid_dye = pos_dye - 0.5 * dt * v0;
    let v_mid = sample_vel_bilinear(mid_dye * 0.5) * 2.0;
    let back_dye = pos_dye - dt * v_mid;

    var thermo = max(sample_dye_bicubic_clamped(back_dye), vec4<f32>(0.0));
    var temp = thermo.x;
    var fuel = thermo.y;
    var soot = thermo.z;
    var blue_rad = thermo.w;

    // Active fuel combustion feeds upward-rising flame core while cooling gas condenses into soot
    let burn = min(fuel, 0.28 * decay_exp);
    fuel = max(fuel - burn, 0.0) * pow(0.955, decay_exp);
    temp += burn * 1.10;

    let top_fade = select(1.0, 0.94, gid.y > DYE_H - 20u);
    let temp_decay = pow(select(0.90, 0.968, gate > 0.05) * top_fade, decay_exp);
    let cooled_temp = temp * temp_decay;
    let cool_delta = max(temp - cooled_temp, 0.0);

    let soot_yield = smoothstep_r(1.10, 0.22, temp) * 0.95 + 0.18;
    let soot_decay = pow(select(0.89, 0.988, gate > 0.05) * top_fade, decay_exp);
    soot = soot * soot_decay + cool_delta * soot_yield;
    temp = cooled_temp;
    blue_rad *= pow(0.86, decay_exp);

    // Hearth fuel & flame injection along bottom edge (gid.y < 18)
    if (gid.y < 18u && gate > 0.01) {
        let time_s = params.sim_info.y;
        for (var i = 0u; i < 16u; i = i + 1u) {
            let em = params.emitters[i];
            if (em.y > 0.015) {
                let ex = em.x * f32(DYE_W);
                let dx = pos_dye.x - ex;
                let dy = pos_dye.y - 3.0;
                let dist2 = (dx * dx) / 14.0 + (dy * dy) / 12.0;
                if (dist2 < 6.0) {
                    let w = exp(-dist2);
                    let turb = 0.80 + 0.20 * sin(time_s * 7.5 + pos_dye.x * 0.35 + f32(i) * 1.9);
                    let inject = em.y * gate * w * turb * decay_exp;
                    temp = min(temp + inject * (0.34 + em.w * 0.26), 2.1);
                    fuel = min(fuel + inject * 0.24, 1.5);
                    if (gid.y < 8u) {
                        blue_rad = min(blue_rad + inject * 0.28, 1.2);
                    }
                }
            }
        }
    }

    dye_out[idx] = safe_vec4(vec4<f32>(temp, fuel, soot, blue_rad), 2.2);
}

@compute @workgroup_size(256, 1, 1)
fn cs_step_particles(@builtin(global_invocation_id) gid: vec3<u32>) {
    let pid = gid.x;
    if (pid >= PARTICLE_COUNT) {
        return;
    }

    let dt = clamp(params.sim_info.x, 0.004, 0.025);
    let decay_exp = dt * 60.0;
    let time_s = params.sim_info.y;
    let gate = clamp(params.mode_info.z, 0.0, 1.0);
    let frame_seed = u32(params.mode_info.w);
    var p = particles[pid];

    var pos = p.pos_life.xy;
    var life = p.pos_life.z;
    var max_life = max(p.pos_life.w, 0.1);
    var heat = p.col_meta.x;
    var energy = p.col_meta.y;
    let seed = p.col_meta.z;

    if (life <= 0.0 || pos.x < 1.0 || pos.x >= f32(DYE_W) - 1.0 || pos.y < 0.0 || pos.y >= f32(DYE_H) - 1.0) {
        let h0 = pcg_hash_common(pid ^ (frame_seed * 1664525u + 1013904223u));
        let h1 = pcg_hash_common(h0 + 0x9E3779B9u);
        let h2 = pcg_hash_common(h1 + 0x85EBCA6Bu);
        let r0 = f32(h0 & 0x00FFFFFFu) / f32(0x01000000);
        let r1 = f32(h1 & 0x00FFFFFFu) / f32(0x01000000);
        let r2 = f32(h2 & 0x00FFFFFFu) / f32(0x01000000);

        let em_idx = h0 % 16u;
        let em = params.emitters[em_idx];
        let spawn_p = clamp((em.y * 0.12 + em.w * 0.18) * gate * decay_exp, 0.004, 0.24);
        if (gate > 0.05 && em.y > 0.06 && r0 < spawn_p) {
            pos = vec2<f32>(
                clamp(em.x * f32(DYE_W) + (r1 - 0.5) * 18.0, 2.0, f32(DYE_W) - 3.0),
                2.0 + r2 * 8.0
            );
            max_life = 1.8 + r1 * 2.8;
            life = max_life;
            heat = clamp(0.65 + em.w * 0.35, 0.0, 1.0);
            energy = clamp(0.60 + em.y * 0.55, 0.0, 1.25);
        } else {
            p.pos_life = vec4<f32>(0.0, 0.0, 0.0, 1.0);
            particles[pid] = p;
            return;
        }
    } else {
        // RK2 streamline-locked advection along fire vortices + buoyant thermal rise
        let v0 = sample_vel_bilinear(pos * 0.5) * 2.0;
        let mid = pos + 0.5 * dt * v0;
        let v_mid = sample_vel_bilinear(mid * 0.5) * 2.0;
        let jitter = vec2<f32>(
            sin(time_s * 6.5 + seed * 37.0),
            cos(time_s * 5.2 + seed * 23.0)
        ) * 5.0;
        pos += (v_mid + vec2<f32>(0.0, 18.0) + jitter) * dt;
        life -= dt;
        heat = max(heat - dt * 0.24, 0.15);
    }

    p.pos_life = safe_vec4(vec4<f32>(pos.x, pos.y, max(life, 0.0), max_life), 1024.0);
    p.col_meta = vec4<f32>(heat, energy, seed, select(0.0, 1.0, life > 0.0));
    particles[pid] = p;

    if (life > 0.0 && pos.x >= 0.0 && pos.x < f32(DYE_W) && pos.y >= 0.0 && pos.y < f32(DYE_H)) {
        let age = 1.0 - clamp(life / max_life, 0.0, 1.0);
        let env = smoothstep(0.0, 0.10, age) * smoothstep_r(1.0, 0.15, age);
        let twinkle = 0.45 + 0.55 * (0.5 + 0.5 * sin(time_s * (9.0 + seed * 9.0) + seed * 53.0));
        let bright = clamp(env * twinkle * energy * gate, 0.0, 1.0);

        let bright_u16 = clamp(u32(bright * 65535.0), 1u, 65535u);
        let heat_u8 = clamp(u32(clamp(heat, 0.0, 1.0) * 255.0), 0u, 255u);
        let packed = (bright_u16 << 16u) | (heat_u8 << 8u) | 255u;

        let ix = clamp(u32(pos.x), 0u, DYE_W - 1u);
        let iy = clamp(u32(pos.y), 0u, DYE_H - 1u);
        atomicMax(&sparkle_grid[iy * DYE_W + ix], packed);
    }
}
