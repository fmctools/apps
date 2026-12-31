//! The screens, built from the native components (`cmf-look`, docs/components.md). Home stays built under everything
//! else, so the microphone that is held while it listens keeps its press; Listening, Thinking, Answer and Error
//! cover it (a black layer, and a list on it), built when the stage changes and deleted with it.

use crate::history::History;
use crate::session::{Fault, Retry, Session, Stage};
use crate::text::{self, Buf};
use cmf_look::{self as look, Glyph};
use cmf_wp2_app::lv::*;

/// What a tap does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    None,
    /// The microphone (a tap: listen until Send; a hold is handled by the loop).
    Ask,
    /// A history entry.
    Open(usize),
    Send,
    FollowUp,
    Done,
    Retry,
    Back,
}

/// Which overlay is up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shown {
    Home,
    Listening,
    Thinking,
    Answer,
    Error,
}

pub fn shown(s: &Session) -> Shown {
    match s.stage {
        Stage::Idle => Shown::Home,
        Stage::Listening => Shown::Listening,
        Stage::Transcribing | Stage::Asking => Shown::Thinking,
        Stage::Answer => Shown::Answer,
        Stage::Error => Shown::Error,
    }
}

const BINDS: usize = 16;
/// The ring that follows the voice while listening: its side and thickness.
const RING: i32 = 238;
const RING_W: i32 = 8;
/// What a note or a paragraph takes (docs/components.md).
const NOTE_MAX: usize = 128;

/// A screen: its black layer (the clock is on it) and, on most, the list over it.
#[derive(Clone, Copy)]
struct Screen {
    layer: Obj,
    list: Option<Obj>,
}

impl Screen {
    fn del(self, b: &mut Batch) -> Result<(), LvError> {
        if let Some(l) = self.list {
            b.del(l)?;
        }
        b.del(self.layer)
    }
}

pub struct Ui {
    home: Option<Screen>,
    overlay: Option<Screen>,
    pub ask: Obj,
    binds: [(Obj, Action); BINDS],
    n: usize,
    ring: Option<Obj>,
    elapsed: Option<Obj>,
    busy: Option<Obj>,
    question: Option<Obj>,
    /// What the overlay shows now, so a change rebuilds it.
    pub on: Shown,
}

/// The words on an error screen.
pub fn fault_text(f: Fault) -> &'static str {
    match f {
        Fault::None => "",
        Fault::Mic => "The mic didn't start.",
        Fault::MicOld => "Update the App Loader in FMC Companion to use the mic.",
        Fault::TooShort => "That was too short to hear.",
        Fault::NoSpeech => "Didn't catch that.",
        Fault::NoPhone => "Can't reach your phone. Open FMC Companion.",
        Fault::AllowVoice => "Allow Speech transcription for Ask Claude in FMC Companion on your phone.",
        Fault::VoiceOff => "Turn on Speech transcription for Ask Claude in FMC Companion on your phone.",
        Fault::UpdateCompanion => "Update FMC Companion to ask by voice.",
        Fault::Transcribe | Fault::TranscribeLate => "Couldn't turn your voice into text.",
        Fault::AllowWeb => "Allow api.anthropic.com for Ask Claude in FMC Companion on your phone.",
        Fault::WebOff => "Turn on api.anthropic.com for Ask Claude in FMC Companion.",
        Fault::Key => "Add your API key in Ask Claude's settings in FMC Companion.",
        Fault::Credit => "No API credit left. Add some at console.anthropic.com.",
        Fault::Busy => "Too many questions right now. Try again in a moment.",
        Fault::Network => "No answer. Check your phone's connection.",
        Fault::Refused => "No answer for that one.",
        Fault::Failed => "Something went wrong with the answer.",
    }
}

/// [`fault_text`], or what the API itself said (`said`) or its HTTP status when we have nothing better.
pub fn fault_words(f: Fault, code: u16, said: &str) -> Buf<NOTE_MAX> {
    let mut out = Buf::new();
    if f == Fault::Failed && code != 0 && code != 200 {
        if said.is_empty() {
            let _ = core::fmt::Write::write_fmt(&mut out, format_args!("Claude answered with error {code}."));
        } else {
            let mut line = Buf::<NOTE_MAX>::new();
            text::short(said, NOTE_MAX - 11, &mut line);
            let _ = core::fmt::Write::write_fmt(&mut out, format_args!("Error {code}: {}", line.as_str()));
        }
    } else {
        out.push(fault_text(f));
    }
    out
}

/// "0:07"
pub fn elapsed_text(ms: u32) -> Buf<8> {
    let s = ms / 1000;
    let mut out = Buf::new();
    let _ = core::fmt::Write::write_fmt(&mut out, format_args!("{}:{:02}", s / 60, s % 60));
    out
}

impl Ui {
    pub const fn new() -> Ui {
        Ui {
            home: None,
            overlay: None,
            ask: ROOT,
            binds: [(ROOT, Action::None); BINDS],
            n: 0,
            ring: None,
            elapsed: None,
            busy: None,
            question: None,
            on: Shown::Home,
        }
    }

    fn bind(&mut self, o: Obj, a: Action) {
        if self.n < BINDS {
            self.binds[self.n] = (o, a);
            self.n += 1;
        }
    }

    /// What a tap on `o` does.
    pub fn action(&self, o: Obj) -> Action {
        if o == self.ask {
            return Action::Ask;
        }
        self.binds[..self.n].iter().find(|(h, _)| *h == o).map_or(Action::None, |(_, a)| *a)
    }

    fn drop_overlay(&mut self, b: &mut Batch) -> Result<(), LvError> {
        if let Some(o) = self.overlay.take() {
            o.del(b)?;
        }
        self.n = 0;
        self.ring = None;
        self.elapsed = None;
        self.busy = None;
        self.question = None;
        Ok(())
    }

    /// A black layer over Home with the clock on it; it takes the taps its controls miss.
    fn cover(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock) -> Result<Obj, LvError> {
        self.drop_overlay(b)?;
        b.submit(lv)?;
        let layer = look::layer(b)?;
        b.flags(layer, &[Flag::Clickable], &[])?;
        clock.add(b, layer)?;
        self.overlay = Some(Screen { layer, list: None });
        Ok(layer)
    }

    /// [`Ui::cover`] with a list on it, `title` above its cards when there is one.
    fn cover_list(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, title: Option<&str>) -> Result<Obj, LvError> {
        let layer = self.cover(b, lv, clock)?;
        let (list, _) = match title {
            Some(t) => look::titled_list(b, t, look::WHITE)?,
            None => look::list(b)?,
        };
        self.overlay = Some(Screen { layer, list: Some(list) });
        Ok(list)
    }

    /// Home: the microphone, then the history, or a hint while there is none. Built again from scratch (the overlay goes too).
    #[inline(never)]
    pub fn home(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, h: &History, accent: i32) -> Result<(), LvError> {
        self.drop_overlay(b)?;
        if let Some(o) = self.home.take() {
            o.del(b)?;
        }
        b.submit(lv)?;
        let layer = look::layer(b)?;
        clock.add(b, layer)?;
        let (list, _) = look::list(b)?;
        self.home = Some(Screen { layer, list: Some(list) });
        let mic = look::mic_action(b, list, if h.len == 0 { "Tap or hold to ask" } else { "" }, accent)?;
        // a hold talks while it lasts
        b.events(mic, &[Ev::LongPressed, Ev::Released])?;
        self.ask = mic;
        b.submit(lv)?;
        if h.len > 0 {
            look::note(b, list, "History")?;
        }
        b.submit(lv)?;
        self.n = 0;
        for i in 0..h.len {
            let e = h.get(i).unwrap();
            let (c, _, _) = look::value_row(b, list, e.q.as_str(), text::first_sentence(e.a.as_str()))?;
            self.bind(c, Action::Open(i));
            b.submit(lv)?;
        }
        self.on = Shown::Home;
        Ok(())
    }

    /// The microphone stays where it was on Home, with the voice around it; `hold`: letting go sends, else a tap on it.
    #[inline(never)]
    pub fn listening(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, hold: bool, accent: i32) -> Result<(), LvError> {
        let layer = self.cover(b, lv, clock)?;
        let (mic, face) = look::round_action(b, layer, "", accent)?;
        look::recording_face(b, mic, face, accent)?;
        b.align(mic, Align::TopMid, 0, look::TOP as i16)?;
        self.bind(mic, Action::Send);
        b.submit(lv)?;
        let ring = look::ring(b, layer, RING, RING_W, 0, accent)?;
        b.align(ring, Align::TopMid, 0, (look::TOP + (look::MIC - RING) / 2) as i16)?;
        self.ring = Some(ring);
        let t = look::big_text(b, layer, "0:00", look::MIC)?;
        b.align(t, Align::TopMid, 0, 326)?;
        self.elapsed = Some(t);
        let h = look::hint(b, layer, if hold { "Release to send" } else { "Tap to send" })?;
        b.align(h, Align::TopMid, 0, 388)?;
        self.on = Shown::Listening;
        b.submit(lv)
    }

    /// The ring follows the voice (`level` 0-100) once the mic is measured; the time counts up.
    #[inline(never)]
    pub fn listening_update(&mut self, b: &mut Batch, live: bool, level: i32, ms: u32, _accent: i32) -> Result<(), LvError> {
        if let Some(r) = self.ring {
            b.value(r, if live { level.clamp(0, 100) } else { 0 }, false)?;
        }
        if let Some(t) = self.elapsed {
            b.text(t, elapsed_text(ms).as_str())?;
        }
        Ok(())
    }

    #[inline(never)]
    pub fn thinking(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, accent: i32) -> Result<(), LvError> {
        let list = self.cover_list(b, lv, clock, None)?;
        let (text, ring) = look::busy(b, list, "One moment", accent)?;
        self.question = Some(text);
        self.busy = Some(ring);
        self.on = Shown::Thinking;
        b.submit(lv)
    }

    /// The question once it is heard, and the ring turning while the phone works.
    #[inline(never)]
    pub fn thinking_update(&mut self, b: &mut Batch, question: &str, step: u32) -> Result<(), LvError> {
        if !question.is_empty() {
            // once: the label goes with it
            if let Some(l) = self.question.take() {
                b.text(l, question)?;
            }
        }
        if let Some(r) = self.busy {
            look::turn(b, r, step)?;
        }
        Ok(())
    }

    #[inline(never)]
    pub fn answer(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, s: &Session, accent: i32) -> Result<(), LvError> {
        let list = self.cover_list(b, lv, clock, None)?;
        let mut q = Buf::<{ NOTE_MAX }>::new();
        text::short(s.question.as_str(), NOTE_MAX, &mut q);
        look::note(b, list, q.as_str())?;
        b.submit(lv)?;
        let mut err = Ok(());
        text::labels(s.answer.as_str(), |piece| {
            if err.is_ok() {
                err = look::paragraph(b, list, piece).and_then(|_| b.submit(lv));
            }
        });
        err?;
        if s.cut {
            look::paragraph(b, list, "...")?;
        }
        if s.can_follow_up() {
            b.submit(lv)?;
            let c = look::mic_action(b, list, "Follow up", accent)?;
            self.bind(c, Action::FollowUp);
        }
        let (d, _) = look::button_row(b, list, "Done")?;
        self.bind(d, Action::Done);
        self.on = Shown::Answer;
        b.submit(lv)
    }

    #[inline(never)]
    pub fn error(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, (f, code, said): (Fault, u16, &str), accent: i32) -> Result<(), LvError> {
        let list = self.cover_list(b, lv, clock, None)?;
        look::message(b, list, Glyph::Alert, fault_words(f, code, said).as_str())?;
        b.submit(lv)?;
        if f.retry() != Retry::None {
            let (c, _) = look::action_row(b, list, "Try again", accent)?;
            self.bind(c, Action::Retry);
        }
        let (c, _) = look::button_row(b, list, "Back")?;
        self.bind(c, Action::Back);
        self.on = Shown::Error;
        b.submit(lv)
    }
}
