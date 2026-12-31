#define FIG_APP_NATIVE
#include "vela.c"
#include <assert.h>
#include <stdio.h>

static double time_s;
static int buzzes, awake, sent;
static uint8_t request[128];
double fig_now(void) { return time_s; }
int fig_clock(void) { return 86399; }
int fig_phone_send(const void *m, int n) {
    memcpy(request, m, n);
    sent = n;
    return FIG_OK;
}
int fig_phone_recv(void *m, int cap) { return 0; }
void fig_keep_on(int on) { awake = on; }
void fig_vibrate(int ms, float strength) { buzzes++; }
void fig_fill_rrect(float x, float y, float w, float h, float r, int c, float a) {}
void fig_fill_circle(float x, float y, float r, int c, float a) {
    // No opaque disc over the current fix, even when the next turn is here.
    if (live && (nav.flags & ACTIVE) && !(nav.flags & ARRIVED))
        assert(hypotf(x - 233, y - 266) > r);
}
void fig_line(float x, float y, float xx, float yy, float w, int c, float a) {}
void fig_arc(float x, float y, float r, float w, float d, float e, int c, float a) {}
void fig_icon(int i, float x, float y, float s, int c, float a) {
    assert(i != FIG_I_CENTER);
}
float fig_text_width(int t, const char *s, int n) { return n * 20; }
static int countdowns;
float fig_text(int t, const char *s, int n, float x, float y, int align, int c, float a) {
    if (y == 348 && live && nav.turn == 6) {
        assert(t == FIG_T_NUMERAL_MEDIUM && x - fig_text_width(t, s, n) / 2 == 181);
        countdowns++;
    }
    return 0;
}

static int seq = 254;
static void packet(char kind, const uint8_t *body, int n) {
    uint8_t b[128] = "R1AV\0\0\1n1";
    b[9] = kind;
    b[10] = seq++;
    memcpy(b + 11, body, n);
    receive(b, n + 11, time_s);
}
int main(void) {
    enter();
    step(0);
    draw();
    assert(sent == 8 && !memcmp(request, "R1QV\xf6n1Q", 8));
    uint8_t state_bytes[24] = {SNAPSHOT};
    packet('P', (uint8_t[]){3, 0}, 2);
    packet('S', state_bytes, 24);
    assert(synced);
    tap(233, 291);
    assert(sent == 9 && !memcmp(request, "R1QV\xf6n1A\2", 9));
    packet('B', (uint8_t[]){2, 2, 0, 3}, 4);
    packet('R', (uint8_t[]){2, 0, 0, 2, 0, 0, 0, 0, 255, 255, 0, 0}, 12);
    packet('E', (uint8_t[]){2, 2, 0}, 3);
    assert(synced && length == 2 && total == 3 && routes[route][1].x == -3);
    packet('B', (uint8_t[]){3, 2, 0, 1}, 4);
    packet('R', (uint8_t[]){3, 0, 0, 2}, 4);
    assert(!synced && total == 3);
    packet('G', (uint8_t[9]){1}, 9);
    packet('H', (uint8_t[]){1, 2, 1, 0, 0, 0, 0, 2, 0, 3, 0}, 11);
    packet('J', (uint8_t[]){1, 1, 0, 2, 0}, 5);
    assert(streets[roads].points == 2);
    state_bytes[0] = SNAPSHOT | ACTIVE | FIX;
    state_bytes[1] = 6;
    state_bytes[2] = 245;
    packet('S', state_bytes, 24);
    step(0);
    draw();
    assert(awake && buzzes == 1 && rotary(1) && zoom == 4);
    assert(turn_side(6) == 1 && turn_side(3) == -1 && turn_side(1) == 0);
    assert(sign_overlap((Point){233, 220}, (Point){455, 220}, 395));
    assert(!sign_overlap((Point){233, 220}, (Point){455, 220}, 71));
    assert(sign_overlap((Point){233, 220}, (Point){10, 220}, 71));
    assert(segment((Point){233, 470}, (Point){233, -10}, 14, ACCENT, 1) == 5);
    assert(segment((Point){233, -10}, (Point){233, 470}, 14, ACCENT, 1) == 5);
    assert(segment((Point){0, 45}, (Point){400, 45}, 3, FG, 1) == 1);
    countdowns = 0;
    for (int m = 9; m <= 100; m++) {
        nav.distance = m;
        draw();
    }
    assert(countdowns == 92);
    nav.distance = 245;
    time_s = .25;
    step(0);
    assert(buzzes == 2);
    state_bytes[2] = 39;
    packet('S', state_bytes, 24);
    packet('S', state_bytes, 24);
    assert(buzzes == 3);
    time_s = 1;
    step(0);
    assert(request[7] == 'U');
    seq++;
    packet('S', state_bytes, 24);
    assert(!synced);
    state_bytes[0] |= ARRIVED;
    packet('S', state_bytes, 24);
    step(0);
    assert(!awake && buzzes == 4);
    time_s = 8;
    step(0);
    assert(!live && !length && request[7] == 'Q');
    memset(state_bytes, 255, 24);
    state_bytes[0] = ACTIVE | IMPERIAL;
    packet('S', state_bytes, 24);
    draw();
    puts("Vela: OK");
}
