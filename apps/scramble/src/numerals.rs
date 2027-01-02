fn edge(g: &mut Canvas, x: i32, y: i32, alpha: u8, ink: C) {
    if g.fx.moving {
        if alpha >= 7 {
            g.span(y, x, x, ink)
        }
        return;
    }
    let p = &mut g.px[(y - g.lo) as usize * W + x as usize];
    let blend = |mask: u16| {
        (((*p & mask) as u32 * (15 - alpha) as u32 + (ink & mask) as u32 * alpha as u32) / 15)
            as u16
            & mask
    };
    *p = blend(0xf800) | blend(0x07e0) | blend(31);
}
const LIME: C = c(0xeaff78);
const GLYPHS: &[u8] = include!("lettering_data.rs");
fn glyph(g: &mut Canvas, id: usize, cx: i32, cy: i32, div: i32, ink: C) {
    let at = |i: usize| u16::from_le_bytes([GLYPHS[i * 4], GLYPHS[i * 4 + 1]]) as usize;
    let x = cx - GLYPHS[id * 4 + 2] as i32 / (2 * div);
    let y = cy - GLYPHS[id * 4 + 3] as i32 / (2 * div);
    for p in GLYPHS[at(id)..at(id + 1)].chunks_exact(4) {
        let row = p[0] as i32;
        if row % div != 0 {
            continue;
        }
        let yy = y + row / div;
        if yy < g.lo {
            continue;
        }
        if yy >= g.hi {
            break;
        }
        let l = x + p[1] as i32 / div;
        let r = x + p[2] as i32 / div;
        if div == 1 {
            g.span(yy, l + 1, r - 1, ink);
            edge(g, l, yy, p[3] >> 4, ink);
            if r > l {
                edge(g, r, yy, p[3] & 15, ink)
            }
        } else {
            g.span(yy, l, r, ink)
        }
    }
}
fn menu(g: &mut Canvas, face: u8, animate: bool) {
    paint(g.px, c(0x090b0a));
    glyph(g, 10, 233, 34, 1, LIME);
    for i in 0..4usize {
        let x = 151 + (i % 2) as i32 * 164;
        let y = 117 + (i / 2) as i32 * 130;
        let selected = face == i as u8 + 2;
        g.disk((x, y), 52, c(0x222521));
        if selected {
            g.ring((x, y), 57, 3, LIME)
        }
        match i {
            0 => {
                g.rect(x - 33, y - 22, 37, 44, c(0xda253b));
                g.rect(x + 4, y - 22, 28, 44, c(0x718be0));
                g.disk((x + 7, y - 6), 19, c(0xffca22))
            }
            1 => {
                g.disk((x - 16, y - 13), 17, c(0x418bff));
                g.rect(x + 3, y, 25, 25, c(0xf64b41));
                g.disk((x - 15, y + 21), 10, LIME)
            }
            2 => {
                g.ring((x, y), 30, 4, c(0xb9d1af));
                g.disk((x + 21, y + 17), 14, c(0xf8baa2))
            }
            _ => {
                g.disk((x, y), 40, c(0xbed5e4));
                g.disk((x + 9, y + 13), 23, c(0xc5a462));
                g.line((x - 24, y - 23), (x + 20, y + 6), 1, c(0x303934))
            }
        }
        glyph(g, 12 + i, x, y + 68, 1, if selected { LIME } else { IVORY });
    }
    glyph(g, 16, 192, 357, 1, IVORY);
    g.capsule((287, 357), (320, 357), 17, if animate { LIME } else { c(0x494d48) });
    g.disk((if animate { 320 } else { 287 }, 357), 12, if animate { DARK } else { IVORY });
    g.capsule((187, 415), (279, 415), 26, c(0x292c27));
    glyph(g, 11, 233, 415, 1, IVORY)
}
impl Scene {
    fn z(&self, v: i32) -> i32 {
        v * self.zoom / 100
    }

    fn colors(&self) -> [u32; 4] {
        [
            [0xd9c4b3, 0xad9a90, 0xfff2e7, 0x98857b],
            [0xb5dbb7, 0x83af99, 0xe3f8de, 0x72957b],
            [0xa2d9ff, 0x6c9cca, 0xe4f7ff, 0x6182aa],
            [0xffb09c, 0xde8077, 0xffede2, 0xb76157],
            [0xd1bbff, 0xa18aca, 0xf7edff, 0x9076b4],
            [0xd1d1d1, 0xaaaaaa, 0xffffff, 0x888888],
        ][self.theme as usize]
    }
    // Lossless glyph data from github.com/tiraq-official/pure-pixel/src/digits.rs
    fn stacked(&self, g: &mut Canvas, dim: bool) {
        let data: &[u8] = include!("pixel_data.rs");
        let offset = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]) as usize;
        // Center the visible ink, including the stagger between rows.
        let widths = [77,44,66,67,78,68,69,63,72,69];
        let w = |i:usize| widths[self.nums[i] as usize];
        let left = 169 - w(0).max(w(2));
        let right = (288+w(1)).max(299+w(3));
        let mid = (left + right + 1) / 2;
        let shrink = |v:i32| (15*v + 8192 + 8) / 16 - 512;
        for i in [1usize, 0, 2, 3] {
            // Pure Pixel widget origins and z order, identical for awake and AOD.
            let (ox, oy) = [(79,52),(198,52),(79,213),(209,213)][i];
            let ox = 233 + shrink(ox-mid);
            let oy = 233 + shrink(oy-229);
            let (cx,cy) = (ox+84,oy+90);
            g.group(36 + i, (cx, cy), 91);
            if g.hi <= oy || g.lo >= oy + 193 { continue; }
            let base = 512 + self.nums[i] as usize * 5;
            let mut at = offset(base);
            let ink = [[0xD5C2B4, 0xAC9D94, 0xF6EEE6, 0xA4958B],[0xB8D8BA, 0x88AA8C, 0xE8F5E9, 0x7E9F83],[0xA8CCF0, 0x789EC4, 0xE3F2FD, 0x7096BC],[0xF2B8AA, 0xC48A7C, 0xFDEAE5, 0xBC8274],[0xD2C0F5, 0xA08EC4, 0xF1EAFF, 0x9886BC],[0xCCCCCC, 0x999999, 0xFFFFFF, 0x8C8C8C]][self.theme as usize][i];
            let mut pal = [c(ink); 13];
            pal[3] = 0;
            for k in 4..13 {
                let a = if k < 8 { (k-3)*4 } else if dim { (12-k)*5 } else { 20 };
                let mut col = 0;
                for shift in [0, 8, 16] {
                    col |= (((ink >> shift) & 255) * a as u32 / 20) << shift;
                }
                pal[k] = c(col);
            }
            // Once the pile has settled to its final scale, all movement
            // translates these runs by whole pixels. Reuse the idle strip
            // workspace only when the full frame lives elsewhere.
            let (s, dx, dy) = g.map;
            let cacheable = g.fx.moving && g.px.len() == W * W
                && s == 52000 / 91 && ((cx*s+dx) | (cy*s+dy)) & 1023 == 0;
            let key = 0xd100 + self.nums[i] as u16;
            let runs = if cacheable {
                // SAFETY: the single-threaded renderer never borrows the strip
                // for a full frame. Each of the four slots holds 1023 runs.
                let tmp = unsafe { buffer() };
                &mut tmp[i*2048..(i+1)*2048]
            } else {
                &mut [][..]
            };
            if cacheable && runs[0] == key {
                let x0 = ((cx*s+dx)>>10)-64;
                let y0 = ((cy*s+dy)>>10)-64;
                for pair in runs[2..runs[1] as usize].chunks_exact(2) {
                    let y = y0 + (pair[0] & 255) as i32;
                    let l = (x0 + (pair[1] & 255) as i32).max(0);
                    let r = (x0 + (pair[1] >> 8) as i32).min(466);
                    if (y as u32) < 466 && l < r {
                        let pos = y as usize * W;
                        let color = pal[(pair[0]>>8) as usize];
                        if r == l+1 {
                            g.px[pos+l as usize] = color;
                        } else {
                            paint(&mut g.px[pos+l as usize..pos+r as usize], color);
                        }
                        g.fx.touched.0 = g.fx.touched.0.min(y);
                        g.fx.touched.1 = g.fx.touched.1.max(y+1);
                    }
                }
                continue;
            }
            let mut used = 2;
            if cacheable { runs[0] = 0; }
            
            for j in 0..data[base + 4] as i32 {
                let row = data[base + 3] as i32 + j;
                let y = oy + shrink(row);
                if shrink(row+1) == shrink(row) { continue; }
                if !cacheable && y >= g.hi { break; }
                let mut x = data[base + 2] as i32;
                let end = at + 1 + data[at] as usize;
                let (scale, _, shift) = g.map;
                let visible_row = !g.fx.moving
                    || scale >= 1024
                    || ((y * scale + shift) >> 10) != (((y + 1) * scale + shift) >> 10);
                // During the pop, drop and return, every run in a
                // shrinking row lands on the same destination scanline.
                // Resolve the transform and clipping once for the row.
                if visible_row && g.fx.moving && !cacheable && scale <= 1024
                    && y >= g.lo && g.px.len() == W*W {
                    let dest = (y*scale+shift)>>10;
                    if (dest as usize) < W {
                        let start = dest as usize * W;
                        let line = &mut g.px[start..start+W];
                        let translate = ox*scale+dx;
                        let project = |u| (shrink(u)*scale+translate)>>10;
                        let mut left = project(x);
                        for &token in &data[at+1..end] {
                            let p = offset(token as usize*2);
                            for &run in &data[p+1..p+1+data[p] as usize] {
                                let state = (run>>4) as usize;
                                let next = x+(run&15) as i32+1;
                                let right = project(next);
                                if state >= 2 && shrink(next) != shrink(x) {
                                    let a = left.max(0);
                                    let b = if state == 2 {
                                        ((translate+(shrink(next)-1)*scale)>>10)+1
                                    } else { right.max(left+1) }.min(466);
                                    if b > a {
                                        let col = pal[state.max(3)];
                                        if b == a+1 {
                                            line[a as usize] = col;
                                        } else {
                                            paint(&mut line[a as usize..b as usize],col);
                                        }
                                    }
                                }
                                x = next;
                                left = right;
                            }
                        }
                        g.fx.touched.0 = g.fx.touched.0.min(dest);
                        g.fx.touched.1 = g.fx.touched.1.max(dest+1);
                    }
                } else if visible_row && (cacheable || y >= g.lo) {
                    for &token in &data[at + 1..end] {
                        let p = offset(token as usize * 2);
                        for &run in &data[p + 1..p + 1 + data[p] as usize] {
                            let state = (run >> 4) as usize;
                            let next = x + (run & 15) as i32 + 1;
                            let left = ox + shrink(x);
                            let right = ox + shrink(next);
                            if cacheable && state >= 2 && right > left && used <= runs.len() {
                                let u = (((left-cx)*s)>>10)+64;
                                let v = ((((right-cx)*s)>>10)+64).max(u+1);
                                let row_key = ((((y-cy)*s)>>10)+64) as u16
                                    | ((state.clamp(3,8) as u16)<<8);
                                if used > 2 && runs[used-2] == row_key && u <= (runs[used-1]>>8) as i32 {
                                    runs[used-1] = runs[used-1].max((runs[used-1]&255) | ((v as u16)<<8));
                                } else {
                                    if used+2 <= runs.len() {
                                        runs[used] = row_key;
                                        runs[used+1] = u as u16 | ((v as u16)<<8);
                                    }
                                    used+=2;
                                }
                            }
                            if state == 1 || state == 2 {
                                for u in left..right {
                                    edge(g, u, y, state as u8 * 5, 0)
                                }
                            } else if state >= 3 && right > left {
                                g.span(y, left, right - 1, pal[state])
                            }
                            x = next;
                        }
                    }
                }
                at = end;
            }
            if cacheable && used <= runs.len() {
                runs[1] = used as u16;
                runs[0] = key;
            }
        }
    }
}
