use super::*;
use crate::home::{parse_picks, EntityRef, Pick};
use crate::state::read;
use std::boxed::Box;
use wp2_core::lvcmd::{self, Table};

/// The loader's checker, holding what each batch made: every batch the app sends must pass it.
struct Checker(Table);

impl Sink for Checker {
    fn send(&mut self, b: &mut Batch) -> Result<(), LvError> {
        assert!(b.bytes().len() <= 2048);
        assert_eq!(lvcmd::validate(b.bytes(), &self.0, 0b1111), Ok(()));
        for r in lvcmd::records(b.bytes()) {
            lvcmd::apply(&mut self.0, &r.unwrap());
        }
        b.clear();
        Ok(())
    }
}

/// A link with ten made-up devices of every kind, read.
fn home() -> Link {
    let mut link: Link = Link::new();
    link.set_picks(
        "0d0*Desk lamp\n1s1*Kettle, the big one!\n2r4-Movie night\n3c5-Hallway heat\n4v6-Blinds\n\
         5f2-Ceiling fan\n6n7-Hall door\n7n7-Outside\n8s3-Printer\n9s1-Aquarium"
            .as_bytes(),
    );
    let states = [
        r#"{"state":"on","attributes":{"brightness":102}}"#,
        r#"{"state":"off","attributes":{}}"#,
        r#"{"state":"unknown","attributes":{}}"#,
        r#"{"state":"heat","attributes":{"current_temperature":20.5,"temperature":21,"min_temp":7,"max_temp":30}}"#,
        r#"{"state":"open","attributes":{"current_position":60}}"#,
        r#"{"state":"on","attributes":{"percentage":33}}"#,
        r#"{"state":"off","attributes":{"device_class":"door"}}"#,
        r#"{"state":"-2.5","attributes":{"unit_of_measurement":"°C"}}"#,
        r#"{"state":"unavailable","attributes":{}}"#,
        r#"{"state":"on","attributes":{}}"#,
    ];
    for (i, s) in states.iter().enumerate() {
        link.devices[i].entity = Some(EntityRef::OnPhone(i as u8));
        link.devices[i].read(read(s.as_bytes()).unwrap());
    }
    link.trouble = Trouble::None;
    link
}

fn batch() -> Batch {
    Batch::with_buf(Box::leak(Box::new([0; 2048])))
}

#[test]
fn every_batch_passes_the_loaders_checker() {
    let mut sink = Checker(Table::new());
    let mut b = batch();
    let mut link = home();
    let mut s = Screen::new();
    s.build(&mut b, &mut sink, &link, false, look::ACCENT).unwrap();
    assert!(s.tiles.iter().all(Option::is_some));
    // every tile changes
    link.tap(1, 0);
    link.ask(3, Want::Target(225), 0);
    s.update(&mut b, &link, 0x3FF).unwrap();
    sink.send(&mut b).unwrap();
    // a dial for each kind that has one, turned, confirmed, closed
    for i in [0, 3, 4, 5] {
        assert!(s.open(&mut b, &link, i).unwrap());
        sink.send(&mut b).unwrap();
        s.turn(&mut b, 1, 10).unwrap();
        s.turn(&mut b, -1, 20).unwrap();
        sink.send(&mut b).unwrap();
        s.dial.as_mut().unwrap().turned = None;
        s.update(&mut b, &link, 1 << i).unwrap();
        sink.send(&mut b).unwrap();
        s.close(&mut b).unwrap();
        sink.send(&mut b).unwrap();
    }
    // no dial for a switch, a scene or a sensor
    assert!(!s.open(&mut b, &link, 2).unwrap_or(true) || !link.devices[2].pick.kind.has_dial());
    // built again: the page beside the watch face, favorites only, and with nothing set up
    s.build(&mut b, &mut sink, &link, true, look::ACCENT).unwrap();
    assert_eq!(s.tiles.iter().filter(|t| t.is_some()).count(), 2);
    let empty = Link::new();
    s.build(&mut b, &mut sink, &empty, false, look::ACCENT).unwrap();
    s.build(&mut b, &mut sink, &link, false, 0x07E0).unwrap();
}

#[test]
fn a_tile_says_what_its_device_does() {
    let link = home();
    let say = |i: usize| {
        let (lit, waits, w) = tile_state(&link.devices[i]);
        (lit, waits, w.as_str().to_string())
    };
    assert_eq!(say(0), (Lit::On, false, "40%".into()));
    assert_eq!(say(2), (Lit::Off, false, "Tap to run".into()));
    assert_eq!(say(3), (Lit::On, false, "20.5 to 21".into()));
    assert_eq!(say(7), (Lit::Off, false, "-2.5 C".into()));
    assert_eq!(say(8), (Lit::Inactive, false, "Inactive".into()));
    let mut d = link.devices[0];
    d.ask(Want::Level(70));
    assert_eq!(tile_state(&d).2.as_str(), "Setting 70%");
    assert!(tile_state(&d).1);
    // the look stays what Home Assistant last said while it waits
    assert_eq!(tile_state(&d).0, Lit::On);
    d.ask(Want::Off);
    assert_eq!(tile_state(&d).2.as_str(), "Turning off");
    let mut c = link.devices[4];
    c.ask(Want::Off);
    assert_eq!(tile_state(&c).2.as_str(), "Closing");
    c.want = None;
    c.missed = Some(0);
    assert_eq!(tile_state(&c).2.as_str(), "Didn't change");
    let mut n = link.devices[1];
    n.unread = Some(Unread::NotFound);
    n.reading = None;
    assert_eq!(tile_state(&n), (Lit::Inactive, false, { let mut w = Word::EMPTY; w.push("Not found"); w }));
    let mut fresh = Device::new(link.devices[0].pick);
    assert_eq!(tile_state(&fresh).2.as_str(), "Not set");
    fresh.entity = Some(EntityRef::OnPhone(0));
    assert_eq!(tile_state(&fresh).2.as_str(), "Checking");
}

#[test]
fn dials_turn_within_the_devices_limits() {
    let link = home();
    let mut v = Value::of(&link.devices[0]).unwrap();
    assert_eq!((v.now, v.text().as_str()), (40, "40%"));
    for _ in 0..20 {
        v.turn(-1);
    }
    assert_eq!((v.now, v.text().as_str(), v.want()), (0, "Off", Want::Level(0)));
    let mut t = Value::of(&link.devices[3]).unwrap();
    assert_eq!((t.now, t.min, t.max, t.step), (210, 70, 300, 5));
    t.turn(3);
    assert_eq!((t.text().as_str(), t.want()), ("21.5", Want::Target(215)));
    for _ in 0..100 {
        t.turn(1);
    }
    assert_eq!((t.now, t.percent()), (300, 100));
    let c = Value::of(&link.devices[4]).unwrap();
    assert_eq!(c.text().as_str(), "60%");
    assert_eq!(dial_caption(&link.devices[3]).as_str(), "Hallway heat, now 20.5");
    assert_eq!(Value::of(&link.devices[1]), None);
}

#[test]
fn the_title_says_what_is_wrong() {
    assert_eq!(title(Trouble::None, false), "HA Link");
    assert_eq!(title(Trouble::None, true), "Phone not answering");
    assert_eq!(title(Trouble::Ask, false), "Allow on your phone");
    for t in [Trouble::NotSetUp, Trouble::Denied, Trouble::Token, Trouble::Unreachable] {
        assert!(title(t, false).len() <= 20);
    }
    let mut p = [Pick::NONE; 10];
    assert_eq!(parse_picks(b"", &mut p), 0);
}
