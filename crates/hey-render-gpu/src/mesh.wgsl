// Perceptual 2D `MeshGradient` shader (`DrawCmd::MeshGradient`).
// Evaluates the exact cubic Hermite UV domain warp + 4x4 bicubic Catmull-Rom `Oklab`
// colour interpolation as `MeshGradient::sample_from_oklab_nodes` in `hey-draw/src/cmd.rs`
// and `draw_mesh_gradient` in `hey-render-cpu/src/material.rs`.

struct Globals {
    size: vec2<f32>,
    hdr: vec2<f32>, // x: 1.0 when rendering to HDR float target, 0.0 when SDR 8-bit
};

struct GpuMeshNode {
    lab_a: vec4<f32>,    // L, a, b, alpha
    d_tu: vec4<f32>,     // reg.x - eff.x, reg.y - eff.y, du_reg - tu.x, -tu.y
    tv_boost: vec4<f32>, // -tv.x, dv_reg - tv.y, hdr_boost, 0.0
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> nodes: array<GpuMeshNode>;

struct MeshInst {
    @location(0) rect: vec4<f32>,   // x, y, w, h
    @location(1) bounds: vec4<f32>, // quad x0, y0, x1, y1
    @location(2) params: vec4<f32>,   // chamfer, cols, rows, node_offset
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) rect: vec4<f32>,
    @location(1) params: vec4<f32>,
};

const SQRT2: f32 = 1.41421356;

@vertex
fn vs(@builtin(vertex_index) vi: u32, inst: MeshInst) -> VOut {
    let cx = f32((vi == 1u) || (vi == 4u) || (vi == 5u));
    let cy = f32((vi == 2u) || (vi == 3u) || (vi == 5u));
    let px = mix(inst.bounds.x, inst.bounds.z, cx);
    let py = mix(inst.bounds.y, inst.bounds.w, cy);
    var o: VOut;
    o.pos = vec4<f32>(px / g.size.x * 2.0 - 1.0, 1.0 - py / g.size.y * 2.0, 0.0, 1.0);
    o.rect = inst.rect;
    o.params = inst.params;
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

fn cr_weights(f: f32) -> vec4<f32> {
    let f2 = f * f;
    let f3 = f2 * f;
    return vec4<f32>(
        0.5 * (-f + 2.0 * f2 - f3),
        0.5 * (2.0 - 5.0 * f2 + 3.0 * f3),
        0.5 * (f + 4.0 * f2 - 3.0 * f3),
        0.5 * (-f2 + f3)
    );
}

fn linear_to_srgb_ch(c: f32) -> f32 {
    if (c <= 0.0) {
        return 0.0;
    }
    if (c <= 0.0031308) {
        return c * 12.92;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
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
    let cov = shape_cov(in.rect, max(in.params.x, 0.0), px, py);
    if (cov <= 0.0 || in.rect.z <= 0.0 || in.rect.w <= 0.0) {
        return vec4<f32>(0.0);
    }

    let u = clamp((px + 0.5 - in.rect.x) / in.rect.z, 0.0, 1.0);
    let v = clamp((py + 0.5 - in.rect.y) / in.rect.w, 0.0, 1.0);

    let cols = u32(max(in.params.y, 2.0) + 0.5);
    let rows = u32(max(in.params.z, 2.0) + 0.5);
    let base = u32(max(in.params.w, 0.0) + 0.5);

    let gx = u * f32(cols - 1u);
    let gy = v * f32(rows - 1u);
    let ci = min(u32(floor(gx)), cols - 2u);
    let ri = min(u32(floor(gy)), rows - 2u);
    let s = clamp(gx - f32(ci), 0.0, 1.0);
    let t = clamp(gy - f32(ri), 0.0, 1.0);

    let n00 = nodes[base + ri * cols + ci];
    let n10 = nodes[base + ri * cols + ci + 1u];
    let n01 = nodes[base + (ri + 1u) * cols + ci];
    let n11 = nodes[base + (ri + 1u) * cols + ci + 1u];

    let s2 = s * s;
    let s3 = s2 * s;
    let h0s = 1.0 - 3.0 * s2 + 2.0 * s3;
    let h1s = 3.0 * s2 - 2.0 * s3;
    let t0s = s - 2.0 * s2 + s3;
    let t1s = s3 - s2;

    let top = h0s * n00.d_tu.xy + h1s * n10.d_tu.xy + t0s * n00.d_tu.zw + t1s * n10.d_tu.zw;
    let bot = h0s * n01.d_tu.xy + h1s * n11.d_tu.xy + t0s * n01.d_tu.zw + t1s * n11.d_tu.zw;
    let tv_top = n00.tv_boost.xy + (n10.tv_boost.xy - n00.tv_boost.xy) * s;
    let tv_bot = n01.tv_boost.xy + (n11.tv_boost.xy - n01.tv_boost.xy) * s;

    let t2 = t * t;
    let t3 = t2 * t;
    let h0t = 1.0 - 3.0 * t2 + 2.0 * t3;
    let h1t = 3.0 * t2 - 2.0 * t3;
    let t0t = t - 2.0 * t2 + t3;
    let t1t = t3 - t2;

    let warped = clamp(
        vec2<f32>(u, v) + h0t * top + h1t * bot + t0t * tv_top + t1t * tv_bot,
        vec2<f32>(0.0),
        vec2<f32>(1.0)
    );

    let wx = warped.x * f32(cols - 1u);
    let wy = warped.y * f32(rows - 1u);
    let cx_i = clamp(i32(floor(wx)), 0, i32(cols) - 2);
    let ry_i = clamp(i32(floor(wy)), 0, i32(rows) - 2);
    let fx = clamp(wx - f32(cx_i), 0.0, 1.0);
    let fy = clamp(wy - f32(ry_i), 0.0, 1.0);

    let wx4 = cr_weights(fx);
    let wy4 = cr_weights(fy);

    var acc_lab = vec4<f32>(0.0);
    var acc_boost = 0.0;
    for (var jj: i32 = 0; jj < 4; jj = jj + 1) {
        let rr = u32(clamp(ry_i + jj - 1, 0, i32(rows) - 1));
        var row_lab = vec4<f32>(0.0);
        var row_boost = 0.0;
        for (var ii: i32 = 0; ii < 4; ii = ii + 1) {
            let cc = u32(clamp(cx_i + ii - 1, 0, i32(cols) - 1));
            let node = nodes[base + rr * cols + cc];
            let w_x = wx4[ii];
            row_lab = row_lab + w_x * node.lab_a;
            row_boost = row_boost + w_x * node.tv_boost.z;
        }
        let w_y = wy4[jj];
        acc_lab = acc_lab + w_y * row_lab;
        acc_boost = acc_boost + w_y * row_boost;
    }

    let L = clamp(acc_lab.x, 0.0, 1.0);
    let a = acc_lab.y;
    let b_ch = acc_lab.z;
    let alpha = clamp(acc_lab.w, 0.0, 1.0);
    if (alpha <= 0.0) {
        return vec4<f32>(0.0);
    }
    let boost = max(acc_boost, 0.0);

    let l_ = L + 0.39633778 * a + 0.21580376 * b_ch;
    let m_ = L - 0.105561346 * a - 0.06385417 * b_ch;
    let s_ = L - 0.08948418 * a - 1.2914855 * b_ch;
    let lms_l = l_ * l_ * l_;
    let lms_m = m_ * m_ * m_;
    let lms_s = s_ * s_ * s_;

    let lr = 4.0767417 * lms_l - 3.3077116 * lms_m + 0.23096994 * lms_s;
    let lg = -1.268438 * lms_l + 2.6097574 * lms_m - 0.34131938 * lms_s;
    let lb = -0.0041960863 * lms_l - 0.7034186 * lms_m + 1.7076147 * lms_s;

    var rgb = vec3<f32>(
        linear_to_srgb_ch(max(lr, 0.0)) * boost,
        linear_to_srgb_ch(max(lg, 0.0)) * boost,
        linear_to_srgb_ch(max(lb, 0.0)) * boost
    );
    if (g.hdr.x > 0.5) {
        rgb = max(rgb, vec3<f32>(0.0));
    } else {
        rgb = vec3<f32>(
            sdr_tonemap_ch(rgb.r, boost),
            sdr_tonemap_ch(rgb.g, boost),
            sdr_tonemap_ch(rgb.b, boost)
        );
    }
    return vec4<f32>(rgb, alpha * cov);
}