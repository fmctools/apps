#![cfg_attr(any(target_os = "none", wp2_sim), no_main, cfg_attr(target_os = "none", no_std))]

#[cfg(not(any(target_os = "none", wp2_sim)))]
fn main() {}

#[cfg(any(target_os = "none", wp2_sim))]
mod device {
    use cmf_wp2_app::{Api, BUTTON, CROWN, RESUME, TOUCH_DOWN, TOUCH_UP};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    const BLACK: u16 = 0x0000;
    const WHITE: u16 = 0xFFFF;
    const GREY: u16 = 0x39E7;
    // branco, laranja, vermelho, verde, azul, amarelo
    const COLORS: [u16; 6] = [0xFFFF, 0xFD20, 0xF800, 0x07E0, 0x001F, 0xFFE0];
    const BRUSH: i32 = 6;
    const BAR: i16 = 60;
    const MAX: usize = 150;

    #[derive(Clone, Copy)]
    struct Seg {
        x0: i16,
        y0: i16,
        x1: i16,
        y1: i16,
        c: u16,
    }

    const EMPTY: Seg = Seg { x0: 0, y0: 0, x1: 0, y1: 0, c: 0 };

    fn blob(api: &Api, x: i32, y: i32, c: u16) {
        api.rect((x - BRUSH / 2) as i16, (y - BRUSH / 2) as i16, BRUSH as u16, BRUSH as u16, c);
    }

    fn draw_seg(api: &Api, s: &Seg) {
        let dx = s.x1 as i32 - s.x0 as i32;
        let dy = s.y1 as i32 - s.y0 as i32;
        let n = dx.abs().max(dy.abs()).max(1);
        let mut i = 0;
        while i <= n {
            blob(api, s.x0 as i32 + dx * i / n, s.y0 as i32 + dy * i / n, s.c);
            i += 3;
        }
        blob(api, s.x1 as i32, s.y1 as i32, s.c);
    }

    fn redraw(api: &Api, segs: &[Seg; MAX], count: usize, color: u16) {
        api.rect(0, 0, api.width, api.height, BLACK);
        for s in segs.iter().take(count) {
            draw_seg(api, s);
        }
        let top = api.height as i16 - BAR;
        api.rect(0, top, api.width, BAR as u16, GREY);
        api.text(api.width as i16 / 2 - 40, top + 18, "LIMPAR", WHITE);
        api.rect(api.width as i16 / 2 + 60, top + 14, 30, 30, color);
        api.show();
    }

    fn main(api: &'static Api) -> i32 {
        let mut segs = [EMPTY; MAX];
        let mut count = 0usize;
        let mut color_idx = 0usize;
        let mut start = (0i16, 0i16);
        let mut down = false;
        let limit = api.height as i16 - BAR;

        redraw(api, &segs, count, COLORS[color_idx]);
        loop {
            let Some(event) = api.event(u32::MAX) else { continue };
            match event.kind {
                BUTTON => return 0,
                CROWN if event.delta != 0 => {
                    let n = COLORS.len();
                    color_idx = if event.delta > 0 {
                        (color_idx + 1) % n
                    } else {
                        (color_idx + n - 1) % n
                    };
                }
                TOUCH_DOWN => {
                    if event.y >= limit {
                        count = 0;
                        down = false;
                    } else {
                        start = (event.x, event.y);
                        down = true;
                        continue;
                    }
                }
                TOUCH_UP => {
                    if !down {
                        continue;
                    }
                    down = false;
                    if count >= MAX {
                        continue;
                    }
                    let ey = if event.y >= limit { limit - 1 } else { event.y };
                    segs[count] = Seg {
                        x0: start.0,
                        y0: start.1,
                        x1: event.x,
                        y1: ey,
                        c: COLORS[color_idx],
                    };
                    count += 1;
                }
                RESUME => {}
                _ => continue,
            }
            redraw(api, &segs, count, COLORS[color_idx]);
        }
    }
}