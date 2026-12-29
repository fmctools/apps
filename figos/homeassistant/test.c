// What homeassistant.c does with the phone's answers and the user's taps, on the computer: make test APP=homeassistant. A
// fake phone and clock.
#define FIG_APP_NATIVE
#include "homeassistant.c"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

static double T = 100;                                          // fig_now
static char req[4096];                                          // the joined payload of the last request
static int req_n, method, asks, busy, offline, confirmed = -1, saves;
static uint8_t rid;
static config_t kept;
double fig_now(void) { return T; }
int fig_phone_send(const void *v, int n)
{
    const uint8_t *m = v;
    if (busy) { busy--; return FIG_ERR_BUSY; }
    if (offline) return FIG_ERR_OFFLINE;
    assert(n <= FIG_PHONE_MSG && !memcmp(m, "R1Q", 3) && m[3]);
    int web_ = m[4] == 0x41, at = web_ ? 7 : 5;
    if (!web_ || m[5] == 0) { req_n = 0; rid = m[3]; method = m[4]; }
    else assert(m[3] == rid && m[4] == method);
    memcpy(req + req_n, m + at, (size_t)(n - at)); req_n += n - at;
    if (!web_ || m[5] == m[6] - 1) asks++;
    assert(!web_ || (m[6] <= PARTS && req_n == (m[5] == m[6] - 1 ? req_n : (m[5] + 1) * RECORD)));
    return FIG_OK;
}
int fig_phone_recv(void *m, int cap) { (void)m; (void)cap; return 0; }
int fig_store_get(const char *k, int kn, void *b, int cap) { (void)k; (void)kn; if (!kept.magic) return FIG_ERR_NOT_FOUND; memcpy(b, &kept, (size_t)cap); return (int)sizeof kept; }
int fig_store_put(const char *k, int kn, const void *v, int n) { (void)k; (void)kn; assert(n == sizeof kept && n <= 3968); memcpy(&kept, v, (size_t)n); saves++; return FIG_OK; }
void fig_edge_button(const char *l, int n, int i) { (void)l; (void)n; (void)i; }
void fig_sfx(int k) { (void)k; }
void fig_vibrate(int ms, float s) { (void)ms; (void)s; }
void fig_swipe_content(int on) { (void)on; }
void fig_confirm(int ok, const char *s, int n) { (void)s; (void)n; confirmed = ok; }
void fig_list(const int *r, int n, int top) { (void)r; (void)top; assert(n <= 4 * (DEVICES + 1)); }
void fig_fill_circle(float x, float y, float r, int c, float a) { (void)x; (void)y; (void)r; (void)c; (void)a; }
void fig_fill_rrect(float x, float y, float w, float h, float r, int c, float a) { (void)x; (void)y; (void)w; (void)h; (void)r; (void)c; (void)a; }
void fig_arc(float x, float y, float r, float w, float d, float e, int c, float a) { (void)x; (void)y; (void)r; (void)w; (void)d; (void)e; (void)c; (void)a; }
void fig_icon(int i, float x, float y, float s, int c, float a) { (void)i; (void)x; (void)y; (void)s; (void)c; (void)a; }
float fig_text(int t, const char *s, int n, float x, float y, int l, int c, float a) { (void)t; (void)s; (void)n; (void)x; (void)y; (void)l; (void)c; (void)a; return 0; }
float fig_text_box(int t, const char *s, int n, float x, float y, float w, int m, int l, int c, float a) { (void)t; (void)s; (void)n; (void)x; (void)y; (void)w; (void)m; (void)l; (void)c; (void)a; return 30; }

/// The phone's answer to what was asked last, its records last to first (any order will do).
static void reply(int st, const void *head, int hn, const char *b, int n)
{
    int total = st || !hn ? 0 : 1 + (n + RECORD - 1) / RECORD;
    uint8_t to = rid;
    for (int i = total ? total - 1 : 0; i >= 0; i--) {
        uint8_t m[128] = { 'R', '1', 'A', to, (uint8_t)st, (uint8_t)i, (uint8_t)total };
        int at = (i - 1) * RECORD, k = !total ? 0 : !i ? hn : n - at > RECORD ? RECORD : n - at;
        if (k) memcpy(m + 7, i ? (const void *)(b + at) : head, (size_t)k);
        take(m, 7 + k);
    }
}
static void refuse(int st) { reply(st, NULL, 0, NULL, 0); step(0); }
static void stored(const char *v) { int n = len(v); uint8_t h[] = { (uint8_t)n, (uint8_t)(n >> 8) }; reply(0, h, n ? 2 : 0, v, n); step(0); }
static void http(int c, const char *b) { int n = len(b); uint8_t h[] = { (uint8_t)c, (uint8_t)(c >> 8), (uint8_t)n, (uint8_t)(n >> 8) }; reply(0, h, 4, b, n); step(0); }
static int asked_key(const char *k) { return method == 0x60 && req_n == len(k) && !memcmp(req, k, strlen(k)); }
/// The request is a POST of `body` (its start) to the address and `path`.
static int posted(const char *path, const char *with)
{
    int u = C.n[K_URL], n = (uint8_t)req[1];
    return method == 0x41 && req[0] == 1 && n == u + len(path) && !memcmp(req + 2, C.s[K_URL], (size_t)u) && !memcmp(req + 2 + u, path, strlen(path))
        && starts(req + 2 + n, req_n - 2 - n, with);
}
static int says(const device_t *d, const char *t) { char b[ID_MAX + 32]; return line(d, b) == len(t) && !memcmp(b, t, strlen(t)); }
static void settings(const char *u, const char *a, const char *b)
{
    assert(asked_key("url")); stored(u);
    assert(asked_key("list1")); stored(a);
    assert(asked_key("list2")); stored(b);
}
static void after_s(double s) { T += s; step(0.03f); }
static void open_app(void) { enter(); step(0); }

static const char URL[] = "https://ha.example:8123", L1[] = "d|light.a|Lamp\nt|switch.b|Plug\na16-30-0.5|climate.c|AC",
                  L2[] = "r|button.d|Bell\nc|cover.e|Blinds\ns|sensor.f|Outside\nr|scene.g|", STATES[] = "49.8|on\nNone|off\n21.5|cool\nNone|unknown\nNone|closed\nNone|21.5 \u00B0C\nNone|unknown";
static void ready(void)                                         // opened with everything set up, the states in
{
    open_app();
    assert(posted("/api/template", "{\"template\":\"{% for e in ['light.a','switch.b','climate.c','button.d','cover.e','sensor.f','scene.g'] %}{{("));
    http(200, STATES);
    settings(URL, L1, L2);
    assert(status == READY && known);
}

int main(void)
{
    // the first time: nothing on the phone, then an address, then the devices
    open_app();
    settings("", "", "");
    assert(status == SETUP && !saves);
    after_s(AGAIN);
    settings(URL, "", "");
    assert(status == NO_DEVICES && saves == 1);
    take((const uint8_t *)"R1C", 3); step(0);                   // saved on the settings page: asked at once
    settings(URL, L1, L2);
    assert(status == WAITING && count == 7 && saves == 2 && says(&D[0], "\u2026"));
    http(200, STATES);
    assert(status == READY && D[0].level == 50 && says(&D[0], "50%") && says(&D[1], "Off") && says(&D[2], "Cool, 21.5\u00B0")
        && says(&D[3], "Tap to run") && says(&D[4], "Closed") && says(&D[5], "21.5 \u00B0C") && !strcmp(D[6].name, "scene.g") && D[6].available);

    // again every 15 s, and nothing in between; opened again: the states first, and the same settings aren't written
    int n = asks;
    after_s(REFRESH - 1); assert(asks == n);
    after_s(1.1); assert(asks == n + 1 && posted("/api/template", ""));
    http(200, STATES);
    ready();
    assert(saves == 2);

    // taps: each its service, one at a time in the list's order, none lost; then the states
    static const struct { int row; const char *path, *body; } TAPS[] = {
        { 1, "/api/services/homeassistant/turn_off", "{\"entity_id\":\"light.a\"}" }, { 2, "/api/services/homeassistant/turn_on", "{\"entity_id\":\"switch.b\"}" },
        { 3, "/api/services/homeassistant/turn_off", "{\"entity_id\":\"climate.c\"}" }, { 4, "/api/services/button/press", "{\"entity_id\":\"button.d\"}" },
        { 5, "/api/services/cover/open_cover", "{\"entity_id\":\"cover.e\"}" }, { 7, "/api/services/homeassistant/turn_on", "{\"entity_id\":\"scene.g\"}" } };
    list_tap(0); list_tap(6); list_tap(8);                      // the title, a sensor, nothing
    for (int i = 0; i < 6; i++) list_tap(TAPS[i].row);
    assert(!shown_on(&D[0]) && shown_on(&D[1]) && says(&D[2], "Turning off\u2026") && says(&D[3], "Running\u2026"));
    step(0);
    for (int i = 0; i < 6; i++) { n = asks; step(0); assert(asks == n && posted(TAPS[i].path, TAPS[i].body)); http(200, "[]"); }
    assert(!D[0].on && D[1].on && !D[2].on && D[4].on && confirmed == 1);
    n = asks; after_s(SETTLE + 0.01); assert(asks == n + 1 && posted("/api/template", ""));
    http(200, STATES);

    // refused, or more changed states than the phone sends on (it ran); a change of mind goes after the command
    list_tap(2); step(0); http(500, ""); assert(!shown_on(&D[1]) && confirmed == 0);
    http(200, STATES);
    list_tap(2); step(0); refuse(5); assert(D[1].on);
    list_tap(2); step(0); list_tap(2); http(200, "[]"); assert(D[1].want == W_ON && posted("/api/services/homeassistant/turn_on", "")); http(200, "[]");
    after_s(1); http(200, STATES);

    // held: the lamp's dial, by the crown and a finger, sent when it rests; 0 is off. The lift afterwards is no tap
    press(0, 0, 1); list_row(1, 414, 104, 36, 1); after_s(HOLD);
    assert(dial == 0 && value == 500);
    press(0, 0, 0); n = asks;
    rotary(1); rotary(2); assert(value == 650); after_s(0.3); assert(asks == n);
    after_s(0.2); assert(posted("/api/services/light/turn_on", "{\"entity_id\":\"light.a\",\"brightness_pct\":65}"));
    http(200, "[]"); step(0); assert(value == 650 && says(&D[0], "65%"));
    drag(FIG_DRAG_BEGIN, 1, 0, 0, 0); drag(FIG_DRAG_MOVE, 1, 0, 400, 0); drag(FIG_DRAG_END, 1, 0, 400, 0);
    assert(value == 0); draw(); edge_tap(); step(0);
    assert(dial < 0 && posted("/api/services/homeassistant/turn_off", "")); http(200, "[]");
    after_s(1); http(200, STATES);

    // a temperature stays in the device's range and steps
    press(0, 0, 1); list_row(3, 414, 104, 36, 1); after_s(HOLD); press(0, 0, 0);
    rotary(1); assert(value == 220); rotary(-1); assert(value == 215); rotary(99); assert(value == 300); rotary(-99); assert(value == 160); rotary(13);
    drag(FIG_DRAG_BEGIN, 0, 0, 0, 0); drag(FIG_DRAG_END, 0, 120, 0, 0); step(0);   // a swipe to the right: the list
    assert(dial < 0 && posted("/api/services/climate/set_temperature", "{\"entity_id\":\"climate.c\",\"temperature\":22.5}")); http(200, "[]");
    // held without a dial (it's off): nothing opens, nothing is switched
    press(0, 0, 1); press(0, 0, 0); list_tap(3); step(0); http(200, "[]"); assert(!D[2].on);
    press(0, 0, 1); list_row(3, 414, 104, 36, 1); after_s(HOLD); press(0, 0, 0); list_tap(3);
    assert(dial < 0 && !D[2].want);
    press(0, 0, 1); press(0, 0, 0);

    // a phone that doesn't answer: the taps are forgotten, and it's asked again
    ready(); list_tap(1); list_tap(2); step(0); n = asks;
    after_s(WEB - 1); assert(asks == n && D[1].want);
    after_s(1.1); assert(status == SILENT && !D[0].want && !D[1].want && asks == n + 1);
    list_tap(1); assert(!D[0].want);
    http(200, STATES); assert(status == READY);
    // no phone at all, then a full queue
    offline = 1; open_app(); after_s(WEB + 0.1); assert(status == SILENT); offline = 0;
    busy = 3; open_app(); for (int i = 0; i < 6; i++) step(0);
    assert(posted("/api/template", "{\"template\"")); http(200, STATES); settings(URL, L1, L2); assert(status == READY);

    // errors say what to do, and it starts over from the settings
    static const struct { int st, code; const char *body; int want; } ENDS[] = { { 4, 0, "", ASK }, { 2, 0, "", DENIED }, { 3, 0, "", UNREACHABLE }, { 5, 0, "", FAILED },
        { 0, 401, "", REFUSED }, { 0, 403, "", REFUSED }, { 0, 500, "", FAILED }, { 0, 200, "<html>|on", FAILED }, { 0, 200, "{\"a\"|1", FAILED }, { 0, 200, "None|on", FAILED } };
    for (int i = 0; i < 10; i++) {
        open_app(); assert(posted("/api/template", ""));
        if (ENDS[i].st) refuse(ENDS[i].st); else http(ENDS[i].code, ENDS[i].body);
        assert(status == ENDS[i].want && count == 7); draw(); list_row(0, 320, 124, 0, 0);
        after_s(ASK_AGAIN); assert(asked_key("url"));
    }

    // lines that aren't a device, addresses that aren't one
    static const char *const BAD[] = { "", "|", "t|", "t|light.a", "x|light.a|A", "tt|light.a|A", "t|light|A", "t|light.a.b|A", "t|.a|A", "t|light.|A", "t|light.a'|A", "t|Light.a|A",
        "a|climate.a|A", "a16-30|climate.a|A", "a30-16-1|climate.a|A", "a16-30-0|climate.a|A", "a16-30-9|climate.a|A", "a16-999-1|climate.a|A", "a-16-30-1|climate.a|A" };
    device_t d;
    for (int i = 0; i < (int)(sizeof BAD / sizeof *BAD); i++) assert(!parse_device(BAD[i], len(BAD[i]), &d));
    assert(parse_device("t|light.a|a|b", 13, &d) && !strcmp(d.name, "a|b"));
    static const char LONG[] = "t|light.a|\u0431\u0431\u0431\u0431\u0431\u0431\u0431\u0431\u0431\u0431\u0431\u0431\u0431x";
    assert(parse_device(LONG, len(LONG), &d) && len(d.name) == NAME_MAX);
    static const char *const URLS[] = { "", "https://", "http://ha.example", "https://ha/x", "https://a b", "https://a'b", "https://a@b", "https://a\"" };
    for (int i = 0; i < 8; i++) assert(!url_ok(URLS[i], len(URLS[i])));

    // the longest settings the page writes: the request still fits
    char big[LIST_MAX + 1] = "", url[URL_MAX + 1], l[128];
    memset(url, 'a', URL_MAX); memcpy(url, "https://", 8); url[URL_MAX] = 0;
    for (int i = 0; i < 5; i++) { snprintf(l, sizeof l, "%sa45-95-0.5|climate.%0*d|%024d", i ? "\n" : "", ID_MAX - 8, i, i); strcat(big, l); }
    open_app(); http(200, STATES); settings(url, big, big);
    assert(count == DEVICES && posted("/api/template", "{\"template\"") && req[req_n - 1] == '}' && req_n <= PARTS * RECORD);
    // its largest answer
    char *all = malloc(BODY_MAX + 1); int k = 0;
    for (int i = 0; i < DEVICES; i++) { memset(all + k, 'x', 200); memcpy(all + k, "None|", 5); k += 200; if (i < DEVICES - 1) all[k++] = '\n'; }
    all[k] = 0; http(200, all); assert(status == READY && len(D[9].reading) == ID_MAX);
    free(all);

    // records that lie: past the end, too many, too short, another request's; states cut anywhere
    after_s(REFRESH);
    for (int i = 0; i < 256; i++) for (int j = 0; j < 4; j++) {
        uint8_t m[128] = { 'R', '1', 'A', rid, 0, (uint8_t)i, (uint8_t)(i + j) };
        take(m, j == 3 ? 128 : 7 + j);
        if (!open_) { after_s(REFRESH); }
    }
    kept = (config_t){ 0 }; C.magic = 0; open_app(); settings(URL, L1, L2);
    for (int cut = 0; cut < len(STATES); cut++) {
        char *p = malloc((size_t)cut + 1);                      // (its own block: a read past it is the sanitizer's)
        memcpy(p, STATES, (size_t)cut);
        assert(!read_states(p, cut) || cut >= len(STATES) - 7);
        free(p);
    }
    puts("homeassistant: ok");
    return 0;
}
