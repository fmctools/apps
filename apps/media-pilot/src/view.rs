//! The player screen, from cmf-look's components: the status line, the stock card with the track and the artist,
//! then one row of three round buttons — previous, play/pause in the accent with the progress ring round it, next.

use crate::model::{self, Remote};
use cmf_look::{self as look, Batch, Glyph, LvError, Obj};

/// Distance of the buttons' centres below the screen's centre: the row sits at y 310.
const BUTTON_Y: i16 = 77;
/// The side buttons' offset from the middle: their centres at x 83 and 383.
const SIDE_X: i16 = 150;
/// Side of the main Play/Pause button (a circle: `round_action` makes it 164, the corner radius stays a circle).
const PLAY_SIDE: i32 = 140;
/// The progress ring around it: 84 px from the middle, 6 px thick, 8 px clear of the button.
const RING_SIDE: i32 = 168;
const RING_WIDTH: i32 = 6;

pub struct View {
    pub caption: Obj,
    pub title: Obj,
    pub artist: Obj,
    /// The main accent button (the tap target), its label (its word) and the progress ring round it.
    pub play: Obj,
    pub play_text: Obj,
    pub prev: Obj,
    pub next: Obj,
    pub ring: Obj,
}

impl View {
    pub fn new(b: &mut Batch, accent: i32) -> Result<View, LvError> {
        look::theme(b)?;
        let layer = look::layer(b)?;
        let caption = look::hint(b, layer, "")?;
        b.align(caption, look::Align::TopMid, 0, 44)?;
        // the stock row: white title over the grey artist, long text ending in dots
        let (card, title, artist) = look::value_row(b, layer, "", "")?;
        b.align(card, look::Align::TopMid, 0, 96)?;
        // the ring first, so the button covers its inner edge
        let ring = look::ring(b, layer, RING_SIDE, RING_WIDTH, 0, accent)?;
        b.align(ring, look::Align::Center, 0, BUTTON_Y)?;
        let (play, play_text) = look::round_action(b, layer, "Play", accent)?;
        b.size(play, PLAY_SIDE, PLAY_SIDE)?; // smaller than the kit's 164: the ring keeps a visible gap from it
        b.align(play, look::Align::Center, 0, BUTTON_Y)?;
        let prev = look::round(b, layer, look::ROUND_LEFT, look::Fill::Grey, Glyph::Back)?;
        b.align(prev.obj, look::Align::Center, -SIDE_X, BUTTON_Y)?;
        let next = look::round(b, layer, look::ROUND_RIGHT, look::Fill::Grey, Glyph::Next)?;
        b.align(next.obj, look::Align::Center, SIDE_X, BUTTON_Y)?;
        Ok(View { caption, title, artist, play, play_text, prev: prev.obj, next: next.obj, ring })
    }

    /// Writes what the remote knows into the labels and the progress ring.
    pub fn show(&self, b: &mut Batch, r: &Remote) -> Result<(), LvError> {
        let (caption, title, artist) = model::words(r);
        b.text(self.caption, caption)?;
        b.text(self.title, title)?;
        b.text(self.artist, artist)?;
        b.text(self.play_text, model::action_text(r))?;
        b.value(self.ring, model::percent(r), false)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::model::State;
    use companion_rpc::{NowPlaying, Text};
    use std::boxed::Box;
    use wp2_core::lvcmd::{self, Table};

    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut fonts = 0u8;
        assert_eq!(lvcmd::validate(b.bytes(), &t, fonts), Ok(()));
        if look::font(&mut b).is_ok() {
            assert_eq!(lvcmd::validate(b.bytes(), &t, fonts), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            fonts = 0b1111;
            b.clear();
        }
        let mut flush = |b: &mut Batch| -> Result<(), LvError> {
            assert_eq!(lvcmd::validate(b.bytes(), &t, fonts), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        let v = View::new(&mut b, look::ACCENT).unwrap();
        flush(&mut b).unwrap();
        // the first screen (Waiting), then every other state with the longest texts the phone's record carries
        let mut states = std::vec![Remote::new()];
        for state in [State::Ok, State::Ask, State::Denied, State::Unavailable, State::Failed] {
            let mut r = Remote::new();
            r.state = state;
            states.push(r);
        }
        let mut playing = Remote::new();
        playing.state = State::Ok;
        playing.now = Some(NowPlaying {
            playing: true,
            position: 100,
            duration: 200,
            app: Text::new(b"Spotify"),
            title: Text::new("T".repeat(48).as_bytes()),
            artist: Text::new("A".repeat(32).as_bytes()),
        });
        states.push(playing);
        for r in &states {
            v.show(&mut b, r).unwrap();
            flush(&mut b).unwrap();
        }
    }
}
