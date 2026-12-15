// Optical SDF material shader (`DrawCmd::Material` and `DrawCmd::MaterialGroup`).
// Matches `hey-render-cpu/src/material.rs` (`MaterialQuality::Exact`) on SDR targets,
// and emits un-clamped extended linear/HDR luminance (`> 1.0`) when `g.hdr.x > 0.5` (`Rgba16Float`).

struct Globals {
    size: vec2<f32>,
    hdr: vec2<f32>, // x: 1.0 when rendering to HDR float target, 0.0 when SDR 8-bit
};

struct GroupShape {
    rect: vec4<f32>, // x, y, w, h
    params: vec4<f32>, // x: chamfer
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> group_shapes: array<GroupShape>;

struct MatInst {
    @location(0) shape: vec4<f32>,  // single: rect x,y,w,h (`z >= 0`); group: `[start, 0, -count, border_flag]`
    @location(1) bounds: vec4<f32>, // quad x0, y0, x1, y1
    @location(2) tint: vec4<f32>,   // r, g, b, a (0..1)
    @location(3) spec: vec4<f32>,   // specular r, g, b, a (0..1)
    @location(4) p0: vec4<f32>,     // chamfer (or smooth_px for group), blur_radius, refraction_px, bezel_width
    @location(5) p1: vec4<f32>,     // dispersion_px, fresnel, light_pos.x, light_pos.y
    @location(6) p2: vec4<f32>,     // light_radius, hdr_boost, anisotropy, opacity
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) shape: vec4<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) spec: vec4<f32>,
    @location(3) p0: vec4<f32>,
    @location(4) p1: vec4<f32>,
    @location(5) p2: vec4<f32>,
};

const SQRT2: f32 = 1.41421356;
const INV_SQRT2: f32 = 0.70710677;

@vertex
fn vs(@builtin(vertex_index) vi: u32, inst: MatInst) -> VOut {
    let cx = f32((vi == 1u) || (vi == 4u) || (vi == 5u));
    let cy = f32((vi == 2u) || (vi == 3u) || (vi == 5u));
    let px = mix(inst.bounds.x, inst.bounds.z, cx);
    let py = mix(inst.bounds.y, inst.bounds.w, cy);
    var o: VOut;
    o.pos = vec4<f32>(px / g.size.x * 2.0 - 1.0, 1.0 - py / g.size.y * 2.0, 0.0, 1.0);
    o.shape = inst.shape;
    o.tint = inst.tint;
    o.spec = inst.spec;
    o.p0 = inst.p0;
    o.p1 = inst.p1;
    o.p2 = inst.p2;
    return o;
}

fn overlap(p: f32, a: f32, b: f32) -> f32 {
    return clamp(min(p + 1.0, b) - max(p, a), 0.0, 1.0);
}

fn shape_cov(r: vec4<f32>, c: f32, px: f32, py: f32) -> f32 {
    var cov = overlap(px, r.x, r.x + r.z) * overlap(py, r.y, r.y + r.w);
    if (c > 0.0) {
        let s = px + 0.5 + py + 0.5;
        let tl = (s - (r.x + r.y + c)) / SQRT2;
        let br = ((r.x + r.z + r.y + r.w - c) - s) / SQRT2;
        cov = cov * clamp(0.5 + tl, 0.0, 1.0) * clamp(0.5 + br, 0.0, 1.0);
    }
    return cov;
}

fn inward_raw(r: vec4<f32>, c: f32, px: f32, py: f32) -> f32 {
    let d_edge = min(min(px - r.x, r.x + r.z - px), min(py - r.y, r.y + r.w - py));
    if (c > 0.0) {
        let d_tl = ((px + py) - (r.x + r.y + c)) / SQRT2;
        let d_br = ((r.x + r.z + r.y + r.w - c) - (px + py)) / SQRT2;
        return min(d_edge, min(d_tl, d_br));
    }
    return d_edge;
}

fn shape_sd(r: vec4<f32>, c: f32, px: f32, py: f32) -> f32 {
    let hx = max(r.z * 0.5, 0.0);
    let hy = max(r.w * 0.5, 0.0);
    let cx = r.x + hx;
    let cy = r.y + hy;
    let qx = abs(px - cx) - hx;
    let qy = abs(py - cy) - hy;
    let ox = max(qx, 0.0);
    let oy = max(qy, 0.0);
    var d = sqrt(ox * ox + oy * oy) + min(max(qx, qy), 0.0);
    if (c > 0.0) {
        let d_tl = ((r.x + r.y + c) - (px + py)) * INV_SQRT2;
        let d_br = ((px + py) - (r.x + r.z + r.y + r.w - c)) * INV_SQRT2;
        d = max(d, max(d_tl, d_br));
    }
    return d;
}

fn smin_poly(a: f32, b: f32, k: f32) -> f32 {
    if (k <= 0.0001) {
        return min(a, b);
    }
    let h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

fn group_inward(start: u32, count: u32, k: f32, px: f32, py: f32) -> f32 {
    if (count == 0u) {
        return -1e6;
    }
    let s0 = group_shapes[start];
    var d = shape_sd(s0.rect, max(s0.params.x, 0.0), px, py);
    for (var i: u32 = 1u; i < count; i = i + 1u) {
        let si = group_shapes[start + i];
        d = smin_poly(d, shape_sd(si.rect, max(si.params.x, 0.0), px, py), k);
    }
    return -d;
}

fn texel_rgb(gx: i32, gy: i32) -> vec3<f32> {
    let dims = vec2<i32>(textureDimensions(backdrop));
    let cx = clamp(gx, 0, max(dims.x - 1, 0));
    let cy = clamp(gy, 0, max(dims.y - 1, 0));
    return textureLoad(backdrop, vec2<i32>(cx, cy), 0).rgb;
}

fn sample_bilinear(ux: f32, uy: f32) -> vec3<f32> {
    let fx = ux - 0.5;
    let fy = uy - 0.5;
    let ix0 = i32(floor(fx));
    let iy0 = i32(floor(fy));
    let tx = fx - f32(ix0);
    let ty = fy - f32(iy0);
    let c00 = texel_rgb(ix0, iy0);
    let c10 = texel_rgb(ix0 + 1, iy0);
    let c01 = texel_rgb(ix0, iy0 + 1);
    let c11 = texel_rgb(ix0 + 1, iy0 + 1);
    let top = c00 + (c10 - c00) * tx;
    let bot = c01 + (c11 - c01) * tx;
    return top + (bot - top) * ty;
}

fn sample_kawase(ux: f32, uy: f32, r_blur: f32) -> vec3<f32> {
    if (r_blur <= 0.05) {
        return sample_bilinear(ux, uy);
    }
    let d = r_blur * INV_SQRT2;
    return 0.40 * sample_bilinear(ux, uy)
        + 0.15 * sample_bilinear(ux - d, uy - d)
        + 0.15 * sample_bilinear(ux + d, uy - d)
        + 0.15 * sample_bilinear(ux - d, uy + d)
        + 0.15 * sample_bilinear(ux + d, uy + d);
}

fn sdr_tonemap_ch(x: f32, hdr_boost: f32) -> f32 {
    let pos = max(x, 0.0);
    if (hdr_boost > 1.0001) {
        if (pos <= 0.8) {
            return pos;
        }
        let ex = pos - 0.8;
        return 0.8 + 0.2 * (ex / (ex + 0.2));
    }
    return min(pos, 1.0);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let px = floor(in.pos.x);
    let py = floor(in.pos.y);
    let cx = px + 0.5;
    let cy = py + 0.5;
    let c = max(in.p0.x, 0.0);

    var cov = 0.0;
    var gx = 0.0;
    var gy = 0.0;
    var inward = 0.0;

    if (in.shape.z < 0.0) {
        let g_start = u32(max(in.shape.x, 0.0) + 0.5);
        let g_count = u32(max(-in.shape.z, 0.0) + 0.5);
        let d_in = group_inward(g_start, g_count, c, cx, cy);
        if (in.shape.w < 0.0) {
            let h = -in.shape.w;
            let b_cov = max(clamp(0.5 + d_in + h, 0.0, 1.0) - clamp(0.5 + d_in - h, 0.0, 1.0), 0.0);
            if (b_cov <= 0.0) {
                return vec4<f32>(0.0);
            }
            return vec4<f32>(in.tint.rgb, in.tint.a * b_cov);
        }
        cov = clamp(0.5 + d_in, 0.0, 1.0);
        if (cov <= 0.0) {
            return vec4<f32>(0.0);
        }
        gx = group_inward(g_start, g_count, c, cx - 0.5, cy) - group_inward(g_start, g_count, c, cx + 0.5, cy);
        gy = group_inward(g_start, g_count, c, cx, cy - 0.5) - group_inward(g_start, g_count, c, cx, cy + 0.5);
        inward = max(d_in, 0.0);
    } else {
        cov = shape_cov(in.shape, c, px, py);
        if (cov <= 0.0) {
            return vec4<f32>(0.0);
        }
        gx = inward_raw(in.shape, c, cx - 0.5, cy) - inward_raw(in.shape, c, cx + 0.5, cy);
        gy = inward_raw(in.shape, c, cx, cy - 0.5) - inward_raw(in.shape, c, cx, cy + 0.5);
        inward = max(inward_raw(in.shape, c, cx, cy), 0.0);
    }

    let glen = sqrt(gx * gx + gy * gy);
    var n = vec2<f32>(0.0, -1.0);
    if (glen > 0.0001) {
        n = vec2<f32>(gx / glen, gy / glen);
    }

    let bezel = max(in.p0.w, 1.0);
    let t = clamp(1.0 - inward / bezel, 0.0, 1.0);
    let rim = t * t * (3.0 - 2.0 * t);
    let r_blur = max(in.p0.y, 0.0) * (1.0 - 0.35 * rim);

    let base_uv = vec2<f32>(cx, cy) - n * (rim * in.p0.z);
    let disp = n * (rim * in.p1.x);

    let bg_r = sample_kawase(base_uv.x + disp.x, base_uv.y + disp.y, r_blur).r;
    let bg_g = sample_kawase(base_uv.x, base_uv.y, r_blur).g;
    let bg_b = sample_kawase(base_uv.x - disp.x, base_uv.y - disp.y, r_blur).b;

    let ta = in.tint.a;
    var rgb = vec3<f32>(bg_r, bg_g, bg_b) * (1.0 - ta) + in.tint.rgb * ta;

    let aniso = clamp(in.p2.z, 0.0, 1.0);
    if (aniso > 0.0) {
        let grain = sin(cy * 1.7 + sin(cx * 0.13) * 1.5) * 0.04 * aniso;
        rgb = clamp(rgb + vec3<f32>(grain), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    let dir_dot = max(n.x * -INV_SQRT2 + n.y * -INV_SQRT2, 0.0);
    let dir_hit = dir_dot * 0.65 + 0.35;
    var light_gain = 1.0;
    if (in.p2.x > 0.0) {
        let dl = length(vec2<f32>(cx - in.p1.z, cy - in.p1.w));
        let spot = clamp(1.0 - dl / in.p2.x, 0.0, 1.0);
        light_gain = 0.45 + 0.85 * spot * spot;
    }

    let fresnel = max(in.p1.y, 0.0);
    let spec_i = rim * sqrt(rim) * fresnel * dir_hit * light_gain * in.spec.a;
    let boost = max(in.p2.y, 0.0);
    rgb = rgb + in.spec.rgb * (spec_i * boost);

    if (g.hdr.x > 0.5) {
        rgb = max(rgb, vec3<f32>(0.0));
    } else {
        rgb = vec3<f32>(
            sdr_tonemap_ch(rgb.r, boost),
            sdr_tonemap_ch(rgb.g, boost),
            sdr_tonemap_ch(rgb.b, boost)
        );
    }

    let out_a = clamp(in.p2.w, 0.0, 1.0) * cov;
    return vec4<f32>(rgb, out_a);
}