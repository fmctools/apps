//! Nocturne Watch Remote: state model and `N1` binary BLE protocol (host-testable, no `Api`).

pub const MAGIC: [u8; 2] = *b"N1";

pub const MAX_QUEUE: usize = 20;
pub const MAX_BROWSE: usize = 20;
pub const MAX_DEVICES: usize = 8;

pub const TITLE_MAX: usize = 34;
pub const ARTIST_MAX: usize = 20;
pub const QUALITY_MAX: usize = 12;
pub const DEV_NAME_MAX: usize = 22;
pub const QUERY_MAX: usize = 24;

// Watch -> phone frame kinds
pub const HELLO: u8 = b'?';
pub const TRANSPORT: u8 = b't';
pub const VOLUME: u8 = b'v';
pub const QUEUE_REQ: u8 = b'q';
pub const QUEUE_PLAY: u8 = b'j';
pub const DEVICES_REQ: u8 = b'd';
pub const DEVICE_SELECT: u8 = b'x';
pub const BROWSE_REQ: u8 = b'b';
pub const BROWSE_PLAY: u8 = b'p';
pub const SEARCH_REQ: u8 = b's';

// Phone -> watch frame kinds
pub const NOW: u8 = b'S';
pub const QUEUE: u8 = b'Q';
pub const QUEUE_ITEMS: u8 = b'J';
pub const DEVICES: u8 = b'D';
pub const LIST_HDR: u8 = b'L';
pub const LIST_ITEMS: u8 = b'I';
pub const HEARTBEAT: u8 = b'H';

// Library / browse category IDs
pub const CAT_QUICK_PICKS: u8 = 1;
pub const CAT_LISTEN_AGAIN: u8 = 2;
pub const CAT_LIKED: u8 = 3;
pub const CAT_PLAYLISTS: u8 = 4;
pub const CAT_OFFLINE: u8 = 5;
pub const CAT_SEARCH: u8 = 6;
pub const SUB_NONE: u8 = 0xFF;

// `L` header flags
pub const LIST_FLAG_FOLDER: u8 = 0x01;

// `S` flags
pub const NOW_PLAYING: u8 = 0x01;
pub const NOW_LIKED: u8 = 0x02;
pub const NOW_HAS_TRACK: u8 = 0x04;

// `D` device flags
pub const DEV_ACTIVE: u8 = 0x01;
pub const DEV_ONLINE: u8 = 0x02;
#[cfg(test)]
pub const DEV_THIS_PHONE: u8 = 0x04;

// `t` transport commands
pub const CMD_TOGGLE: u8 = 0;
pub const CMD_NEXT: u8 = 1;
pub const CMD_PREV: u8 = 2;
pub const CMD_LIKE: u8 = 3;

/// Phone heartbeat silence threshold before showing offline state (ms).
pub const OFFLINE_MS: u32 = 25_000;

fn text(bytes: &[u8], len: u8) -> &str {
    let n = (len as usize).min(bytes.len());
    core::str::from_utf8(&bytes[..n]).unwrap_or("")
}

fn copy_str(dst: &mut [u8], src: &[u8]) -> u8 {
    let mut n = src.len().min(dst.len());
    while n > 0 && core::str::from_utf8(&src[..n]).is_err() {
        n -= 1;
    }
    dst[..n].copy_from_slice(&src[..n]);
    n as u8
}

#[derive(Clone, Copy)]
pub struct Now {
    pub has: bool,
    pub playing: bool,
    pub liked: bool,
    pub pos: u8,
    pub vol: u8,
    pub qlen: u8,
    pub quality: [u8; QUALITY_MAX],
    pub tlen: u8,
    pub title: [u8; TITLE_MAX],
    pub alen: u8,
    pub artist: [u8; ARTIST_MAX],
    pub colour: u16,
}

impl Now {
    pub const EMPTY: Now = Now {
        has: false,
        playing: false,
        liked: false,
        pos: 0,
        vol: 50,
        qlen: 0,
        quality: [0; QUALITY_MAX],
        tlen: 0,
        title: [0; TITLE_MAX],
        alen: 0,
        artist: [0; ARTIST_MAX],
        colour: 0x529F, // Nocturne indigo fallback
    };

    pub fn title(&self) -> &str {
        if self.tlen == 0 {
            "Nothing playing"
        } else {
            text(&self.title, self.tlen)
        }
    }

    pub fn artist(&self) -> &str {
        if self.alen == 0 {
            "Open Nocturne on phone"
        } else {
            text(&self.artist, self.alen)
        }
    }

    pub fn quality(&self) -> &str {
        text(&self.quality, self.qlen)
    }
}

#[derive(Clone, Copy)]
pub struct QueueItem {
    pub tlen: u8,
    pub title: [u8; TITLE_MAX],
    pub alen: u8,
    pub artist: [u8; ARTIST_MAX],
    pub colour: u16,
}

impl QueueItem {
    pub const EMPTY: QueueItem = QueueItem {
        tlen: 0,
        title: [0; TITLE_MAX],
        alen: 0,
        artist: [0; ARTIST_MAX],
        colour: 0,
    };

    pub fn title(&self) -> &str {
        text(&self.title, self.tlen)
    }

    pub fn artist(&self) -> &str {
        text(&self.artist, self.alen)
    }
}

#[derive(Clone, Copy)]
pub struct Device {
    pub flags: u8,
    pub nlen: u8,
    pub name: [u8; DEV_NAME_MAX],
}

impl Device {
    pub const EMPTY: Device = Device { flags: 0, nlen: 0, name: [0; DEV_NAME_MAX] };

    pub fn name(&self) -> &str {
        text(&self.name, self.nlen)
    }

    pub fn is_active(&self) -> bool {
        (self.flags & DEV_ACTIVE) != 0
    }

    pub fn is_online(&self) -> bool {
        (self.flags & DEV_ONLINE) != 0
    }

    #[cfg(test)]
    pub fn is_this_phone(&self) -> bool {
        (self.flags & DEV_THIS_PHONE) != 0
    }
}

pub struct Model {
    pub now: Now,
    pub now_version: u8,
    pub queue: [QueueItem; MAX_QUEUE],
    pub queue_total: u8,
    pub queue_count: u8,
    pub queue_current: u8,
    pub queue_version: u8,
    pub devices: [Device; MAX_DEVICES],
    pub device_count: u8,
    pub devices_version: u8,
    pub browse_cat: u8,
    pub browse_sub: u8,
    pub browse_flags: u8,
    pub browse_title_len: u8,
    pub browse_title: [u8; DEV_NAME_MAX],
    pub browse_total: u8,
    pub browse_count: u8,
    pub browse_items: [QueueItem; MAX_BROWSE],
    pub browse_version: u8,
    pub last_rx: u32,
    pub ever_rx: bool,
}

impl Model {
    pub const fn new() -> Self {
        Self {
            now: Now::EMPTY,
            now_version: 0,
            queue: [QueueItem::EMPTY; MAX_QUEUE],
            queue_total: 0,
            queue_count: 0,
            queue_current: 0,
            queue_version: 0,
            devices: [Device::EMPTY; MAX_DEVICES],
            device_count: 0,
            devices_version: 0,
            browse_cat: 0,
            browse_sub: SUB_NONE,
            browse_flags: 0,
            browse_title_len: 0,
            browse_title: [0; DEV_NAME_MAX],
            browse_total: 0,
            browse_count: 0,
            browse_items: [QueueItem::EMPTY; MAX_BROWSE],
            browse_version: 0,
            last_rx: 0,
            ever_rx: false,
        }
    }

    pub fn browse_title(&self) -> &str {
        if self.browse_title_len == 0 {
            "Library"
        } else {
            text(&self.browse_title, self.browse_title_len)
        }
    }

    pub fn browse_is_folder(&self) -> bool {
        (self.browse_flags & LIST_FLAG_FOLDER) != 0
    }

    pub fn alive(&self, now_ms: u32) -> bool {
        self.ever_rx && now_ms.wrapping_sub(self.last_rx) < OFFLINE_MS
    }

    /// Parses one phone -> watch `N1` frame and updates model state.
    pub fn apply(&mut self, frame: &[u8], now_ms: u32) -> Option<u8> {
        if frame.len() < 3 || frame[0..2] != MAGIC {
            return None;
        }
        let kind = frame[2];
        let body = &frame[3..];
        match kind {
            HEARTBEAT => {
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(HEARTBEAT)
            }
            NOW => {
                // flags pos vol qlen quality tlen title alen artist colour:u16le
                if body.len() < 7 {
                    return None;
                }
                let mut i = 0usize;
                let flags = body[i];
                i += 1;
                let pos = body[i].min(100);
                i += 1;
                let vol = body[i].min(100);
                i += 1;

                let qlen = body.get(i).copied()? as usize;
                i += 1;
                let qslice = body.get(i..i + qlen)?;
                i += qlen;

                let tlen = body.get(i).copied()? as usize;
                i += 1;
                let tslice = body.get(i..i + tlen)?;
                i += tlen;

                let alen = body.get(i).copied()? as usize;
                i += 1;
                let aslice = body.get(i..i + alen)?;
                i += alen;

                let c_lo = *body.get(i)?;
                let c_hi = *body.get(i + 1)?;
                let colour = u16::from_le_bytes([c_lo, c_hi]);

                let mut next = Now::EMPTY;
                next.has = (flags & NOW_HAS_TRACK) != 0;
                next.playing = (flags & NOW_PLAYING) != 0;
                next.liked = (flags & NOW_LIKED) != 0;
                next.pos = pos;
                next.vol = vol;
                next.qlen = copy_str(&mut next.quality, qslice);
                next.tlen = copy_str(&mut next.title, tslice);
                next.alen = copy_str(&mut next.artist, aslice);
                next.colour = colour;

                self.now = next;
                self.now_version = self.now_version.wrapping_add(1);
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(NOW)
            }
            QUEUE => {
                if body.len() < 2 {
                    return None;
                }
                self.queue_total = body[0].min(MAX_QUEUE as u8);
                self.queue_current = body[1];
                self.queue_count = 0;
                self.queue_version = self.queue_version.wrapping_add(1);
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(QUEUE)
            }
            QUEUE_ITEMS => {
                if body.len() < 2 {
                    return None;
                }
                let start = body[0] as usize;
                let count = body[1] as usize;
                let mut i = 2usize;
                for k in 0..count {
                    let tlen = *body.get(i)? as usize;
                    i += 1;
                    let tslice = body.get(i..i + tlen)?;
                    i += tlen;
                    let alen = *body.get(i)? as usize;
                    i += 1;
                    let aslice = body.get(i..i + alen)?;
                    i += alen;
                    let c_lo = *body.get(i)?;
                    let c_hi = *body.get(i + 1)?;
                    i += 2;
                    let idx = start + k;
                    if idx < MAX_QUEUE {
                        let mut item = QueueItem::EMPTY;
                        item.tlen = copy_str(&mut item.title, tslice);
                        item.alen = copy_str(&mut item.artist, aslice);
                        item.colour = u16::from_le_bytes([c_lo, c_hi]);
                        self.queue[idx] = item;
                        let end = (idx + 1) as u8;
                        if end > self.queue_count {
                            self.queue_count = end;
                        }
                    }
                }
                self.queue_version = self.queue_version.wrapping_add(1);
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(QUEUE_ITEMS)
            }
            DEVICES => {
                if body.is_empty() {
                    return None;
                }
                let count = (body[0] as usize).min(MAX_DEVICES);
                let mut i = 1usize;
                let mut parsed = 0usize;
                for k in 0..count {
                    let flags = *body.get(i)?;
                    i += 1;
                    let nlen = *body.get(i)? as usize;
                    i += 1;
                    let nslice = body.get(i..i + nlen)?;
                    i += nlen;
                    let mut dev = Device::EMPTY;
                    dev.flags = flags;
                    dev.nlen = copy_str(&mut dev.name, nslice);
                    self.devices[k] = dev;
                    parsed = k + 1;
                }
                self.device_count = parsed as u8;
                self.devices_version = self.devices_version.wrapping_add(1);
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(DEVICES)
            }
            LIST_HDR => {
                // cat sub total flags tlen title
                if body.len() < 5 {
                    return None;
                }
                let cat = body[0];
                let sub = body[1];
                let total = body[2].min(MAX_BROWSE as u8);
                let flags = body[3];
                let tlen = body[4] as usize;
                let tslice = body.get(5..5 + tlen)?;
                self.browse_cat = cat;
                self.browse_sub = sub;
                self.browse_total = total;
                self.browse_flags = flags;
                self.browse_title = [0; DEV_NAME_MAX];
                self.browse_title_len = copy_str(&mut self.browse_title, tslice);
                self.browse_count = 0;
                self.browse_version = self.browse_version.wrapping_add(1);
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(LIST_HDR)
            }
            LIST_ITEMS => {
                // cat start count (tlen title alen artist)*
                if body.len() < 3 {
                    return None;
                }
                let cat = body[0];
                if cat != self.browse_cat {
                    return None;
                }
                let start = body[1] as usize;
                let count = body[2] as usize;
                let mut i = 3usize;
                for k in 0..count {
                    let tlen = *body.get(i)? as usize;
                    i += 1;
                    let tslice = body.get(i..i + tlen)?;
                    i += tlen;
                    let alen = *body.get(i)? as usize;
                    i += 1;
                    let aslice = body.get(i..i + alen)?;
                    i += alen;
                    let idx = start + k;
                    if idx < MAX_BROWSE {
                        let mut item = QueueItem::EMPTY;
                        item.tlen = copy_str(&mut item.title, tslice);
                        item.alen = copy_str(&mut item.artist, aslice);
                        self.browse_items[idx] = item;
                        let end = (idx + 1) as u8;
                        if end > self.browse_count {
                            self.browse_count = end;
                        }
                    }
                }
                self.browse_version = self.browse_version.wrapping_add(1);
                self.last_rx = now_ms;
                self.ever_rx = true;
                Some(LIST_ITEMS)
            }
            _ => None,
        }
    }
}

pub fn enc_hello() -> [u8; 3] {
    [MAGIC[0], MAGIC[1], HELLO]
}

pub fn enc_transport(cmd: u8) -> [u8; 4] {
    [MAGIC[0], MAGIC[1], TRANSPORT, cmd]
}

pub fn enc_volume(level: u8) -> [u8; 4] {
    [MAGIC[0], MAGIC[1], VOLUME, level.min(100)]
}

pub fn enc_queue_req() -> [u8; 3] {
    [MAGIC[0], MAGIC[1], QUEUE_REQ]
}

pub fn enc_queue_play(idx: u8) -> [u8; 4] {
    [MAGIC[0], MAGIC[1], QUEUE_PLAY, idx]
}

pub fn enc_devices_req() -> [u8; 3] {
    [MAGIC[0], MAGIC[1], DEVICES_REQ]
}

pub fn enc_device_select(idx: u8) -> [u8; 4] {
    [MAGIC[0], MAGIC[1], DEVICE_SELECT, idx]
}

pub fn enc_browse_req(cat: u8, sub: u8) -> [u8; 5] {
    [MAGIC[0], MAGIC[1], BROWSE_REQ, cat, sub]
}

pub fn enc_browse_play(cat: u8, sub: u8, idx: u8) -> [u8; 6] {
    [MAGIC[0], MAGIC[1], BROWSE_PLAY, cat, sub, idx]
}

pub fn enc_search_req(query: &str, out: &mut [u8; 4 + QUERY_MAX]) -> usize {
    out[0] = MAGIC[0];
    out[1] = MAGIC[1];
    out[2] = SEARCH_REQ;
    let n = query.len().min(QUERY_MAX);
    out[3] = n as u8;
    out[4..4 + n].copy_from_slice(&query.as_bytes()[..n]);
    4 + n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_now_playing_with_quality_and_like_flag() {
        let mut m = Model::new();
        let mut frame = Vec::new();
        frame.extend_from_slice(&MAGIC);
        frame.push(NOW);
        frame.push(NOW_PLAYING | NOW_LIKED | NOW_HAS_TRACK);
        frame.push(42);
        frame.push(75);
        frame.push(5);
        frame.extend_from_slice(b"HIRES");
        frame.push(13);
        frame.extend_from_slice(b"Midnight City");
        frame.push(3);
        frame.extend_from_slice(b"M83");
        frame.extend_from_slice(&0xF81Fu16.to_le_bytes());

        assert_eq!(m.apply(&frame, 1000), Some(NOW));
        assert!(m.now.has);
        assert!(m.now.playing);
        assert!(m.now.liked);
        assert_eq!(m.now.pos, 42);
        assert_eq!(m.now.vol, 75);
        assert_eq!(m.now.quality(), "HIRES");
        assert_eq!(m.now.title(), "Midnight City");
        assert_eq!(m.now.artist(), "M83");
        assert_eq!(m.now.colour, 0xF81F);
        assert!(m.alive(5000));
        assert!(!m.alive(30_000));
    }

    #[test]
    fn parses_queue_and_play_anywhere_devices() {
        let mut m = Model::new();
        assert_eq!(m.apply(&[b'N', b'1', QUEUE, 2, 1], 100), Some(QUEUE));
        let mut j = vec![b'N', b'1', QUEUE_ITEMS, 0, 2];
        j.push(4);
        j.extend_from_slice(b"One ");
        j.push(1);
        j.extend_from_slice(b"A");
        j.extend_from_slice(&0x1234u16.to_le_bytes());
        j.push(3);
        j.extend_from_slice(b"Two");
        j.push(1);
        j.extend_from_slice(b"B");
        j.extend_from_slice(&0x5678u16.to_le_bytes());
        assert_eq!(m.apply(&j, 200), Some(QUEUE_ITEMS));
        assert_eq!(m.queue_count, 2);
        assert_eq!(m.queue_current, 1);
        assert_eq!(m.queue[1].title(), "Two");

        let mut d = vec![b'N', b'1', DEVICES, 2];
        d.push(DEV_ACTIVE | DEV_ONLINE | DEV_THIS_PHONE);
        d.push(10);
        d.extend_from_slice(b"This Phone");
        d.push(DEV_ONLINE);
        d.push(11);
        d.extend_from_slice(b"Nocturne PC");
        assert_eq!(m.apply(&d, 300), Some(DEVICES));
        assert_eq!(m.device_count, 2);
        assert!(m.devices[0].is_active());
        assert!(m.devices[0].is_this_phone());
        assert_eq!(m.devices[1].name(), "Nocturne PC");
        assert!(m.devices[1].is_online());
        assert!(!m.devices[1].is_active());
    }

    #[test]
    fn encodes_commands_compactly() {
        assert_eq!(enc_hello(), *b"N1?");
        assert_eq!(enc_transport(CMD_LIKE), [b'N', b'1', b't', 3]);
        assert_eq!(enc_volume(150), [b'N', b'1', b'v', 100]);
        assert_eq!(enc_queue_play(4), [b'N', b'1', b'j', 4]);
        assert_eq!(enc_device_select(1), [b'N', b'1', b'x', 1]);
    }
}
