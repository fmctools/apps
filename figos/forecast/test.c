// What forecast.c makes of the phone's answers, the clock and the user's taps, on the computer: make test APP=forecast. A
// fake phone and clock.
#define FIG_APP_NATIVE
#include "forecast.c"
#include <assert.h>
#include <stdio.h>

static double T = 100;                                          // fig_now
static int date = 20261228, sec = 9 * 3600 + 40 * 60, h24, offline, asks, saves, own;
static uint8_t req[128];                                        // the last request
static int req_n;
static wx_t kept;
static char set[3][8];                                          // the settings: temp, wind, unsent
static char shown[16], bar[64];                                 // the face's value, the top bar's label
double fig_now(void) { return T; }
int fig_clock(void) { return sec; }
int fig_clock_24h(void) { return h24; }
int fig_date(void) { return date; }
int fig_phone_send(const void *m, int n) { if (offline) return FIG_ERR_OFFLINE; memcpy(req, m, (size_t)n); req_n = n; asks++; return FIG_OK; }
int fig_phone_recv(void *m, int cap) { (void)m; (void)cap; return 0; }
int fig_store_get(const char *k, int kn, void *b, int cap) { (void)k; (void)kn; if (!kept.magic) return FIG_ERR_NOT_FOUND; memcpy(b, &kept, (size_t)cap); return cap; }
int fig_store_put(const char *k, int kn, const void *v, int n) { (void)k; (void)kn; assert(n == sizeof kept && n <= 3968); memcpy(&kept, v, (size_t)n); saves++; return FIG_OK; }
static int slot(const char *k) { return k[0] == 't' ? 0 : k[0] == 'w' ? 1 : 2; }
int fig_setting_get(const char *k, int kn, char *o, int cap) { (void)kn; int n = LEN(set[slot(k)]); assert(n <= cap); memcpy(o, set[slot(k)], (size_t)n); return n ? n : -1; }
int fig_setting_set(const char *k, int kn, const char *v, int n) { (void)kn; assert(n < 8); memcpy(set[slot(k)], v, (size_t)n); set[slot(k)][n] = 0; return 1; }
int fig_weather_get(int *o, int bytes)                          // came at 9:00: 7 degrees, then 10, 11, 12 …
{
    assert(bytes == FIG_WEATHER_INTS * 4);
    if (!own) return FIG_ERR_NOT_FOUND;
    memset(o, 0, (size_t)bytes);
    o[FIG_W_TEMP] = 7; o[FIG_W_FIRST_HOUR] = 10;
    for (int i = 0; i < 24; i++) o[FIG_W_HOURS_AT + 2 * i] = 10 + i;
    o[FIG_W_DAYS_AT] = 3; o[FIG_W_DAYS_AT + 1] = 12;
    return FIG_OK;
}
int fig_weather_city(char *o, int cap) { if (!own) return -1; assert(cap > 6); memcpy(o, "Berlin", 6); return 6; }
void fig_top_bar(const char *l, int n, int i, int t) { (void)i; (void)t; assert(n <= 15); memcpy(bar, l, (size_t)n); bar[n] = 0; }
void fig_face_changed(void) { }
void fig_face_value(float v, float lo, float hi, double c, int i, const char *s, int n) { (void)c; (void)i; assert(lo <= v && v <= hi); memcpy(shown, s, (size_t)n); shown[n] = 0; }
void fig_edge_button(const char *l, int n, int i) { (void)l; (void)n; (void)i; }
void fig_menu_row(const char *l, int n, const char *s, int sn, int i) { (void)l; (void)n; (void)s; (void)sn; (void)i; }
void fig_list(const int *r, int n, int top) { (void)r; (void)top; assert(n <= 4 * MAX_ROWS); }
void fig_fill_circle(float x, float y, float r, int c, float a) { (void)x; (void)y; (void)r; (void)c; (void)a; }
void fig_fill_rrect(float x, float y, float w, float h, float r, int c, float a) { (void)x; (void)y; (void)w; (void)h; (void)r; (void)c; (void)a; }
void fig_line(float x, float y, float u, float v, float w, int c, float a) { (void)x; (void)y; (void)u; (void)v; (void)w; (void)c; (void)a; }
void fig_icon(int i, float x, float y, float s, int c, float a) { (void)i; (void)x; (void)y; (void)s; (void)c; (void)a; }
float fig_text(int t, const char *s, int n, float x, float y, int l, int c, float a) { (void)t; (void)s; (void)x; (void)y; (void)l; (void)c; (void)a; return 10.0f * n; }
float fig_text_width(int t, const char *s, int n) { (void)t; (void)s; return 10.0f * n; }
float fig_text_box(int t, const char *s, int n, float x, float y, float w, int m, int l, int c, float a) { (void)t; (void)s; (void)n; (void)x; (void)y; (void)w; (void)m; (void)l; (void)c; (void)a; return 30; }

// one record of the answer to what was asked last
static void rec(int st, int i, int total, const void *r, int n)
{
    uint8_t m[128] = { 'R', '1', 'A', req[3], (uint8_t)st, (uint8_t)i, (uint8_t)total };
    if (n) memcpy(m + 7, r, (size_t)n);
    take(m, 7 + n);
}
static void none(int st) { rec(st, 0, 0, NULL, 0); }
static void text(const char *s) { uint8_t h[2] = { (uint8_t)LEN(s), 0 }; rec(0, 1, 2, s, LEN(s)); rec(0, 0, 2, h, 2); step(0); }
static int asked_is(int method, const char *rest) { return req[4] == method && req_n == 5 + LEN(rest) && !memcmp(req + 5, rest, strlen(rest)); }
static void later(int s) { T += s; sec += s; while (sec >= 86400) { sec -= 86400; date++; } frame(0); step(0.03f); for (int i = 0; i < nrows; i++) list_row(i, 414, 88, 36, 0); draw(); }
static int is(int from, int temp) { now_t n = now(); return n.from == from && n.temp == temp; }
static const char *face_says(void) { face(); return shown; }

/// 4.2 degrees, cloudy, read 4 minutes ago; from `first` o'clock 5, 6, 7 …; two days, the first today. Last record first.
static void forecast_comes(int first)
{
    uint8_t c[] = { 0, 42, 0, 3, 5, 82, 4 }, h[2 + 3 * HOURS] = { 2, (uint8_t)first }, d0[] = { 1, 0, (uint8_t)-2, 6, 61, 80 }, d1[] = { 1, 1, (uint8_t)-9, 1, 71, 40 };
    assert(req[4] == 0x30 && req_n == 7 && req[5] == DAYS && req[6] == HOURS);
    for (int i = 0; i < HOURS; i++) { h[2 + 3 * i] = (uint8_t)(5 + i); h[3 + 3 * i] = 61; h[4 + 3 * i] = 128 | 30; }
    rec(0, 3, 4, d1, 6); rec(0, 3, 4, d1, 6); rec(0, 2, 4, d0, 6); rec(0, 1, 4, h, sizeof h);
    assert(todo >> WEATHER & 1);                                // (one is missing, and one came twice)
    rec(0, 0, 4, c, 7);
    step(0);
}
static void place_comes(const char *s) { uint8_t p[80] = { 0 }; assert(req[4] == 0x20 && req_n == 5); memcpy(p + 6, s, strlen(s)); rec(0, 0, 1, p, 6 + LEN(s)); step(0); }
static void open_app(void) { frame(0); enter(); step(0); }

int main(void)
{
    char b[48];
    // the words
    assert(days_of(1970, 1, 1) == 0 && days_of(2026, 12, 28) == 20815 && days_of(2028, 3, 1) - days_of(2028, 2, 28) == 2);
    fahrenheit = 0; assert(put_temp(b, 0, -4) == 3 && !memcmp(b, "0", 1) && put_temp(b, 0, -5) == 4 && !memcmp(b, "-1", 2));
    fahrenheit = 1; b[put_temp(b, 0, -400) - 2] = 0; assert(!strcmp(b, "-40")); fahrenheit = 0;
    wind = 1; b[put_wind(b, 0, 5)] = 0; assert(!strcmp(b, "18 km/h"));
    wind = 2; b[put_wind(b, 0, 17)] = 0; assert(!strcmp(b, "38 mph")); wind = 0;
    b[put_hour(b, 0)] = 0; assert(!strcmp(b, "12AM")); b[put_hour(b, 12)] = 0; assert(!strcmp(b, "12PM"));
    b[put_ago(b, 0, 59)] = 0; assert(!strcmp(b, "59 min ago")); b[put_ago(b, 0, 119)] = 0; assert(!strcmp(b, "1 h ago"));
    assert(cut("\u041C\u043E\u0441", 6, 5) == 4 && fits("San Francisco", 13) && fits("M\u00FCnchen", 8) && !fits("\u041C\u043E\u0441", 6) && !fits("Sixteen letters!", 16));

    // the first time: the user is asked on the phone, then says yes
    start();
    open_app();
    none(4); step(0);
    assert(status == ASK && now().from == NOTHING && asked_is(0x60, "temp"));
    none(0); step(0); assert(asked_is(0x60, "wind")); none(0); step(0);
    assert(!todo && !fahrenheit && !wind && !strcmp(face_says(), "--"));
    later(11); forecast_comes(9);
    assert(status == OK && saves == 1 && is(READING, 42) && now().lo == -2 && now().hi == 6 && !strcmp(face_says(), "4\u00B0"));
    place_comes("San Francisco");
    assert(!strcmp(bar, "San Francisco") && saves == 2 && !todo);

    // again every 15 minutes, and nothing in between
    int n = asks;
    later(REFRESH - 60); assert(asks == n);
    later(60); assert(asks == n + 1);
    none(3);                                                    // the phone has none now: the one it had stays
    assert(status == UNAVAILABLE && is(READING, 42) && kept.temp == 42);
    later(301); { uint8_t x[] = { 9, 0 }; rec(0, 0, 1, x, 2); } // an answer with nothing in it is no forecast either
    assert(status == UNAVAILABLE && is(READING, 42));

    // it grows old: this hour's own entry (9:00 was 5 degrees), then nothing
    offline = 1;
    later(3600 + 1800);
    assert(sec / 3600 == 11 && is(FORECAST, 70) && now().night && status == SILENT);
    later(10 * 3600);
    assert(sec / 3600 == 21 && is(FORECAST, 170));
    later(3600);
    assert(now().from == NOTHING && !strcmp(face_says(), "--"));
    own = 1; clock_read();                                      // the watch's own from 9:00: 22:00 is the 13th hour's
    assert(is(WATCH, 220) && now().lo == 3 && now().code == -1);
    build(); assert(!strcmp(bar, "Berlin"));
    own = 0; clock_read();

    // a forecast over midnight: the second day's low and high are today's; the clock set back: not shown
    offline = 0; sec = 23 * 3600 + 1800; open_app(); forecast_comes(0);    // (its first hour is the next one)
    assert(is(READING, 42) && this_hour() == -1);
    offline = 1; later(3600 * 2);
    assert(is(FORECAST, 60) && now().lo == -9 && now().hi == 1);
    date -= 2; clock_read(); assert(now().from == NOTHING); date += 2; clock_read();

    // the units: set on the phone, then on the watch away from it, which is sent before the phone's are read
    offline = 0; take((const uint8_t *)"R1C", 3); step(0);
    if (req[4] == 0x30) { forecast_comes(1); }
    assert(asked_is(0x60, "temp")); text("f"); assert(asked_is(0x60, "wind")); text("kmh");
    assert(fahrenheit && wind == 1 && !strcmp(set[0], "1") && !strcmp(set[1], "1") && !strcmp(face_says(), "40\u00B0"));
    none(2); step(0); assert(!C.place[0] && !strcmp(bar, "Weather"));      // the location refused: no name
    offline = 1; menu_pick(0, 0); menu_pick(1, 2); step(0);
    assert(!fahrenheit && wind == 2 && unsent == 3);
    offline = 0; start(); open_app();
    assert(unsent == 3 && req[4] == 0x61 && req[5] == 0 && req[6] == 1 && req[7] == 4 && !memcmp(req + 8, "tempc", 5) && req_n == 13);
    none(0); step(0); assert(!memcmp(req + 8, "windmph", 7) && req_n == 15);
    none(0); step(0); assert(!unsent && req[4] == 0x30);

    // a Companion that knows no hours is asked for the days only; one that doesn't answer is asked less and less
    none(1); step(0); assert(req[4] == 0x30 && req_n == 6);
    n = asks;
    for (int i = 0; i < 600; i++) later(1);
    assert(asks - n <= 9 && status == SILENT);
    // anything at all: no crash
    uint32_t r = 1;
    for (int i = 0; i < 200000; i++) {
        uint8_t m[128];
        for (int k = 0; k < 128; k++) m[k] = (uint8_t)((r = r * 1103515245 + 12345) >> 16);
        memcpy(m, "R1A", 3); m[3] = id; m[4] = 0; m[5] %= 3; m[6] = 1 + m[6] % 3; m[7] %= 4;
        if (!todo) { open_app(); }
        take(m, 3 + m[9] % 126);
        step(0);
        if (i % 50 == 0) later(m[10]);
    }
    puts("forecast: ok");
    return 0;
}
