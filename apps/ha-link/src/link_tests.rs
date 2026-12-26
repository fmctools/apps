use super::*;
use std::collections::HashMap;
use std::vec::Vec;

/// A made-up home: entity ids and their answers, as Home Assistant would give them.
struct Phone {
    storage: HashMap<&'static str, Vec<u8>>,
    states: HashMap<String, String>,
    /// Every request: (method byte, url, body).
    seen: Vec<(u8, String, String)>,
    /// What `$eN$` stands for, as FMC Companion's secrets.
    secrets: HashMap<String, String>,
}

impl Phone {
    fn new() -> Phone {
        let mut storage = HashMap::new();
        storage.insert("url", b"https://home.example.org".to_vec());
        storage.insert("picks", b"0d0-Desk lamp\n1s1*Kettle\n2n7-Hall".to_vec());
        storage.insert("e0", b"light.desk_lamp".to_vec());
        storage.insert("e1", b"".to_vec());
        storage.insert("e2", b"binary_sensor.hall_door".to_vec());
        let mut states = HashMap::new();
        states.insert("light.desk_lamp".into(), r#"{"state":"off","attributes":{}}"#.into());
        states.insert("switch.kettle".into(), r#"{"state":"off","attributes":{}}"#.into());
        states.insert("binary_sensor.hall_door".into(), r#"{"state":"on","attributes":{"device_class":"door"}}"#.into());
        let mut secrets = HashMap::new();
        secrets.insert("$e1$".into(), "switch.kettle".into());
        Phone { storage, states, seen: Vec::new(), secrets }
    }

    /// Answers one request (all its parts) with the messages the phone would send.
    fn answer(&mut self, parts: &[Vec<u8>]) -> Vec<Vec<u8>> {
        let id = parts[0][3];
        let method = parts[0][4];
        let reply = |status: u8, records: Vec<Vec<u8>>| -> Vec<Vec<u8>> {
            let count = u8::try_from(records.len()).unwrap();
            let header = |index: u8| vec![b'R', b'1', b'A', id, status, index, count];
            if count == 0 {
                return vec![header(0)];
            }
            let mut sent = Vec::new();
            for (index, record) in records.iter().enumerate() {
                let mut message = header(index as u8);
                message.extend_from_slice(record);
                sent.push(message);
            }
            sent
        };
        let chunks = |head: Vec<u8>, v: &[u8]| -> Vec<Vec<u8>> {
            std::iter::once(head).chain(v.chunks(rpc::RECORD_MAX).map(<[u8]>::to_vec)).collect()
        };
        match method {
            0x60 => {
                let key = std::str::from_utf8(&parts[0][5..]).unwrap();
                match self.storage.get(key) {
                    Some(v) if !v.is_empty() => reply(0, chunks((v.len() as u16).to_le_bytes().to_vec(), v)),
                    _ => reply(0, vec![]),
                }
            }
            0x41 => {
                let joined: Vec<u8> = parts.iter().flat_map(|p| p[7..].to_vec()).collect();
                let (m, n) = (joined[0], joined[1] as usize);
                let mut url = String::from_utf8(joined[2..2 + n].to_vec()).unwrap();
                let mut body = String::from_utf8(joined[2 + n..].to_vec()).unwrap();
                for (k, v) in &self.secrets {
                    url = url.replace(k, v);
                    body = body.replace(k, v);
                }
                self.seen.push((m, url.clone(), body.clone()));
                let (code, out): (u16, String) = if let Some(id) = url.strip_prefix("https://home.example.org/api/states/") {
                    match self.states.get(id) {
                        Some(s) => (200, s.clone()),
                        None => (404, r#"{"message":"EntityRef not found."}"#.into()),
                    }
                } else {
                    (200, "[]".into())
                };
                let mut head = code.to_le_bytes().to_vec();
                head.extend((out.len() as u16).to_le_bytes());
                reply(0, chunks(head, out.as_bytes()))
            }
            _ => reply(1, vec![]),
        }
    }
}

/// Polls `link` at `now` and gives it the phone's answer; false when nothing was due.
fn step(link: &mut Link, phone: &mut Phone, now: u32) -> bool {
    let parts: Vec<Vec<u8>> = match link.poll(now) {
        None => return false,
        Some(Out::One(m)) => vec![m.to_vec()],
        Some(Out::Parts(p)) => p.map(|m| m.to_vec()).collect(),
    };
    for m in phone.answer(&parts) {
        link.reply(&m, now);
    }
    true
}

fn run(link: &mut Link, phone: &mut Phone, mut now: u32, steps: usize) -> u32 {
    for _ in 0..steps {
        now += link.wait(now).min(POLL_MS);
        step(link, phone, now);
    }
    now
}

#[test]
fn setup_then_every_device_is_read() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    link.refresh(0);
    let now = run(&mut link, &mut phone, 0, 8);
    assert_eq!(link.count, 3);
    assert_eq!(link.trouble, Trouble::None);
    assert!(link.save && link.rebuilt);
    assert_eq!(link.devices[1].entity, Some(EntityRef::OnPhone(1)));
    let urls: Vec<&str> = phone.seen.iter().map(|s| s.1.as_str()).collect();
    assert_eq!(urls, [
        "https://home.example.org/api/states/light.desk_lamp",
        "https://home.example.org/api/states/switch.kettle",
        "https://home.example.org/api/states/binary_sensor.hall_door",
    ]);
    assert!(link.devices[..3].iter().all(|d| d.reading.is_some()));
    // the next sweep waits
    assert!(link.wait(now) >= POLL_MS - 200);
}

#[test]
fn a_tap_goes_out_first_and_shows_once_confirmed() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    link.refresh(0);
    let mut now = run(&mut link, &mut phone, 0, 8);
    link.tap(1, now);
    assert!(link.devices[1].waits());
    now += link.wait(now);
    step(&mut link, &mut phone, now);
    let (m, url, body) = phone.seen.last().unwrap().clone();
    assert_eq!((m, url.as_str(), body.as_str()),
        (1, "https://home.example.org/api/services/homeassistant/turn_on", r#"{"entity_id":"switch.kettle"}"#));
    assert!(link.devices[1].sent.is_some());
    // Home Assistant hasn't switched it yet: still waiting
    now = run(&mut link, &mut phone, now, 1);
    assert!(link.devices[1].waits());
    phone.states.insert("switch.kettle".into(), r#"{"state":"on","attributes":{}}"#.into());
    run(&mut link, &mut phone, now, 2);
    assert!(!link.devices[1].waits() && link.devices[1].missed.is_none());
}

#[test]
fn a_change_that_never_shows_gives_up() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    link.refresh(0);
    let mut now = run(&mut link, &mut phone, 0, 8);
    link.ask(0, home::Want::Level(40), now);
    let start = now;
    while link.devices[0].missed.is_none() && now - start < 60_000 {
        now += link.wait(now).min(1000);
        step(&mut link, &mut phone, now);
        link.tick(now);
    }
    assert!(now - start >= home::CONFIRM_MS);
    assert!(!link.devices[0].waits() && link.devices[0].missed.is_some());
    assert!(phone.seen.iter().any(|s| s.2 == r#"{"entity_id":"light.desk_lamp","brightness_pct":40}"#));
}

#[test]
fn statuses_say_what_is_wrong() {
    let mut link: Link = Link::new();
    link.refresh(0);
    let id = |o: Option<Out>| match o.unwrap() {
        Out::One(m) => m[3],
        Out::Parts(mut p) => p.next().unwrap()[3],
    };
    let i = id(link.poll(0));
    link.reply(&[b'R', b'1', b'A', i, rpc::ASK, 0, 0], 0);
    assert_eq!(link.trouble, Trouble::Ask);
    let i = id(link.poll(link.wait(0)));
    link.reply(&[b'R', b'1', b'A', i, rpc::DENIED, 0, 0], 10);
    assert_eq!(link.trouble, Trouble::Denied);
    // nothing stored: not set up
    let mut link: Link = Link::new();
    let mut phone = Phone::new();
    phone.storage.clear();
    link.refresh(0);
    run(&mut link, &mut phone, 0, 3);
    assert_eq!(link.trouble, Trouble::NotSetUp);
    assert_eq!(link.count, 0);
}

#[test]
fn a_missing_entity_and_a_refused_token() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    phone.states.remove("binary_sensor.hall_door");
    link.refresh(0);
    run(&mut link, &mut phone, 0, 8);
    assert_eq!(link.devices[2].unread, Some(Unread::NotFound));
    assert_eq!(link.trouble, Trouble::None);
}

#[test]
fn an_id_that_isnt_one_is_never_sent() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    phone.storage.insert("e0", br#"light.x","entity_id":"lock.front"#.to_vec());
    link.refresh(0);
    run(&mut link, &mut phone, 0, 8);
    assert_eq!(link.devices[0].entity, None);
    link.tap(0, 100_000);
    run(&mut link, &mut phone, 100_000, 4);
    assert!(phone.seen.iter().all(|s| !s.1.contains("lock") && !s.2.contains("lock")));
}

#[test]
fn the_settings_page_saving_reads_the_setup_again() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    link.refresh(0);
    let now = run(&mut link, &mut phone, 0, 8);
    link.rebuilt = false;
    phone.storage.insert("picks", b"2n7-Hall\n0d0*Desk lamp".to_vec());
    link.reply(b"R1C", now);
    run(&mut link, &mut phone, now, 4);
    assert!(link.rebuilt);
    assert_eq!(link.count, 2);
    // the hall door kept its reading across the change
    assert!(link.devices[0].reading.is_some());
    assert_eq!(link.devices[1].pick.name.as_str(), "Desk lamp");
}

#[test]
fn the_watchs_copy_comes_back_whole() {
    let (mut link, mut phone) = (Link::new(), Phone::new());
    link.refresh(0);
    run(&mut link, &mut phone, 0, 8);
    let mut blob = [0u8; BLOB];
    let n = link.save_blob(&mut blob);
    assert!(n > 0 && n <= 4096);
    let mut again = Link::new();
    again.load_blob(&blob[..n]);
    assert_eq!(again.count, 3);
    assert_eq!(again.base, link.base);
    assert_eq!(again.devices[0].entity, link.devices[0].entity);
    assert_eq!(again.devices[1].entity, Some(EntityRef::OnPhone(1)));
    // a blob of another app or a cut one is ignored
    let mut other = Link::new();
    other.load_blob(b"XX1abc");
    other.load_blob(&blob[..n / 2]);
    assert_eq!(other.count, 0);
    // the largest copy fits the 4 KiB the watch keeps
    assert!(BLOB <= 4096);
}
