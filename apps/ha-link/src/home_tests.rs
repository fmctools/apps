use super::*;
use crate::state;

fn picks(text: &str) -> ([Pick; PICKS], usize) {
    let mut out = [Pick::NONE; PICKS];
    let n = parse_picks(text.as_bytes(), &mut out);
    (out, n)
}

#[test]
fn picks_keep_the_users_order_and_drop_what_isnt_one() {
    let (p, n) = picks("3d0*Desk lamp\n0s1-Coffee maker\r\nxx\n3s0-Same slot\n5z0-Bad kind\n6s9-Bad icon\n7s0+Bad flag\n8s0-\n9r4-Movie night");
    assert_eq!(n, 3);
    assert_eq!((p[0].slot, p[0].kind, p[0].shape, p[0].starred, p[0].name.as_str()), (3, Kind::Dimmer, 0, true, "Desk lamp"));
    assert_eq!((p[1].slot, p[1].kind, p[1].starred, p[1].name.as_str()), (0, Kind::Switch, false, "Coffee maker"));
    assert_eq!((p[2].slot, p[2].kind, p[2].shape), (9, Kind::Run, 4));
}

#[test]
fn names_are_bounded_and_plain() {
    let twenty = "Abcdefghijklmnopqrst";
    assert_eq!(picks(&format!("0s0-{twenty}")).1, 1);
    assert_eq!(picks(&format!("0s0-{twenty}u")).1, 0);
    assert_eq!(picks("0s0-Tab\there").1, 0);
    // a Cyrillic name: 10 letters, 20 bytes
    assert_eq!(picks("0s0-Кухнякухня").1, 1);
    // bytes that aren't UTF-8
    let mut out = [Pick::NONE; PICKS];
    assert_eq!(parse_picks(b"0s0-ab\xFFcd", &mut out), 0);
}

#[test]
fn at_most_ten_picks() {
    let text: String = (0..10).map(|i| format!("{i}s0-Device {i}\n")).collect::<String>() + "0s0-Eleventh";
    assert_eq!(picks(&text).1, 10);
}

#[test]
fn favorites_first_and_alone_on_the_page() {
    let (p, n) = picks("0s0-A\n1s0*B\n2s0-C\n3s0*D");
    let mut o = [0; PICKS];
    let k = order(&p[..n], false, &mut o);
    assert_eq!(&o[..k], &[1, 3, 0, 2]);
    let k = order(&p[..n], true, &mut o);
    assert_eq!(&o[..k], &[1, 3]);
}

#[test]
fn the_address_is_https_a_host_and_a_port() {
    let ok = |s: &str| Base::parse(s.as_bytes()).map(|b| String::from_utf8(b.as_bytes().to_vec()).unwrap());
    assert_eq!(ok("https://home.example.org").as_deref(), Some("https://home.example.org"));
    assert_eq!(ok("https://home.example.org:8123/").as_deref(), Some("https://home.example.org:8123"));
    assert_eq!(ok("http://home.example.org"), None);
    assert_eq!(ok("https://home.example.org/path"), None);
    assert_eq!(ok("https://user@home.example.org"), None);
    assert_eq!(ok("https://home.example.org:80a"), None);
    assert_eq!(ok("https://home.example.org:"), None);
    assert_eq!(ok("https://"), None);
    assert_eq!(ok("https://.example.org"), None);
    assert_eq!(ok("https://home.example.org?x=1"), None);
    assert_eq!(ok(&format!("https://{}.org", "a".repeat(100))), None);
}

#[test]
fn entity_ids_follow_home_assistants_rule() {
    for good in ["light.desk_lamp", "switch.coffee_2", "sensor.a", "climate.x1_y2", "binary_sensor.front_door"] {
        assert!(entity_ok(good.as_bytes()), "{good}");
    }
    for wrong in [
        "light", "", "light.", ".lamp", "Light.lamp", "light.Lamp", "light.desk lamp", "light.desk-lamp",
        "light._lamp", "light.lamp_", "_light.lamp", "light_.lamp", "light.desk__lamp", "li__ght.lamp",
        "light.lamp.two", "light.lamp\"}", "light.lamp/../x", "light.$e1$",
    ] {
        assert!(!entity_ok(wrong.as_bytes()), "{wrong}");
    }
    assert!(entity_ok(format!("light.{}", "a".repeat(ENTITY_MAX - 6)).as_bytes()));
    assert!(!entity_ok(format!("light.{}", "a".repeat(ENTITY_MAX - 5)).as_bytes()));
}

#[test]
fn an_entity_id_is_read_or_left_to_the_phone() {
    assert_eq!(EntityRef::from_storage(4, b""), Some(EntityRef::OnPhone(4)));
    assert!(matches!(EntityRef::from_storage(4, b"light.desk_lamp"), Some(EntityRef::Here { used: 15, .. })));
    assert_eq!(EntityRef::from_storage(4, b"light.desk lamp"), None);
}

fn text(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap()
}

fn base() -> Base {
    Base::parse(b"https://home.example.org:8123").unwrap()
}

#[test]
fn requests_name_the_entity_or_the_phones_placeholder() {
    let mut address = [0; 255];
    let here = EntityRef::from_storage(0, b"light.desk_lamp").unwrap();
    let n = read_request(&base(), &here, &mut address).unwrap();
    assert_eq!(text(&address[..n]), "https://home.example.org:8123/api/states/light.desk_lamp");
    let n = read_request(&base(), &EntityRef::OnPhone(7), &mut address).unwrap();
    assert_eq!(text(&address[..n]), "https://home.example.org:8123/api/states/$e7$");

    let mut payload = [0; 200];
    let cases: &[(Kind, Want, &str, &str)] = &[
        (Kind::Switch, Want::On, "homeassistant/turn_on", r#"{"entity_id":"$e7$"}"#),
        (Kind::Switch, Want::Off, "homeassistant/turn_off", r#"{"entity_id":"$e7$"}"#),
        (Kind::Dimmer, Want::Level(40), "light/turn_on", r#"{"entity_id":"$e7$","brightness_pct":40}"#),
        (Kind::Dimmer, Want::Level(100), "light/turn_on", r#"{"entity_id":"$e7$","brightness_pct":100}"#),
        (Kind::Dimmer, Want::Level(0), "light/turn_off", r#"{"entity_id":"$e7$"}"#),
        (Kind::Fan, Want::Level(33), "fan/set_percentage", r#"{"entity_id":"$e7$","percentage":33}"#),
        (Kind::Cover, Want::Level(0), "cover/set_cover_position", r#"{"entity_id":"$e7$","position":0}"#),
        (Kind::Cover, Want::On, "cover/open_cover", r#"{"entity_id":"$e7$"}"#),
        (Kind::Climate, Want::Target(215), "climate/set_temperature", r#"{"entity_id":"$e7$","temperature":21.5}"#),
        (Kind::Climate, Want::Target(-35), "climate/set_temperature", r#"{"entity_id":"$e7$","temperature":-3.5}"#),
        (Kind::Run, Want::Ran(9), "homeassistant/turn_on", r#"{"entity_id":"$e7$"}"#),
    ];
    for &(kind, want, service, expect) in cases {
        let (u, b) = write_request(&base(), &EntityRef::OnPhone(7), kind, want, &mut address, &mut payload).unwrap();
        assert_eq!(text(&address[..u]), format!("https://home.example.org:8123/api/services/{service}"));
        assert_eq!(text(&payload[..b]), expect);
    }
    assert_eq!(write_request(&base(), &EntityRef::OnPhone(7), Kind::Sensor, Want::On, &mut address, &mut payload), None);
    assert_eq!(write_request(&base(), &EntityRef::OnPhone(7), Kind::Switch, Want::Target(200), &mut address, &mut payload), None);
}

#[test]
fn the_longest_request_fits_the_transport() {
    let host = format!("https://{}:8123", "h".repeat(BASE_MAX - 13));
    let base = Base::parse(host.as_bytes()).unwrap();
    let id = format!("climate.{}", "x".repeat(ENTITY_MAX - 8));
    let e = EntityRef::from_storage(0, id.as_bytes()).unwrap();
    let mut address = [0; 255];
    let mut payload = [0; 200];
    let n = read_request(&base, &e, &mut address).unwrap();
    assert!(n <= 255);
    let (u, b) = write_request(&base, &e, Kind::Climate, Want::Target(1500), &mut address, &mut payload).unwrap();
    // http.request: method, address length, address, payload in at most 9 parts of 121 bytes
    assert!(u <= 255 && 2 + u + b <= companion_rpc::JOINED_MAX, "{u} {b}");
}

fn reading(json: &str) -> state::Reading {
    state::read(json.as_bytes()).unwrap()
}

#[test]
fn a_change_shows_only_once_home_assistant_has_it() {
    let pick = Pick { slot: 0, kind: Kind::Dimmer, shape: 0, starred: false, name: Name::new(b"Lamp").unwrap() };
    let mut d = Device::new(pick);
    d.entity = Some(EntityRef::OnPhone(0));
    d.read(reading(r#"{"state":"off","attributes":{}}"#));
    d.tap();
    assert_eq!(d.want, Some(Want::On));
    // not sent yet: a reading doesn't settle it
    d.read(reading(r#"{"state":"on","attributes":{"brightness":255}}"#));
    assert!(d.waits());
    d.sent = Some(1000);
    d.read(reading(r#"{"state":"off","attributes":{}}"#));
    assert!(d.waits());
    d.read(reading(r#"{"state":"on","attributes":{"brightness":128}}"#));
    assert!(!d.waits() && d.missed.is_none());

    d.ask(Want::Level(40));
    d.sent = Some(2000);
    d.read(reading(r#"{"state":"on","attributes":{"brightness":200}}"#));
    assert!(d.waits());
    assert!(!d.expire(2000 + CONFIRM_MS - 1));
    assert!(d.expire(2000 + CONFIRM_MS));
    assert!(!d.waits() && d.missed.is_some());
    assert!(!d.expire(2000 + CONFIRM_MS + MISSED_MS - 1));
    assert!(d.expire(2000 + CONFIRM_MS + MISSED_MS) && d.missed.is_none());
    // brightness 102 is 40 %
    d.ask(Want::Level(40));
    d.sent = Some(3000);
    d.read(reading(r#"{"state":"on","attributes":{"brightness":102}}"#));
    assert!(!d.waits() && d.missed.is_none());
}

#[test]
fn confirming_each_kind() {
    let r = |j: &str| reading(j);
    assert!(confirmed(Kind::Cover, Want::Off, &r(r#"{"state":"closed","attributes":{"current_position":0}}"#)));
    assert!(!confirmed(Kind::Cover, Want::Off, &r(r#"{"state":"closing","attributes":{}}"#)));
    assert!(confirmed(Kind::Cover, Want::Level(30), &r(r#"{"state":"open","attributes":{"current_position":30}}"#)));
    assert!(confirmed(Kind::Fan, Want::Level(0), &r(r#"{"state":"off","attributes":{"percentage":0}}"#)));
    assert!(confirmed(Kind::Climate, Want::Target(215), &r(r#"{"state":"heat","attributes":{"temperature":21.5}}"#)));
    assert!(!confirmed(Kind::Climate, Want::Target(215), &r(r#"{"state":"heat","attributes":{"temperature":21}}"#)));
    let before = r(r#"{"state":"2026-12-26T10:04:31+00:00","attributes":{}}"#).mark;
    assert!(!confirmed(Kind::Run, Want::Ran(before), &r(r#"{"state":"2026-12-26T10:04:31+00:00","attributes":{}}"#)));
    assert!(confirmed(Kind::Run, Want::Ran(before), &r(r#"{"state":"2026-12-26T11:30:17+00:00","attributes":{}}"#)));
    // a script: off before and after, the time it last ran moved
    let before = r(r#"{"state":"off","attributes":{"last_triggered":"2026-11-30T19:45:10+00:00"}}"#).mark;
    assert!(confirmed(Kind::Run, Want::Ran(before), &r(r#"{"state":"off","attributes":{"last_triggered":"2026-12-01T06:15:40+00:00"}}"#)));
}

#[test]
fn a_sensor_and_a_device_without_an_id_take_no_change() {
    let mut d = Device::new(Pick { kind: Kind::Sensor, ..Pick::NONE });
    d.entity = Some(EntityRef::OnPhone(0));
    d.tap();
    assert_eq!(d.want, None);
    let mut d = Device::new(Pick { kind: Kind::Switch, ..Pick::NONE });
    d.tap();
    assert_eq!(d.want, None);
}
