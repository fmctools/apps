//! Compose offscreen, then send a complete image to the FMC canvas when memory permits.
use cmf_wp2_app::Api;
type P = (i32, i32);
type C = u16;
const W: usize = 466;
const STRIP: usize = 29;
const PIXELS: usize = W * STRIP;
static mut BUFFER: [u16; PIXELS] = [0; PIXELS];
/// The loader runs one thread per app. No nested draws or asynchronous BLITs.
unsafe fn buffer() -> &'static mut [u16; PIXELS] {
    unsafe { &mut *core::ptr::addr_of_mut!(BUFFER) }
}
const fn c(hex: u32) -> C {
    (((hex >> 8) & 0xf800) | ((hex >> 5) & 0x7e0) | ((hex >> 3) & 31)) as C
}
const IVORY: C = c(0xfff5dd);
const DARK: C = c(0x222323);
const SIN: [i16; 360] = [
    0, 18, 36, 54, 71, 89, 107, 125, 143, 160, 178, 195, 213, 230, 248, 265, 282, 299, 316, 333,
    350, 367, 384, 400, 416, 433, 449, 465, 481, 496, 512, 527, 543, 558, 573, 587, 602, 616, 630,
    644, 658, 672, 685, 698, 711, 724, 737, 749, 761, 773, 784, 796, 807, 818, 828, 839, 849, 859,
    868, 878, 887, 896, 904, 912, 920, 928, 935, 943, 949, 956, 962, 968, 974, 979, 984, 989, 994,
    998, 1002, 1005, 1008, 1011, 1014, 1016, 1018, 1020, 1022, 1023, 1023, 1024, 1024, 1024, 1023,
    1023, 1022, 1020, 1018, 1016, 1014, 1011, 1008, 1005, 1002, 998, 994, 989, 984, 979, 974, 968,
    962, 956, 949, 943, 935, 928, 920, 912, 904, 896, 887, 878, 868, 859, 849, 839, 828, 818, 807,
    796, 784, 773, 761, 749, 737, 724, 711, 698, 685, 672, 658, 644, 630, 616, 602, 587, 573, 558,
    543, 527, 512, 496, 481, 465, 449, 433, 416, 400, 384, 367, 350, 333, 316, 299, 282, 265, 248,
    230, 213, 195, 178, 160, 143, 125, 107, 89, 71, 54, 36, 18, 0, -18, -36, -54, -71, -89, -107,
    -125, -143, -160, -178, -195, -213, -230, -248, -265, -282, -299, -316, -333, -350, -367, -384,
    -400, -416, -433, -449, -465, -481, -496, -512, -527, -543, -558, -573, -587, -602, -616, -630,
    -644, -658, -672, -685, -698, -711, -724, -737, -749, -761, -773, -784, -796, -807, -818, -828,
    -839, -849, -859, -868, -878, -887, -896, -904, -912, -920, -928, -935, -943, -949, -956, -962,
    -968, -974, -979, -984, -989, -994, -998, -1002, -1005, -1008, -1011, -1014, -1016, -1018,
    -1020, -1022, -1023, -1023, -1024, -1024, -1024, -1023, -1023, -1022, -1020, -1018, -1016,
    -1014, -1011, -1008, -1005, -1002, -998, -994, -989, -984, -979, -974, -968, -962, -956, -949,
    -943, -935, -928, -920, -912, -904, -896, -887, -878, -868, -859, -849, -839, -828, -818, -807,
    -796, -784, -773, -761, -749, -737, -724, -711, -698, -685, -672, -658, -644, -630, -616, -602,
    -587, -573, -558, -543, -527, -512, -496, -481, -465, -449, -433, -416, -400, -384, -367, -350,
    -333, -316, -299, -282, -265, -248, -230, -213, -195, -178, -160, -143, -125, -107, -89, -71,
    -54, -36, -18,
];
fn sin(a: i32, r: i32) -> i32 {
    SIN[a.rem_euclid(360) as usize] as i32 * r / 1024
}
fn polar((x, y): P, a: i32, r: i32) -> P {
    (x + sin(a + 90, r), y + sin(a, r))
}
fn local(o: P, a: i32, u: i32, v: i32) -> P {
    polar(polar(o, a, u), a + 90, v)
}
// Normalize by powers of four and use floor(sqrt((bin+0.5)*65536)).
// A midpoint seed differs by <0.005*sqrt(x)+1 after rescaling.
// Newton error (n-sqrt(x))^2/(2*n) is then <1 for x in 2..=i32::MAX.
fn root(v: i32) -> i32 {
    if v < 2 { return v.max(0); }
    const SEED: [u16;192] = [
        2055, 2071, 2087, 2103, 2118, 2134, 2149, 2164, 2179, 2194, 2209, 2224,
        2239, 2253, 2268, 2282, 2296, 2311, 2325, 2339, 2353, 2367, 2380, 2394,
        2408, 2421, 2435, 2448, 2462, 2475, 2488, 2501, 2514, 2527, 2540, 2553,
        2566, 2579, 2591, 2604, 2616, 2629, 2641, 2654, 2666, 2678, 2691, 2703,
        2715, 2727, 2739, 2751, 2763, 2774, 2786, 2798, 2810, 2821, 2833, 2844,
        2856, 2867, 2879, 2890, 2901, 2913, 2924, 2935, 2946, 2957, 2968, 2979,
        2990, 3001, 3012, 3023, 3034, 3045, 3055, 3066, 3077, 3087, 3098, 3109,
        3119, 3130, 3140, 3150, 3161, 3171, 3182, 3192, 3202, 3212, 3222, 3233,
        3243, 3253, 3263, 3273, 3283, 3293, 3303, 3313, 3323, 3332, 3342, 3352,
        3362, 3372, 3381, 3391, 3401, 3410, 3420, 3429, 3439, 3448, 3458, 3467,
        3477, 3486, 3496, 3505, 3514, 3524, 3533, 3542, 3551, 3561, 3570, 3579,
        3588, 3597, 3606, 3615, 3624, 3633, 3642, 3651, 3660, 3669, 3678, 3687,
        3696, 3705, 3714, 3723, 3731, 3740, 3749, 3758, 3766, 3775, 3784, 3792,
        3801, 3810, 3818, 3827, 3835, 3844, 3852, 3861, 3869, 3878, 3886, 3895,
        3903, 3911, 3920, 3928, 3936, 3945, 3953, 3961, 3970, 3978, 3986, 3994,
        4002, 4011, 4019, 4027, 4035, 4043, 4051, 4059, 4067, 4075, 4083, 4091,
    ];
    let x = v as u32;
    let shift = (x.leading_zeros() & !1) as usize;
    let bin = ((x << shift) >> 24) as usize;
    let n = ((SEED[bin-64] as u32) << 4).div_ceil(1 << (shift/2));
    let q = (n+x/n)>>1;
    (q-u32::from(q*q>x)) as i32
}
include!("paint.rs");
include!("play.rs");
struct Canvas<'a> {
    fx: &'a mut Play,
    map: (i32, i32, i32),
    origin: i32,
    end: i32,
    px: &'a mut [u16],
    lo: i32,
    hi: i32,
}
impl Canvas<'_> {
    fn span(&mut self, y: i32, l: i32, r: i32, col: C) {
        if self.fx.moving {
            if l > r {
                return;
            }
            let (k, dx, dy) = self.map;
            let top = ((y * k + dy) >> 10) - self.origin;
            // A shrinking transform can never cover two output rows.
            if k <= 1024 {
                if top as u32 >= (self.end-self.origin) as u32 { return; }
                let left = (l*k + dx)>>10;
                let a = left.max(0);
                let b = (((r+1)*k+dx)>>10).max(left+1).min(466);
                if b <= a { return; }
                self.fx.touched.0 = self.fx.touched.0.min(top);
                self.fx.touched.1 = self.fx.touched.1.max(top+1);
                let base = top as usize * W;
                if b == a+1 {
                    self.px[base+a as usize] = col;
                } else {
                    paint(&mut self.px[base+a as usize..base+b as usize],col);
                }
                return;
            }
            let end = (((y + 1) * k + dy) >> 10) - self.origin;
            let draw_from = top.max(0);
            let draw_to = end.max(top + 1).min(self.end - self.origin);
            if draw_from >= draw_to {
                return;
            }
            let left = (l * k + dx) >> 10;
            let a = left.max(0);
            let b = (((r + 1) * k + dx) >> 10).max(left + 1).min(466);
            if b <= a {
                return;
            }
            self.fx.touched.0 = self.fx.touched.0.min(draw_from);
            self.fx.touched.1 = self.fx.touched.1.max(draw_to);
            for row in draw_from..draw_to {
                let base = row as usize * W;
                paint(&mut self.px[base + a as usize..base + b as usize], col)
            }
            return;
        }
        let left = l.max(0);
        let right = r.min(465);
        if y >= self.lo && y < self.hi && left <= right {
            let base = (y - self.lo) as usize * W;
            paint(
                &mut self.px[base + left as usize..=base + right as usize],
                col,
            );
        }
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: C) {
        // A transformed solid rectangle is still solid. Map its union
        // once, preserving the last row when the scale is below one.
        if self.fx.moving && h > 2 {
            let (s, dx, dy) = self.map;
            let first = y.max(self.lo);
            let last = self.hi.min(y+h);
            if last <= first { return; }
            let left = (x*s + dx) >> 10;
            let right = (((x+w)*s+dx)>>10).max(left+1).min(466);
            let left = left.max(0);
            let top = (((first*s+dy)>>10)-self.origin).max(0);
            let bottom = ((((last*s+dy)>>10).max((((last-1)*s+dy)>>10)+1))-self.origin).min(self.end-self.origin);
            if top < bottom && left < right {
                self.fx.touched.0 = self.fx.touched.0.min(top);
                self.fx.touched.1 = self.fx.touched.1.max(bottom);
                for j in top..bottom {
                    let base = j as usize * W;
                    paint(&mut self.px[base+left as usize..base+right as usize], col);
                }
            }
            return;
        }
        for j in y.max(self.lo)..self.hi.min(y + h) {
            self.span(j, x, x + w - 1, col)
        }
    }
    // Only the two edge pixels of each moving span need blending.
    // Q6 coordinates keep subpixel motion without a second frame buffer.
    fn soft_span(&mut self, y: i32, left: i32, right: i32, col: C) {
        if self.fx.moving {
            self.span(y, (left + 32) >> 6, (right + 32) >> 6, col);
            return;
        }
        let l = left >> 6;
        let r = right >> 6;
        if l >= r {
            return;
        }
        let row = (y-self.lo) as usize * W;
        let start = (l+1).max(0);
        let end = r.min(466);
        if start < end {
            paint(&mut self.px[row+start as usize..row+end as usize],col);
        }
        for (x, alpha) in [(l, 64 - (left & 63)), (r, right & 63)] {
            if (x as usize) < W && alpha != 0 {
                let p = &mut self.px[(y - self.lo) as usize * W + x as usize];
                let mix = |mask: u32| {
                    (((*p as u32 & mask) * (64 - alpha) as u32
                        + (col as u32 & mask) * alpha as u32)
                        >> 6)
                        & mask
                };
                *p = (mix(0xf81f) | mix(0x07e0)) as u16;
            }
        }
    }
    fn float_circle(&mut self, (x, y): P, r: i32, width: i32, col: C) {
        let outer = r * 64 + 16;
        let inner = (outer - width * 64).max(0);
        for j in self.lo.max((y - outer + 63) >> 6)..self.hi.min(((y + outer) >> 6) + 1) {
            let dy = j * 64 - y;
            let w = root(outer * outer - dy * dy);
            let hole = inner * inner - dy * dy;
            if hole > 0 {
                let cut = root(hole);
                self.soft_span(j, x + 32 - w, x + 32 - cut, col);
                self.soft_span(j, x + 32 + cut, x + 32 + w, col);
            } else {
                self.soft_span(j, x + 32 - w, x + 32 + w, col);
            }
        }
    }
    fn disk(&mut self, (x, y): P, r: i32, col: C) {
        for j in self.lo.max(y - r)..self.hi.min(y + r + 1) {
            let dy = (j - y).abs();
            let w = match r {
                1 => 1 - dy,
                2 => 2 - (dy == 2) as i32,
                _ => root(r * r + r / 2 - dy * dy),
            };
            self.span(j, x - w, x + w, col)
        }
    }
    fn ring(&mut self, (x, y): P, r: i32, width: i32, col: C) {
        for j in self.lo.max(y - r)..self.hi.min(y + r + 1) {
            let t = (j - y) * (j - y);
            let outer = root(r * r - t);
            let inner = root((r - width) * (r - width) - t);
            self.span(j, x - outer, x - inner, col);
            self.span(j, x + inner, x + outer, col)
        }
    }
    fn line(&mut self, (x, y): P, (u, v): P, r: i32, col: C) {
        if y.min(v) - r >= self.hi || y.max(v) + r < self.lo {
            return;
        }
        let n = (u - x).abs().max((v - y).abs()).max(1);
        let (first, last) = if y.min(v) >= self.lo && y.max(v) < self.hi {
            (0,n)
        } else if (v - y).abs() > 0 {
            let slope = (v - y).abs();
            let (l, h) = if v > y {
                (self.lo - y - 1 - r, self.hi - y + 1 + r)
            } else {
                (y - self.hi - r - 1, y - self.lo + r + 1)
            };
            ((l * n / slope).max(0), (h * n / slope + 1).min(n))
        } else {
            (0, n)
        };
        // Thin stems and outlines need only one clipped pixel per step.
        if r == 0 && self.fx.moving && self.map.0 <= 1024 {
            let (k, dx, dy) = self.map;
            let mut top = self.fx.touched.0;
            let mut bottom = self.fx.touched.1;
            for i in first..=last {
                let px = ((x + (u-x)*i/n)*k + dx) >> 10;
                let row = (((y + (v-y)*i/n)*k + dy) >> 10) - self.origin;
                if (px as usize) < W && (row as u32) < (self.end-self.origin) as u32 {
                    self.px[row as usize * W + px as usize] = col;
                    top = top.min(row);
                    bottom = bottom.max(row+1);
                }
            }
            self.fx.touched = (top, bottom);
            return;
        }
        if r == 0 && !self.fx.moving {
            for i in first..=last {
                let px = x + (u - x) * i / n;
                let row = y + (v - y) * i / n - self.lo;
                if (px as usize) < W && (row as u32) < (self.hi - self.lo) as u32 {
                    self.px[row as usize * W + px as usize] = col;
                }
            }
            return;
        }
        if r == 1 && !self.fx.moving && x.min(u) >= 0 && x.max(u) < 465
            && y.min(v) >= self.lo && y.max(v)+1 < self.hi {
            for i in first..=last {
                let xx = x + (u-x)*i/n;
                let yy = y + (v-y)*i/n - self.lo;
                let at = yy as usize * W + xx as usize;
                self.px[at..at+2].fill(col);
                self.px[at+W..at+W+2].fill(col);
            }
            return;
        }
        for i in first..=last {
            let p = (x + (u - x) * i / n, y + (v - y) * i / n);
            if r <= 1 {
                self.rect(p.0, p.1, 1 + r, 1 + r, col)
            } else {
                self.disk(p, r, col)
            }
        }
    }
    // Convex pieces, filled from edge intersections on each scanline.
    fn poly(&mut self, pts: &[P], col: C) {
        if pts.len() > 8 {
            // Scan each long contour edge once, instead of testing every
            // vertex on every row of a leaf or dome.
            let mut bounds = [(466i16, -1i16); 256];
            let first = pts.iter().map(|p| p.1).min().unwrap().max(self.lo);
            let end = pts.iter().map(|p| p.1).max().unwrap().min(self.hi);
            if first >= end {
                return;
            }
            if end - first <= 256 {
                let mut a = pts[pts.len() - 1];
                for &b in pts {
                    for y in first.max(a.1.min(b.1))..end.min(a.1.max(b.1)) {
                        let x = (a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1)) as i16;
                        let v = &mut bounds[(y - first) as usize];
                        v.0 = v.0.min(x);
                        v.1 = v.1.max(x);
                    }
                    a = b
                }
                for y in first..end {
                    let (l, r) = bounds[(y - first) as usize];
                    self.span(y, l as i32, r as i32, col);
                }
                return;
            }
        }
        let mut y0 = self.hi;
        let mut y1 = self.lo;
        for &(_, y) in pts {
            y0 = y0.min(y);
            y1 = y1.max(y)
        }
        for y in y0.max(self.lo)..y1.min(self.hi) {
            let (mut l, mut r) = (466, -1);
            let mut a = pts[pts.len() - 1];
            for &b in pts {
                if (a.1 <= y) != (b.1 <= y) {
                    let x = a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1);
                    l = l.min(x);
                    r = r.max(x);
                }
                a = b
            }
            self.span(y, l, r, col);
        }
    }
    fn capsule(&mut self, p: P, q: P, r: i32, col: C) {
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let n = root(dx * dx + dy * dy).max(1);
        let (u, v) = (dy * r / n, -dx * r / n);
        self.poly(
            &[
                (p.0 + u, p.1 + v),
                (q.0 + u, q.1 + v),
                (q.0 - u, q.1 - v),
                (p.0 - u, p.1 - v),
            ],
            col,
        );
        self.disk(p, r, col);
        self.disk(q, r, col)
    }
    fn arc(&mut self, o: P, r: i32, start: i32, end: i32, w: i32, col: C) {
        if o.1 - r - w >= self.hi || o.1 + r + w < self.lo {
            return;
        }
        let mut p = polar(o, start, r);
        // Accumulate overlapping disk runs before writing each row.
        // Flush disjoint intervals so the open middle stays untouched.
        let first = (o.1-r-w).max(self.lo);
        let last = (o.1+r+w+1).min(self.hi);
        if (5..=32).contains(&w) && last-first <= 264 && self.map.0 >= 256 {
            let mut width = [0; 33];
            for j in 0..=w {
                width[j as usize] = root(w*w+w/2-j*j);
            }
            let mut rows = [(1i16,0i16); 264];
            for i in core::iter::once(start).chain((start+1..=end).step_by(5)) {
                let q = polar(o,i,r);
                for y in first.max(q.1-w)..last.min(q.1+w+1) {
                    let dx = width[(y-q.1).unsigned_abs() as usize];
                    let (l,r) = ((q.0-dx) as i16,(q.0+dx) as i16);
                    let b = &mut rows[(y-first) as usize];
                    if b.0 > b.1 {
                        *b = (l,r);
                    } else if l > b.1+1 || r+1 < b.0 {
                        self.span(y,b.0 as i32,b.1 as i32,col);
                        *b = (l,r);
                    } else {
                        b.0 = b.0.min(l);
                        b.1 = b.1.max(r);
                    }
                }
            }
            for y in first..last {
                let (l,r) = rows[(y-first) as usize];
                if l <= r { self.span(y,l as i32,r as i32,col); }
            }
            return;
        }
        for i in (start + 1..=end).step_by(if w > 4 { 5 } else { 2 }) {
            let q = polar(o, i, r);
            if w > 4 {
                self.disk(q, w, col)
            } else {
                self.line(p, q, w, col)
            }
            p = q
        }
        self.disk(polar(o, start, r), w, col);
    }
    fn curve(&mut self, a: P, b: P, d: P, col: C) {
        if a.1.min(b.1).min(d.1) >= self.hi || a.1.max(b.1).max(d.1) < self.lo {
            return;
        }
        let mut p = a;
        for j in 1..=32 {
            let i = 32 - j;
            let q = (
                (a.0 * i * i + 2 * b.0 * i * j + d.0 * j * j) / 1024,
                (a.1 * i * i + 2 * b.1 * i * j + d.1 * j * j) / 1024,
            );
            self.line(p, q, 0, col);
            p = q
        }
    }
}
const FONT: [[u8; 7]; 10] = [
    [14, 17, 17, 17, 17, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [30, 1, 1, 14, 1, 1, 30],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 16, 30, 1, 17, 14],
    [7, 8, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 2, 28],
];
fn matrix(g: &mut Canvas, nums: [u8; 4], col: C, radius: i32) {
    if !g.fx.moving && (g.lo > 282 || g.hi < 184) {
        return;
    }
    for (i, d) in nums.into_iter().enumerate() {
        g.group(36 + i, ([97, 174, 292, 369][i], 233), 48);
        for (j, &row) in FONT[d as usize % 10].iter().enumerate() {
            for k in 0..5 {
                if row & (16 >> k) != 0 {
                    g.disk(
                        ([71, 148, 266, 343][i] + k * 13, 194 + j as i32 * 13),
                        radius,
                        col,
                    )
                }
            }
        }
    }
    for y in [220, 246] {
        g.group(if y == 220 { 40 } else { 41 }, (233, y), 9);
        g.disk((233, y), radius, col)
    }
}
include!("numerals.rs");
pub struct Motion {
    from: P,
    to: P,
    start: i32,
    at: u32,
}
fn ease(ms: i32, duration: i32) -> i32 {
    let u = ms.clamp(0, duration) * 1024 / duration;
    (u * u * (3072 - 2 * u) + 524288) >> 20
}
impl Motion {
    pub fn new(now: u32) -> Self {
        Self {
            from: (233, 233),
            to: (233, 233),
            start: 0,
            at: now.wrapping_sub(2000),
        }
    }
    fn sample(&self, now: u32) -> (P, i32) {
        let t = now.wrapping_sub(self.at).min(1350) as i32;
        let progress = ease(t, 360);
        let mix = |a: i32, b: i32| a + (((b - a) * progress + 512) >> 10);
        let point = (mix(self.from.0, self.to.0), mix(self.from.1, self.to.1));
        let strength = match t {
            0..360 => mix(self.start, 80),
            360..980 => 80 - ((88 * ease(t - 360, 620) + 512) >> 10),
            _ => -8 + ((8 * ease(t - 980, 370) + 512) >> 10),
        };
        (point, strength)
    }
    pub fn tap(&mut self, x: i16, y: i16, now: u32) {
        let (point, strength) = self.sample(now);
        self.to = (x.clamp(0, 465) as i32, y.clamp(0, 465) as i32);
        self.from = if strength == 0 { self.to } else { point };
        self.start = strength;
        self.at = now;
    }
}
struct Scene {
    theme: u8,
    zoom: i32,
    gravity: P,
    twist: i32,
    bounce: i32,
    spring: i32,
    fraction: i32,
    tap: P,
    t: i32,
    kick: i32,
    nums: [u8; 4],
    second_ms: i32,
}
impl Scene {
    fn push(&self, (x, y): P) -> i32 {
        if self.kick == 0 { return 0; }
        let dx = x - self.tap.0;
        let dy = y - self.tap.1;
        self.kick * (320 - root(dx * dx + dy * dy)).clamp(0, 230) / 230
    }
    // Fractional-degree interpolation for the slow floating paths.
    fn wave(&self, a: i32, r: i32) -> i32 {
        let v = SIN[a.rem_euclid(360) as usize] as i32;
        let w = SIN[(a + 1).rem_euclid(360) as usize] as i32;
        ((v * 1000 + (w - v) * self.fraction) * r + 512000).div_euclid(1024000)
    }
    fn float(&self, p: P, i: i32) -> P {
        let amp = self.push(p);
        let a = self.t + i * 87;
        (
            p.0 * 64
                + self.wave(a, 576)
                + self.gravity.0 * (6 + i % 4) / 8
                + self.spring * sin(i * 127 + 45, 64) / 64
                + amp * 64 * (p.0 - self.tap.0 + sin(i * 113 + 40, 80)) / 315,
            p.1 * 64
                + self.wave(a + 90, 512)
                + self.gravity.1 * (6 + i % 4) / 8
                + self.spring * sin(i * 127 + 135, 64) / 64
                + amp * 64 * (p.1 - self.tap.1 + sin(i * 233 + 15, 60)) / 415,
        )
    }
    fn drift(&self, p: P, i: i32) -> P {
        let (x, y) = self.float(p, i);
        ((x + 32) >> 6, (y + 32) >> 6)
    }
    fn relay(&self, g: &mut Canvas, retained: bool) {
        let (navy, red, blue, gold, peach) = (
            c(0x102f63),
            c(0xd21c35),
            c(0x839fe1),
            c(0xffcb05),
            c(0xf68b58),
        );
        // Keep the entire numeral band clear by construction, including
        // maximum zoom, a full tilt and the crest of a shake.
        if retained {
            paint(&mut g.px[..183 * W], 0);
            for row in g.px[183 * W..283 * W].chunks_exact_mut(W) {
                paint(&mut row[..60], 0);
                paint(&mut row[406..], 0);
            }
            paint(&mut g.px[283 * W..], 0);
        } else if !g.fx.moving {
            paint(g.px, 0);
        }
        let shift =
            (self.wave(self.t, 14) + self.gravity.0 / 160 + self.bounce / 2 + self.kick / 5)
                .clamp(-44, 44);
        for (id, (x, y, w, h, ink)) in [
            (83, 81, 102, 127, peach),
            (182, 41, 126, 84, blue),
            (248, 102, 144, 70, red),
            (362, 61, 87, 105, gold),
            (404, 116, 86, 98, blue),
            (100, 116, 120, 54, red),
            (42, 143, 61, 64, gold),
            (368, 114, 63, 50, peach),
            (62, 354, 89, 83, blue),
            (141, 377, 130, 134, red),
            (183, 414, 103, 104, gold),
            (85, 370, 92, 65, peach),
            (300, 399, 83, 155, blue),
            (358, 409, 114, 107, red),
            (416, 331, 89, 75, gold),
        ]
        .into_iter()
        .enumerate()
        {
            let (w, h) = (self.z(w), self.z(h));
            let top = if y < 233 {
                (y - h / 2).min(176 - (x % 5) * 8 - h)
            } else {
                (y - h / 2).max(290 + (x % 5) * 8)
            };
            let cx = x + shift * (x % 3 - 1);
            g.scaled_group(id, (cx, top + h / 2), w.max(h) / 2, 340);
            g.rect(cx - w / 2, top, w, h, ink)
        }
        for (j, x) in [23, 443].into_iter().enumerate() {
            let y = 233 + self.wave(self.t + j as i32 * 180, 25) + self.gravity.1 / 160;
            g.group(33 + j, (x, y), 24);
            g.disk((x, y), self.z(13), if j == 0 { blue } else { gold });
            g.ring((x, y), self.z(19), 2, IVORY)
        }
        g.scaled_group(15, (125, 360), 54, 360);
        for i in 0..18 {
            for j in 0..15 {
                if i * i + j * j < 276 {
                    let x = 76 + i*6;
                    let y = 317 + j*6;
                    let r = 1 + (i+j)%2;
                    if !g.fx.moving && g.origin == 0 && g.end == 466 {
                        let at = (y*466+x) as usize;
                        if r == 1 {
                            g.px[at-W] = navy;
                            g.px[at-1..at+2].fill(navy);
                            g.px[at+W] = navy;
                        } else {
                            for k in [at-2*W,at+2*W] { g.px[k-1..k+2].fill(navy); }
                            for k in [at-W,at,at+W] { g.px[k-2..k+3].fill(navy); }
                        }
                    } else { g.disk((x,y),r,navy) }
                }
            }
        }
        for (i, (p, r, a, b)) in [
            ((323, 102), 55, gold, blue),
            ((129, 98), 27, peach, navy),
            ((163, 366), 52, blue, gold),
            ((374, 353), 26, peach, navy),
        ]
        .into_iter()
        .enumerate()
        {
            let r = self.z(r + self.push(p) / 5);
            let (x, y) = self.float(p, i as i32);
            let y = if p.1 < 233 {
                y.min((174 - r) * 64)
            } else {
                y.max((292 + r) * 64)
            };
            g.scaled_group(16 + i, (x >> 6, y >> 6), r, 430);
            g.float_circle((x, y), r, 500, a);
            let q = ((x + 32) >> 6, (y + 32) >> 6);
            let split = self.wave(self.t + i as i32 * 100, r / 2) + self.twist;
            for row in (q.1 - r).max(g.lo)..=(q.1 + r).min(g.hi - 1) {
                let dx = root(r * r - (row - q.1) * (row - q.1));
                g.span(row, q.0 + split.max(-dx), q.0 + dx, b)
            }
        }
        for j in 0..3 {
            let w = (self.z(122 + j * 43) + self.wave(self.t + j * 37, 9) + self.kick / 3).min(226);
            for sign in [-1, 1] {
                for side in [-1, 1] {
                    g.scaled_group(
                        (20 + j * 4 + (sign + 1) + (side + 1) / 2) as usize,
                        (233 + side * w / 2, 233 + sign * 115),
                        115,
                        190,
                    );
                    let tip = (233, 233 + sign * 66);
                    let p = (233 + side * w, 233 + sign * (62 + j * 6));
                    let mid = (
                        233 + side * w * 2 / 5,
                        233 + sign * (131 + 20 * j + self.wave(self.t + j * 32, 9)),
                    );
                    g.curve(tip, (233 + side * 22, mid.1), mid, IVORY);
                    g.curve(mid, (p.0, mid.1), p, IVORY)
                }
            }
        }
        g.scaled_group(32, (233, 233), 290, 88);
        for y in (5..466).step_by(23) {
            if !(175..292).contains(&y) {
                for x in (5..466).step_by(23) {
                    if !g.fx.moving && x < 465 && y >= g.lo && y+1 < g.hi {
                        let pos = (y-g.lo) as usize * W + x as usize;
                        g.px[pos..pos+2].fill(c(0xfbe6c1));
                        g.px[pos+W..pos+W+2].fill(c(0xfbe6c1));
                    } else { g.rect(x, y, 2, 2, c(0xfbe6c1)) }
                }
            }
        }
        if !retained { matrix(g, self.nums, 0xffff, 5); }
    }

    fn tumble(&self, g: &mut Canvas, retained: bool) {
        let (red, blue, yellow, green, coal) = (
            c(self.colors()[0]),
            c(self.colors()[1]),
            c(self.colors()[2]),
            c(self.colors()[3]),
            c(0x303032),
        );
        if retained {
            // Preserve the native clock box across idle frames.
            paint(&mut g.px[..50 * W], 0);
            for row in g.px[50 * W..408 * W].chunks_exact_mut(W) {
                paint(&mut row[..78], 0);
                paint(&mut row[392..], 0);
            }
            paint(&mut g.px[408 * W..], 0);
        } else if !g.fx.moving {
            paint(g.px, 0);
        }
        // kind, centre, radius, angle, ink
        for (i, (kind, x, y, r, a, col)) in [
            (1, 75, 99, 40, -14, red),
            (0, 235, 24, 35, 0, coal),
            (3, 145, 62, 17, 65, yellow),
            (0, 181, 29, 17, 0, green),
            (2, 315, 57, 34, 39, blue),
            (0, 368, 96, 20, 0, green),
            (1, 415, 156, 30, 22, red),
            (0, 58, 194, 36, 0, blue),
            (0, 414, 262, 35, 0, coal),
            (3, 62, 322, 22, -20, coal),
            (1, 233, 405, 19, -14, red),
            (0, 316, 408, 42, 0, green),
            (1, 399, 330, 35, 4, yellow),
            (2, 133, 406, 43, 17, yellow),
            (0, 209, 452, 21, 0, blue),
            (0, 91, 354, 16, 0, green),
            (3, 286, 461, 14, -14, coal),
            (1, 45, 267, 12, 12, red),
            (0, 385, 208, 13, 0, yellow),
            (0, 420, 380, 12, 0, blue),
        ]
        .into_iter()
        .enumerate()
        {
            let p = (x, y);
            let k = self.push(p);
            let r = self.z(r + r * k / 460);
            let a = a + self.twist + (k + self.bounce) * if i % 2 == 0 { 1 } else { -1 };
            // Keep each whole shape outside the protected type area.
            let (mut fx, mut fy) = self.float(p, i as i32);
            let extent = match kind {
                0 => r + 1,
                3 => 2 * r + 1,
                _ => r * 14 / 10 + 3,
            };
            if y < 90 || y > 378 {
                if y < 90 {
                    fy = fy.min((49 - extent) * 64)
                } else {
                    fy = fy.max((409 + extent) * 64)
                }
            } else if x < 233 {
                fx = fx.min((77 - extent) * 64)
            } else {
                fx = fx.max((393 + extent) * 64)
            }
            let o = ((fx + 32) >> 6, (fy + 32) >> 6);
            g.group(i, o, extent);
            if o.1 + 2 * r < g.lo || o.1 - 2 * r >= g.hi {
                continue;
            }
            match kind {
                0 => g.float_circle((fx, fy), r, 500, col),
                3 => g.capsule(polar(o, a, r), polar(o, a, -r), r, col),
                _ => {
                    // One rounded outline replaces the polygon plus four edge capsules.
                    let mut pts = [(0, 0); 12];
                    let n = if kind == 1 { 4 } else { 3 };
                    let corner = (r / 8).max(2);
                    for j in 0..n {
                        let angle = a + if n == 4 { 45 } else { 0 } + 360 * j / n;
                        let center = polar(o, angle, if n == 4 { r * 12 / 10 } else { r });
                        for d in -1..=1 {
                            pts[(3 * j + d + 1) as usize] =
                                polar(center, angle + d * 180 / n, corner);
                        }
                    }
                    g.poly(&pts[..(n * 3) as usize], col);
                }
            }
        }
        if !retained { self.stacked(g, false); }
    }
    fn hands(&self, g: &mut Canvas, ink: C, tip: C) {
        let (h, m) = (
            self.nums[0] as i32 * 10 + self.nums[1] as i32,
            self.nums[2] as i32 * 10 + self.nums[3] as i32,
        );
        let o = (233, 233);
        for j in 0..12 {
            let a = j * 30;
            g.group(10 + j as usize, polar(o, a, 204), 11);
            g.capsule(
                polar(o, a, if j % 3 == 0 { 196 } else { 204 }),
                polar(o, a, 211),
                if j % 3 == 0 { 4 } else { 2 },
                ink,
            )
        }
        for (a, r, w) in [(30 * h + m / 2 - 90, 99, 9), (6 * m - 90, 151, 6)] {
            g.group(
                if w == 9 { 22 } else { 23 },
                polar(o, a, (r - 13) / 2),
                r / 2 + 10,
            );
            if g.fx.pop_ms < 480 && g.fx.mix == 0 {
                g.anchor_hand();
            }
            if ink == IVORY {
                g.capsule(polar(o, a, -13), polar(o, a, r), w + 2, 0)
            }
            g.capsule(polar(o, a, -13), polar(o, a, r), w, ink)
        }
        // Interpolate the unit vector between degree samples before rounding.
        let angle = self.second_ms * 6;
        let sweep = |r: i32| {
            let component = |shift: i32| {
                let d = angle / 1000 + shift;
                let a = SIN[d.rem_euclid(360) as usize] as i32;
                let b = SIN[(d + 1).rem_euclid(360) as usize] as i32;
                ((a * 1000 + (b - a) * (angle % 1000)) * r + 512000).div_euclid(1024000)
            };
            (o.0 + component(0), o.1 + component(-90))
        };
        g.group(24, sweep(69), 102);
        if g.fx.pop_ms < 480 && g.fx.mix == 0 {
            g.anchor_hand();
        }
        let end = sweep(168);
        g.line(sweep(-30), end, 1, tip);
        g.disk(end, 6, tip);
        g.group(25, o, 15);
        g.disk(o, 14, ink);
        g.disk(o, 6, tip)
    }
    fn loop_face(&self, g: &mut Canvas) {
        let (mint, salmon, ember, line) = (c(0xbad5bc), c(0xf5c7af), c(0xff8b45), c(0x817e77));
        if !g.fx.moving { paint(g.px, DARK); }
        let a = self.t;
        let p = self.drift((135, 151), 2);
        g.group(0, p, 80);
        let t = 128 + self.twist + self.push((105, 108));
        g.arc(p, self.z(64), t, t + 115, self.z(20), salmon);
        g.disk(polar(p, t + 115, self.z(64)), self.z(16), ember);
        let u = self.drift((165, 332), 1);
        g.group(1, u, 80);
        let w = 227 + self.twist - self.push(u);
        g.arc(u, self.z(29), w, w + 180, self.z(16), mint);
        for i in [0, 180] {
            let b = polar(u, w + i, self.z(29));
            let q = polar(b, w - 90, self.z(55));
            g.capsule(b, q, self.z(16), mint);
            if i == 180 {
                g.disk(q, self.z(12), ember)
            }
        }
        let q = self.drift((332, 298), 4);
        g.group(2, q, 80);
        let r = self.z(64 + self.push(q) / 4);
        let dot = self.z(24);
        g.ring(q, r, 3, c(0xb9b8aa));
        let sub = polar(self.float((332, 298), 4), a + 87 + self.push(q), r * 64);
        let pt = ((sub.0 + 32) >> 6, (sub.1 + 32) >> 6);
        g.group(4, pt, 26);
        g.float_circle(sub, dot, 500, c(0x9999cb));
        for j in (pt.1 - dot).max(g.lo)..(pt.1 + dot + 1).min(g.hi) {
            let dx = root(dot * dot - (j - pt.1) * (j - pt.1));
            let h = r * r - (j - q.1) * (j - q.1);
            if h >= 0 {
                g.span(
                    j,
                    (pt.0 - dx).max(q.0 - root(h)),
                    (pt.0 + dx).min(q.0 + root(h)),
                    IVORY,
                )
            }
        }
        let v = self.drift((318, 115), 7);
        g.group(3, v, 80);
        let t = 62 + self.twist + self.push(v) / 2;
        g.arc(v, self.z(25), t + 90, t + 270, 1, line);
        for s in [-1, 1] {
            let b = polar(v, t + 90, s * self.z(25));
            g.line(
                b,
                polar(b, t, self.z(if s == 1 { 96 } else { 74 })),
                1,
                line,
            )
        }
        let b = local(v, t, self.z(73), -self.z(25));
        g.line(b, polar(b, t + 90, self.z(81)), 1, line);
        g.disk(b, self.z(14), mint);
        g.disk(b, self.z(4), DARK);
    }
    fn branch(&self, g: &mut Canvas) {
        // Keep the base anchored. Bend each row together, with more travel
        // near the tips. The slow wave lags along the stem.
        let data: &[u8] = include!("branch_data.rs");
        let at = |row: usize| 530 + u16::from_le_bytes([data[2 * row], data[2 * row + 1]]) as usize;
        let wind = self.gravity.0 - self.gravity.1 / 2 + self.spring * 70 / 64
            - self.push((357, 126)) * 32;
        let base = self.gravity.0 / 3;
        let mut last_band = -1000;
        let mut gust = 0;
        for y in g.lo..g.hi {
            let source = if self.zoom == 100 { y } else { 148 + (y - 148) * 100 / self.zoom };
            if !(0..264).contains(&source) {
                continue;
            }
            let row = source as usize;
            let h = 259 - y;
            if h/4 != last_band {
                last_band = h/4;
                gust = wind + self.wave(self.t + 65 - last_band, 960);
            }
            let bend = base + gust * h * h / 65536;
            for v in data[at(row)..at(row + 1)].chunks_exact(6) {
                let x = |i: usize| {
                    let raw = u16::from_le_bytes([v[i], v[i + 1]]) as i32;
                    if self.zoom == 100 { bend + raw }
                    else { bend + 352 * 64 + self.z(raw - 352 * 64) }
                };
                let (l, m, r) = (x(0), x(2), x(4));
                // A scaled leaf row is opaque. Clip the two shades
                // together, avoiding drawing the light half twice.
                let (s, dx, dy) = g.map;
                if g.fx.moving && s <= 1024 {
                    let py = ((y*s+dy)>>10)-g.origin;
                    if py as u32 >= (g.end-g.origin) as u32 { continue; }
                    let project = |u| (((u+32)>>6)*s+dx)>>10;
                    let x0: i32 = project(l);
                    let x1: i32 = project(m);
                    let x2: i32 = ((((r+32)>>6)+1)*s+dx)>>10;
                    let start = x0.max(0);
                    let stop = if r-l > 256 { x2.max(x1+1) } else { x2.max(x0+1) }.min(466);
                    if start < stop {
                        let split = if r-l > 256 { x1.clamp(start,stop) } else { stop };
                        let pos = py as usize * W;
                        if start < split {
                            paint(&mut g.px[pos+start as usize..pos+split as usize],c(0x797e6d));
                        }
                        if split < stop {
                            paint(&mut g.px[pos+split as usize..pos+stop as usize],c(0x959984));
                        }
                        g.fx.touched.0 = g.fx.touched.0.min(py);
                        g.fx.touched.1 = g.fx.touched.1.max(py+1);
                    }
                    continue;
                }
                g.soft_span(y, l, r, c(0x797e6d));
                if r - l > 256 {
                    g.soft_span(y, m, r, c(0x959984))
                }
            }
        }
    }

    fn tide(&self, g: &mut Canvas) {
        let (butter, sage, sky, sand) = (c(0xece8af), c(0xb7bf9f), c(0xbed5e4), c(0xc5a462));
        let a = self.t;
        let (offset, left, right) = (
            self.wave(a, 13) + self.gravity.1 / 256 + self.bounce / 6,
            self.push((49, 252)) / 3 + self.gravity.0 / 160,
            self.push((400, 244)) / 3 - self.gravity.0 / 192,
        );
        // Composite from front to back so each background pixel is written once.
        let mut maps = [g.map; 5];
        let (mut lo, mut hi) = (g.lo, g.hi);
        if g.fx.moving {
            lo = 466;
            hi = 0;
            let centers = [(95, 300), (125, 100), (140, 155), (235, 235), (415, 215)];
            for (i, center) in centers.into_iter().enumerate() {
                g.group(i, center, 245);
                maps[i] = g.map;
                lo = lo.min(g.lo);
                hi = hi.max(g.hi);
            }
        }
        for y in lo..hi {
            let i = y + offset;
            let blue = 187 + sin(i * 2 / 3, 50) + sin(a + i, 14) + (y - 343) / 2
                - (301 - i).max(0).pow(2) / 51;
            let gray = 413 - sin(i + 57, 55) - right;
            let yellow = 247 + sin(i + 40, 81) - i / 2 - (i - 122).max(0).pow(2) / 34;
            let green = 121 + sin(i * 2 / 3, 42) + sin(a + i, 9) + left;
            if !g.fx.moving {
                // Tide covers each row exactly once. Fill adjacent ranges
                // directly, avoiding transformed span setup for five layers.
                let row = (y-g.lo) as usize * W;
                let mut tail = &mut g.px[row..row+W];
                let mut x = 0;
                for (end, ink) in [(blue+1,sky),((yellow+1).min(gray),butter),
                    ((green+1).min(gray),sage),(gray,c(0xf6f2e4))] {
                    let n = (end.clamp(x,466)-x) as usize;
                    if n != 0 {
                        let (head,rest) = tail.split_at_mut(n);
                        paint(head,ink);
                        tail = rest;
                        x += n as i32;
                    }
                }
                paint(tail,c(0xddd6cb));
                continue;
            }
            // The five layers share a scale but move independently.
            // Clip in destination coordinates without reconfiguring the
            // canvas for each run. Keep source order for overlapping layers.
            if maps[0].0 <= 1024 && maps.iter().all(|m| m.0 == maps[0].0) {
                let s = maps[0].0;
                let mut emit = |idx:usize,l:i32,r:i32,col| {
                    if l > r { return; }
                    let (_,dx,dy) = maps[idx];
                    let py = ((y*s+dy)>>10)-g.origin;
                    if py as u32 >= (g.end-g.origin) as u32 { return; }
                    let first = (l*s+dx)>>10;
                    let last = (((r+1)*s+dx)>>10).max(first+1).min(466);
                    let first = first.max(0);
                    if first < last {
                        let pos = py as usize * W;
                        paint(&mut g.px[pos+first as usize..pos+last as usize],col);
                        g.fx.touched.0 = g.fx.touched.0.min(py);
                        g.fx.touched.1 = g.fx.touched.1.max(py+1);
                    }
                };
                emit(0,0,blue,sky);
                emit(1,blue+1,yellow.min(gray-1),butter);
                emit(2,blue.max(yellow)+1,green.min(gray-1),sage);
                emit(3,blue.max(yellow).max(green)+1,gray-1,c(0xf6f2e4));
                emit(4,gray.max(blue+1),465,c(0xddd6cb));
                continue;
            }
            g.map = maps[0];
            g.span(y, 0, blue, sky);
            g.map = maps[1];
            g.span(y, blue + 1, yellow.min(gray - 1), butter);
            g.map = maps[2];
            g.span(y, blue.max(yellow) + 1, green.min(gray - 1), sage);
            g.map = maps[3];
            g.span(y, blue.max(yellow).max(green) + 1, gray - 1, c(0xf6f2e4));
            g.map = maps[4];
            g.span(y, gray.max(blue + 1), 465, c(0xddd6cb));
        }
        g.group(5, (364, 392), 84);
        let p = self.drift((364, 392), 6);
        g.float_circle(
            self.float((364, 392), 6),
            self.z(84 + self.push(p) / 4),
            500,
            sand,
        );
        g.group(6, (53, 172), 46);
        g.float_circle(self.float((53, 172), 7), self.z(46), 500, c(0x919eac));
        g.group(7, (340, 151), 142);
        self.branch(g);
    }
}
// The loader reserves memory for stock UI before granting an arena. Keep
// the original static strips for loaders without memory or with little space.
pub struct Scratch {
    arena: Option<cmf_wp2_app::memory::Arena<'static>>,
    digits: Option<([u8; 4], u8, u8)>,
    pile: Option<(u8, i32, i32)>,
}
impl Scratch {
    pub fn new(a: &'static Api, canvas: bool) -> Self {
        let arena = if canvas {
            cmf_wp2_app::memory::Memory::open(a).ok()
                .and_then(|m| m.take(2 * W * 64..=2 * W * W).ok())
        } else { None };
        Self { arena, digits: None, pile: None }
    }
    pub fn mode(&self) -> u8 {
        match self.arena.as_ref() {
            None => 0,
            Some(m) if m.len() >= 2 * W * W => 2,
            Some(_) => 3,
        }
    }
}
pub fn show(
    a: &Api,
    direct: Option<&mut cmf_wp2_app::Display>,
    scratch: &mut Scratch,
    style: u8,
    m: &Motion,
    tilt: &mut crate::tilt::Tilt,
    ambient: bool,

    theme: u8,
    zoom: i32,
    editing: bool, animate: bool,
    fx: &mut Play,
) -> bool {
    let mut frame = if let Some(d) = direct {
        let Ok(f) = d.acquire() else { return false };
        Some(f)
    } else {
        None
    };
    let Some(clock) = a.time() else { return false };
    let now = a.now();
    let (tap, kick) = m.sample(now);
    let (gx, gy, spring) = tilt.frame(now);
    if ambient || editing {
        fx.moving = false;
        fx.last = now;
    } else {
        fx.frame(now, gx, gy, spring)
    }
    let bounce = (spring + 32) >> 6;
    let phase = now % 6000 * 60;
    let scene = Scene {
        theme,
        zoom,
        gravity: (gx, gy),
        twist: gx / 168,
        spring,
        bounce,
        fraction: (phase % 1000) as i32,
        tap,
        kick,
        t: (phase / 1000) as i32,
        second_ms: clock.second as i32 * 1000 + (clock.millis as i32).min(999),
        nums: [
            clock.hour % 24 / 10,
            clock.hour % 10,
            clock.minute % 60 / 10,
            clock.minute % 10,
        ],
    };
    // SAFETY: the single app thread finishes every synchronous BLIT before reusing the strip.
    // The digital faces each keep a clear central region at rest. AOD, menu, physics, pop, palette or clock changes
    // invalidate it. Never reuse a region in a strip or a leased buffer.
    let key = (scratch.mode() == 2 && matches!(style, 2 | 3) && !ambient && !editing && !fx.moving)
        .then_some((scene.nums, theme, style));
    let retained = key.is_some() && key == scratch.digits;
    scratch.digits = key;
    // Only a persistent full buffer can keep the blank rows above a pile.
    // Invalidate on any face/lifecycle change or failed transfer.
    let track = scratch.mode() == 2 && fx.moving && !ambient && !editing;
    let prev = scratch.pile.take().filter(|p| track && p.0 == style);
    fx.touched = (466, 0);
    let render = |mut g: Canvas| {
        if ambient {
            scene.dim(&mut g, style);
        } else if editing {
            menu(&mut g, style, animate);
        } else {
            if g.fx.moving {
                let bg = match style { 4 => DARK, 5 => c(0xf6f2e4), _ => 0 };
                if let Some((_, top, bottom)) = prev {
                    paint(&mut g.px[top as usize * W..bottom as usize * W], bg);
                } else {
                    paint(g.px, bg);
                }
            }
            match style {
                2 => scene.relay(&mut g, retained),
                3 => scene.tumble(&mut g, retained),
                4 => scene.loop_face(&mut g),
                _ => scene.tide(&mut g),
            }
            if style == 4 {
                scene.hands(&mut g, IVORY, c(0xff8b45))
            }
            if style == 5 {
                scene.hands(&mut g, c(0x303934), c(0xd16742))
            }
        }
    };
    if let Some(mut f) = frame.take() {
        render(Canvas {
            fx,
            map: (1024, 0, 0),
            origin: 0,
            end: 466,
            px: f.pixels(),
            lo: 0,
            hi: 466,
        });
        f.present().is_ok()
    } else {
        let pixels: &mut [u16] = match scratch.arena.as_mut() {
            // SAFETY: the SDK gives an exclusive zeroed 64-byte aligned
            // allocation. All bit patterns are valid RGB565 pixels.
            Some(arena) => unsafe { arena.as_mut_slice().align_to_mut::<u16>().1 },
            None => unsafe { buffer() },
        };
        let rows = pixels.len() / W;
        for y in (0..W).step_by(rows) {
            let h = rows.min(W - y);
            render(Canvas {
                px: &mut pixels[..h * W],
                lo: if fx.moving { 0 } else { y as i32 },
                hi: if fx.moving { 466 } else { (y + h) as i32 },
                map: (1024, 0, 0),
                origin: y as i32,
                end: (y + h) as i32,
                fx,
            });
            let (top, bottom) = fx.touched;
            let (start, end) = match prev {
                Some((_, old_top, old_bottom)) => (top.min(old_top) as usize, bottom.max(old_bottom) as usize),
                None => (0, h),
            };
            if a.pixels(&pixels[start * W..end * W], 0, (y + start) as i16, 466, (end-start) as u16) != 0 {
                return false;
            }
            if track && bottom > top {
                scratch.pile = Some((style, top, bottom));
            }
        }
        a.show();
        true
    }
}
