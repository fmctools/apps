//! The card left of the watch face. On a watch whose stub draws the `code` record (stub 24) it is the member card:
//! sage or gold, the code to scan, the name, the tier, the leaves and how many to go for a free drink; on a Watch 3
//! Pro a round card the size of the screen (`WIDGET_FULL` in `main.rs`). On an older one it is leaves, how many to go
//! for a free drink, and a drink that is ready, and before stub 10 two lines of text.
//!
//! The phone writes the same record while this app is closed (the stub's `PUSH`), so the bytes here are a contract:
//! `code`, `columns` and `text` below, checked by the tests against the record the phone app's own tests hold.

use crate::card::Card;
use crate::line::Line;
use crate::qr;

/// The `code` record: `FF 02` paint:u16 ink:u16 side:u8 bits[56] title[20] line[13] line[16] line[16].
pub const CODE: usize = 128;
const BITS_AT: usize = 7;
const TITLE_AT: usize = BITS_AT + 56;
const STATUS_AT: usize = TITLE_AT + 20;
const LEAVES_AT: usize = STATUS_AT + 13;
const TO_GO_AT: usize = LEAVES_AT + 16;

/// The brand's sage and the gold of a gold card, each with its type, as RGB565.
const SAGE: (u16, u16) = (rgb565(125, 152, 142), rgb565(33, 36, 35));
const GOLD: (u16, u16) = (rgb565(189, 168, 122), rgb565(42, 41, 39));

const fn rgb565(r: u16, g: u16, b: u16) -> u16 {
    (r >> 3) << 11 | (g >> 2) << 5 | b >> 3
}

/// How the card left of the face was last written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Code,
    Columns,
    Text,
}

/// `text` into `field`, cut at a character so the field keeps its closing NUL.
fn put(field: &mut [u8], text: &str) {
    let mut length = text.len().min(field.len() - 1);
    while !text.is_char_boundary(length) {
        length -= 1;
    }
    field[..length].copy_from_slice(&text.as_bytes()[..length]);
}

/// The member card as a `code` record. None when nobody is signed in or the code cannot be drawn.
pub fn code(card: Option<&Card>) -> Option<[u8; CODE]> {
    let card = card?;
    let grid = qr::encode(&card.code)?;
    let mut record = [0; CODE];
    let (paint, ink) = if card.gold { GOLD } else { SAGE };
    record[..2].copy_from_slice(&[0xFF, 2]);
    record[2..4].copy_from_slice(&paint.to_le_bytes());
    record[4..6].copy_from_slice(&ink.to_le_bytes());
    record[6] = qr::SIDE as u8;
    for (y, row) in grid.iter().enumerate() {
        for x in 0..qr::SIDE {
            let bit = y * qr::SIDE + x;
            record[BITS_AT + bit / 8] |= ((row >> x & 1) as u8) << (7 - bit % 8);
        }
    }
    let name = card.name.as_str();
    put(&mut record[TITLE_AT..STATUS_AT], if name.is_empty() { TITLE } else { name });
    put(&mut record[STATUS_AT..LEAVES_AT], card.status.as_str());
    if let Some(leaves) = card.leaves {
        put(&mut record[LEAVES_AT..TO_GO_AT], Line::new().number(leaves).text(if leaves == 1 { " leaf" } else { " leaves" }).as_str());
    }
    match (card.ready(), card.leaves_to_go()) {
        (Some(drinks), _) => put(&mut record[TO_GO_AT..], ready(drinks).as_str()),
        (None, Some(to_go)) => put(&mut record[TO_GO_AT..], Line::new().number(to_go).text(" to go").as_str()),
        (None, None) => {}
    }
    Some(record)
}

/// Free drinks with nothing on the way to the next, in the 15 bytes the cards left of the face have for it.
fn ready(drinks: u32) -> Line {
    Line::new().number(drinks).text(if drinks == 1 { " drink ready" } else { " drinks ready" })
}

/// What a watch with no card says to do, in the words of the phone app's own button. On the card left of the face.
pub const NOBODY: &str = "Tap Add to my CMF watch on your phone";

/// Indexes into `widget-icons/`, in file name order.
const LEAF: u8 = 0;
const CUP: u8 = 1;

pub const TITLE: &str = "Moody Teas";

pub struct Column {
    pub caption: &'static str,
    pub icon: u8,
    pub value: Line,
}

pub struct Tile {
    /// Leaves, to go, ready: as many as are known. None: there is only the text.
    pub columns: [Option<Column>; 3],
    /// The value under `TITLE` on a watch that draws text cards only, and when no column is known.
    pub text: Line,
    /// What only the `code` card shows: the name and the tier, and gold or not.
    member: Line,
    gold: bool,
}

impl Tile {
    pub fn new(card: Option<&Card>) -> Tile {
        let Some(card) = card else {
            return Tile { columns: [None, None, None], text: Line::new().text(NOBODY), member: Line::new(), gold: false };
        };
        let (member, gold) = (Line::new().text(card.name.as_str()).text("\n").text(card.status.as_str()), card.gold);
        let Some(leaves) = card.leaves else {
            return Tile { columns: [None, None, None], text: Line::new().text("Member card"), member, gold };
        };
        let count = Line::new().number(leaves).text(if leaves == 1 { " leaf" } else { " leaves" });
        let text = match (card.ready(), card.leaves_to_go()) {
            (Some(drinks), _) => count.text("\n").text(ready(drinks).as_str()),
            (None, Some(to_go)) => count.text("\n").number(to_go).text(" to a free drink"),
            (None, None) => count,
        };
        let drinks = card.drinks();
        let ready = Line::new().number(drinks).text(if drinks == 1 { " drink" } else { " drinks" });
        Tile {
            columns: [
                Some(Column { caption: "Leaves", icon: LEAF, value: Line::new().number(leaves) }),
                card.leaves_to_go().map(|to_go| Column { caption: "To go", icon: CUP, value: Line::new().number(to_go) }),
                (drinks > 0).then_some(Column { caption: "Ready", icon: CUP, value: ready }),
            ],
            text,
            member,
            gold,
        }
    }

    pub fn columns(&self) -> impl Iterator<Item = &Column> {
        self.columns.iter().flatten()
    }

    /// Changes when what the card says changes, and with how it was written; never 0.
    pub fn mark(&self, kind: Kind) -> u32 {
        let mut mark: u32 = 0x811C_9DC5;
        let mut take = |bytes: &[u8]| {
            for &byte in bytes {
                mark = (mark ^ u32::from(byte)).wrapping_mul(0x0100_0193);
            }
        };
        for column in self.columns() {
            take(column.caption.as_bytes());
            take(column.value.as_str().as_bytes());
            take(&[0]);
        }
        take(self.text.as_str().as_bytes());
        take(self.member.as_str().as_bytes());
        take(&[self.gold as u8, kind as u8]);
        mark | 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::tests::{member, test};
    use cmf_wp2_app::{columns_record, widget_record};

    fn record(card: Option<&Card>) -> Vec<u8> {
        let tile = Tile::new(card);
        let columns: Vec<cmf_wp2_app::Column> =
            tile.columns().map(|column| cmf_wp2_app::Column { caption: column.caption, icon: Some(column.icon), value: column.value.as_str() }).collect();
        match columns_record(&columns) {
            Some((bytes, length)) => bytes[..length].to_vec(),
            None => widget_record(TITLE, tile.text.as_str())[4..].to_vec(),
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The same vectors are in the phone app's tests (CMFWatchTileTests): change both or neither.
    #[test]
    fn the_records_the_phone_also_writes() {
        let record_of = |leaves, goal| hex(&record(Some(&test(leaves, goal, "Jordan"))));
        assert_eq!(record_of(Some(45), Some(100)), "ff01024c6561766573000000000034350000000000000000546f20676f00000000000135350000000000000000");
        assert_eq!(
            record_of(Some(245), Some(100)),
            "ff01034c6561766573000000000032343500000000000000546f20676f00000000\
             000135350000000000000000526561647900000000000132206472696e6b730000"
        );
        assert_eq!(record_of(Some(7), None), "ff01014c6561766573000000000037000000000000000000");
        let nobody = record(None);
        assert_eq!(nobody.len(), 64);
        assert_eq!(&nobody[..10], b"Moody Teas");
        assert_eq!(&nobody[24..62], b"Tap Add to my CMF watch on your phone\0");
    }

    /// The same vectors are in the phone app's tests (CMFWatchTileTests): change both or neither.
    #[test]
    fn the_member_card_the_phone_also_writes() {
        let gold = code(Some(&member(245, 100, "Tea Princess", "Legend", true))).unwrap();
        assert_eq!(
            hex(&gold),
            "ff024fbd442915fe33fc17906e86bb74b5dba8aec10507faafe00f00aa50908f3e80aaae8a81e8f09c8068cbf944904329ba\
             b43dd293aebaf304ee7fecda80546561205072696e6365737300000000000000004c6567656e640000000000000032343520\
             6c6561766573000000000000353520746f20676f0000000000000000"
        );
        let plain = code(Some(&member(1, 100, "", "Expert", false))).unwrap();
        assert_eq!(hex(&plain[..7]), "ff02d17c242115");
        assert_eq!(plain[BITS_AT..TITLE_AT], gold[BITS_AT..TITLE_AT], "the same member code");
        assert_eq!((&plain[TITLE_AT..TITLE_AT + 11], &plain[LEAVES_AT..LEAVES_AT + 7]), (&b"Moody Teas\0"[..], &b"1 leaf\0"[..]));
        assert_eq!(&plain[TO_GO_AT..TO_GO_AT + 9], b"99 to go\0");
        // a whole number of drinks: the last line says what is ready, where "100 to go" would read as none
        let line = |leaves| code(Some(&member(leaves, 100, "", "", false))).unwrap()[TO_GO_AT..].to_vec();
        assert_eq!((&line(100)[..14], &line(300)[..15]), (&b"1 drink ready\0\0"[..14], &b"3 drinks ready\0"[..]));
        assert_eq!(&line(9_999_900)[..], b"99999 drinks re\0", "cut, and never past the record");
        assert_eq!(&line(0)[..10], b"100 to go\0");
        let long = code(Some(&member(9_999_999, 9_999_999, &"é".repeat(24), &"é".repeat(12), false))).unwrap();
        assert_eq!((long[TITLE_AT + 18], long[TITLE_AT + 19], long[STATUS_AT + 12], long[LEAVES_AT + 15], long[CODE - 1]), (0, 0, 0, 0, 0), "cut at a character");
        assert_eq!(code(None), None);
    }

    #[test]
    fn the_text_for_a_watch_without_columns() {
        let text = |leaves, goal| Tile::new(Some(&test(leaves, goal, ""))).text.as_str().to_owned();
        assert_eq!(text(Some(245), Some(100)), "245 leaves\n55 to a free drink");
        assert_eq!(text(Some(1), None), "1 leaf");
        assert_eq!((text(Some(100), Some(100)), text(Some(300), Some(100))), ("100 leaves\n1 drink ready".to_owned(), "300 leaves\n3 drinks ready".to_owned()));
        assert!(text(Some(9_999_999), Some(1)).len() <= 39 && NOBODY.len() <= 39, "fits the text card's value");
        assert_eq!(text(None, Some(100)), "Member card");
        assert!(text(Some(9_999_999), Some(9_999_999)).len() <= 39, "fits the text card's value");
    }

    #[test]
    fn the_mark_follows_what_the_card_says() {
        let mark = |leaves, goal| Tile::new(Some(&test(leaves, goal, "Jordan"))).mark(Kind::Columns);
        assert_ne!(mark(Some(245), Some(100)), mark(Some(246), Some(100)));
        assert_ne!(mark(Some(245), Some(100)), mark(Some(245), None));
        let of = |card: &Card, kind| Tile::new(Some(card)).mark(kind);
        let jordan = member(245, 100, "Jordan", "Expert", false);
        assert_ne!(of(&jordan, Kind::Code), of(&member(245, 100, "Sam", "Expert", false), Kind::Code));
        assert_ne!(of(&jordan, Kind::Code), of(&member(245, 100, "Jordan", "Legend", false), Kind::Code));
        assert_ne!(of(&jordan, Kind::Code), of(&member(245, 100, "Jordan", "Expert", true), Kind::Code));
        assert_ne!(of(&jordan, Kind::Code), of(&jordan, Kind::Columns), "written another way is written again");
        assert_ne!(Tile::new(None).mark(Kind::Text), 0);
    }
}
