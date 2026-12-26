use super::*;

fn r(json: &str) -> Reading {
    read(json.as_bytes()).unwrap()
}

fn says(kind: Kind, json: &str) -> (Lit, String) {
    let (lit, w) = r(json).describe(kind);
    (lit, w.as_str().to_string())
}

#[test]
fn reads_the_values_and_skips_the_rest() {
    let x = r(r#"{"entity_id":"light.desk_lamp","state":"on","attributes":{"supported_color_modes":["brightness"],
        "brightness":127.6,"friendly_name":"Desk \"lamp\" \u00e9","effect_list":[{"a":[1,2,{"b":null}]}],"min_mireds":153},
        "last_changed":"2026-12-26T10:04:31+00:00","context":{"id":"x","parent_id":null}}"#);
    assert_eq!(x.state.as_str(), "on");
    assert_eq!(x.brightness, Some(128));
    assert_eq!(x.level(Kind::Dimmer), Some(50));
    let t = r(r#"{"state":"heat","attributes":{"current_temperature":20.75,"temperature":21.5,"min_temp":7,"max_temp":35,
        "target_temp_step":0.5,"hvac_modes":["off","heat"]}}"#);
    assert_eq!((t.current, t.target, t.min, t.max, t.step), (Some(208), Some(215), Some(70), Some(350), Some(5)));
    let n = r(r#"{"state":"-3.5","attributes":{"unit_of_measurement":"\u00b0C","device_class":"temperature"}}"#);
    assert_eq!((n.state.as_str(), n.unit.as_str(), n.class.as_str()), ("-3.5", "C", "temperature"));
    let raw = r("{\"state\":\"21.4\",\"attributes\":{\"unit_of_measurement\":\"°C\"}}");
    assert_eq!(raw.unit.as_str(), "C");
}

#[test]
fn what_isnt_an_entitys_state_is_refused() {
    for refused in [
        "[]", "", "{", r#"{"attributes":{}}"#, r#"{"state":1}"#, r#"{"state":"on""#, r#"{"state":"on",}"#,
        r#"{"state":"o\x"}"#, "{\"state\":\"o\u{1}n\"}", r#"{"state":"on","attributes":{"brightness":1e3}}"#,
    ] {
        assert_eq!(read(refused.as_bytes()), None, "{refused}");
    }
    // nesting past the limit
    let deep = format!(r#"{{"state":"on","x":{}{}}}"#, "[".repeat(40), "]".repeat(40));
    assert_eq!(read(deep.as_bytes()), None);
    let fine = format!(r#"{{"state":"on","x":{}{}}}"#, "[".repeat(30), "]".repeat(30));
    assert_ne!(read(fine.as_bytes()), None);
}

#[test]
fn long_text_is_cut_whole() {
    let x = r(r#"{"state":"a state far longer than twenty four bytes","attributes":{"device_class":"aaaaaaaaaaaaaaaaaaaaaaaa"}}"#);
    assert_eq!(x.state.as_str(), "a state far longer than twenty f");
    assert_eq!(x.class.as_str().len(), 16);
    // a two-byte letter across the cut
    let x = r(r#"{"state":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaЖ","attributes":{}}"#);
    assert_eq!(x.state.as_str(), "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
}

#[test]
fn each_kind_says_what_it_is() {
    assert_eq!(says(Kind::Switch, r#"{"state":"on","attributes":{}}"#), (Lit::On, "On".into()));
    assert_eq!(says(Kind::Switch, r#"{"state":"unavailable","attributes":{}}"#), (Lit::Inactive, "Inactive".into()));
    assert_eq!(says(Kind::Switch, r#"{"state":"unknown","attributes":{}}"#), (Lit::Inactive, "Inactive".into()));
    assert_eq!(says(Kind::Dimmer, r#"{"state":"on","attributes":{"brightness":255}}"#), (Lit::On, "100%".into()));
    assert_eq!(says(Kind::Dimmer, r#"{"state":"off","attributes":{"brightness":null}}"#), (Lit::Off, "Off".into()));
    assert_eq!(says(Kind::Fan, r#"{"state":"on","attributes":{"percentage":33}}"#), (Lit::On, "33%".into()));
    assert_eq!(says(Kind::Cover, r#"{"state":"open","attributes":{"current_position":40}}"#), (Lit::On, "40% open".into()));
    assert_eq!(says(Kind::Cover, r#"{"state":"closing","attributes":{}}"#), (Lit::Off, "Closing".into()));
    assert_eq!(says(Kind::Climate, r#"{"state":"heat","attributes":{"current_temperature":20.5,"temperature":21}}"#), (Lit::On, "20.5 to 21".into()));
    assert_eq!(says(Kind::Climate, r#"{"state":"off","attributes":{"current_temperature":19}}"#), (Lit::Off, "Off, 19".into()));
    assert_eq!(says(Kind::Run, r#"{"state":"unknown","attributes":{}}"#), (Lit::Off, "Tap to run".into()));
    assert_eq!(says(Kind::Run, r#"{"state":"on","attributes":{}}"#), (Lit::On, "Running".into()));
    assert_eq!(says(Kind::Sensor, r#"{"state":"on","attributes":{"device_class":"door"}}"#), (Lit::On, "Open".into()));
    assert_eq!(says(Kind::Sensor, r#"{"state":"off","attributes":{"device_class":"motion"}}"#), (Lit::Off, "Clear".into()));
    assert_eq!(says(Kind::Sensor, r#"{"state":"45","attributes":{"unit_of_measurement":"%"}}"#), (Lit::Off, "45 %".into()));
}

#[test]
fn tenths_read_as_people_write_them() {
    let mut b = [0u8; 12];
    assert_eq!(tenths_text(215, &mut b), "21.5");
    assert_eq!(tenths_text(220, &mut b), "22");
    assert_eq!(tenths_text(-35, &mut b), "-3.5");
    assert_eq!(tenths_text(0, &mut b), "0");
    assert_eq!(tenths_text(i32::MIN, &mut b), "-214748364.8");
}

#[test]
fn the_biggest_answer_the_phone_sends_is_read() {
    // 3751 bytes: what the phone sends at most
    let pad = "x".repeat(3751 - 60);
    let body = format!(r#"{{"state":"on","attributes":{{"brightness":10,"note":"{pad}"}}}}"#);
    let body = &body[..body.len()];
    assert!(body.len() <= 3751, "{}", body.len());
    let biggest = read(body.as_bytes()).expect("the largest answer reads");
    assert_eq!(biggest.brightness, Some(10));
}

#[test]
fn sensor_numbers_in_tenths_and_times_in_words() {
    assert_eq!(says(Kind::Sensor, r#"{"state":"12.3456789012345","attributes":{"unit_of_measurement":"%"}}"#), (Lit::Off, "12.3 %".into()));
    assert_eq!(says(Kind::Sensor, r#"{"state":"-0.06","attributes":{}}"#), (Lit::Off, "-0.1".into()));
    assert_eq!(says(Kind::Sensor, r#"{"state":"1013","attributes":{"unit_of_measurement":"hPa"}}"#), (Lit::Off, "1013 hPa".into()));
    assert_eq!(says(Kind::Sensor, r#"{"state":"2026-12-26T09:05:00+00:00","attributes":{"device_class":"timestamp"}}"#), (Lit::Off, "Dec 26 09:05 UTC".into()));
    // a time in another zone is shown as HA wrote it, without a zone; words stay as they are
    assert_eq!(says(Kind::Sensor, r#"{"state":"2026-12-26T03:05:00-06:00","attributes":{}}"#).1, "Dec 26 03:05");
    assert_eq!(says(Kind::Sensor, r#"{"state":"2026-12-26T09:05:00Z","attributes":{}}"#).1, "Dec 26 09:05 UTC");
    assert_eq!(says(Kind::Sensor, r#"{"state":"home","attributes":{}}"#).1, "home");
    for not in ["", "-", ".5", "1.", "1e3", "1,5", "12345678901", "--1", "1.2.3", "nan"] {
        assert_eq!(decimal_tenths(not), if not == "1." { Some(10) } else { None }, "{not}");
    }
    assert_eq!(decimal_tenths("0.04"), Some(0));
    assert_eq!(decimal_tenths("99999999.96"), None);
    assert_eq!(timestamp("2026-13-01T00:00"), None);
    assert_eq!(timestamp("2026-00-01T00:00"), None);
}
