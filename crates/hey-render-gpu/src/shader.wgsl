// Analytic-coverage shader. Reproduces the CPU reference (`hey-render-cpu/src/raster.rs`) per pixel,
// including 2D affine transforms (`PushTransform` / `PopTransform`).

struct Globals {
    size: vec2<f32>,
    hdr: vec2<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

struct Instance {
    @location(0) shape: vec4<f32>,       // rect x, y, w, h (line: ax, ay, bx, by)
    @location(1) color: vec4<f32>,       // straight alpha, 0..1
    @location(2) p: vec4<f32>,           // x: chamfer, y: border half-width, z: shadow sigma / line width, w: kind
    @location(3) bounds: vec4<f32>,      // quad bounds x0, y0, x1, y1 in pixels
    @location(4) inv_mat: vec4<f32>,     // inverse affine [a, b, c, d]
    @location(5) inv_tr: vec4<f32>,      // inverse [tx, ty, px_scale, has_xf]
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) shape: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) p: vec4<f32>,
    @location(3) inv_mat: vec4<f32>,
    @location(4) inv_tr: vec4<f32>,
};

const SQRT2: f32 = 1.41421356;

@vertex
fn vs(@builtin(vertex_index) vi: u32, inst: Instance) -> VOut {
    let cx = f32((vi == 1u) || (vi == 4u) || (vi == 5u));
    let cy = f32((vi == 2u) || (vi == 3u) || (vi == 5u));
    let px = mix(inst.bounds.x, inst.bounds.z, cx);
    let py = mix(inst.bounds.y, inst.bounds.w, cy);
    var o: VOut;
    o.pos = vec4<f32>(px / g.size.x * 2.0 - 1.0, 1.0 - py / g.size.y * 2.0, 0.0, 1.0);
    o.shape = inst.shape;
    o.color = inst.color;
    o.p = inst.p;
    o.inv_mat = inst.inv_mat;
    o.inv_tr = inst.inv_tr;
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

fn exact_chamfer_sdf(r: vec4<f32>, c: f32, p: vec2<f32>) -> f32 {
    let hx = r.z * 0.5;
    let hy = r.w * 0.5;
    let q = abs(p - vec2<f32>(r.x + hx, r.y + hy)) - vec2<f32>(hx, hy);
    let outside = length(max(q, vec2<f32>(0.0)));
    let inside = min(max(q.x, q.y), 0.0);
    var d_in = -(outside + inside);
    if (c > 0.0) {
        let d_tl = ((p.x - r.x) + (p.y - r.y) - c) / SQRT2;
        let d_br = ((r.x + r.z - p.x) + (r.y + r.w - p.y) - c) / SQRT2;
        d_in = min(d_in, min(d_tl, d_br));
    }
    return d_in;
}

fn inflate(r: vec4<f32>, d: f32) -> vec4<f32> {
    return vec4<f32>(r.x - d, r.y - d, max(r.z + 2.0 * d, 0.0), max(r.w + 2.0 * d, 0.0));
}

fn erf(x: f32) -> f32 {
    let s = select(-1.0, 1.0, x >= 0.0);
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let y = 1.0 - (((((1.0614054 * t - 1.4531521) * t) + 1.4214138) * t - 0.28449672) * t + 0.2548296) * t * exp(-a * a);
    return s * y;
}

fn axis(p: f32, a: f32, b: f32, k: f32) -> f32 {
    return 0.5 * (erf((b - p) / k) - erf((a - p) / k));
}

fn seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let d = b - a;
    let len2 = dot(d, d);
    var t = 0.0;
    if (len2 != 0.0) {
        t = clamp(dot(p - a, d) / len2, 0.0, 1.0);
    }
    return length(p - (a + t * d));
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    let px = floor(i.pos.x);
    let py = floor(i.pos.y);
    let kind = u32(i.p.w + 0.5);
    var cov = 0.0;
    if (i.inv_tr.w >= 0.5 && (kind == 0u || kind == 1u)) {
        let sx = px + 0.5;
        let sy = py + 0.5;
        let lp = vec2<f32>(
            i.inv_mat.x * sx + i.inv_mat.z * sy + i.inv_tr.x,
            i.inv_mat.y * sx + i.inv_mat.w * sy + i.inv_tr.y
        );
        let pscale = max(i.inv_tr.z, 0.0001);
        if (kind == 0u) {
            cov = clamp(0.5 + exact_chamfer_sdf(i.shape, i.p.x, lp) / pscale, 0.0, 1.0);
        } else {
            let h = i.p.y;
            let k = h * (2.0 - SQRT2);
            let outer = clamp(0.5 + exact_chamfer_sdf(inflate(i.shape, h), i.p.x + k, lp) / pscale, 0.0, 1.0);
            let inner = clamp(0.5 + exact_chamfer_sdf(inflate(i.shape, -h), max(i.p.x - k, 0.0), lp) / pscale, 0.0, 1.0);
            cov = max(outer - inner, 0.0);
        }
    } else if (kind == 0u) {
        cov = shape_cov(i.shape, i.p.x, px, py);
    } else if (kind == 1u) {
        let h = i.p.y;
        let k = h * (2.0 - SQRT2);
        let outer = shape_cov(inflate(i.shape, h), i.p.x + k, px, py);
        let inner = shape_cov(inflate(i.shape, -h), max(i.p.x - k, 0.0), px, py);
        cov = max(outer - inner, 0.0);
    } else if (kind == 2u) {
        let k = i.p.z * SQRT2;
        let r = i.shape;
        cov = axis(px + 0.5, r.x, r.x + r.z, k) * axis(py + 0.5, r.y, r.y + r.w, k);
    } else {
        let d = seg_dist(vec2<f32>(px + 0.5, py + 0.5), i.shape.xy, i.shape.zw);
        cov = clamp(0.5 + i.p.z * 0.5 - d, 0.0, 1.0);
    }
    return vec4<f32>(i.color.rgb, i.color.a * clamp(cov, 0.0, 1.0));
}