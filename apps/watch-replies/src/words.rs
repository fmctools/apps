//! Suggested words and next-word hints. The lists are not in the app: they come from word packs, small files the
//! phone sends and swaps (`r1P`, `receive`; built by fonts/mkpacks.py). A pack holds one language: the words, likeliest
//! first, and the `word=next,next` lines. A pack is searched in place, a 256-byte window at a time, and the last answer
//! is kept, so typing costs about one file read per key and redrawing costs none. Without a pack there are no
//! suggestions (the quick replies still show).
//!
//! Pack file: `ver u8 | words_len u16 | next_len u16 | words | next`, both sections end with a newline.

#[cfg(not(test))]
use cmf_wp2_app::Api;

// The file calls of the SDK (`Api::file_*`) keep a 2 KiB buffer of their own, and a static is part of the app image, which
// is what the packs are there to save. So the FILE records (docs/abi-1.4.md, "Files") are sent from here, from the
// one `REC` buffer that is also the window the pack is searched in (a read lands in the record it was asked in).

/// Pack languages, as the phone numbers them: 0 English, 1 Arabic. The file is the app's own `wpk_<lang>`.
const FILES: [&str; 2] = ["wpk_en", "wpk_ar"];
const HDR: usize = 5;
/// A suggestion is at most this long; the byte after it holds its length.
const WORD: usize = 31;
/// The FILE record and the window: at most this much of the pack comes with one read.
const REC: usize = 256;
const KEY: usize = 40;

// `r1P` flags
const FIRST: u8 = 1; // replace the file (else append)
const DELETE: u8 = 2;
const LAST: u8 = 4;

#[derive(Clone, Copy)]
struct Pack {
    ver: u8,
    words: usize,
    next: usize,
}

struct State {
    /// per language: not looked at yet / no valid pack / the pack
    packs: [Option<Option<Pack>>; 2],
    rec: [u8; REC],
    /// the last answer: what it was for (0 none, 1 suggestion, 2 next word), the question, the words
    kind: u8,
    key: [u8; KEY],
    key_len: u8,
    out: [[u8; WORD + 1]; 3],
    n: u8,
    /// the next piece of the pack being received: language, `seq`
    rx: (u8, u8),
}

impl State {
    const fn new() -> Self {
        State { packs: [None; 2], rec: [0; REC], kind: 0, key: [0; KEY], key_len: 0, out: [[0; WORD + 1]; 3], n: 0, rx: (0, 0) }
    }
}

#[cfg(not(test))]
fn st() -> &'static mut State {
    static mut S: State = State::new();
    // one app thread
    unsafe { &mut *core::ptr::addr_of_mut!(S) }
}

// the tests run on several threads, each with its own state and its own files
#[cfg(test)]
std::thread_local! {
    static S: core::cell::UnsafeCell<State> = const { core::cell::UnsafeCell::new(State::new()) };
    static FILES_T: core::cell::Cell<[&'static [u8]; 2]> = const { core::cell::Cell::new([include_bytes!("../packs/en.pack") as &[u8], include_bytes!("../packs/ar.pack") as &[u8]]) };
}
#[cfg(test)]
fn st() -> &'static mut State {
    S.with(|s| unsafe { &mut *s.get() })
}

/// FILE record `[0x16, 0, 0, 0, cmd, name_len, name, rest]` (1 read from `rest` = skip u32, 2 write, 3 append, 4 delete):
/// the bytes of a read come back in the record, up to `len`. A negative answer is an error (-22: a loader before ABI 1.2).
#[cfg(not(test))]
fn file(api: &Api, cmd: u8, name: &str, rest: &[u8], len: usize) -> i32 {
    let (r, n) = (&mut st().rec, name.len());
    let end = 6 + n + rest.len();
    if api.abi_minor < 2 || end > REC {
        return -22;
    }
    r[..6].copy_from_slice(&[0x16, 0, 0, 0, cmd, n as u8]);
    r[6..6 + n].copy_from_slice(name.as_bytes());
    r[6 + n..end].copy_from_slice(rest);
    (api.lv_submit)(r.as_ptr(), len.clamp(end, REC))
}

/// Reads up to `n` bytes of the pack of `lang` from `skip` into the window `st().rec`: how many came.
#[cfg(not(test))]
fn read(lang: usize, skip: usize, n: usize) -> usize {
    let Some(api) = cmf_wp2_app::api() else { return 0 };
    // always a whole window: the loader has no seek, it reads over `skip` window by window
    (file(api, 1, FILES[lang], &(skip as u32).to_le_bytes(), REC).max(0) as usize).min(n)
}

#[cfg(test)]
fn read(lang: usize, skip: usize, n: usize) -> usize {
    let f = FILES_T.get()[lang];
    let k = f.len().saturating_sub(skip).min(n).min(REC);
    st().rec[..k].copy_from_slice(&f[skip.min(f.len())..][..k]);
    k
}

/// The pack of `lang`, if its file is whole: it must end where its header says.
fn pack(lang: usize) -> Option<Pack> {
    if let Some(p) = st().packs[lang] {
        return p;
    }
    let p = (read(lang, 0, HDR) == HDR).then(|| {
        let h = &st().rec;
        Pack { ver: h[0], words: u16::from_le_bytes([h[1], h[2]]) as usize, next: u16::from_le_bytes([h[3], h[4]]) as usize }
    });
    let p = p.filter(|p| p.ver != 0 && p.words + p.next > 0 && read(lang, HDR + p.words + p.next - 1, 1) == 1 && st().rec[0] == b'\n');
    st().packs[lang] = Some(p);
    p
}

/// Calls `f` with each line of `len` bytes at `start` of the pack file until it says stop.
fn lines(lang: usize, start: usize, len: usize, mut f: impl FnMut(&[u8]) -> bool) {
    let (mut at, end) = (start, start + len);
    while at < end {
        let got = read(lang, at, REC.min(end - at));
        if got == 0 {
            return;
        }
        let (mut from, chunk) = (0, &st().rec[..got]);
        while let Some(i) = chunk[from..].iter().position(|&b| b == b'\n') {
            if f(&chunk[from..from + i]) {
                return;
            }
            from += i + 1;
        }
        if from == 0 {
            return; // a line longer than the window: not a pack of ours
        }
        at += from; // the next window starts at the unfinished line
    }
}

/// Keeps `w` as the next answer if it fits and is text. True when there are three.
fn push(n: &mut usize, out: &mut [[u8; WORD + 1]; 3], w: &[u8]) -> bool {
    if w.len() <= WORD && !w.is_empty() && core::str::from_utf8(w).is_ok() && !out[..*n].iter().any(|o| &o[..o[WORD] as usize] == w) {
        out[*n][..w.len()].copy_from_slice(w);
        out[*n][WORD] = w.len() as u8;
        *n += 1;
    }
    *n == 3
}

/// The answer to `kind` / `q`: the last one when it is the same question, else a search of the pack.
fn answer(kind: u8, q: &[u8], out: &mut [&'static str; 3]) -> usize {
    if q.is_empty() || q.len() > KEY {
        return 0;
    }
    let Ok(qs) = core::str::from_utf8(q) else { return 0 };
    let s = st();
    if s.kind != kind || s.key_len as usize != q.len() || s.key[..q.len()] != *q {
        let lang = contains_arabic(qs) as usize;
        let (mut found, mut n) = ([[0u8; WORD + 1]; 3], 0);
        if let Some(p) = pack(lang) {
            if kind == 1 {
                lines(lang, HDR, p.words, |w| {
                    w.len() > q.len() && w[..q.len()].eq_ignore_ascii_case(q) && push(&mut n, &mut found, w)
                });
            } else {
                lines(lang, HDR + p.words, p.next, |line| {
                    let Some(eq) = line.iter().position(|&b| b == b'=') else { return false };
                    let w = &line[..eq];
                    if if lang == 1 { w != q } else { !w.eq_ignore_ascii_case(q) } {
                        return false;
                    }
                    for c in line[eq + 1..].split(|&b| b == b',').take(3) {
                        push(&mut n, &mut found, c);
                    }
                    true
                });
            }
        }
        let s = st();
        (s.kind, s.key_len, s.out, s.n) = (kind, q.len() as u8, found, n as u8);
        s.key[..q.len()].copy_from_slice(q);
    }
    let s = st();
    for i in 0..s.n as usize {
        out[i] = core::str::from_utf8(&s.out[i][..s.out[i][WORD] as usize]).unwrap_or("");
    }
    s.n as usize
}

/// True for Arabic letters in the basic and commonly used extended Arabic blocks.
fn is_arabic_letter(c: char) -> bool {
    matches!(c as u32, 0x0621..=0x064A | 0x066E..=0x06D3 | 0x0750..=0x077F | 0x08A0..=0x08FF)
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '\'' || is_arabic_letter(c)
}

fn contains_arabic(text: &str) -> bool {
    text.chars().any(is_arabic_letter)
}

/// Up to 3 words that continue the current English or Arabic word fragment (not the word itself). The words are good
/// until the next question with other text.
pub fn suggest(frag: &[u8], out: &mut [&'static str; 3]) -> usize {
    answer(1, frag, out)
}

/// The letters being typed at the end of `text` (empty after a space or a symbol).
/// Walk Unicode characters so an Arabic word is never cut in the middle of a UTF-8 sequence.
pub fn fragment(text: &[u8]) -> &[u8] {
    let Ok(s) = core::str::from_utf8(text) else { return &[] };
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if !is_word_char(c) {
            start = i + c.len_utf8();
        }
    }
    &text[start..]
}

/// Up to three next-word suggestions after a trailing space, based on the previous word.
pub fn predict_next(text: &[u8], out: &mut [&'static str; 3]) -> usize {
    if text.last() != Some(&b' ') || text.len() < 2 {
        return 0;
    }
    answer(2, fragment(&text[..text.len() - 1]), out)
}

/// `r1P` from the phone, the part after the kind byte: `lang flags seq data`. A pack comes in pieces, `FIRST` replaces
/// the file, the rest append; `seq` counts the pieces from 0 so a piece sent twice (its ack got lost) is not added
/// twice. `DELETE` removes the pack. True when the pack is complete (or gone): the phone is told what is on the watch.
#[cfg(not(test))]
pub fn receive(api: &Api, d: &[u8]) -> bool {
    receive_with(d, |name, data, append| match data {
        None => file(api, 4, name, &[], 0),
        Some(data) => file(api, if append { 3 } else { 2 }, name, data, 0),
    })
}

/// `receive` on any storage: `io(name, None, _)` deletes the file, `io(name, Some(data), append)` writes it.
fn receive_with(d: &[u8], mut io: impl FnMut(&str, Option<&[u8]>, bool) -> i32) -> bool {
    let [lang, flags, seq, data @ ..] = d else { return false };
    let Some(&name) = FILES.get(*lang as usize) else { return false };
    let s = st();
    (s.packs[*lang as usize], s.kind) = (None, 0);
    if flags & DELETE != 0 {
        io(name, None, false);
        return true;
    }
    if flags & FIRST != 0 {
        s.rx = (*lang, 0);
    }
    if s.rx != (*lang, *seq) {
        // the same piece again is ignored; a gap spoils the pack, which is removed so the phone sends it anew
        if s.rx != (*lang, seq.wrapping_add(1)) {
            io(name, None, false);
        }
        return false;
    }
    s.rx.1 = seq.wrapping_add(1);
    if io(name, Some(data), flags & FIRST == 0) < 0 {
        io(name, None, false);
        return true; // the phone sees it is not there
    }
    flags & LAST != 0
}

/// `r1k ver_en ver_ar`: the version of each pack on the watch, 0 for none (or not whole).
pub fn report() -> [u8; 5] {
    [b'r', b'1', b'k', pack(0).map_or(0, |p| p.ver), pack(1).map_or(0, |p| p.ver)]
}

#[cfg(test)]
pub fn test_packs() {
    FILES_T.set([include_bytes!("../packs/en.pack"), include_bytes!("../packs/ar.pack")]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ho_offers_home() {
        test_packs();
        let mut o = [""; 3];
        let n = suggest(b"Ho", &mut o);
        assert!(n >= 1 && o[..n].contains(&"home"), "{:?}", &o[..n]);
        assert_eq!(suggest(b"", &mut o), 0);
        assert_eq!(fragment(b"see you at ho"), b"ho");
        assert_eq!(fragment(b"hi "), b"");
    }

    #[test]
    fn arabic_prefixes_offer_arabic_words() {
        test_packs();
        let mut out = [""; 3];
        let n = suggest("مر".as_bytes(), &mut out);
        assert!(n > 0 && out[..n].contains(&"مرحبا"), "{:?}", &out[..n]);

        let n = suggest("شك".as_bytes(), &mut out);
        assert!(n > 0 && out[..n].contains(&"شكرا"), "{:?}", &out[..n]);
    }

    #[test]
    fn fragment_finds_arabic_utf8_words_after_spaces_and_punctuation() {
        assert_eq!(fragment("انا في البيت".as_bytes()), "البيت".as_bytes());
        assert_eq!(fragment("Hello، يا صديقي".as_bytes()), "صديقي".as_bytes());
        assert_eq!(fragment("مرحبا ".as_bytes()), b"");
        assert_eq!(fragment("hello! مر".as_bytes()), "مر".as_bytes());
    }

    #[test]
    fn egyptian_dictionary_prioritizes_everyday_colloquial_words() {
        test_packs();
        let mut out = [""; 3];
        let n = suggest("عا".as_bytes(), &mut out);
        assert!(n > 0 && out[..n].contains(&"عايز"), "{:?}", &out[..n]);
        let n = suggest("دل".as_bytes(), &mut out);
        assert!(n > 0 && out[..n].contains(&"دلوقتي"), "{:?}", &out[..n]);
        let n = suggest("معل".as_bytes(), &mut out);
        assert!(n > 0 && out[..n].contains(&"معلش"), "{:?}", &out[..n]);
    }

    #[test]
    fn next_word_predictions_work_in_both_languages_without_hiding_quick_replies() {
        test_packs();
        let mut model = crate::proto::Model::new();
        model.set_defaults();
        let (quick, quick_n) = model.items(b"");
        assert_eq!(quick_n, 3);
        assert!(quick[..quick_n].contains(&"Ok"));

        let (english, english_n) = model.items(b"How are ");
        assert!(english_n > 0 && english[..english_n].contains(&"you"));

        let (arabic, arabic_n) = model.items("ازيك ".as_bytes());
        assert!(arabic_n > 0 && arabic[..arabic_n].contains(&"عامل"));
    }

    #[test]
    fn no_pack_no_suggestions_and_a_cut_pack_is_not_used() {
        FILES_T.set([&[], &[]]);
        let mut o = [""; 3];
        assert_eq!(suggest(b"Ho", &mut o), 0);
        let whole: &'static [u8] = include_bytes!("../packs/en.pack");
        FILES_T.set([&whole[..whole.len() - 3], &[]]);
        st().packs = [None; 2];
        assert_eq!(suggest(b"Ho", &mut o), 0);
        assert_eq!(report(), *b"r1k\0\0");
        test_packs();
        st().packs = [None; 2];
        st().kind = 0;
        assert_eq!(report(), [b'r', b'1', b'k', 1, 1]);
    }

    #[test]
    fn words_are_found_across_window_edges_and_without_repeats() {
        test_packs();
        // every word of the English list is offered for its own first letters, whichever window it sits in
        let list = include_str!("../packs/en.txt").split("---").next().unwrap();
        let mut o = [""; 3];
        for w in list.lines().skip(1).filter(|w| w.len() > 3) {
            let n = suggest(&w.as_bytes()[..w.len() - 1], &mut o);
            assert!(n > 0, "{w}");
        }
        let arabic = include_str!("../packs/ar.txt").split("---").next().unwrap();
        for w in arabic.lines().skip(1).filter(|w| w.chars().count() > 2) {
            let cut = w.char_indices().last().unwrap().0;
            assert!(suggest(&w.as_bytes()[..cut], &mut o) > 0, "{w}");
        }
    }

    /// The phone's way of sending a pack, against a file kept in memory: pieces, a repeated piece, a gap, a delete.
    #[test]
    fn pieces_make_a_pack_and_a_repeat_or_gap_does_not_spoil_it() {
        let pack: &[u8] = include_bytes!("../packs/ar.pack");
        let mut file: Option<Vec<u8>> = Some(vec![9; 3]); // an older pack is replaced
        let mut io = |_: &str, data: Option<&[u8]>, append: bool| {
            match data {
                None => file = None,
                Some(d) if append => file.get_or_insert_with(Vec::new).extend_from_slice(d),
                Some(d) => file = Some(d.to_vec()),
            }
            0
        };
        let pieces: Vec<&[u8]> = pack.chunks(122).collect();
        let mut done = false;
        for (i, p) in pieces.iter().enumerate() {
            let flags = if i == 0 { FIRST } else { 0 } | if i + 1 == pieces.len() { LAST } else { 0 };
            let msg = [&[1u8, flags, i as u8][..], p].concat();
            done = receive_with(&msg, &mut io);
            if i == 3 {
                assert!(!receive_with(&msg, &mut io)); // sent twice: ignored
            }
        }
        assert!(done);
        let file = file.unwrap();
        assert_eq!(file, pack);
        FILES_T.set([&[], Box::leak(file.into_boxed_slice())]);
        assert_eq!(report(), [b'r', b'1', b'k', 0, 1]);

        // a gap removes the file; a delete too
        let gone = core::cell::Cell::new(false);
        let mut io = |_: &str, data: Option<&[u8]>, _: bool| { gone.set(gone.get() | data.is_none()); 0 };
        assert!(!receive_with(&[1, FIRST, 0, b'a'], &mut io));
        assert!(!receive_with(&[1, 0, 2, b'b'], &mut io) && gone.get());
        assert!(receive_with(&[1, DELETE, 0], &mut io));
        assert!(!receive_with(&[7, 0, 0], &mut io)); // no such language
    }
}
