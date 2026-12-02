//! Animated green-felt Blackjack 21 renderer with lightweight partial updates.

use crate::logic::{
    ACT_SZ, ACT_Y, C, CARD_H, CARD_W, Card, DEAL_SZ, DEAL_X, DEAL_Y, DEALER_CX, DEALER_Y, DECK_X,
    DECK_Y, Game, HIT_X, Hand, Outcome, PLAYER_CX, PLAYER_Y, Phase, SIZE, STAND_X, Suit, TOP_H,
    TOP_W, TOP_Y, hand_card_x,
};
use cmf_wp2_ui::color::Rgb;
use cmf_wp2_ui::draw::{ring, rrect};
use cmf_wp2_ui::text::{big, big_width, int};
use cmf_wp2_ui::{ONE, Surface};

const BG: Rgb = Rgb(14, 58, 34); // Casino baize green
const FELT_DARK: Rgb = Rgb(9, 40, 23);
const FELT_BORDER: Rgb = Rgb(56, 138, 86);
const EMERALD: Rgb = Rgb(58, 224, 132);
const GOLD: Rgb = Rgb(245, 194, 72);
const RED: Rgb = Rgb(235, 76, 86);
const BLUE: Rgb = Rgb(106, 186, 255);
const WHITE: Rgb = Rgb(244, 248, 252);
const DIM_TEXT: Rgb = Rgb(168, 206, 182);
const CARD_BG: Rgb = Rgb(246, 248, 252);
const CARD_BORDER: Rgb = Rgb(30, 44, 56);
const CARD_BACK: Rgb = Rgb(30, 68, 132);
const CARD_RED: Rgb = Rgb(216, 46, 58);
const CARD_BLK: Rgb = Rgb(22, 32, 48);

fn centre_big(s: &mut impl Surface, cx: i32, y: i32, text: &str, scale: i32, c: Rgb) {
    big(s, cx - big_width(text, scale) / 2, y, text, scale, c.rgb565());
}

fn format_prefix_num<'a>(prefix: &[u8], num: i32, out: &'a mut [u8]) -> &'a str {
    let mut db = [0u8; 11];
    let n = prefix.len().min(out.len());
    out[..n].copy_from_slice(&prefix[..n]);
    let d = int(num, &mut db).as_bytes();
    let m = d.len().min(out.len() - n);
    out[n..n + m].copy_from_slice(&d[..m]);
    core::str::from_utf8(&out[..n + m]).unwrap_or("")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seen {
    phase: Phase,
    outcome: Outcome,
    wins: u16,
    losses: u16,
    player: Hand,
    dealer: Hand,
    hole_hidden: bool,
    flying_active: bool,
    flying_x: i32,
    flying_y: i32,
    flip_w: i32,
    flip_front: bool,
}

fn snapshot(g: &Game) -> Seen {
    let (fx, fy) = g.flying.map_or((0, 0), |f| f.pos());
    let (fw, ff) = g.hole_flip_width();
    Seen {
        phase: g.phase,
        outcome: g.outcome,
        wins: g.wins,
        losses: g.losses,
        player: g.player,
        dealer: g.dealer,
        hole_hidden: g.hole_hidden,
        flying_active: g.flying.is_some(),
        flying_x: fx,
        flying_y: fy,
        flip_w: fw,
        flip_front: ff,
    }
}

fn rects_overlap(ax: i32, ay: i32, aw: i32, ah: i32, bx: i32, by: i32, bw: i32, bh: i32) -> bool {
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}

fn draw_suit_icon(s: &mut impl Surface, cx: i32, cy: i32, suit: Suit, col: Rgb) {
    let c = col.rgb565();
    match suit {
        Suit::Hearts => {
            s.rect(cx - 8, cy - 6, 7, 5, c);
            s.rect(cx + 1, cy - 6, 7, 5, c);
            s.rect(cx - 8, cy - 2, 16, 5, c);
            s.rect(cx - 5, cy + 3, 10, 3, c);
            s.rect(cx - 2, cy + 6, 4, 2, c);
        }
        Suit::Diamonds => {
            s.rect(cx - 2, cy - 8, 4, 3, c);
            s.rect(cx - 5, cy - 5, 10, 3, c);
            s.rect(cx - 8, cy - 2, 16, 4, c);
            s.rect(cx - 5, cy + 2, 10, 3, c);
            s.rect(cx - 2, cy + 5, 4, 3, c);
        }
        Suit::Spades => {
            s.rect(cx - 2, cy - 8, 4, 3, c);
            s.rect(cx - 5, cy - 5, 10, 3, c);
            s.rect(cx - 8, cy - 2, 16, 5, c);
            s.rect(cx - 7, cy + 3, 5, 2, c);
            s.rect(cx + 2, cy + 3, 5, 2, c);
            s.rect(cx - 1, cy + 3, 2, 6, c);
            s.rect(cx - 4, cy + 7, 8, 2, c);
        }
        Suit::Clubs => {
            s.rect(cx - 4, cy - 8, 8, 5, c);
            s.rect(cx - 8, cy - 3, 6, 5, c);
            s.rect(cx + 2, cy - 3, 6, 5, c);
            s.rect(cx - 3, cy - 3, 6, 6, c);
            s.rect(cx - 1, cy + 3, 2, 6, c);
            s.rect(cx - 4, cy + 7, 8, 2, c);
        }
    }
}

fn draw_card_box(s: &mut impl Surface, x: i32, y: i32, w: i32, border: Rgb, fill: Rgb) {
    let b = border.rgb565();
    let f = fill.rgb565();
    if w <= 6 {
        s.rect(x, y + 2, w, CARD_H - 4, b);
        return;
    }
    s.rect(x + 2, y, w - 4, CARD_H, b);
    s.rect(x, y + 2, w, CARD_H - 4, b);
    s.rect(x + 2, y + 2, w - 4, CARD_H - 4, f);
}

fn draw_card_scaled(s: &mut impl Surface, x: i32, y: i32, w: i32, card_id: u8, hidden: bool) {
    if hidden {
        draw_card_box(s, x, y, w, GOLD, CARD_BACK);
        if w >= 22 {
            s.rect(x + 7, y + 9, w - 14, CARD_H - 18, FELT_BORDER.rgb565());
        }
        if w >= 36 {
            centre_big(s, x + w / 2, y + 27, "?", 3, GOLD);
        }
        return;
    }
    let card = Card::from_id(card_id);
    let fg = if card.is_red() { CARD_RED } else { CARD_BLK };
    draw_card_box(s, x, y, w, CARD_BORDER, CARD_BG);
    if w >= 32 {
        let scale = if card.rank == 10 { 2 } else { 3 };
        let ry = if scale == 3 { y + 10 } else { y + 14 };
        centre_big(s, x + w / 2, ry, card.rank_str(), scale, fg);
        draw_suit_icon(s, x + w / 2, y + 54, card.suit, fg);
    }
}

fn draw_deck(s: &mut impl Surface) {
    s.rect(DECK_X - 6, DECK_Y - 6, CARD_W + 10, CARD_H + 10, BG.rgb565());
    draw_card_box(s, DECK_X - 4, DECK_Y - 4, CARD_W, FELT_BORDER, FELT_DARK);
    draw_card_box(s, DECK_X - 2, DECK_Y - 2, CARD_W, FELT_BORDER, CARD_BACK);
    draw_card_scaled(s, DECK_X, DECK_Y, CARD_W, 0, true);
}

fn draw_top_pill(s: &mut impl Surface, g: &Game) {
    s.rect(C - TOP_W / 2 - 4, TOP_Y - 2, TOP_W + 8, TOP_H + 4, BG.rgb565());
    rrect(s, C - TOP_W / 2, TOP_Y, TOP_W, TOP_H, 10, GOLD, BG);
    rrect(s, C - TOP_W / 2 + 2, TOP_Y + 2, TOP_W - 4, TOP_H - 4, 8, FELT_DARK, GOLD);
    let mut wb = [0u8; 11];
    let mut lb = [0u8; 11];
    let ws = int(g.wins as i32, &mut wb).as_bytes();
    let ls = int(g.losses as i32, &mut lb).as_bytes();
    let mut out = [0u8; 24];
    let mut pos = 0;
    out[pos..pos + 2].copy_from_slice(b"W ");
    pos += 2;
    let wn = ws.len().min(6);
    out[pos..pos + wn].copy_from_slice(&ws[..wn]);
    pos += wn;
    out[pos..pos + 5].copy_from_slice(b" | L ");
    pos += 5;
    let ln = ls.len().min(6);
    out[pos..pos + ln].copy_from_slice(&ls[..ln]);
    pos += ln;
    let txt = core::str::from_utf8(&out[..pos]).unwrap_or("W 0 | L 0");
    centre_big(s, C, TOP_Y + 6, txt, 2, GOLD);
}

fn draw_dealer_zone(s: &mut impl Surface, g: &Game) {
    s.rect(176, 72, 206, 108, BG.rgb565());
    if g.dealer.len == 0 {
        centre_big(s, DEALER_CX, 118, "DEALER", 2, DIM_TEXT);
        return;
    }
    let mut buf = [0u8; 20];
    let label = if g.hole_hidden || g.phase == Phase::FlippingHole {
        let up = Card::from_id(g.dealer.cards[0]).points();
        format_prefix_num(b"DEALER ", up as i32, &mut buf)
    } else {
        let (v, _) = g.dealer.value();
        format_prefix_num(b"DEALER ", v as i32, &mut buf)
    };
    centre_big(s, DEALER_CX, 74, label, 2, DIM_TEXT);

    let (fw, ff) = g.hole_flip_width();
    for i in 0..g.dealer.len {
        let x = hand_card_x(DEALER_CX, g.dealer.len, i);
        if i == 1 && g.phase == Phase::FlippingHole {
            let fx = x + (CARD_W - fw) / 2;
            draw_card_scaled(s, fx, DEALER_Y, fw, g.dealer.cards[i], !ff);
        } else {
            draw_card_scaled(s, x, DEALER_Y, CARD_W, g.dealer.cards[i], g.hole_hidden && i == 1);
        }
    }
}

fn draw_banner(s: &mut impl Surface, g: &Game) {
    s.rect(52, 188, SIZE - 104, 34, BG.rgb565());
    match g.phase {
        Phase::Idle => centre_big(s, C, 196, "BLACKJACK 21", 3, GOLD),
        Phase::Dealing => centre_big(s, C, 198, "DEALING...", 2, DIM_TEXT),
        Phase::PlayerTurn => centre_big(s, C, 198, "YOUR TURN", 2, EMERALD),
        Phase::FlippingHole | Phase::DealerTurn => {
            centre_big(s, C, 198, "DEALER TURN...", 2, BLUE);
        }
        Phase::Done => {
            let (txt, col) = match g.outcome {
                Outcome::Blackjack => ("BLACKJACK!", GOLD),
                Outcome::Win => ("YOU WIN!", EMERALD),
                Outcome::Push => ("PUSH!", BLUE),
                Outcome::Bust => ("BUST!", RED),
                Outcome::Lose | Outcome::None => ("DEALER WINS", RED),
            };
            centre_big(s, C, 194, txt, 3, col);
        }
    }
}

fn draw_player_zone(s: &mut impl Surface, g: &Game) {
    s.rect(48, 236, 166, 110, BG.rgb565());
    if g.player.len == 0 {
        centre_big(s, PLAYER_CX, 286, "YOUR HAND", 2, DIM_TEXT);
        return;
    }
    let (v, soft) = g.player.value();
    let mut buf = [0u8; 20];
    let prefix: &[u8] = if soft && v < 21 { b"SOFT " } else { b"YOU " };
    let label = format_prefix_num(prefix, v as i32, &mut buf);
    let col = if v > 21 {
        RED
    } else if v == 21 {
        GOLD
    } else {
        WHITE
    };
    centre_big(s, PLAYER_CX, 240, label, 2, col);

    for i in 0..g.player.len {
        let x = hand_card_x(PLAYER_CX, g.player.len, i);
        draw_card_scaled(s, x, PLAYER_Y, CARD_W, g.player.cards[i], false);
    }
}

fn draw_btn(s: &mut impl Surface, x: i32, y: i32, w: i32, h: i32, label: &str, accent: Rgb) {
    let fill = FELT_DARK.mix(accent, ONE * 28 / 100);
    rrect(s, x, y, w, h, 10, accent, BG);
    rrect(s, x + 2, y + 2, w - 4, h - 4, 8, fill, accent);
    centre_big(s, x + w / 2, y + (h - 16) / 2, label, 2, WHITE);
}

fn draw_controls(s: &mut impl Surface, g: &Game) {
    s.rect(216, 234, 202, 112, BG.rgb565());
    match g.phase {
        Phase::Idle | Phase::Done => {
            let lbl = if g.phase == Phase::Done { "AGAIN!" } else { "DEAL!" };
            draw_btn(s, DEAL_X, DEAL_Y, DEAL_SZ, DEAL_SZ, lbl, GOLD);
        }
        Phase::PlayerTurn => {
            draw_btn(s, HIT_X, ACT_Y, ACT_SZ, ACT_SZ, "HIT", EMERALD);
            draw_btn(s, STAND_X, ACT_Y, ACT_SZ, ACT_SZ, "STAND", RED);
        }
        Phase::Dealing | Phase::FlippingHole | Phase::DealerTurn => {}
    }
}

fn draw_flying(s: &mut impl Surface, g: &Game) {
    if let Some(fc) = g.flying {
        let (x, y) = fc.pos();
        draw_card_scaled(s, x, y, CARD_W, fc.card_id, fc.hidden);
    }
}

pub fn frame(s: &mut impl Surface, g: &Game, prev: Option<Seen>) -> (Seen, bool) {
    let cur = snapshot(g);
    let Some(old) = prev else {
        s.rect(0, 0, SIZE, SIZE, BG.rgb565());
        ring(s, C, C, 218, 226, GOLD.mix(BG, ONE * 45 / 100), BG);
        draw_top_pill(s, g);
        draw_deck(s);
        draw_dealer_zone(s, g);
        draw_banner(s, g);
        draw_player_zone(s, g);
        draw_controls(s, g);
        draw_flying(s, g);
        return (cur, true);
    };

    if old == cur {
        return (cur, false);
    }

    let mut need_deck = false;
    let mut need_dealer = old.dealer != cur.dealer
        || old.hole_hidden != cur.hole_hidden
        || old.flip_w != cur.flip_w
        || old.flip_front != cur.flip_front
        || (old.phase == Phase::FlippingHole) != (cur.phase == Phase::FlippingHole);
    let mut need_banner = old.phase != cur.phase || old.outcome != cur.outcome;
    let mut need_player = old.player != cur.player;
    let mut need_controls = (matches!(old.phase, Phase::Idle | Phase::Done)
        != matches!(cur.phase, Phase::Idle | Phase::Done))
        || ((old.phase == Phase::PlayerTurn) != (cur.phase == Phase::PlayerTurn))
        || (old.phase == Phase::Idle && cur.phase != Phase::Idle);

    if old.flying_active {
        let ox = old.flying_x;
        let oy = old.flying_y;
        s.rect(ox, oy, CARD_W, CARD_H, BG.rgb565());
        need_deck |= rects_overlap(ox, oy, CARD_W, CARD_H, DECK_X - 6, DECK_Y - 6, CARD_W + 10, CARD_H + 10);
        need_dealer |= rects_overlap(ox, oy, CARD_W, CARD_H, 176, 72, 206, 108);
        need_banner |= rects_overlap(ox, oy, CARD_W, CARD_H, 52, 188, SIZE - 104, 34);
        need_player |= rects_overlap(ox, oy, CARD_W, CARD_H, 48, 236, 166, 110);
        need_controls |= rects_overlap(ox, oy, CARD_W, CARD_H, 216, 234, 202, 112);
    }

    if old.wins != cur.wins || old.losses != cur.losses {
        draw_top_pill(s, g);
    }
    if need_deck {
        draw_deck(s);
    }
    if need_dealer {
        draw_dealer_zone(s, g);
    }
    if need_banner {
        draw_banner(s, g);
    }
    if need_player {
        draw_player_zone(s, g);
    }
    if need_controls {
        draw_controls(s, g);
    }
    draw_flying(s, g);

    (cur, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cmf_wp2_ui::{Count, Fb};

    #[test]
    fn partial_frames_match_full_render() {
        let mut g = Game::new(11);
        let mut px_part = vec![0u16; (SIZE * SIZE) as usize];
        let mut px_full = vec![0u16; (SIZE * SIZE) as usize];

        let (mut seen, _) = frame(&mut Fb::new(&mut px_part), &g, None);
        frame(&mut Fb::new(&mut px_full), &g, None);
        assert_eq!(px_part, px_full);

        let check = |g: &Game, seen: &mut Seen, part: &mut [u16], full: &mut [u16]| {
            let (next, _) = frame(&mut Fb::new(part), g, Some(*seen));
            *seen = next;
            frame(&mut Fb::new(full), g, None);
            for y in 0..SIZE {
                for x in 0..SIZE {
                    let i = (y * SIZE + x) as usize;
                    assert_eq!(part[i], full[i], "drift at ({x}, {y}) phase={:?}", g.phase);
                }
            }
        };

        g.deal();
        check(&g, &mut seen, &mut px_part, &mut px_full);

        while g.phase == Phase::Dealing {
            g.tick(45);
            check(&g, &mut seen, &mut px_part, &mut px_full);
        }

        if g.phase == Phase::PlayerTurn {
            g.hit();
            check(&g, &mut seen, &mut px_part, &mut px_full);
            while g.flying.is_some() {
                g.tick(45);
                check(&g, &mut seen, &mut px_part, &mut px_full);
            }
        }
        if g.phase == Phase::PlayerTurn {
            g.stand();
            check(&g, &mut seen, &mut px_part, &mut px_full);
        }
        while g.is_animating() {
            g.tick(45);
            check(&g, &mut seen, &mut px_part, &mut px_full);
        }
    }

    #[test]
    fn animation_frames_stay_lightweight_for_watch_spi() {
        let mut g = Game::new(19);
        let mut dummy = vec![0u16; (SIZE * SIZE) as usize];
        let (mut seen, _) = frame(&mut Fb::new(&mut dummy), &g, None);

        g.deal();
        let mut peak = 0u32;
        for _ in 0..25 {
            g.tick(40);
            let mut count = Count::default();
            let (next, _) = frame(&mut count, &g, Some(seen));
            seen = next;
            peak = peak.max(count.rects);
        }
        assert!(peak < 520, "animation frame too heavy for SPI: {} rects", peak);
    }
}
