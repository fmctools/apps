use crate::{game::*, view};
use cmf_wp2_ui::Fb;

// Repeatable pacing comparison, capped at two minutes per seed. The third
// pilot reacts every 250 ms to nearby objects but never steers or uses powers.
#[test]
#[ignore = "balance report; run with --ignored --nocapture"]
fn pacing_report() {
    for strategy in ["idle", "click every 2s", "reactive lanes", "steer and dodge"] {
        let mut times = [0; 100];
        for (seed, time) in times.iter_mut().enumerate() {
            let mut g = Game::new(Save::load(&[]), seed as u32);
            g.tap(233, 330);
            while g.mode == Mode::Play && g.ms < 120000 {
                if strategy == "click every 2s" && g.ms % 2000 == 0 {
                    g.click();
                } else if matches!(strategy, "reactive lanes" | "steer and dodge") {
                    if let Some(w) = g.wave() {
                        if w.danger(g.lane) {
                            g.click();
                        }
                    } else {
                        if g.rocks.iter().any(|r| {
                            r.end != 0
                                && g.ms >= r.live
                                && r.lane == g.lane
                                && (g.angle.wrapping_sub(r.angle) as i16).unsigned_abs() < 5800
                        }) {
                            g.click();
                        }
                        if strategy == "steer and dodge" && g.ms % 500 == 0 {
                            g.crown(1);
                        }
                    }
                }
                advance(&mut g, 250);
            }
            *time = g.ms;
        }
        times.sort_unstable();
        println!(
            "{strategy}: median {} ms; 60s: {}/100; 120s: {}/100",
            times[50],
            times.iter().filter(|&&t| t >= 60000).count(),
            times.iter().filter(|&&t| t >= 120000).count()
        );
    }
}

fn play() -> Game {
    let mut g = Game::new(Save::load(&[]), 72);
    g.tap(233, 330);
    g
}
#[test]
fn launch_planets_are_distinct_and_stable_on_restart() {
    let mut seen = [false; 50];
    let mut pixels = vec![0; 466 * 466];
    let mut images = Vec::new();
    for seed in 0..500 {
        let mut g = Game::new(Save::load(&[]), seed * 1000);
        let variant = g.planet;
        if seen[variant as usize] {
            continue;
        }
        seen[variant as usize] = true;
        g.tap(233, 330);
        g.pause();
        g.tap(150, 310);
        assert_eq!(g.mode, Mode::Play);
        assert_eq!(g.planet, variant);
        view::frame(&mut Fb::new(&mut pixels), &g, None);
        let image: Vec<u16> = (189..259)
            .flat_map(|y| pixels[y * 466 + 176..y * 466 + 290].iter().copied())
            .collect();
        assert!(!images.contains(&image));
        images.push(image);
    }
    assert_eq!(images.len(), 50);
}
#[test]
fn upgrade_preserves_old_preferences_and_high_score() {
    let mut old = [b'O', b'R', 1, 2, 0, 1, 0x34, 0x12, 0, 0, 0, 0];
    let sum = old[..10].iter().fold(0u16, |a, &v| a.rotate_left(3) ^ v as u16);
    old[10..].copy_from_slice(&sum.to_le_bytes());
    let s = Save::load(&old);
    assert_eq!((s.best, s.sensitivity, s.haptics, s.effects), (0x1234, 2, false, true));
    assert_eq!(s.stats.runs, 0);
    assert_eq!(Save::load(&s.bytes()), s);
    old[3] = 1;
    assert_eq!(Save::load(&old), Save::load(&[]));
    for i in 0..crate::career::SAVE_LEN {
        assert_eq!(Save::load(&s.bytes()[..i]), Save::load(&[]));
    }
}
fn crash(g: &mut Game) {
    g.lives = 1;
    g.rocks[0] = Rock::default();
    g.rocks[0].lane = g.lane;
    g.rocks[0].angle = g.angle;
    g.rocks[0].end = g.ms + 100;
    assert_eq!(g.step(), Cue::End);
}
#[test]
fn completed_runs_accumulate_once_and_unlock_cosmetics() {
    let mut g = play();
    for count in [3, 2] {
        for _ in 0..count {
            g.stars[1] = g.angle;
            g.step();
        }
        g.ms = 32000;
        crash(&mut g);
        let saved = g.save;
        advance(&mut g, 100);
        assert_eq!(g.save, saved);
        if count == 3 {
            assert!(!g.save.unlocked(1));
            g.tap(233, 330);
        }
    }
    let s = g.save.stats;
    assert_eq!((s.runs, s.stars, s.streak, s.seconds), (2, 5, 3, 32));
    assert_eq!(g.new_badges, 1 << 1);
    g.tap(230, 390);
    assert_eq!(g.mode, Mode::Career);
    g.tap(313, 310);
    assert_eq!((g.mode, g.selection), (Mode::Hangar, 1));
    g.crown(1);
    g.tap(233, 315);
    assert_eq!(g.save.ship, 0, "locked ships cannot be equipped");
    g.tap(90, 154);
    g.tap(233, 315);
    assert_eq!(g.save.ship, 1);
    let mut reloaded = Game::new(Save::load(&g.save.bytes()), 42);
    assert_eq!(reloaded.save, g.save);
    reloaded.tap(230, 390);
    reloaded.tap(155, 310);
    assert_eq!(reloaded.mode, Mode::Badges);
    reloaded.crown(-1);
    reloaded.crown(1);
    reloaded.tap(233, 390);
    reloaded.tap(233, 390);
    assert_eq!(reloaded.mode, Mode::Ready);
}
#[test]
fn streak_boss_and_dodge_goals_survive_last_hit() {
    let mut g = play();
    for _ in 0..10 {
        g.stars[1] = g.angle;
        g.step();
    }
    g.ms = 68990;
    g.dodged = 20;
    g.step();
    crash(&mut g);
    assert_eq!(g.save.stats.streak, 10);
    assert_eq!(g.save.stats.bosses, 1);
    assert_eq!(g.save.stats.dodges, 20);
    assert!((0..5).all(|i| g.save.unlocked(i)));
    assert!((5..SHIPS.len()).all(|i| !g.save.unlocked(i)));
    assert!(!g.save.unlocked(255));
    let mut next = Game::new(Save::load(&g.save.bytes()), 1);
    next.crown(1);
    crash(&mut next);
    assert_eq!(next.new_badges, 0);
    assert_eq!(next.save.stats.streak, 10);
}
#[test]
fn platinum_needs_every_other_badge_and_survives_reload() {
    let mut g = play();
    g.save.best = 5000;
    g.save.stats = crate::career::Stats {
        runs: 10,
        stars: 500,
        seconds: 359,
        dodges: 500,
        bosses: 30,
        streak: 50,
    };
    assert_eq!(g.save.badge(19).current, 18);
    assert!(!g.save.unlocked(14));
    g.ms = 359990;
    g.pause();
    g.tap(300, 310);
    g.tap(233, 240);
    assert_eq!(g.new_badges, 0);
    g.tap(233, 330);
    g.ms = 360000;
    g.pause();
    g.tap(300, 310);
    g.tap(233, 240);
    assert_eq!(g.new_badges, (1 << 18) | (1 << 19));
    assert_eq!(g.featured(), Some(19));
    assert_eq!(g.save.earned_mask(), (1 << 20) - 1);
    g.tap(230, 390);
    g.tap(315, 310);
    assert_eq!(g.selection, 14);
    g.crown(1);
    assert_eq!(g.selection, 0);
    g.crown(-1);
    g.tap(233, 310);
    assert_eq!(Save::load(&g.save.bytes()).ship, 14);
    let mut pixels = vec![0; 466 * 466];
    let mut silhouettes = Vec::new();
    for i in 0..SHIPS.len() {
        assert!(g.save.unlocked(i));
        g.selection = i;
        view::frame(&mut Fb::new(&mut pixels), &g, None);
        let shape: Vec<_> = (108..198)
            .flat_map(|y| &pixels[y * 466 + 190..y * 466 + 276])
            .map(|&p| p != 0)
            .collect();
        assert!(!silhouettes.contains(&shape), "duplicate silhouette: {}", SHIPS[i]);
        silhouettes.push(shape);
    }
}
fn advance(g: &mut Game, ms: u32) {
    for _ in 0..ms / STEP {
        g.step();
    }
}
#[test]
fn crown_click_cycles_lanes_without_steering() {
    let mut g = play();
    g.crown(1);
    g.step();
    let state = (g.angle, g.velocity);
    for lane in [2, 0, 1] {
        assert!(g.click());
        assert_eq!(g.lane, lane);
        assert_eq!((g.angle, g.velocity), state);
    }
    g.tap(368, 233);
    assert!(g.click());
    assert_eq!(g.lane, 1);
    g.pause();
    assert!(!g.click());
}
#[test]
fn impulse_braking_and_coasting() {
    let mut g = play();
    g.crown(100);
    let v = g.velocity;
    g.crown(1);
    assert_eq!(g.velocity, v * 2);
    g.crown(-1);
    assert_eq!(g.velocity, v);
    g.crown(-1);
    g.crown(-1);
    g.step();
    assert!(g.angle > 65000);
    advance(&mut g, 1500);
    assert_eq!(g.velocity, 0);
}
#[test]
fn end_game_can_be_cancelled_or_banked_once() {
    let mut g = play();
    advance(&mut g, 11000);
    g.pause();
    g.tap(316, 312);
    assert_eq!(g.mode, Mode::ConfirmEnd);
    advance(&mut g, 5000);
    g.tap(233, 330);
    assert_eq!((g.mode, g.ms, g.save.stats.runs), (Mode::Pause, 11000, 0));
    g.tap(316, 312);
    assert_eq!(g.tap(233, 240), Cue::End);
    assert_eq!((g.mode, g.save.best, g.save.stats.seconds), (Mode::Over, 25, 11));
    g.tap(233, 240);
    g.tap(233, 330);
    assert_eq!((g.mode, g.save.stats.runs, g.score), (Mode::Play, 1, 0));
    g.pause();
    g.tap(150, 312);
    assert_eq!((g.mode, g.save.stats.runs), (Mode::Play, 1));
}
#[test]
fn pause_freezes_cooldowns() {
    let mut g = play();
    assert_eq!(g.tap(280, 311), Cue::Boost);
    g.tap(233, 220);
    advance(&mut g, 2000);
    assert_eq!((g.ms, g.angle), (0, 0));
    g.crown(-1);
    g.tap(233, 220);
    advance(&mut g, 2000);
    assert_eq!(g.tap(280, 311), Cue::Quiet);
    advance(&mut g, 3000);
    assert_eq!(g.tap(280, 311), Cue::Boost);
}
#[test]
fn seam_shield_grace_and_streak() {
    let mut g = play();
    for _ in 0..5 {
        g.stars[1] = 65535;
        assert_eq!(g.step(), Cue::Star);
    }
    assert_eq!(g.score, 55);
    let collision = |g: &mut Game| {
        let r = &mut g.rocks[0];
        r.lane = g.lane;
        r.angle = 65535;
        r.end = g.ms + 1000;
        g.step()
    };
    g.tap(187, 310);
    assert_eq!(collision(&mut g), Cue::Block);
    assert_eq!(g.lives, 3);
    assert_eq!(collision(&mut g), Cue::Hit);
    assert_eq!(g.multiplier(), "x1");
    assert_eq!(collision(&mut g), Cue::Quiet);
    assert_eq!(g.lives, 2);
    advance(&mut g, 1800);
    assert_eq!(collision(&mut g), Cue::Hit);
}
#[test]
fn stationary_run_and_retry() {
    for seed in 0..64 {
        let mut g = Game::new(Save::load(&[]), seed);
        g.crown(1);
        advance(&mut g, 5000);
        assert_eq!((g.lives, g.score), (3, 0));
        let r = g.rocks[0];
        assert!(r.live > g.ms && (r.angle.wrapping_sub(g.angle) as i16).unsigned_abs() >= 13500);
        advance(&mut g, 60000);
        assert_eq!(g.mode, Mode::Over);
        assert!((13000..30000).contains(&g.ms));
        assert_eq!(g.save.best, g.score);
        assert!(g.record);
        g.tap(233, 330);
        assert_eq!((g.mode, g.ms, g.lives, g.score), (Mode::Play, 0, 3, 0));
        assert!(g.save.best > 0);
    }
}
#[test]
fn settings_and_saved_data() {
    let mut g = play();
    g.pause();
    for y in [400, 135, 222, 294, 390] {
        g.tap(233, y);
    }
    assert_eq!(g.mode, Mode::Pause);
    assert_eq!((g.save.sensitivity, g.save.haptics, g.save.effects), (2, false, false));
    g.save.best = 2030;
    let mut b = g.save.bytes();
    assert_eq!(Save::load(&b), g.save);
    b[9] ^= 1;
    assert_eq!(Save::load(&b), Save::load(&[]));
}
#[test]
fn near_miss_only_scores_once_and_warning_is_safe() {
    let mut g = play();
    g.rocks[0].lane = g.lane;
    g.rocks[0].angle = 1600;
    g.rocks[0].live = STEP;
    g.rocks[0].end = 500;
    g.step();
    assert_eq!(g.lives, 3);
    assert_eq!(g.rocks[0].end, 0);
    g.rocks[0].end = 500;
    for a in [1600, 2500, 1600, 2500] {
        g.rocks[0].angle = a;
        g.step();
    }
    assert_eq!(g.score, 15);
}
#[test]
fn motion_is_cosmetic_and_reduced_motion_stays_still() {
    let mut animated = play();
    let mut still = animated.clone();
    still.save.effects = false;
    let mut pixels = vec![0; 466 * 466];
    let mut later = pixels.clone();
    view::frame(&mut Fb::new(&mut pixels), &still, None);
    advance(&mut animated, 650);
    advance(&mut still, 650);
    view::frame(&mut Fb::new(&mut later), &still, None);
    assert!(pixels == later);
    for i in 0..240 {
        for g in [&mut animated, &mut still] {
            if i % 6 == 0 {
                g.crown(1);
            }
            if i % 25 == 0 {
                g.click();
            }
            advance(g, 100);
        }
        assert_eq!(
            (animated.score, animated.lives, animated.angle),
            (still.score, still.lives, still.angle)
        );
        assert!(still.wake.iter().all(Option::is_none));
    }
}
#[test]
fn incremental_render_matches_full_orbit() {
    let mut pixels = vec![0; 466 * 466];
    let mut full = pixels.clone();
    let mut g = play();
    let mut last = None;
    for i in 0..480 {
        if i % 3 == 0 {
            g.crown(1)
        }
        if i == 35 {
            g.tap(187, 310);
        }
        if i == 66 {
            g.tap(280, 310);
        }
        if i == 115 {
            g.ms = 14990;
        }
        if i % 35 == 0 {
            g.tap(233 + RADII[(i / 35) % 3], 233);
        }
        if i == 135 {
            g.ms = 17990;
        }
        if i == 210 {
            g.ms = 24990;
        }
        if i == 218 {
            g.ms = 39990;
        }
        if i == 226 {
            g.ms = 43990;
        }
        if i == 240 {
            g.ms = 59990;
        }
        if i == 385 {
            g.ms = 65990;
        }
        g.lives = 3;
        advance(&mut g, 30);
        view::frame(&mut Fb::new(&mut pixels), &g, last.as_ref());
        view::frame(&mut Fb::new(&mut full), &g, None);
        if let Some(n) = pixels.iter().zip(&full).position(|(x, y)| x != y) {
            panic!("frame {i} at {},{}: {} != {}", n % 466, n / 466, pixels[n], full[n]);
        }
        last = Some(g.clone());
    }
}
#[test]
fn three_lanes_and_mines() {
    let mut g = play();
    g.ms = 24990;
    g.step();
    let mine = *g.rocks.iter().find(|r| r.mine).unwrap();
    assert_eq!(mine.lane, 1);
    assert!(mine.live > g.ms);
    g.tap(428, 233);
    assert_eq!(g.lane, 2);
    g.angle = mine.angle;
    advance(&mut g, 1500);
    assert_eq!(g.lives, 3);
    g.tap(368, 233);
    assert_eq!(g.lane, 0);
    g.step();
    assert_eq!(g.lives, 3);
    g.tap(398, 233);
    assert_eq!(g.step(), Cue::Hit);
    assert_eq!(g.lives, 2);
}
#[test]
fn pickups_are_lane_bound_and_temporary() {
    let mut g = play();
    g.ms = 9990;
    g.step();
    let p = g.core.unwrap();
    g.angle = p.angle;
    g.step();
    assert!(g.core.is_some());
    g.lane = p.lane;
    assert_eq!(g.step(), Cue::Core);
    assert_eq!(g.score, 75);
    g.rocks[0] = Rock::default();
    g.rocks[0].lane = p.lane;
    g.rocks[0].angle = p.angle;
    g.rocks[0].end = g.ms + 100;
    g.step();
    assert_eq!(g.lives, 3);
    advance(&mut g, 2700);
    assert!(g.invincible <= g.ms);
    g.ms = 17990;
    g.lives = 2;
    g.step();
    let p = g.repair.unwrap();
    g.lane = p.lane;
    g.angle = p.angle;
    g.step();
    assert_eq!(g.lives, 3);
    assert!(g.repair.is_none());
}
#[test]
fn gravity_wraps_and_can_be_resisted() {
    let mut g = play();
    g.vortex = Some(Item {
        lane: 1,
        angle: 65500,
        end: 5000,
    });
    g.angle = 3000;
    g.save.sensitivity = 0;
    g.step();
    assert_eq!(g.angle, 2880);
    g.crown(1);
    g.step();
    assert!(g.angle > 2880);
    g.lane = 2;
    g.velocity = 0;
    let a = g.angle;
    advance(&mut g, 5000);
    assert_eq!(g.angle, a);
    assert!(g.vortex.is_none());
}
#[test]
fn gravity_reaches_farther_and_boost_escapes_the_center() {
    let mut g = play();
    g.vortex = Some(Item {
        lane: g.lane,
        angle: 0,
        end: 5000,
    });
    g.angle = 16000;
    g.step();
    assert_eq!(g.angle, 16000);
    g.angle = 14000;
    g.step();
    assert_eq!(g.angle, 13950);
    advance(&mut g, 1600);
    assert!(g.angle < 6);
    let center = g.angle;
    advance(&mut g, 100);
    assert_eq!(g.angle, center);
    g.tap(272, 295);
    advance(&mut g, BOOST);
    assert!((g.angle as i16).unsigned_abs() > 16000);
}
#[test]
fn boss_warns_then_strikes_once_and_rotates() {
    let mut g = play();
    g.ms = 59990;
    g.step();
    let first = g.wave().unwrap();
    assert_ne!(first.safe_lane, g.lane);
    advance(&mut g, first.strike - STEP);
    assert_eq!(g.lives, 3);
    assert_eq!(g.step(), Cue::Hit);
    advance(&mut g, WAVE - first.strike);
    let score = g.score;
    let mut last = first.safe_lane;
    for _ in 1..WAVES {
        let lane = g.wave().unwrap().safe_lane;
        assert_ne!(lane, last);
        last = lane;
        g.tap(233 + RADII[lane], 233);
        advance(&mut g, WAVE);
    }
    assert_eq!(g.lives, 2);
    assert_eq!(g.score, score + 150 + 25 * (WAVES - 1));
    assert_eq!(g.dodged, WAVES - 1);
    assert!(g.wave().is_none());
    advance(&mut g, 2000);
    assert!(g.rocks.iter().any(|r| r.end != 0));
}

#[test]
fn paired_rocks_warn_together_and_leave_a_lane() {
    let mut g = play();
    let mut last_pair = 0;
    // Keep dodging throughout the first minute so the director can escalate.
    while g.ms < 59000 {
        g.step();
        if g.rocks.iter().any(|r| {
            r.lane == g.lane
                && r.end != 0
                && r.live <= g.ms
                && (r.angle.wrapping_sub(g.angle) as i16).unsigned_abs() < 3800
        }) {
            g.click();
        }
        if let Some(f) = g.flare {
            if f.contains(g.angle) {
                g.crown(1);
            }
        }
        assert_eq!(g.mode, Mode::Play);
        let mut spawning = g
            .rocks
            .iter()
            .filter(|r| r.live > g.ms && r.live > last_pair && !r.mine);
        if let (Some(a), Some(b)) = (spawning.next(), spawning.next()) {
            assert!(g.ms >= 20000);
            assert_ne!(a.lane, b.lane);
            assert_eq!((a.angle, a.speed, a.live), (b.angle, b.speed, b.live));
            assert!(a.live >= g.ms + 900);
            assert!(spawning.next().is_none());
            last_pair = a.live;
        }
    }
    assert!(last_pair > 0);
}
#[test]
fn flare_targets_bearing_across_lanes_and_can_be_outrun() {
    let mut g = play();
    g.angle = 65500;
    g.ms = 17990;
    g.step();
    let f = g.flare.unwrap();
    assert!(f.contains(100));
    let mut pilot = g.clone();
    let mut shield = g.clone();
    for game in [&mut g, &mut pilot, &mut shield] {
        game.rocks.fill(Rock::default());
        game.click();
        advance(game, 1100);
    }
    shield.tap(187, 310);
    for _ in 0..3 {
        pilot.crown(1);
    }
    for game in [&mut g, &mut pilot, &mut shield] {
        advance(game, 990);
        assert_eq!(game.lives, 3);
        game.step();
        assert!(game.flare.is_none());
    }
    assert_eq!(g.lives, 2);
    assert_eq!(pilot.lives, 3);
    assert_eq!(pilot.dodged, 1);
    assert_eq!(shield.lives, 3);
    assert_eq!(shield.shield, 0);
}
