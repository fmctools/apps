//! Pure Blackjack (21) state machine with card slide-in and hole-flip animations.

pub const SIZE: i32 = 466;
pub const C: i32 = SIZE / 2;

pub const TOP_Y: i32 = 42;
pub const TOP_W: i32 = 176;
pub const TOP_H: i32 = 28;

pub const CARD_W: i32 = 56;
pub const CARD_H: i32 = 78;

// Top-left deck / shoe
pub const DECK_X: i32 = 82;
pub const DECK_Y: i32 = 90;

// Top-right dealer hand
pub const DEALER_CX: i32 = 286;
pub const DEALER_Y: i32 = 98;

// Bottom-left player hand
pub const PLAYER_CX: i32 = 131;
pub const PLAYER_Y: i32 = 262;

// Bottom-right square controls
pub const HIT_X: i32 = 218;
pub const STAND_X: i32 = 320;
pub const ACT_Y: i32 = 240;
pub const ACT_SZ: i32 = 96;

pub const DEAL_X: i32 = 264;
pub const DEAL_Y: i32 = 236;
pub const DEAL_SZ: i32 = 108;

pub const DEAL_ANIM_MS: u32 = 340;
pub const FLIP_ANIM_MS: u32 = 420;
pub const MAX_HAND: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Suit {
    Spades = 0,
    Hearts = 1,
    Diamonds = 2,
    Clubs = 3,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub rank: u8, // 1=A, 2..=10, 11=J, 12=Q, 13=K
    pub suit: Suit,
}

impl Card {
    pub fn from_id(id: u8) -> Self {
        let suit = match (id / 13) % 4 {
            0 => Suit::Spades,
            1 => Suit::Hearts,
            2 => Suit::Diamonds,
            _ => Suit::Clubs,
        };
        let rank = (id % 13) + 1;
        Self { rank, suit }
    }

    pub fn points(self) -> u8 {
        match self.rank {
            1 => 11,
            2..=10 => self.rank,
            _ => 10,
        }
    }

    pub fn rank_str(self) -> &'static str {
        match self.rank {
            1 => "A",
            2 => "2",
            3 => "3",
            4 => "4",
            5 => "5",
            6 => "6",
            7 => "7",
            8 => "8",
            9 => "9",
            10 => "10",
            11 => "J",
            12 => "Q",
            _ => "K",
        }
    }

    pub fn is_red(self) -> bool {
        matches!(self.suit, Suit::Hearts | Suit::Diamonds)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hand {
    pub cards: [u8; MAX_HAND],
    pub len: usize,
}

impl Hand {
    pub const fn empty() -> Self {
        Self {
            cards: [0; MAX_HAND],
            len: 0,
        }
    }

    pub fn push(&mut self, card_id: u8) {
        if self.len < MAX_HAND {
            self.cards[self.len] = card_id;
            self.len += 1;
        }
    }

    pub fn value(&self) -> (u8, bool) {
        let mut total: u8 = 0;
        let mut aces: u8 = 0;
        for i in 0..self.len {
            let c = Card::from_id(self.cards[i]);
            total = total.saturating_add(c.points());
            if c.rank == 1 {
                aces += 1;
            }
        }
        while total > 21 && aces > 0 {
            total -= 10;
            aces -= 1;
        }
        (total, aces > 0)
    }

    pub fn is_blackjack(&self) -> bool {
        self.len == 2 && self.value().0 == 21
    }
}

pub fn hand_stride(count: usize) -> i32 {
    match count {
        0..=2 => 58,
        3 => 46,
        4 => 36,
        _ => 26,
    }
}

pub fn hand_card_x(cx: i32, count: usize, idx: usize) -> i32 {
    let stride = hand_stride(count);
    let total_w = (count.max(1) as i32 - 1) * stride + CARD_W;
    cx - total_w / 2 + (idx as i32) * stride
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Idle,
    Dealing,
    PlayerTurn,
    FlippingHole,
    DealerTurn,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    None,
    Blackjack,
    Win,
    Lose,
    Bust,
    Push,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feedback {
    None,
    Tap,
    Win,
    Lose,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FlyingCard {
    pub card_id: u8,
    pub to_dealer: bool,
    pub hidden: bool,
    pub start_x: i32,
    pub start_y: i32,
    pub end_x: i32,
    pub end_y: i32,
    pub elapsed_ms: u32,
}

impl FlyingCard {
    pub fn pos(&self) -> (i32, i32) {
        let t = ((self.elapsed_ms.min(DEAL_ANIM_MS) as i64 * 256) / DEAL_ANIM_MS as i64) as i32;
        let inv = 256 - t;
        let eased = 256 - ((inv * inv) >> 8);
        let x = self.start_x + (((self.end_x - self.start_x) * eased) >> 8);
        let y = self.start_y + (((self.end_y - self.start_y) * eased) >> 8);
        (x, y)
    }
}

pub struct Game {
    rng: u32,
    shoe: [u8; 52],
    shoe_pos: usize,
    pub phase: Phase,
    pub outcome: Outcome,
    pub wins: u16,
    pub losses: u16,
    pub player: Hand,
    pub dealer: Hand,
    pub flying: Option<FlyingCard>,
    pub deal_step: u8,
    pub flip_ms: u32,
    pub hole_hidden: bool,
}

impl Game {
    pub fn new(seed: u32) -> Self {
        let mut g = Self {
            rng: if seed == 0 { 0xCAFE_2121 } else { seed },
            shoe: [0; 52],
            shoe_pos: 52,
            phase: Phase::Idle,
            outcome: Outcome::None,
            wins: 0,
            losses: 0,
            player: Hand::empty(),
            dealer: Hand::empty(),
            flying: None,
            deal_step: 0,
            flip_ms: 0,
            hole_hidden: true,
        };
        g.shuffle();
        g
    }

    pub fn is_animating(&self) -> bool {
        self.flying.is_some()
            || matches!(
                self.phase,
                Phase::Dealing | Phase::FlippingHole | Phase::DealerTurn
            )
    }

    pub fn hole_flip_width(&self) -> (i32, bool) {
        if self.phase != Phase::FlippingHole {
            return (CARD_W, !self.hole_hidden);
        }
        let half = FLIP_ANIM_MS / 2;
        if self.flip_ms < half {
            let w = ((half - self.flip_ms) as i32 * CARD_W / half as i32).max(4);
            (w, false)
        } else {
            let w = ((self.flip_ms - half) as i32 * CARD_W / half as i32).clamp(4, CARD_W);
            (w, true)
        }
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn shuffle(&mut self) {
        for i in 0..52 {
            self.shoe[i] = i as u8;
        }
        for i in (1..52).rev() {
            let j = (self.next_u32() as usize) % (i + 1);
            self.shoe.swap(i, j);
        }
        self.shoe_pos = 0;
    }

    fn draw_card(&mut self) -> u8 {
        if self.shoe_pos >= 52 {
            self.shuffle();
        }
        let c = self.shoe[self.shoe_pos];
        self.shoe_pos += 1;
        c
    }

    fn draw_card_avoiding_natural_21(&mut self, first_card_id: u8) -> u8 {
        let first_pts = Card::from_id(first_card_id).points();
        let mut c = self.draw_card();
        if first_pts + Card::from_id(c).points() == 21 && (self.next_u32() % 100) < 85 {
            for _ in 0..8 {
                let alt = self.draw_card();
                if first_pts + Card::from_id(alt).points() != 21 {
                    c = alt;
                    break;
                }
            }
        }
        c
    }

    fn launch_card(&mut self, to_dealer: bool, hidden: bool) {
        let card_id = if self.phase == Phase::Dealing {
            if to_dealer && self.dealer.len == 1 {
                self.draw_card_avoiding_natural_21(self.dealer.cards[0])
            } else if !to_dealer && self.player.len == 1 {
                self.draw_card_avoiding_natural_21(self.player.cards[0])
            } else {
                self.draw_card()
            }
        } else {
            self.draw_card()
        };
        let (cx, cy, cur_len) = if to_dealer {
            (DEALER_CX, DEALER_Y, self.dealer.len)
        } else {
            (PLAYER_CX, PLAYER_Y, self.player.len)
        };
        let target_x = hand_card_x(cx, cur_len + 1, cur_len);
        self.flying = Some(FlyingCard {
            card_id,
            to_dealer,
            hidden,
            start_x: DECK_X,
            start_y: DECK_Y,
            end_x: target_x,
            end_y: cy,
            elapsed_ms: 0,
        });
    }

    pub fn deal(&mut self) -> Feedback {
        if !matches!(self.phase, Phase::Idle | Phase::Done) {
            return Feedback::None;
        }
        if 52 - self.shoe_pos < 15 {
            self.shuffle();
        }
        self.outcome = Outcome::None;
        self.player = Hand::empty();
        self.dealer = Hand::empty();
        self.hole_hidden = true;
        self.deal_step = 0;
        self.flip_ms = 0;
        self.phase = Phase::Dealing;
        self.launch_card(false, false); // P1
        Feedback::Tap
    }

    pub fn hit(&mut self) -> Feedback {
        if self.phase != Phase::PlayerTurn || self.flying.is_some() {
            return Feedback::None;
        }
        self.launch_card(false, false);
        Feedback::Tap
    }

    pub fn stand(&mut self) -> Feedback {
        if self.phase != Phase::PlayerTurn || self.flying.is_some() {
            return Feedback::None;
        }
        self.start_hole_flip();
        Feedback::Tap
    }

    fn start_hole_flip(&mut self) {
        self.phase = Phase::FlippingHole;
        self.flip_ms = 0;
    }

    fn settle_natural(&mut self) -> Feedback {
        let p_bj = self.player.is_blackjack();
        let d_bj = self.dealer.is_blackjack();
        self.phase = Phase::Done;
        self.hole_hidden = false;
        match (p_bj, d_bj) {
            (true, true) => {
                self.outcome = Outcome::Push;
                Feedback::Tap
            }
            (true, false) => {
                self.wins = self.wins.saturating_add(1);
                self.outcome = Outcome::Blackjack;
                Feedback::Win
            }
            (false, true) => {
                self.losses = self.losses.saturating_add(1);
                self.outcome = Outcome::Lose;
                Feedback::Lose
            }
            _ => Feedback::None,
        }
    }

    fn settle(&mut self) -> Feedback {
        let (p_val, _) = self.player.value();
        let (d_val, _) = self.dealer.value();
        self.phase = Phase::Done;
        self.hole_hidden = false;
        if d_val > 21 || p_val > d_val {
            self.wins = self.wins.saturating_add(1);
            self.outcome = Outcome::Win;
            Feedback::Win
        } else if p_val < d_val {
            self.losses = self.losses.saturating_add(1);
            self.outcome = Outcome::Lose;
            Feedback::Lose
        } else {
            self.outcome = Outcome::Push;
            Feedback::Tap
        }
    }

    pub fn tick(&mut self, raw_dt_ms: u32) -> Feedback {
        let dt = raw_dt_ms.min(80);
        if dt == 0 {
            return Feedback::None;
        }

        if let Some(mut fc) = self.flying {
            fc.elapsed_ms = fc.elapsed_ms.saturating_add(dt);
            if fc.elapsed_ms < DEAL_ANIM_MS {
                self.flying = Some(fc);
                return Feedback::None;
            }
            self.flying = None;
            if fc.to_dealer {
                self.dealer.push(fc.card_id);
            } else {
                self.player.push(fc.card_id);
            }
            return self.on_card_landed();
        }

        if self.phase == Phase::FlippingHole {
            self.flip_ms = self.flip_ms.saturating_add(dt);
            if self.flip_ms < FLIP_ANIM_MS {
                return Feedback::None;
            }
            self.hole_hidden = false;
            if self.player.is_blackjack() || self.dealer.is_blackjack() {
                return self.settle_natural();
            }
            let (d_val, _) = self.dealer.value();
            if d_val >= 17 || self.dealer.len >= MAX_HAND {
                return self.settle();
            }
            self.phase = Phase::DealerTurn;
            self.launch_card(true, false);
            return Feedback::Tap;
        }

        Feedback::None
    }

    fn on_card_landed(&mut self) -> Feedback {
        match self.phase {
            Phase::Dealing => {
                self.deal_step += 1;
                match self.deal_step {
                    1 => {
                        self.launch_card(true, false); // D1
                        Feedback::Tap
                    }
                    2 => {
                        self.launch_card(false, false); // P2
                        Feedback::Tap
                    }
                    3 => {
                        self.launch_card(true, true); // D2 (hole card)
                        Feedback::Tap
                    }
                    _ => {
                        if self.player.is_blackjack() || self.dealer.is_blackjack() {
                            self.start_hole_flip();
                            Feedback::Tap
                        } else {
                            self.phase = Phase::PlayerTurn;
                            Feedback::Tap
                        }
                    }
                }
            }
            Phase::PlayerTurn => {
                let (val, _) = self.player.value();
                if val > 21 {
                    self.phase = Phase::Done;
                    self.hole_hidden = false;
                    self.outcome = Outcome::Bust;
                    self.losses = self.losses.saturating_add(1);
                    Feedback::Lose
                } else if val == 21 || self.player.len >= MAX_HAND {
                    self.start_hole_flip();
                    Feedback::Tap
                } else {
                    Feedback::Tap
                }
            }
            Phase::DealerTurn => {
                let (d_val, _) = self.dealer.value();
                if d_val < 17 && self.dealer.len < MAX_HAND {
                    self.launch_card(true, false);
                    Feedback::Tap
                } else {
                    self.settle()
                }
            }
            _ => Feedback::None,
        }
    }

    pub fn tap(&mut self, tx: i32, ty: i32) -> Feedback {
        match self.phase {
            Phase::Idle | Phase::Done => {
                if in_rect(tx, ty, DEAL_X - 10, DEAL_Y - 10, DEAL_SZ + 20, DEAL_SZ + 20) {
                    return self.deal();
                }
                Feedback::None
            }
            Phase::PlayerTurn if self.flying.is_none() => {
                if in_rect(tx, ty, HIT_X - 4, ACT_Y - 6, ACT_SZ + 8, ACT_SZ + 12) {
                    return self.hit();
                }
                if in_rect(tx, ty, STAND_X - 4, ACT_Y - 6, ACT_SZ + 8, ACT_SZ + 12) {
                    return self.stand();
                }
                Feedback::None
            }
            _ => Feedback::None,
        }
    }
}

fn in_rect(x: i32, y: i32, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_soft_ace_adjusts_above_21() {
        let mut h = Hand::empty();
        h.push(0); // Ace of Spades
        h.push(5); // 6 of Spades
        assert_eq!(h.value(), (17, true));

        h.push(9); // 10 of Spades
        assert_eq!(h.value(), (17, false));
    }

    #[test]
    fn animated_deal_hit_stand_completes_cleanly() {
        let mut g = Game::new(42);
        g.deal();
        assert_eq!(g.phase, Phase::Dealing);

        while g.phase == Phase::Dealing {
            g.tick(60);
        }
        assert!(matches!(
            g.phase,
            Phase::PlayerTurn | Phase::FlippingHole | Phase::Done
        ));

        if g.phase == Phase::PlayerTurn {
            g.hit();
            while g.flying.is_some() {
                g.tick(60);
            }
        }
        if g.phase == Phase::PlayerTurn {
            g.stand();
        }
        while g.is_animating() {
            g.tick(60);
        }
        assert_eq!(g.phase, Phase::Done);
        assert_eq!(g.wins + g.losses + u16::from(g.outcome == Outcome::Push), 1);
    }
}
