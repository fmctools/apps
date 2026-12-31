//! The request the phone sends to the Messages API for the watch, and what the watch reads from the answer.
//!
//! FMC Companion's `http.request` carries it: POST, JSON body (the companion adds `Content-Type: application/json`
//! for a body that starts with `{`), and the headers the settings page set for `api.anthropic.com` (`x-api-key`,
//! `anthropic-version`). The joined payload is at most 9 x 121 bytes, so the body is kept under [`BODY_MAX`]: the
//! system prompt, the last exchange when following up (the answer cut first, then the question), and the question.
//! The answer may be at most 3751 bytes: thinking is off (no signature blocks) and `max_tokens` is small.

use crate::json;
use crate::text::{self, Buf};
use companion_rpc as rpc;

pub const URL: &str = "https://api.anthropic.com/v1/messages";
#[cfg(test)]
pub const MODEL: &str = "claude-haiku-5-5";
#[cfg(test)]
/// About 600 characters: the prompt asks for under 280, this only stops a runaway answer (written into `HEAD`).
pub const MAX_TOKENS: u32 = 160;
/// The joined payload is method, url length, url, body.
pub const BODY_MAX: usize = rpc::JOINED_MAX - 2 - URL.len();

/// Itself plain ASCII, so its byte count is known: it keeps answers short, plain and sized for a round screen.
pub const SYSTEM: &str = "You answer questions spoken into a small round watch. Reply in plain text: two to four short \
sentences, under 280 characters. No markdown, lists, headings, emoji or links. Answer in the \
language of the question, in Latin or Cyrillic letters only. If the question is \
unclear or cut off, say so in one sentence.";

const HEAD: &str = "{\"model\":\"claude-haiku-5-5\",\"max_tokens\":160,\"thinking\":{\"type\":\"disabled\"},\
\"output_config\":{\"effort\":\"low\"},\"system\":\"";

/// A turn before the question (the last exchange), to follow up on.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub question: &'a str,
    pub answer: &'a str,
}

/// The request body into `out`; its length, or `None` if not even the question fits.
pub fn body(question: &str, context: Option<Context>, out: &mut Buf<BODY_MAX>) -> Option<usize> {
    out.clear();
    let fixed = HEAD.len() + SYSTEM.len() + "\",\"messages\":[".len() + "]}".len();
    let user = |len: usize| "{\"role\":\"user\",\"content\":\"\"}".len() + len;
    let asst = |len: usize| ",{\"role\":\"assistant\",\"content\":\"\"},".len() + len;
    let q = text::json_len(question);
    if fixed + user(q) > BODY_MAX {
        return None;
    }
    // what is left for the context, cut answer first, then question; both or neither
    let mut keep = None;
    if let Some(c) = context {
        let room = BODY_MAX - fixed - user(q);
        let (cq, ca) = (text::json_len(c.question), text::json_len(c.answer));
        let base = user(0) + asst(0);
        if room > base + 40 {
            let avail = room - base;
            // the answer takes up to two thirds when it must be cut; the question the rest
            let cq_keep = cq.min(avail - ca.min(avail * 2 / 3));
            let ca_keep = ca.min(avail - cq_keep);
            if cq_keep > 0 && ca_keep > 0 {
                keep = Some((cut_json(c.question, cq_keep), cut_json(c.answer, ca_keep)));
            }
        }
    }
    out.push(HEAD);
    out.push(SYSTEM);
    out.push("\",\"messages\":[");
    if let Some((cq, ca)) = keep {
        out.push("{\"role\":\"user\",\"content\":\"");
        text::json_escape(cq, out);
        out.push("\"},{\"role\":\"assistant\",\"content\":\"");
        text::json_escape(ca, out);
        out.push("\"},");
    }
    out.push("{\"role\":\"user\",\"content\":\"");
    text::json_escape(question, out);
    out.push("\"}]}").then_some(out.n)
}

/// The longest prefix of `s` whose JSON form fits `max` bytes.
fn cut_json(s: &str, max: usize) -> &str {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        let w = text::json_len(c.encode_utf8(&mut [0u8; 4]));
        if used + w > max {
            return &s[..i];
        }
        used += w;
    }
    s
}

/// What an answer said.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// The text (into the caller's buffer), and whether `max_tokens` cut it.
    Text { len: usize, cut: bool },
    /// Declined (`stop_reason` "refusal") or no text.
    Refused,
    /// No key, or a key the API refuses (401, 403).
    Key,
    /// The API account has no credit (402).
    Credit,
    /// Too many requests or overloaded (429, 529): try again later.
    Busy,
    /// Any other HTTP status, or a body that isn't a Messages answer.
    Failed(u16),
}

/// What the API says is wrong (`error.message` of an error body) into `out`; its length, 0 without one.
pub fn complaint(body: &[u8], out: &mut [u8]) -> usize {
    json::get(body, 0, b"error")
        .and_then(|e| json::get(body, e, b"message"))
        .and_then(|m| json::string(body, m, out))
        .unwrap_or(0)
}

/// Reads a Messages API response with HTTP `code`: the text blocks joined (by type, never by position) into `out`.
pub fn read(code: u16, body: &[u8], out: &mut [u8]) -> Outcome {
    match code {
        200 => {}
        401 | 403 => return Outcome::Key,
        402 => return Outcome::Credit,
        429 | 529 => return Outcome::Busy,
        _ => {
            return Outcome::Failed(code);
        }
    }
    let Some(content) = json::get(body, 0, b"content") else { return Outcome::Failed(code) };
    let stop = json::get(body, 0, b"stop_reason");
    if stop.is_some_and(|s| json::is_str(body, s, b"refusal")) {
        return Outcome::Refused;
    }
    let mut n = 0;
    let ok = json::items(body, content, |item| {
        let is_text = json::get(body, item, b"type").is_some_and(|t| json::is_str(body, t, b"text"));
        if !is_text {
            return;
        }
        if let Some(t) = json::get(body, item, b"text") {
            if n > 0 && n < out.len() {
                out[n] = b' ';
                n += 1;
            }
            n += json::string(body, t, &mut out[n..]).unwrap_or(0);
        }
    });
    if !ok {
        return Outcome::Failed(code);
    }
    if n == 0 {
        return Outcome::Refused;
    }
    let cut = stop.is_some_and(|s| json::is_str(body, s, b"max_tokens"));
    Outcome::Text { len: n, cut }
}
