// Home Assistant as an installable app (id "homeassistant": the stock firmware's app in apps/ has "home-assistant", and
// this is its port: src/home.rs, src/link.rs). Up to ten devices the user picked on the phone, in the OS's list: a tap
// turns one on or off, a hold opens a dial for a light's brightness or a temperature. The phone keeps the settings and the
// sign-in (settings.html, the same page as the stock app's) and calls Home Assistant's REST API for the watch: FMC
// Companion's http.request (its docs/miniapp-rpc.md). One request at a time: a command first, then the settings, then the
// states every 15 s while the app shows.
#include <math.h>
#include <string.h>
#include "figos_app.h"

FIG_APP("homeassistant", "Home Assistant", "18BCF2", "lightbulb");
FIG_ICON("homeassistant.icon");

#define DEVICES 10
#define URL_MAX 200
#define LIST_MAX 512                                            // the phone keeps up to 512 bytes under a key
#define ID_MAX 64
#define NAME_MAX 24
#define RECORD 121                                              // a reply's or a part's bytes
#define BODY_MAX 2048                                           // http.request's largest answer
#define RECORDS (1 + (BODY_MAX + RECORD - 1) / RECORD)
#define PARTS 9                                                 // a request's most

#define REFRESH 15.0                                            // s; the states again
#define SETTLE 0.3                                              // after a command: some devices report a moment later
#define AGAIN 5.0                                               // after an error, or with nothing set up yet
#define ASK_AGAIN 10.0                                          // while the user has to allow it on the phone
#define WEB 9.0                                                 // the phone answers a web request within 8 s
#define HOLD 0.5                                                // a finger down this long opens the dial

// what the user asked of a device and Home Assistant hasn't answered: one of these, a value (tenths) above
enum { W_NONE, W_ON, W_OFF, W_RUN, W_LEVEL, W_TEMP };
#define WANT(k, v) ((k) | (v) << 8)
typedef struct {
    char kind;                                                  // t on and off, d a light that dims, c blinds, a climate, r run, s sensor
    uint8_t min, max, step;                                     // a climate device's degrees, and its step in tenths
    uint8_t available, on, level;                               // level: percent, 0 when off
    int temp, want;                                             // temp: what it's set to, tenths; 0: none, or two
    float sw, h;                                                // its switch on the screen, 0…1; its name's height
    char id[ID_MAX + 1], name[NAME_MAX + 1], reading[ID_MAX + 1];
} device_t;
static device_t D[DEVICES];
static int count, known;                                        // known: the states came once for these devices

enum { K_URL, K_LIST1, K_LIST2, KEYS };
static const char *const KEY[KEYS] = { "url", "list1", "list2" };
typedef struct { int magic, n[KEYS]; char s[KEYS][LIST_MAX]; } config_t;   // the texts as the phone has them, zero-filled
#define MAGIC 0x31414846
static config_t C, fresh;                                       // in use (and kept), and as it comes

enum { WAITING, READY, SETUP, NO_DEVICES, ASK, DENIED, SILENT, UNREACHABLE, REFUSED, FAILED };
static const char *const SAY[][3] = {                           // a screen without devices (two texts), a line over them
    [WAITING] = { "Asking your phone", "", "" },
    [READY] = { "", "", "" },
    [SETUP] = { "Not set up", "Open this app\u2019s Settings in FMC Companion.", "Not set up" },
    [NO_DEVICES] = { "No devices", "Choose them in this app\u2019s Settings in FMC Companion.", "No devices" },
    [ASK] = { "Allow it", "Answer FMC Companion on your phone.", "Allow on phone" },
    [DENIED] = { "No access", "Turn on its requests in FMC Companion.", "No access" },
    [SILENT] = { "No answer", "Open FMC Companion on your phone.", "No phone" },
    [UNREACHABLE] = { "Can\u2019t reach it", "Home Assistant or your phone\u2019s network doesn\u2019t answer.", "Can\u2019t reach it" },
    [REFUSED] = { "Sign-in ended", "Sign in again in its Settings on your phone, as an administrator.", "Sign in on phone" },
    [FAILED] = { "Can\u2019t load", "Home Assistant answered with an error.", "Home Assistant error" },
};
static int status;

static int len(const char *s) { return (int)strlen(s); }
static int put(char *b, int n, const char *s) { memcpy(b + n, s, strlen(s)); return n + len(s); }
static int starts(const char *s, int n, const char *with) { return n >= len(with) && !memcmp(s, with, strlen(with)); }
static int put_tenths(char *b, int n, int v)                    // 215 is "21.5", 220 is "22"
{
    n += fig_itoa(v / 10, b + n);
    if (v % 10) { b[n++] = '.'; b[n++] = (char)('0' + v % 10); }
    return n;
}
static int utf8_cut(const char *s, int n, int max)              // at most max bytes of s, no letter cut in two
{
    if (n <= max) return n;
    while (max > 0 && ((uint8_t)s[max] & 0xC0) == 0x80) max--;
    return max;
}

// ----- the settings and the states. Every byte is untrusted -----
static int digits(const char *s, int n) { for (int i = 0; i < n; i++) if (s[i] < '0' || s[i] > '9') return 0; return n > 0; }
/// A decimal number in tenths, cut after the first decimal: "21.55" is 215. -1: not one.
static int tenths(const char *s, int n)
{
    const char *dot = memchr(s, '.', (size_t)n);
    int w = dot ? (int)(dot - s) : n, v = 0;
    if (w > 3 || !digits(s, w) || (dot && !digits(dot + 1, n - w - 1))) return -1;
    for (int i = 0; i < w; i++) v = v * 10 + s[i] - '0';
    return v * 10 + (dot ? dot[1] - '0' : 0);
}
/// `domain.object`, lowercase letters, digits and `_`: it goes into a template and into JSON as it is.
static int id_ok(const char *s, int n)
{
    int dots = 0;
    if (n < 3 || n > ID_MAX || s[0] == '.' || s[n - 1] == '.') return 0;
    for (int i = 0; i < n; i++) {
        if (s[i] == '.') dots++;
        else if (!((s[i] >= 'a' && s[i] <= 'z') || (s[i] >= '0' && s[i] <= '9') || s[i] == '_')) return 0;
    }
    return dots == 1;
}
/// `https://host` or `https://host:port`, nothing after it: the watch adds the path.
static int url_ok(const char *s, int n)
{
    if (n <= 8 || n > URL_MAX || !starts(s, n, "https://")) return 0;
    for (int i = 8; i < n; i++) {
        char c = s[i] | 0x20;
        if (!((c >= 'a' && c <= 'z') || (s[i] >= '0' && s[i] <= '9') || s[i] == '.' || s[i] == '-' || s[i] == ':')) return 0;
    }
    return 1;
}
/// "kind|entity_id|name"; a climate device's kind is `a16-30-0.5`: its lowest and highest temperature and the step.
static int parse_device(const char *s, int n, device_t *d)
{
    const char *a = memchr(s, '|', (size_t)n), *b = a ? memchr(a + 1, '|', (size_t)(s + n - a - 1)) : NULL;
    memset(d, 0, sizeof *d);
    if (!b || a == s) return 0;
    int k = (int)(a - s), idn = (int)(b - a - 1), nn = utf8_cut(b + 1, (int)(s + n - b - 1), NAME_MAX);
    d->kind = s[0];
    if (s[0] == 'a') {
        const char *x = memchr(s, '-', (size_t)k), *y = x ? memchr(x + 1, '-', (size_t)(a - x - 1)) : NULL;
        if (!y) return 0;
        int lo = tenths(s + 1, (int)(x - s - 1)), hi = tenths(x + 1, (int)(y - x - 1)), by = tenths(y + 1, (int)(a - y - 1));
        if (lo < 0 || hi / 10 <= lo / 10 || hi / 10 > 255 || by < 1 || by > 50) return 0;
        d->min = (uint8_t)(lo / 10); d->max = (uint8_t)(hi / 10); d->step = (uint8_t)by;
    } else if (k != 1 || !strchr("tdcrs", s[0])) return 0;
    if (!id_ok(a + 1, idn)) return 0;
    memcpy(d->id, a + 1, (size_t)idn);
    if (nn) memcpy(d->name, b + 1, (size_t)nn); else memcpy(d->name, d->id, (size_t)utf8_cut(d->id, idn, NAME_MAX));
    return 1;
}
/// The devices of the settings in use, in the user's order; lines that aren't one are left out.
static void read_config(void)
{
    count = known = 0;
    if (!url_ok(C.s[K_URL], C.n[K_URL])) return;
    for (int k = K_LIST1; k < KEYS; k++)
        for (const char *s = C.s[k], *e = s + C.n[k], *q; s < e && count < DEVICES; s = q + 1) {
            if (!(q = memchr(s, '\n', (size_t)(e - s)))) q = e;
            count += parse_device(s, (int)(q - s), &D[count]);
        }
}
static int is(const char *s, int n, const char *what) { return n == len(what) && !memcmp(s, what, (size_t)n); }
/// One line of the template's answer, `value|state`: the brightness in percent, else the temperature it's set to.
static int read_state(device_t *d, const char *s, int n)
{
    const char *bar = memchr(s, '|', (size_t)n);
    if (!bar || bar == s || strchr("<{[", s[0])) return 0;      // (a page or JSON, from something that isn't the template)
    int v = tenths(s, (int)(bar - s));                          // "None" when there is neither
    const char *t = bar + 1, *e = s + n;
    while (t < e && (uint8_t)*t <= ' ') t++;
    while (e > t && (uint8_t)e[-1] <= ' ') e--;
    n = (int)(e - t);
    if (v < 0) v = 0;
    int unknown = !n || is(t, n, "unknown");                    // (a scene nobody has run yet is that, and can be run)
    d->available = !is(t, n, "unavailable") && (!unknown || d->kind == 'r');
    d->on = d->available && (d->kind == 'a' ? !is(t, n, "off") : is(t, n, "on") || is(t, n, "open") || is(t, n, "opening"));
    d->temp = d->kind == 'a' ? v : 0;
    v = (v + 5) / 10;                                           // (a light at its lowest is 0 percent of 255 and still on)
    d->level = d->on ? (uint8_t)(v < 1 ? 1 : v > 100 ? 100 : v) : 0;
    memset(d->reading, 0, sizeof d->reading);
    if (!d->available) return 1;
    n = utf8_cut(t, n, ID_MAX);
    for (int i = 0; i < n; i++) d->reading[i] = t[i] == '_' || (uint8_t)t[i] < ' ' ? ' ' : t[i];   // "fan_only": "Fan only"
    if (d->reading[0] >= 'a' && d->reading[0] <= 'z') d->reading[0] -= 32;
    return 1;
}
/// A line for each device, in order, and nothing else; 0 when it isn't that.
static int read_states(const char *s, int n)
{
    const char *e = s + n;
    for (int i = 0; i < count; i++) {
        const char *q = s <= e ? memchr(s, '\n', (size_t)(e - s)) : NULL;
        if (s > e || !read_state(&D[i], s, (int)((q ? q : e) - s))) return 0;
        s = (q ? q : e) + 1;
    }
    return s == e + 1;
}
/// What the watch shows: the wish until Home Assistant has answered it.
static int shown_on(const device_t *d)
{
    int k = d->want & 255;
    return k == W_ON || k == W_LEVEL || k == W_TEMP ? 1 : k == W_OFF ? 0 : d->on;
}

// ----- the phone -----
enum { O_COMMAND = KEYS, O_STATES };                            // what is asked: a setting (K_*), or one of these
static int op, op_dev, op_want;                                 // of a command
static int part;                                                // the setting to read next, KEYS: all are read
static int asked;                                               // the states were asked for since then: the settings now
static uint8_t id;
static double next, wait_s, askedAt;                            // askedAt: the first ask without an answer (0: none)
static int open_;                                               // a request's answer is to come
static char out[PARTS * RECORD], body[(RECORDS - 1) * RECORD];
static int out_n, out_part, out_parts;                          // the request, and its part to send next
static int body_n, head_n, code;                                // body_n: up to where records came, head_n: its length by the head
static uint32_t have;                                           // which records came

static int dial = -1;                                           // the device whose dial is open, or -1
static void build(int top);
static void dial_close(void);
static void set(int st) { if (st != status) { status = st; build(-1); } }
static void forget(void) { for (int i = 0; i < count; i++) D[i].want = 0; }   // (done late, it would be a surprise)
static void now(void) { next = 0; open_ = 0; out_part = out_parts = 0; }
static int commanding(void) { return open_ && op == O_COMMAND; }

/// `method, url length, url, body` for the states or a command, into out. It fits: test.c builds the longest.
static void web(void)
{
    int n = 2;
    memcpy(out + n, C.s[K_URL], (size_t)C.n[K_URL]); n += C.n[K_URL];
    if (op == O_STATES) {
        n = put(out, n, "/api/template");
        out[1] = (char)(n - 2);
        n = put(out, n, "{\"template\":\"{% for e in [");
        for (int i = 0; i < count; i++) n = put(out, put(out, put(out, n, i ? ",'" : "'"), D[i].id), "'");
        n = put(out, n, "] %}{{(state_attr(e,'brightness')or 0)/2.55 or state_attr(e,'temperature')}}|"
                        "{{(states(e,with_unit=True)|string)[:40]|replace('\\\\n',' ')}}\\n{% endfor %}\"}");
    } else {
        const device_t *d = &D[op_dev];
        int k = op_want & 255, press = starts(d->id, len(d->id), "button.") || starts(d->id, len(d->id), "input_button.");
        n = put(out, n, "/api/services/");
        if (d->kind == 'c') n = put(out, n, k == W_OFF ? "cover/close_cover" : "cover/open_cover");
        else if (d->kind == 'r' && press) n = put(out, put(out, n, d->id[0] == 'b' ? "button" : "input_button"), "/press");
        else n = put(out, n, k == W_LEVEL ? "light/turn_on" : k == W_TEMP ? "climate/set_temperature"
                           : k == W_OFF ? "homeassistant/turn_off" : "homeassistant/turn_on");
        out[1] = (char)(n - 2);
        n = put(out, put(out, put(out, n, "{\"entity_id\":\""), d->id), "\"");
        if (k == W_LEVEL || k == W_TEMP) n = put_tenths(out, put(out, n, k == W_LEVEL ? ",\"brightness_pct\":" : ",\"temperature\":"), op_want >> 8);
        n = put(out, n, "}");
    }
    out[0] = 1;                                                 // POST
    out_n = n; out_part = 0; out_parts = (n + RECORD - 1) / RECORD;
}
/// Sends what is left of the request; the phone's queue takes a message or two at a time.
static void send_parts(void)
{
    for (; out_part < out_parts; out_part++) {
        int at = out_part * RECORD, k = out_n - at > RECORD ? RECORD : out_n - at;
        uint8_t m[FIG_PHONE_MSG] = { 'R', '1', 'Q', id, 0x41, (uint8_t)out_part, (uint8_t)out_parts };
        memcpy(m + 7, out + at, (size_t)k);
        int r = fig_phone_send(m, 7 + k);
        if (r == FIG_ERR_BUSY) return;
        if (r != FIG_OK) { out_part = out_parts; return; }      // (no phone: the wait for its answer ends in SILENT)
    }
}
static void ask(void)
{
    double t = fig_now();
    if (askedAt && t - askedAt >= WEB) { forget(); set(SILENT); }
    if (!askedAt) wait_s = 3;
    op = O_STATES;
    for (int i = count - 1; i >= 0; i--) if (D[i].want) { op = O_COMMAND; op_dev = i; op_want = D[i].want; }
    if (op != O_COMMAND && part < KEYS && (asked || !count)) op = part;
    if (!++id) id = 1;
    if (op < KEYS) {
        uint8_t m[16] = { 'R', '1', 'Q', id, 0x60 };            // storage.get
        memcpy(m + 5, KEY[op], strlen(KEY[op]));
        if (fig_phone_send(m, 5 + len(KEY[op])) == FIG_ERR_BUSY) { next = t + 0.05; return; }
    } else { web(); send_parts(); }
    have = 0; body_n = 0; head_n = -1; code = 0; open_ = 1;
    if (!askedAt) askedAt = t;
    next = t + (op < KEYS || wait_s > WEB ? wait_s : WEB);      // no answer by then: again, less often each time
    wait_s = wait_s >= REFRESH / 2 ? REFRESH : wait_s * 2;
}
/// Asked again after an error from the settings: the user may be changing them.
static void fail(int st)
{
    forget();
    part = K_URL;
    next = fig_now() + (st == ASK || st == DENIED ? ASK_AGAIN : AGAIN);
    set(st);
}
/// Every text has come.
static void settings_read(void)
{
    part = KEYS;
    fresh.magic = MAGIC;
    if (memcmp(&fresh, &C, sizeof C)) {
        C = fresh;
        fig_store_put(FIG_S("config"), &C, sizeof C);
        dial_close();
        read_config();
        status = WAITING;
        build(0);
    }
    if (!count) fail(C.n[K_URL] && url_ok(C.s[K_URL], C.n[K_URL]) ? NO_DEVICES : SETUP);
    else next = status == READY ? fig_now() + REFRESH : 0;
}
static void commanded(int ok)
{
    device_t *d = &D[op_dev];
    int k = op_want & 255, v = op_want >> 8;
    if (ok) {                                                   // the next states say it too
        if (k == W_ON || k == W_LEVEL) d->on = 1;
        if (k == W_OFF) d->on = d->level = 0;
        if (k == W_LEVEL) d->level = (uint8_t)(v / 10);
        if (k == W_TEMP) d->temp = v;
        if (k == W_RUN) fig_confirm(1, d->name, len(d->name));
    } else { fig_vibrate(200, 0.8f); fig_confirm(0, FIG_S("Not done")); }
    if (d->want == op_want) d->want = 0;                        // unless the user asked for something else meanwhile
    int more = !ok;
    for (int i = 0; i < count; i++) more |= D[i].want;
    next = more ? 0 : fig_now() + SETTLE;
    asked = 0;                                                  // the states before the settings
}
static void answered(int st)                                    // an answer, all of it
{
    int whole = head_n >= 0 && head_n == body_n;
    open_ = 0; askedAt = 0;
    if (op == O_COMMAND) {                                      // (5: the states it changed are more than the phone sends on)
        commanded(st == 5 || (!st && whole && code / 100 == 2));
    } else if (op == O_STATES) {
        asked = 1;
        if (st) fail(st == 4 ? ASK : st == 2 ? DENIED : st == 3 ? UNREACHABLE : FAILED);
        else if (code == 401 || code == 403) fail(REFUSED);
        else if (code != 200 || !whole || !read_states(body, body_n)) fail(FAILED);
        else {
            if (!known) for (int i = 0; i < count; i++) D[i].sw = D[i].on;
            known = 1;
            next = part < KEYS ? 0 : fig_now() + REFRESH;
            set(READY);
        }
    } else if (st) fail(FAILED);
    else {
        int n = whole && body_n <= LIST_MAX ? body_n : 0;       // (nothing is kept under this key, or no text of the page's)
        memset(fresh.s[op], 0, LIST_MAX);
        memcpy(fresh.s[op], body, (size_t)(fresh.n[op] = n));
        next = 0;
        if ((part = op + 1) == KEYS) settings_read();
    }
}
static void take(const uint8_t *m, int n)                       // "R1A" id status index total record, or "R1C"
{
    if (n == 3 && m[2] == 'C') { part = K_URL; asked = 1; if (!commanding()) now(); return; }   // saved on the settings page
    if (n < 7 || m[3] != id || !open_) return;
    int i = m[5], total = m[6], k = n - 7, set_ = op < KEYS;
    if (m[4] || !total) { if (!m[4]) head_n = 0; answered(m[4]); return; }
    if (i >= total || total > RECORDS || k > RECORD) return;
    if (i == 0) {
        if (k < (set_ ? 2 : 4)) return;
        code = set_ ? 200 : m[7] | m[8] << 8;
        head_n = set_ ? m[7] | m[8] << 8 : m[9] | m[10] << 8;
    } else {
        int at = (i - 1) * RECORD;
        memcpy(body + at, m + 7, (size_t)k);
        if (at + k > body_n) body_n = at + k;
    }
    have |= 1u << i;
    if (have == (1u << total) - 1) answered(0);
}
static void start(void)
{
    forget();
    part = K_URL; asked = 0; askedAt = 0;
    set(WAITING);
    now();
}
/// Asks for it as soon as the command before is answered. 0: not now.
static int command(int i, int want)
{
    if (status != READY || i >= count) return 0;
    D[i].want = want;
    if (!commanding()) now();                                   // a read in progress can wait
    return 1;
}

// ----- the dial: brightness or a temperature, in tenths -----
static int value, moved;                                        // moved: turned and not sent yet
static double movedAt;
static float arc_v;                                             // its arc, 0…1
static int has_dial(const device_t *d)                             // (a climate device that's off: some turn on when given a temperature)
{
    return status == READY && d->available && (d->kind == 'd' || (d->kind == 'a' && shown_on(d) && d->temp > 0));
}
static void range(const device_t *d, int *lo, int *hi, int *by)
{
    *lo = d->kind == 'a' ? d->min * 10 : 0; *hi = d->kind == 'a' ? d->max * 10 : 1000; *by = d->kind == 'a' ? d->step : 50;
}
static float part_of(int v) { int lo, hi, by; range(&D[dial], &lo, &hi, &by); return (float)((v < lo ? lo : v > hi ? hi : v) - lo) / (float)(hi - lo); }
static void turn(int by)                                        // steps, each to the next multiple of the step
{
    int lo, hi, st, was = value;
    range(&D[dial], &lo, &hi, &st);
    for (; by > 0; by--) value = (value / st + 1) * st;
    for (; by < 0; by++) value = value < 1 ? 0 : (value - 1) / st * st;
    value = value < lo ? lo : value > hi ? hi : value;
    if (value == was) return;
    fig_sfx(FIG_SFX_CLICK);
    moved = 1; movedAt = fig_now();
}
static void dial_send(void)
{
    if (!moved) return;
    moved = 0;
    command(dial, D[dial].kind == 'a' ? WANT(W_TEMP, value) : value ? WANT(W_LEVEL, value) : W_OFF);
}
static int now_value(const device_t *d) { return (d->want & 255) >= W_LEVEL ? d->want >> 8 : d->want == W_OFF ? 0 : d->kind == 'a' ? d->temp : d->level * 10; }
static void dial_open(int i)
{
    dial = i;
    value = now_value(&D[i]);
    moved = 0;
    arc_v = part_of(value);
    fig_swipe_content(1);                                       // a swipe to the right is back to the list
    build(-1);
}
static void dial_close(void)
{
    if (dial < 0) return;
    dial_send();
    dial = -1;
    fig_swipe_content(0);
    build(-1);
}

// ----- the list -----
#define PAD 28.0f
#define SWITCH_W 64.0f
static float text_w(const device_t *d) { return 414 - 2 * PAD - (d->kind == 's' ? 0 : SWITCH_W + 12); }
static float line_h;                                            // of the text under a name (build measures them: in draw() that draws)
static int row_top = -1;                                        // the row to begin at when the dial closes
static int trouble(void) { return status != READY && status != WAITING; }
static void build(int top)                                      // top: the row to begin at, -1: it stays where it is
{
    int h[DEVICES + 1], list = dial < 0 && count && (known || status == WAITING);
    fig_edge_button("Done", dial >= 0 ? 4 : 0, 0);
    if (dial < 0) fig_edge_button("Ask again", !list && status != WAITING ? 9 : 0, 0);
    if (!list) { if (dial >= 0 && row_top < 0) row_top = 0; fig_list(h, 0, -1); return; }
    h[0] = trouble() ? -124 : -92;
    line_h = fig_text_box(FIG_T_LABEL_SMALL, FIG_S("0"), 0, 0, 100, 1, FIG_ALIGN_LEFT, 0, 1);
    for (int i = 0; i < count; i++) {
        device_t *d = &D[i];
        d->h = fig_text_box(FIG_T_LABEL_MEDIUM, d->name, len(d->name), 0, 0, text_w(d), 2, FIG_ALIGN_LEFT, 0, 1);
        h[i + 1] = (int)(d->h + 2 + line_h + 32);
        if (h[i + 1] < 104) h[i + 1] = 104;
    }
    fig_list(h, (count + 1) * 4, top >= 0 ? top : row_top);
    row_top = -1;
}
/// What a row says under the name.
static int line(const device_t *d, char *b)
{
    int k = d->want & 255;
    if (!known) return put(b, 0, "\u2026");
    if (!d->available) return put(b, 0, "Unavailable");
    switch (d->kind) {
    case 'r': return put(b, 0, k == W_RUN ? "Running\u2026" : "Tap to run");
    case 's': return put(b, 0, d->reading);
    case 'c': return put(b, 0, k == W_ON ? "Opening\u2026" : k == W_OFF ? "Closing\u2026" : d->on ? "Open" : "Closed");
    case 'd': return !shown_on(d) ? put(b, 0, "Off") : k == W_ON || !d->level ? put(b, 0, "On") : put(b, put_tenths(b, 0, now_value(d)), "%");
    case 'a': {
        if (k == W_ON || k == W_OFF) return put(b, 0, k == W_ON ? "Turning on\u2026" : "Turning off\u2026");
        if (!d->on) return put(b, 0, "Off");
        int n = put(b, 0, !strcmp(d->reading, "Off") ? "On" : d->reading), t = now_value(d);   // (just turned on)
        return t ? put(b, put_tenths(b, put(b, n, ", "), t), "\u00B0") : n;
    }
    default: return put(b, 0, shown_on(d) ? "On" : "Off");
    }
}
static double downAt;                                           // a finger is down since then (0: none)
static int downRow, held;                                       // on this row of the list (-1: none); held: its lift is no tap

FIG_EXPORT(list_row) void list_row(int i, float w, float h, float r, int pressed)
{
    char b[ID_MAX + 32];
    if (i == 0) {
        fig_text(FIG_T_TITLE_MEDIUM, FIG_S("Home Assistant"), w / 2, 48, FIG_ALIGN_MIDDLE, FIG_C_ON_SURFACE, 1);
        if (trouble()) fig_text(FIG_T_BODY_SMALL, SAY[status][2], len(SAY[status][2]), w / 2, 88, FIG_ALIGN_MIDDLE, FIG_C_WARNING, 1);
        return;
    }
    if (i > count) return;
    const device_t *d = &D[i - 1];
    if (pressed && downAt) downRow = i - 1;
    float a = known && status == READY && d->available ? 1 : 0.55f, t = (h - d->h - 2 - line_h) / 2;
    fig_fill_rrect(0, 0, w, h, r, d->kind == 's' ? FIG_C_SURFACE_CONTAINER_LOW : FIG_C_SURFACE_CONTAINER, 1);
    if (pressed && d->kind != 's') fig_fill_rrect(0, 0, w, h, r, FIG_C_ON_SURFACE, 0.1f);
    fig_text_box(FIG_T_LABEL_MEDIUM, d->name, len(d->name), PAD, t, text_w(d), 2, FIG_ALIGN_LEFT, FIG_C_ON_SURFACE, a);
    fig_text_box(FIG_T_LABEL_SMALL, b, line(d, b), PAD, t + d->h + 2, text_w(d), 1, FIG_ALIGN_LEFT, shown_on(d) && known ? FIG_C_PRIMARY : FIG_C_ON_SURFACE_VARIANT, a);
    float x = w - PAD - SWITCH_W, y = h / 2, on = d->sw;
    if (d->kind == 's') return;
    if (d->kind == 'r') {
        fig_fill_circle(x + 40, y, 24, FIG_C_PRIMARY_CONTAINER, a);
        fig_icon(FIG_I_PLAY, x + 40, y, 28, FIG_C_ON_PRIMARY_CONTAINER, a);
        return;
    }
    // the OS's switch (docs/components.md, "Switch"), which an installed app has to draw itself
    int lit = on > 0.5f;
    fig_fill_rrect(x, y - 22, 64, 44, 22, lit ? FIG_C_PRIMARY : FIG_C_OUTLINE, a);
    if (!lit) fig_fill_rrect(x + 4, y - 18, 56, 36, 18, FIG_C_SURFACE_CONTAINER, 1);
    float th = 12 + 6 * on, tx = x + 22 + 20 * on;
    fig_fill_circle(tx, y, th, lit ? FIG_C_PRIMARY_CONTAINER : FIG_C_OUTLINE, a);
    if (lit) fig_icon(FIG_I_CHECK, tx, y, 24, FIG_C_PRIMARY, a);
}
FIG_EXPORT(list_tap) void list_tap(int i)
{
    if (held || i < 1 || i > count) return;
    const device_t *d = &D[i - 1];
    if (d->kind == 's' || !d->available) return;
    if (command(i - 1, d->kind == 'r' ? W_RUN : shown_on(d) ? W_OFF : W_ON)) fig_sfx(FIG_SFX_CLICK);
}
FIG_EXPORT(press) void press(float x, float y, int down)
{
    (void)x; (void)y;
    if (down) { downAt = fig_now(); downRow = -1; held = 0; } else downAt = 0;
}

FIG_EXPORT(enter) void enter(void)
{
    if (!C.magic) {
        if (fig_store_get(FIG_S("config"), &C, sizeof C) != sizeof C || C.magic != MAGIC) C = (config_t){ .magic = MAGIC };
        for (int k = 0; k < KEYS; k++) if (C.n[k] < 0 || C.n[k] > LIST_MAX) C.n[k] = 0;
        read_config();
    }
    dial = -1; downAt = 0; held = 0;
    fig_swipe_content(0);
    start();
    build(0);
}
FIG_EXPORT(step) void step(float dt)
{
    uint8_t m[FIG_PHONE_MSG];
    for (int k = 0, n; k < 4 && (n = fig_phone_recv(m, sizeof m)) > 0; k++) take(m, n);
    double t = fig_now();
    if (dial >= 0) {
        if (status != READY) dial_close();
        else if (moved && t - movedAt >= (D[dial].kind == 'a' ? 1.0 : 0.4)) dial_send();   // (an air conditioner beeps at each)
        else if (!moved && !D[dial].want) value = now_value(&D[dial]);
    }
    if (dial < 0 && downAt && downRow >= 0 && t - downAt >= HOLD) {
        held = 1; downAt = 0;                                   // (without a dial too: a hold never switches anything)
        if (has_dial(&D[downRow])) {
            fig_vibrate(30, 0.5f);
            row_top = downRow;                                  // the row over it, so its own is where it was, or near
            dial_open(downRow);
        }
    }
    if (out_part < out_parts) send_parts();
    else if (t >= next) ask();
    float k = dt * 14 > 1 ? 1 : dt * 14;
    for (int i = 0; i < count; i++) { float to = shown_on(&D[i]) ? 1 : 0, g = to - D[i].sw; D[i].sw = fabsf(g) < 0.01f ? to : D[i].sw + g * k; }
    if (dial >= 0) { float to = part_of(value), g = to - arc_v; arc_v = fabsf(g) < 0.002f ? to : arc_v + g * k; }
}

FIG_EXPORT(draw) void draw(void)
{
    if (dial >= 0) {
        const device_t *d = &D[dial];
        char b[16];
        int climate = d->kind == 'a', n = put_tenths(b, 0, value);
        const char *what = climate ? !strcmp(d->reading, "Off") ? "On" : d->reading : "Brightness";
        fig_arc(233, 233, 216, 18, 140, 400, FIG_C_TRACK, 1);
        if (arc_v > 0) fig_arc(233, 233, 216, 18, 140, 140 + 260 * arc_v, FIG_C_SEED, 1);
        fig_text_box(FIG_T_TITLE_MEDIUM, d->name, len(d->name), 93, 84, 280, 2, FIG_ALIGN_CENTER, FIG_C_ON_SURFACE, 1);
        fig_text(FIG_T_NUMERAL_LARGE, b, put(b, n, climate ? "\u00B0" : "%"), 233, 222, FIG_ALIGN_MIDDLE, FIG_C_ON_SURFACE, 1);
        fig_text_box(FIG_T_BODY_MEDIUM, what, len(what), 83, 286, 300, 1, FIG_ALIGN_CENTER, FIG_C_ON_SURFACE_VARIANT, 1);
        return;
    }
    if (count && (known || status == WAITING)) return;          // (the list is the OS's to draw)
    const char *const *s = SAY[status];
    int icon = status == WAITING ? FIG_I_TIMELAPSE : status == SETUP || status == NO_DEVICES ? FIG_I_SETTINGS
             : status == ASK || status == DENIED || status == REFUSED ? FIG_I_LOCK : FIG_I_REFRESH;
    fig_fill_circle(233, 136, 36, FIG_C_PRIMARY_CONTAINER, 1);
    fig_icon(icon, 233, 136, 40, FIG_C_ON_PRIMARY_CONTAINER, 1);
    fig_text(FIG_T_TITLE_MEDIUM, s[0], len(s[0]), 233, 212, FIG_ALIGN_MIDDLE, FIG_C_ON_SURFACE, 1);
    fig_text_box(FIG_T_BODY_MEDIUM, s[1], len(s[1]), 63, 238, 340, 3, FIG_ALIGN_CENTER, FIG_C_ON_SURFACE_VARIANT, 1);
}
FIG_EXPORT(edge_tap) void edge_tap(void) { if (dial >= 0) dial_close(); else start(); }
FIG_EXPORT(rotary) int rotary(int detents)
{
    if (dial < 0) return 0;                                     // (the list's)
    turn(detents);
    return 1;
}
FIG_EXPORT(drag) int drag(int phase, int axis, float dx, float dy, float v)
{
    static float at;                                            // the finger's place at the last step
    static int back;
    (void)v;
    if (dial < 0) return 0;
    if (phase == FIG_DRAG_BEGIN) { at = 0; back = axis == 0; return 1; }
    if (back) { if (phase == FIG_DRAG_END && dx > 80) dial_close(); return 1; }
    int n = (int)((at - dy) / 20);                              // up is more, a step for each 20 px
    at -= (float)n * 20;
    if (n) turn(n);
    return 1;
}
