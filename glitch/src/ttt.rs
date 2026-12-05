// Tic Tac Toe for two people on one watch: white X and red O take turns, X first. Tap a cell to place the mark.

use crate::gfx::*;
use cmf_wp2_ui::color::{rgb565, Rgb};
use cmf_wp2_ui::draw::{line, ring};

const WHITEC_565: u16 = WHITE;
use cmf_wp2_ui::Surface;

const CS: i32 = 112;
const X0: i32 = C - CS * 3 / 2;
const Y0: i32 = C - CS * 3 / 2 - 4;
const LINES: [[usize; 3]; 8] = [[0, 1, 2], [3, 4, 5], [6, 7, 8], [0, 3, 6], [1, 4, 7], [2, 5, 8], [0, 4, 8], [2, 4, 6]];

pub struct Ttt {
    pub b: [u8; 9], // 0 empty, 1 X, 2 O
    pub turn: u8, // whose mark is next: 1 X, 2 O
    pub res: u8, // 0 playing, 1 X wins, 2 O wins, 3 draw
    wl: usize,
    wins: u32,
    best: u32,
    redraw: bool,
}

pub fn winner(b: &[u8; 9]) -> Option<usize> {
    LINES.iter().position(|l| b[l[0]] != 0 && b[l[0]] == b[l[1]] && b[l[1]] == b[l[2]])
}

impl Ttt {
    fn empties(&self) -> u32 {
        self.b.iter().filter(|v| **v == 0).count() as u32
    }

    fn judge(&mut self) -> u8 {
        if let Some(l) = winner(&self.b) {
            self.wl = l;
            self.res = self.b[LINES[l][0]];
            self.wins += 1;
            return EV_DOUBLE;
        }
        if self.empties() == 0 {
            self.res = 3;
            return EV_DONE;
        }
        0
    }
}

fn centre(i: usize) -> (i32, i32) {
    (X0 + (i as i32 % 3) * CS + CS / 2, Y0 + (i as i32 / 3) * CS + CS / 2)
}

impl Game for Ttt {
    fn new(seed: u32, best: u32) -> Self {
        let _ = seed;
        Ttt { b: [0; 9], turn: 1, res: 0, wl: 0, wins: 0, best, redraw: true }
    }

    fn period(&self) -> u32 {
        100
    }

    fn running(&self) -> bool {
        false
    }

    fn tick(&mut self) -> u8 {
        0
    }

    fn touch(&mut self, x: i32, y: i32, down: bool) -> u8 {
        if !down {
            return 0;
        }
        if self.res != 0 {
            self.b = [0; 9];
            self.turn = 1;
            self.res = 0;
            return EV_DIRTY;
        }
        let (cx, cy) = (x - X0, y - Y0);
        if cx < 0 || cy < 0 || cx >= CS * 3 || cy >= CS * 3 {
            return 0;
        }
        let i = (cy / CS * 3 + cx / CS) as usize;
        if self.b[i] != 0 {
            return 0;
        }
        self.b[i] = self.turn;
        self.turn = 3 - self.turn;
        let mut ev = self.judge();
        if ev == 0 {
            ev = EV_TICK;
        }
        ev | EV_DIRTY
    }

    fn crown(&mut self, _d: i32) -> u8 {
        0
    }

    fn score(&self) -> u32 {
        self.wins
    }

    fn draw<S: Surface>(&mut self, s: &mut S, _full: bool) {
        clear(s);
        for k in 1..3 {
            s.rect(X0 + k * CS - 3, Y0 + 6, 6, CS * 3 - 12, LINE);
            s.rect(X0 + 6, Y0 + k * CS - 3, CS * 3 - 12, 6, LINE);
        }
        let over = self.res == 1 || self.res == 2;
        let win = if over { LINES[self.wl] } else { [9; 3] };
        for i in 0..9 {
            let (cx, cy) = centre(i);
            let part = win.contains(&i);
            // after a win everything outside the winning line goes dim, as in the widget
            let (xc, oc) = if over && !part { (rgb565(86, 85, 90), Rgb(81, 29, 33)) } else { (WHITEC_565, REDC) };
            match self.b[i] {
                1 => {
                    let (a, b) = (34, 34);
                    line(s, cx - a, cy - b, cx + a, cy + b, 18, Rgb::from565(xc), BGC);
                    line(s, cx - a, cy + b, cx + a, cy - b, 18, Rgb::from565(xc), BGC);
                }
                2 => ring(s, cx, cy, 21, 41, oc, BGC),
                _ => {}
            }
        }
        if over {
            let (a, b) = (centre(win[0]), centre(win[2]));
            line(s, a.0, a.1, b.0, b.1, 13, REDC, BGC);
        }
        let msg = match self.res {
            1 => "X WINS",
            2 => "O WINS",
            3 => "DRAW",
            _ => "",
        };
        let _ = msg; // the widget shows no text: the red line and the dimmed marks say it
        let _ = self.best;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winner_lines() {
        let mut b = [0u8; 9];
        b[2] = 1;
        b[4] = 1;
        b[6] = 1;
        assert_eq!(winner(&b), Some(7));
    }

    #[test]
    fn two_players_alternate() {
        let mut g = Ttt::new(3, 0);
        let t = |g: &mut Ttt, i: usize| g.touch(centre(i).0, centre(i).1, true);
        assert!(t(&mut g, 0) & EV_DIRTY != 0);
        assert_eq!(g.b.iter().filter(|v| **v != 0).count(), 1, "no bot reply");
        assert_eq!(g.b[0], 1);
        assert_eq!(t(&mut g, 0), 0); // occupied, turn not consumed
        t(&mut g, 4);
        assert_eq!(g.b[4], 2);
        t(&mut g, 1);
        assert_eq!(g.b[1], 1);
        t(&mut g, 8);
        t(&mut g, 2); // X completes 0,1,2
        assert_eq!(g.res, 1);
        assert_eq!(t(&mut g, 5), 0 | EV_DIRTY); // tap restarts, does not place
        assert_eq!(g.b, [0; 9]);
        assert_eq!(g.turn, 1);
    }

    #[test]
    fn o_can_win_and_draw_is_detected() {
        let mut g = Ttt::new(1, 0);
        let t = |g: &mut Ttt, i: usize| g.touch(centre(i).0, centre(i).1, true);
        for i in [0, 3, 1, 4, 8, 5] {
            t(&mut g, i);
        }
        assert_eq!(g.res, 2);
        t(&mut g, 0);
        // X O X / X O O / O X X (no line)
        for i in [0, 1, 2, 4, 3, 5, 7, 6, 8] {
            t(&mut g, i);
        }
        assert_eq!(g.res, 3);
    }

    #[test]
    fn win_screen_renders() {
        use cmf_wp2_ui::Fb;
        let mut g = Ttt::new(1, 0);
        g.b = [1, 2, 0, 2, 1, 0, 2, 0, 1];
        g.judge();
        assert_eq!(g.res, 1);
        let mut px = vec![0u16; (SIZE * SIZE) as usize];
        g.draw(&mut Fb::new(&mut px), true);
        if let Ok(dir) = std::env::var("SHOTS_DIR") {
            let mut out = format!("P6\n{SIZE} {SIZE}\n255\n").into_bytes();
            for p in &px {
                out.push(((p >> 11) as u8 & 31) << 3);
                out.push(((p >> 5) as u8 & 63) << 2);
                out.push((*p as u8 & 31) << 3);
            }
            std::fs::write(format!("{dir}/ttt_win.ppm"), out).unwrap();
        }
    }
}

#[cfg(test)]
impl Ttt {
    pub fn set_ref(&mut self, b: [u8; 9]) {
        self.b = b;
        self.judge();
        self.redraw = true;
    }
}
