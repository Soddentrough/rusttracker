// =====================================================
// Solar Flare Visualizer
// Raymarched sun with audio-reactive plasma, sunspots, and coronal prominences
// =====================================================

const MAX_MARCH_STEPS: i32 = 64;
const MAX_MARCH_DIST: f32 = 20.0;
const HIT_THRESHOLD: f32 = 0.01;
const NORMAL_EPS: f32 = 0.01;
const BASE_RADIUS: f32 = 3.2;

var<private> g_flare_rot1_s: array<f32, 12>;
var<private> g_flare_rot1_c: array<f32, 12>;
var<private> g_flare_rot2_s: array<f32, 12>;
var<private> g_flare_rot2_c: array<f32, 12>;
var<private> g_flare_rot3_s: array<f32, 12>;
var<private> g_flare_rot3_c: array<f32, 12>;
var<private> g_flare_loop_height: array<f32, 12>;
var<private> g_flare_loop_thick: array<f32, 12>;
var<private> g_flare_ex1: array<f32, 12>;
var<private> g_flare_ex2: array<f32, 12>;
var<private> g_last_flare_dist: f32;
var<private> g_bass_energy: f32;
var<private> g_high_energy: f32;

// INCLUDE: common

struct FluidScoreParams {
    sim_info: vec4<f32>,
    audio_levels: vec4<f32>,
    mode_info: vec4<f32>,
    fluid_cfg: vec4<f32>,
    emitters: array<vec4<f32>, 16>,
    rungs: array<vec4<f32>, 16>,
}

@group(0) @binding(0)
var<uniform> audio: AudioUniforms;
@group(1) @binding(0) var<uniform> params: FluidScoreParams;
@group(1) @binding(1) var<storage, read> dye_grid: array<vec4<f32>>;
@group(1) @binding(2) var<storage, read> sparkle_grid: array<u32>;
@group(1) @binding(3) var<storage, read> score_lanes: array<vec4<f32>>;

const DYE_W: u32 = 512u;
const DYE_H: u32 = 288u;

fn wrap_solar_x(x: i32) -> u32 {
    let m = x % i32(DYE_W);
    return u32(select(m, m + i32(DYE_W), m < 0));
}

fn sample_solar_dye(uv: vec2<f32>) -> vec4<f32> {
    let px = fract(uv.x) * f32(DYE_W) - 0.5;
    let py = clamp(uv.y, 0.0, 1.0) * f32(DYE_H - 1u);
    let x0 = i32(floor(px));
    let y0 = clamp(i32(floor(py)), 0, i32(DYE_H) - 2);
    let fx = px - f32(x0);
    let fy = py - f32(y0);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);

    let cx0 = wrap_solar_x(x0);
    let cx1 = wrap_solar_x(x0 + 1);
    let cy0 = u32(y0);
    let cy1 = u32(y0 + 1);

    let d00 = dye_grid[cy0 * DYE_W + cx0];
    let d10 = dye_grid[cy0 * DYE_W + cx1];
    let d01 = dye_grid[cy1 * DYE_W + cx0];
    let d11 = dye_grid[cy1 * DYE_W + cx1];
    return mix(mix(d00, d10, ux), mix(d01, d11, ux), uy);
}

fn sample_solar_sparkles(uv: vec2<f32>) -> vec3<f32> {
    let p_dye = vec2<f32>(fract(uv.x) * f32(DYE_W), clamp(uv.y, 0.0, 1.0) * f32(DYE_H - 1u));
    let cx = i32(floor(p_dye.x));
    let cy = i32(floor(p_dye.y));
    var acc = vec3<f32>(0.0);
    for (var oy = -1; oy <= 1; oy = oy + 1) {
        for (var ox = -1; ox <= 1; ox = ox + 1) {
            let sy = clamp(cy + oy, 0, i32(DYE_H) - 1);
            let sx = i32(wrap_solar_x(cx + ox));
            let packed = sparkle_grid[u32(sy) * DYE_W + u32(sx)];
            if (packed > 0u) {
                let bright = f32(packed >> 16u) / 65535.0;
                let center = vec2<f32>(f32(cx + ox) + 0.5, f32(sy) + 0.5);
                let d = p_dye - center;
                let r2 = dot(d, d);
                acc += vec3<f32>(1.0, 0.88, 0.42) * bright * exp(-r2 * 10.0) * 1.4;
            }
        }
    }
    return acc;
}

fn hash(n: f32) -> f32 { return fract(sin(n) * 43758.5453123); }

fn hash3(p: vec3<f32>) -> f32 {
    return hash(dot(floor(p), vec3<f32>(1.0, 57.0, 113.0)));
}

fn snoise3(x: vec3<f32>) -> f32 {
    let p = floor(x);
    let f = fract(x);
    let f2 = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hash3(p + vec3<f32>(0.0,0.0,0.0)), hash3(p + vec3<f32>(1.0,0.0,0.0)), f2.x),
            mix(hash3(p + vec3<f32>(0.0,1.0,0.0)), hash3(p + vec3<f32>(1.0,1.0,0.0)), f2.x), f2.y),
        mix(mix(hash3(p + vec3<f32>(0.0,0.0,1.0)), hash3(p + vec3<f32>(1.0,0.0,1.0)), f2.x),
            mix(hash3(p + vec3<f32>(0.0,1.0,1.0)), hash3(p + vec3<f32>(1.0,1.0,1.0)), f2.x), f2.y), f2.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    var f = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        f += a * snoise3(q);
        q = q * 2.0;
        a *= 0.5;
    }
    return f;
}

// Bounds-clamped channel VU accessor with stereo 12-flare upmixing
fn get_vu(i: u32) -> f32 {
    let n = max(1u, audio.num_channels);
    if n > 2u {
        let idx = i % n;
        return audio.channels[idx / 4u][idx % 4u];
    }
    let ch_l = audio.channels[0].x;
    let ch_r = select(ch_l, audio.channels[0].y, n >= 2u);
    let ph_l = audio.channel_phases[0].x;
    let ph_r = audio.channel_phases[0].y;
    let lowmid = clamp((audio.spectrum[4].x + audio.spectrum[6].x) / 140.0, 0.0, 1.0);
    let mid = clamp((audio.spectrum[16].x + audio.spectrum[24].x) / 130.0, 0.0, 1.0);
    return stereo_upmix_12(i, ch_l, ch_r, ph_l, ph_r, g_bass_energy, lowmid, mid, g_high_energy);
}

fn sdTorus(p: vec3<f32>, t: vec2<f32>) -> f32 {
    let q = vec2<f32>(length(p.xy) - t.x, p.z);
    return length(q) - t.y;
}

fn get_flare_dist(p: vec3<f32>, full_detail: bool) -> f32 {
    var flare_d = 100.0;
    let t_anim = audio.smooth_time;
    for (var i = 0u; i < 12u; i++) {
        let seed = f32(i) * 123.45;

        let s1 = g_flare_rot1_s[i]; let c1 = g_flare_rot1_c[i];
        let s2 = g_flare_rot2_s[i]; let c2 = g_flare_rot2_c[i];
        let s3 = g_flare_rot3_s[i]; let c3 = g_flare_rot3_c[i];

        var lp = p;
        lp = vec3<f32>(lp.x * c1 + lp.z * s1, lp.y, -lp.x * s1 + lp.z * c1);
        lp = vec3<f32>(lp.x * c2 + lp.y * s2, -lp.x * s2 + lp.y * c2, lp.z);
        lp = vec3<f32>(lp.x, lp.y * c3 + lp.z * s3, -lp.y * s3 + lp.z * c3);

        lp.x -= BASE_RADIUS - 0.02;

        let loop_height = g_flare_loop_height[i];
        let loop_thick = g_flare_loop_thick[i];

        var t_dist = sdTorus(lp, vec2<f32>(loop_height, loop_thick));
        if full_detail && t_dist < 0.2 {
            let plasma_noise = snoise3(lp * 15.0 - vec3<f32>(t_anim * 4.0, t_anim * 2.0, 0.0));
            t_dist -= plasma_noise * 0.035;
        }

        let ex1 = g_flare_ex1[i];
        let ejecta_p1 = lp - vec3<f32>(ex1, (hash(seed+4.0)-0.5)*ex1, (hash(seed+5.0)-0.5)*ex1);
        var ejecta_dist1 = length(ejecta_p1) - 0.015;
        if full_detail && ejecta_dist1 < 0.1 {
            ejecta_dist1 -= snoise3(ejecta_p1 * 15.0) * 0.02;
        }

        let ex2 = g_flare_ex2[i];
        let ejecta_p2 = lp - vec3<f32>(ex2, (hash(seed+6.0)-0.5)*ex2, (hash(seed+7.0)-0.5)*ex2);
        var ejecta_dist2 = length(ejecta_p2) - 0.01;
        if full_detail && ejecta_dist2 < 0.1 {
            ejecta_dist2 -= snoise3(ejecta_p2 * 20.0) * 0.015;
        }

        var obj = smin_poly(t_dist, ejecta_dist1, 0.04);
        obj = smin_poly(obj, ejecta_dist2, 0.04);

        flare_d = min(flare_d, obj);
    }
    return flare_d;
}

fn setup_flares() {
    let t_anim = audio.smooth_time;
    for (var i = 0u; i < 12u; i++) {
        let vu = get_vu(i);
        let seed = f32(i) * 123.45;

        let angle1 = hash(seed) * 6.28 + t_anim * 0.05 * (hash(seed+1.0)*2.0-1.0);
        let angle2 = (hash(seed + 2.0) - 0.5) * 3.14;
        let angle3 = hash(seed + 3.0) * 6.28;

        g_flare_rot1_s[i] = sin(angle1); g_flare_rot1_c[i] = cos(angle1);
        g_flare_rot2_s[i] = sin(angle2); g_flare_rot2_c[i] = cos(angle2);
        g_flare_rot3_s[i] = sin(angle3); g_flare_rot3_c[i] = cos(angle3);

        g_flare_loop_height[i] = 0.09 + vu * 0.44;
        g_flare_loop_thick[i] = 0.015 + vu * 0.022;

        let t_shoot1 = fract(t_anim * 0.4 + seed);
        let pulse1 = sin(t_shoot1 * 3.14159);
        g_flare_ex1[i] = pulse1 * pulse1 * (0.75 + vu * 1.55);

        let t_shoot2 = fract(t_anim * 0.6 + seed * 1.3);
        let pulse2 = sin(t_shoot2 * 3.14159);
        g_flare_ex2[i] = pulse2 * pulse2 * (0.55 + vu * 2.0);
    }
}

fn map(p: vec3<f32>, full_detail: bool) -> f32 {
    let r = length(p);
    if r > 6.0 {
        return r - 5.85;
    }

    let t_rot = audio.smooth_time * 0.02;
    let s = sin(t_rot);
    let c = cos(t_rot);
    let rot_p = vec3<f32>(p.x * c - p.z * s, p.y, p.x * s + p.z * c);

    // Photosphere radius breathes subtly on heavy bass transients
    let dynamic_radius = BASE_RADIUS + g_bass_energy * 0.04;
    var d_sphere = r - dynamic_radius;
    if full_detail && d_sphere < 0.2 {
        let surface_noise = (snoise3(rot_p * 8.0 + vec3<f32>(audio.smooth_time * 0.12, 0.0, 0.0)) - 0.5) * (0.04 + g_bass_energy * 0.02);
        d_sphere -= surface_noise;
    }

    let flare_d = get_flare_dist(p, full_detail);
    g_last_flare_dist = flare_d;

    return smin_poly(d_sphere, flare_d, 0.04);
}

fn calcNormal(p: vec3<f32>) -> vec3<f32> {
    let h = NORMAL_EPS;
    let k = vec2<f32>(1.0, -1.0);
    return normalize(
        k.xyy * map(p + k.xyy * h, false) +
        k.yyx * map(p + k.yyx * h, false) +
        k.yxy * map(p + k.yxy * h, false) +
        k.xxx * map(p + k.xxx * h, false)
    );
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * 2.0 - 1.0;
    let aspect = max(audio.aspect_ratio, 0.1);
    let fit_scale = min(aspect / 1.48, 1.0);
    let p = vec2<f32>(uv.x * aspect, -uv.y) / fit_scale;

    g_bass_energy = clamp((audio.spectrum[0].x + audio.spectrum[1].x + audio.spectrum[2].x) / 210.0, 0.0, 1.0);
    g_high_energy = clamp((audio.spectrum[48].x + audio.spectrum[72].x + audio.spectrum[96].x) / 180.0, 0.0, 1.0);

    // Camera
    let ro = vec3<f32>(0.0, 0.0, 11.0);
    let cam_target = vec3<f32>(0.0, 0.0, 0.0);

    let ww = normalize(cam_target - ro);
    let uu = normalize(cross(ww, vec3<f32>(0.0, 1.0, 0.0)));
    let vv = normalize(cross(uu, ww));

    let fov = 4.0;
    let rd = normalize(p.x * uu + p.y * vv + fov * ww);

    var col = vec3<f32>(0.0);
    var glow = 0.0;
    var flare_glow = 0.0;
    var t = 0.0;
    var hit = false;
    var final_p = vec3<f32>(0.0);
    var hit_flare_dist = 0.0;

    let photosphere_ceil = BASE_RADIUS + 0.025 + g_bass_energy * 0.05;

    let ray_miss_dist = length(cross(ro, rd));
    // Expanded bounding cylinder (5.85 vs 5.0) so tall flares are never clipped,
    // and setup_flares() is ONLY called for rays intersecting the solar corona!
    if (ray_miss_dist < 5.85) {
        setup_flares();

        let half_chord = sqrt(max(0.0, 34.2225 - ray_miss_dist * ray_miss_dist));
        let t_start = max(0.0, 11.0 - half_chord);
        t = t_start;
        let t_end = 11.0 + half_chord;

        for (var i = 0; i < 48; i++) {
            let p_current = ro + rd * t;
            let d = map(p_current, true);

            let r = length(p_current);
            if (r > photosphere_ceil && g_last_flare_dist < 0.18) {
                flare_glow += 0.05 / (1.0 + abs(g_last_flare_dist) * 40.0);
            } else if (r > BASE_RADIUS) {
                glow += 0.04 / (1.0 + abs(d) * 20.0);
            }

            if (d < HIT_THRESHOLD) {
                hit = true;
                final_p = p_current;
                hit_flare_dist = g_last_flare_dist;
                break;
            }

            t += d * 0.95;
            if (t > t_end) { break; }
        }
    } else {
        let outer_glow = 1.0 / (1.0 + (ray_miss_dist - 4.5) * 7.5);
        glow = outer_glow * (0.15 + g_bass_energy * 0.08);
    }

    if hit {
        let n = calcNormal(final_p);
        let r = length(final_p);
        let f_dist = hit_flare_dist;
        let _lanes_len = arrayLength(&score_lanes);

        let t_rot = audio.smooth_time * 0.04;
        let sr = sin(t_rot);
        let cr = cos(t_rot);
        let rot_p = vec3<f32>(final_p.x * cr - final_p.z * sr, final_p.y, final_p.x * sr + final_p.z * cr);
        let dir = normalize(rot_p);
        let lon_u = fract(atan2(dir.z, dir.x) * 0.15915494);
        let pole_u = fract(dir.x * 0.5 + 0.5);
        let eq_u = mix(lon_u, pole_u, smoothstep(0.75, 0.96, abs(dir.y)));
        let eq_v = clamp(asin(clamp(dir.y, -0.999, 0.999)) * 0.31830989 + 0.5, 0.02, 0.98);
        let solar_uv = vec2<f32>(eq_u, eq_v);

        let s_c = sample_solar_dye(solar_uv);
        let s_r = sample_solar_dye(solar_uv + vec2<f32>(0.006, 0.0));
        let s_l = sample_solar_dye(solar_uv - vec2<f32>(0.006, 0.0));
        let s_u = sample_solar_dye(solar_uv + vec2<f32>(0.0, 0.009));
        let s_d = sample_solar_dye(solar_uv - vec2<f32>(0.0, 0.009));
        let grad_plasma = length(vec2<f32>(s_r.x - s_l.x, s_u.x - s_d.x));

        let dark_red = vec3<f32>(0.18, 0.012, 0.002);
        let fiery_orange = vec3<f32>(0.96, 0.26 + g_bass_energy * 0.08, 0.015);
        let solar_gold = vec3<f32>(1.45, 0.82, 0.16);
        let hot_core = vec3<f32>(2.10, 1.55, 0.65);

        let micro_gran = snoise3(rot_p * 12.0 + vec3<f32>(audio.smooth_time * 0.18));
        let plasma_field = clamp(
            0.24 + s_c.x * 0.36 + s_c.w * 0.24 + grad_plasma * 0.62 + s_c.z * 0.16 + micro_gran * 0.24,
            0.0,
            1.35
        );
        var surface_col = mix(dark_red, fiery_orange, smoothstep(0.18, 0.62, plasma_field));
        surface_col = mix(surface_col, solar_gold, smoothstep(0.56, 0.96, plasma_field));
        surface_col = mix(surface_col, hot_core, smoothstep(0.92, 1.32, plasma_field));
        surface_col += sample_solar_sparkles(solar_uv) * 0.50;

        let anchor_proximity = smoothstep_r(0.08, 0.0, f_dist);
        let is_surface = smoothstep_r(photosphere_ceil + 0.03, BASE_RADIUS, r);
        let spot_field = clamp(anchor_proximity * 0.72 + smoothstep(0.32, 0.82, s_c.y) * 0.68, 0.0, 1.0);
        let sunspot_intensity = spot_field * is_surface;

        let sunspot_color = vec3<f32>(0.025, 0.004, 0.001);
        surface_col = mix(surface_col, sunspot_color, sunspot_intensity * 0.85);

        let fresnel = pow(1.0 - max(0.0, dot(n, -rd)), 1.5);
        surface_col = mix(surface_col, vec3<f32>(0.16, 0.014, 0.002), fresnel * 0.84);

        let is_flare = smoothstep(photosphere_ceil, photosphere_ceil + 0.06, r) * smoothstep_r(0.08, 0.008, f_dist);
        let flare_col = vec3<f32>(1.0, 0.86, 0.48) * (2.6 + g_high_energy * 1.1);

        col = mix(surface_col, flare_col, is_flare);
    }

    // Coronal radial streamers modulated by high-frequency energy
    let corona_angle = atan2(p.y, p.x);
    let streamer = (0.5 + 0.5 * sin(corona_angle * 9.0 + audio.smooth_time * 0.4))
                 * (0.5 + 0.5 * cos(corona_angle * 15.0 - audio.smooth_time * 0.7));
    let sun_bloom_color = vec3<f32>(0.85, 0.22 + g_bass_energy * 0.08, 0.02);
    col += sun_bloom_color * glow * (0.4 + streamer * g_high_energy * 0.22);

    let flare_bloom_color = vec3<f32>(1.0, 0.72, 0.28);
    col += flare_bloom_color * flare_glow * (0.75 + g_bass_energy * 0.28);

    let vignette = smoothstep_r(1.5, 0.5, length(uv));
    col *= vignette;

    col = dither_aces_8bit(col, in.clip_position.xy, params.sim_info.y);

    return vec4<f32>(col, 1.0);
}
