// Vela's n1 protocol (apps/vela-nav/src/proto.rs) inside figOS phone-service records.
#include "figos_app.h"
#include <stdint.h>
#include <math.h>
#include <string.h>

FIG_APP("vela", "Vela Nav", "54EAC7", "play");
#ifndef FIG_APP_NATIVE
FIG_ICON("vela.icon");
#endif

enum { ACTIVE = 1, ARRIVED = 2, IMPERIAL = 8, FIX = 16, CLOCK24 = 32, SNAPSHOT = 64 };
enum { FG = FIG_C_ON_SURFACE, BG = FIG_C_BACKGROUND, MUTED = FIG_C_ON_SURFACE_VARIANT, ACCENT = FIG_C_SEED };
typedef struct {
    float x, y;
} Point;
typedef struct {
    Point origin;
    int lines, points;
    uint8_t count[240], major[240];
    int16_t xy[1200][2];
} Streets;
typedef struct {
    int flags, turn, distance, after, after_m, left, seconds, limit, progress;
    Point pos;
    float heading;
} Drive;

static Drive nav;
static Point routes[2][512];
static Streets streets[2];
static int route, length, route_id, expected, got, scale, frame_id, next_frame;
static int roads, roads_id, zoom = 3;
static float total;
static char road[101];
static int places, status, last_seq, synced, live, soon, near_turn, arrived;
static double last_state, poll_at, second_buzz, pending;
static Point center, from;
static float angle, start_angle;
static double moved;

static int word(const uint8_t *p) { return p[0] + 256 * p[1]; }
static int32_t coord(const uint8_t *p) { return (int32_t)(word(p) | ((uint32_t)word(p + 2) << 16)); }
static float distance(Point a, Point b) {
    float x = a.x - b.x, y = a.y - b.y;
    return sqrtf(x * x + y * y);
}
static void clear_map(void) {
    length = 0;
    route_id = roads_id = frame_id = -1;
    streets[roads].lines = 0;
    total = 0;
}
static void cue(Drive d, double now) {
    if (!(d.flags & ACTIVE)) {
        soon = near_turn = arrived = second_buzz = 0;
        return;
    }
    if (d.turn != nav.turn || d.distance > nav.distance + 60)
        soon = near_turn = 0;
    int done = (d.flags & ARRIVED) || (d.turn == 13 && d.distance <= 40);
    if (done) {
        if (!arrived)
            fig_vibrate(480, 1);
        second_buzz = 0;
    } else if (d.turn == 12) {
        if (nav.turn != 12)
            fig_vibrate(350, 1);
    } else if (d.turn >= 2 && d.turn <= 13) {
        if (d.distance <= 40 && !near_turn) {
            near_turn = soon = 1;
            second_buzz = 0;
            fig_vibrate(260, 1);
        } else if (d.distance <= 250 && !soon) {
            soon = 1;
            fig_vibrate(100, .85f);
            second_buzz = now + .22;
        }
    }
    arrived = done;
}
static void state(const uint8_t *p, double now) {
    Drive d = {p[0],
               p[1],
               word(p + 2),
               p[4],
               word(p + 5),
               word(p + 7) * 10,
               word(p + 9),
               p[11],
               word(p + 22),
               {coord(p + 12), coord(p + 16)},
               word(p + 20) * .0000958738f};
    if (!(d.flags & ACTIVE))
        clear_map();
    if (!live || !(nav.flags & ACTIVE) || distance(center, d.pos) > 150) {
        center = d.pos;
        angle = d.heading;
    }
    from = center;
    start_angle = angle;
    if (d.heading - angle > 3.141593f)
        start_angle += 6.283185f;
    if (d.heading - angle < -3.141593f)
        start_angle -= 6.283185f;
    moved = last_state = now;
    cue(d, now);
    nav = d;
    live = 1;
    pending = 0;
    if (d.flags & SNAPSHOT)
        synced = 1;
}

// Keep both geometries visible until each replacement is complete.
static int apply(char kind, const uint8_t *p, int n, double now) {
    Streets *s = &streets[!roads];
    switch (kind) {
    case 'S':
        if (n < 24)
            return 0;
        state(p, now);
        break;
    case 'P':
        if (n < 2)
            return 0;
        places = p[0] & 3;
        status = p[1];
        break;
    case 'T':
        if (n > 100)
            return 0;
        memcpy(road, p, n);
        road[n] = 0;
        break;
    case 'B':
        if (n < 4 || word(p + 1) > 512 || !p[3])
            return 0;
        route_id = p[0];
        expected = word(p + 1);
        scale = p[3];
        got = 0;
        next_frame = n >= 6 ? word(p + 4) : -1;
        break;
    case 'R':
        if (n < 4 || route_id != p[0] || word(p + 1) != got || got + p[3] > expected || n != 4 + 4 * p[3])
            return 0;
        for (int i = 4; i < n; i += 4)
            routes[!route][got++] = (Point){(int16_t)word(p + i) * scale, (int16_t)word(p + i + 2) * scale};
        break;
    case 'E':
        if (n < 3 || route_id != p[0] || got != expected || got != word(p + 1))
            return 0;
        if (next_frame < 0 || frame_id != next_frame) {
            streets[roads].lines = 0;
            roads_id = -1;
        }
        frame_id = next_frame;
        route_id = -1;
        route = !route;
        length = got;
        total = 0;
        for (int i = 1; i < length; i++)
            total += distance(routes[route][i - 1], routes[route][i]);
        break;
    case 'G':
        if (n < 9)
            return 0;
        roads_id = p[0];
        s->lines = s->points = 0;
        s->origin = (Point){coord(p + 1), coord(p + 5)};
        break;
    case 'H':
        if (n < 2 || roads_id != p[0])
            return 0;
        for (int at = 1; at < n;) {
            int k = p[at++];
            if (k < 2 || k > 30 || at + 1 + 4 * k > n || s->lines >= 240 || s->points + k > 1200)
                return 0;
            s->count[s->lines] = k;
            s->major[s->lines++] = p[at++] == 1;
            for (int i = 0; i < k; i++, at += 4) {
                s->xy[s->points][0] = (int16_t)word(p + at);
                s->xy[s->points++][1] = (int16_t)word(p + at + 2);
            }
        }
        break;
    case 'J':
        if (n < 5 || roads_id != p[0] || word(p + 1) != s->lines || word(p + 3) != s->points)
            return 0;
        roads = !roads;
        roads_id = -1;
        break;
    default:
        return 0;
    }
    return 1;
}
static void receive(const uint8_t *m, int n, double now) {
    if (n < 11 || n > 128 || memcmp(m, "R1AV\0\0\1n1", 9))
        return;
    int gap = last_seq >= 0 && m[10] != ((last_seq + 1) & 255);
    last_seq = m[10];
    if (gap)
        route_id = roads_id = -1;
    if (!apply(m[9], m + 11, n - 11, now)) {
        synced = 0;
        route_id = roads_id = -1;
    }
    if (gap)
        synced = 0;
}
static int ask(int action) {
    uint8_t msg[] = {'R', '1', 'Q', 'V', 0xf6, 'n', '1', action ? 'A' : synced ? 'U' : 'Q', action};
    return fig_phone_send(msg, action ? 9 : 8) == FIG_OK;
}
FIG_EXPORT(enter) void enter(void) {
    uint8_t m[128];
    for (int i = 0; i < 32 && fig_phone_recv(m, 128) > 0; i++) {
    }
    clear_map();
    nav = (Drive){0};
    live = synced = places = status = soon = near_turn = arrived = 0;
    last_seq = -1;
    road[0] = 0;
    poll_at = pending = second_buzz = 0;
    fig_keep_on(0);
}
FIG_EXPORT(step) void step(float dt) {
    double now = fig_now();
    uint8_t m[128];
    for (int i = 0; i < 12; i++) {
        int n = fig_phone_recv(m, sizeof m);
        if (n <= 0)
            break;
        receive(m, n, now);
    }
    if (live && now - last_state > 6) {
        live = synced = 0;
        clear_map();
        road[0] = 0;
    }
    if (now >= poll_at)
        poll_at = now + (ask(0) ? 1 : .5);
    if (second_buzz && now >= second_buzz) {
        if (now - second_buzz < .4)
            fig_vibrate(100, .85f);
        second_buzz = 0;
    }
    fig_keep_on(live && (nav.flags & ACTIVE) && !(nav.flags & ARRIVED));
    float t = fminf(1, (now - moved) / .85);
    center = (Point){from.x + (nav.pos.x - from.x) * t, from.y + (nav.pos.y - from.y) * t};
    angle = start_angle + (nav.heading - start_angle) * t;
}
FIG_EXPORT(rotary) int rotary(int d) {
    if (!live || !(nav.flags & ACTIVE))
        return 0;
    if (d > 0 && zoom < 5)
        zoom++;
    if (d < 0 && zoom > 0)
        zoom--;
    return 1;
}
FIG_EXPORT(tap) void tap(float x, float y) {
    if (!live || (nav.flags & ACTIVE) || status == 1 || fig_now() < pending || x < 78 || x > 388)
        return;
    int action = fabsf(y - 197) < 39 ? 1 : fabsf(y - 291) < 39 ? 2 : 0;
    if ((places & action) && ask(action))
        pending = fig_now() + 4;
}

// Heading up, with the car below centre. Clip before crossing the WASM boundary:
// distant route endpoints can be millions of pixels away.
static Point project(Point p, float c, float s) {
    float x = p.x - center.x, y = p.y - center.y;
    return (Point){233 + x * c - y * s, 266 - x * s - y * c};
}
static int clip(float a, float b, float low, float high, float *lo, float *hi) {
    if (a == b)
        return a >= low && a <= high;
    float t = (low - a) / (b - a), u = (high - a) / (b - a);
    *lo = fmaxf(*lo, fminf(t, u));
    *hi = fminf(*hi, fmaxf(t, u));
    return *lo < *hi;
}
static int segment(Point a, Point b, float width, int color, float alpha) {
    float lo = 0, hi = 1;
    if (!clip(a.x, b.x, -8, 474, &lo, &hi) || !clip(a.y, b.y, -8, 474, &lo, &hi))
        return 0;
    float dx = b.x - a.x, dy = b.y - a.y;
    // Continue even long, straight segments under the overlays. Split only at
    // the label boundaries so short street segments still cost one draw call.
    const float edges[] = {82, 126, 306, 389};
    int calls = 0;
    for (int i = 0; i <= 4; i++) {
        float end = hi;
        if (i < 4 && dy != 0) {
            float t = (edges[dy > 0 ? i : 3 - i] - a.y) / dy;
            if (t <= lo || t >= hi)
                continue;
            end = t;
        }
        float y = a.y + dy * (lo + end) / 2;
        float opacity = 1;
        if (y < 126 || y > 306) {
            int outer = y < 82 || y > 389;
            opacity = color == ACCENT ? (outer ? .14f : .26f) : (outer ? .32f : .52f);
        }
        fig_line(a.x + dx * lo, a.y + dy * lo, a.x + dx * end, a.y + dy * end, width, color, alpha * opacity);
        calls++;
        lo = end;
        if (end == hi)
            break;
    }
    return calls;
}
static int sign_overlap(Point a, Point b, int x) {
    float lo = 0, hi = 1;
    return clip(a.x, b.x, x - 41, x + 41, &lo, &hi) && clip(a.y, b.y, 179, 261, &lo, &hi);
}
static int map(void) {
    static const int mpp[] = {13, 8, 5, 3, 2, 1};
    float c = cosf(angle) / mpp[zoom], s = sinf(angle) / mpp[zoom];
    Streets *st = &streets[roads];
    int budget = 135;
    for (int l = 0, i = 0; l < st->lines && budget > 0; l++) {
        Point a = {0};
        for (int k = 0; k < st->count[l] && budget > 0; k++, i++) {
            Point p = {st->origin.x + st->xy[i][0], st->origin.y + st->xy[i][1]};
            Point b = project(p, c, s);
            if (k) {
                float fade = fmaxf(.12f, .38f - fabsf(a.x + b.x - 466) * .00055f);
                budget -= segment(a, b, st->major[l] ? 5 : 3, FIG_C_OUTLINE, fade);
            }
            a = b;
        }
    }
    Point car = {233, 266}, a = {0};
    int split = nav.progress, blocked = 0;
    // Draw from the current step outwards so a dense route always includes the next turn.
    if (split > length)
        split = length;
    // Reserve most of the line budget for the road ahead, even on a dense
    // winding track. Unused history calls carry over to the forward pass.
    budget = 36;
    for (int pass = 0; pass < 2; pass++) {
        if (pass)
            budget += 104;
        int start = pass ? split : split - 1, dir = pass ? 1 : -1;
        a = car;
        for (int i = start; i >= 0 && i < length && budget > 0; i += dir) {
            Point b = project(routes[route][i], c, s);
            if (i != start || (split > 0 && split < length && nav.turn != 12)) {
                int drawn = segment(a, b, pass ? 14 : 9, pass ? ACCENT : FIG_C_OUTLINE, pass ? 1 : .7f);
                budget -= drawn;
                if (drawn && pass && nav.limit) {
                    if (sign_overlap(a, b, 71)) blocked |= 1;
                    if (sign_overlap(a, b, 395)) blocked |= 2;
                }
            }
            a = b;
        }
    }
    // The tip marks the fix. Keep the entire chevron behind it, with no
    // backing disc that could hide a junction even at the widest zoom.
    for (int d = -1; d <= 1; d += 2)
        fig_line(car.x, car.y + 4, car.x + d * 13, car.y + 27, 8, FG, 1);
    return blocked;
}
static void label(int type, const char *str, int x, int y, int color) {
    fig_text(type, str, strlen(str), x, y, FIG_ALIGN_MIDDLE, color, 1);
}
static void number(char *b, int v) { fig_itoa(v, b + strlen(b)); }
static void clock_text(char *b, int minute) {
    int h = (minute / 60) % 24;
    number(b, (nav.flags & CLOCK24) ? h : (h + 11) % 12 + 1);
    strcat(b, minute % 60 < 10 ? ":0" : ":");
    number(b, minute % 60);
    if (!(nav.flags & CLOCK24))
        strcat(b, h >= 12 ? "pm" : "am");
}
// Return the unit separately so only the number uses the tabular numeral font.
static const char *distance_text(char *b, int m) {
    int miles = nav.flags & IMPERIAL;
    if (m < (miles ? 161 : 1000)) {
        number(b, miles ? (m * 328 + 50) / 100 : m);
        return miles ? "ft" : "m";
    } else {
        int divisor = miles ? 1609 : 1000;
        int tenths = (m * 10 + divisor / 2) / divisor;
        number(b, tenths / 10);
        if (tenths < 100 && tenths % 10) {
            strcat(b, ".");
            number(b, tenths % 10);
        }
        if (m == 65535 || m == 655350)
            strcat(b, "+");
        return miles ? "mi" : "km";
    }
}
// The launcher artwork isn't exposed to draw(). Recreate its route, progress
// arc and two-tone pointer at 128 px with the watch's drawing primitives.
static void vela_logo(float x, float y) {
    fig_fill_circle(x, y, 65, FIG_C_OUTLINE_VARIANT, 1);
    fig_fill_circle(x, y, 63, FIG_C_SURFACE_CONTAINER_LOW, 1);
    fig_arc(x, y, 52, 7, 45, 135, FIG_C_OUTLINE_VARIANT, 1);
    fig_arc(x, y, 52, 7, 84, 135, FG, 1);
    fig_line(x, y + 32, x, y + 42, 8, FIG_C_OUTLINE, 1);
    fig_line(x, y + 10, x, y - 21, 13, FG, 1);
    fig_arc(x + 15, y - 21, 15, 13, 180, 270, FG, 1);
    fig_line(x + 15, y - 36, x + 33, y - 36, 13, FG, 1);
    for (int d = -1; d <= 1; d += 2) {
        fig_line(x, y - 4, x + d * 19, y + 39, 8, BG, 1);
        fig_line(x + d * 19, y + 39, x, y + 29, 8, BG, 1);
    }
    for (int i = -16; i < 16; i++) {
        float offset = fabsf(i + .5f);
        float top = 1 + 2.12f * offset;
        fig_fill_rrect(x + i, y + top, 1, 28 + .5f * offset - top, 0, i < 0 ? FG : MUTED, 1);
    }
}
static void idle(void) {
    label(FIG_T_DISPLAY_SMALL, "Vela Nav", 233, 93, ACCENT);
    if (!live) {
        vela_logo(233, 203);
        label(FIG_T_TITLE_MEDIUM, "Waiting for Vela", 233, 300, FG);
        label(FIG_T_BODY_SMALL, "Open Vela on your phone", 233, 344, MUTED);
        return;
    }
    for (int i = 0; i < 2; i++) {
        int on = places & (1 << i), y = 197 + 94 * i;
        int ink = on ? ACCENT : FIG_C_OUTLINE;
        fig_fill_rrect(78, y - 39, 310, 78, 39, on ? ACCENT : FIG_C_SURFACE_CONTAINER, on ? .15f : 1);
        if (i) {
            fig_fill_rrect(131, y - 18, 20, 14, 5, ink, 1);
            fig_fill_rrect(136, y - 14, 10, 8, 2, BG, 1);
            fig_fill_rrect(120, y - 10, 42, 28, 6, ink, 1);
            fig_line(122, y + 2, 160, y + 2, 3, BG, 1);
        } else {
            fig_fill_rrect(126, y - 3, 30, 20, 3, ink, 1);
            for (int d = -1; d <= 1; d += 2)
                fig_line(141, y - 16, 141 + d * 17, y, 7, ink, 1);
            fig_fill_rrect(137, y + 5, 8, 13, 2, BG, 1);
        }
        label(FIG_T_TITLE_LARGE, i ? "Work" : "Home", 233, y, on ? FG : FIG_C_OUTLINE);
        for (int d = -1; d <= 1; d += 2)
            fig_line(344, y, 335, y + d * 9, 5, ink, 1);
    }
    const char *hint = status == 1 || pending > fig_now() ? "Starting…"
                       : status == 2                      ? "No route found"
                       : status == 3                      ? "Check your phone"
                       : places                           ? "Ready to drive"
                                                          : "Set places in Vela";
    label(FIG_T_BODY_SMALL, hint, 233, 378, MUTED);
}
static int turn_side(int turn) {
    if (turn == 8 || (turn >= 2 && turn <= 4))
        return -1;
    return turn == 9 || (turn >= 5 && turn <= 7) ? 1 : 0;
}
static void arrow(int turn, float x, float y) {
    if (turn == 10) {
        fig_line(x + 17, y + 24, x + 17, y - 9, 9, BG, 1);
        fig_arc(x, y - 9, 17, 9, 180, 360, BG, 1);
        fig_line(x - 17, y - 9, x - 17, y + 16, 9, BG, 1);
        for (int d = -1; d <= 1; d += 2)
            fig_line(x - 17, y + 16, x - 17 + d * 12, y + 4, 8, BG, 1);
        return;
    }
    if (turn == 11) {
        fig_icon(FIG_I_REFRESH, x, y - 4, 72, BG, 1);
        fig_line(x, y + 16, x, y + 29, 8, BG, 1);
        return;
    }
    int side = turn_side(turn);
    float dx = side, dy = 0;
    if (!side)
        dy = -1;
    else if (turn != 3 && turn != 6) {
        dx *= .707f;
        dy = (turn == 4 || turn == 7) ? .707f : -.707f;
    }
    float bx = x - side * 16, by = y + (dy > 0 ? -25 : dy < 0 ? 5 : -12);
    float tx = bx + dx * 40, ty = by + dy * 40;
    fig_line(bx, y + 26, bx, by, 9, BG, 1);
    fig_line(bx, by, tx, ty, 9, BG, 1);
    for (int i = -1; i <= 1; i += 2)
        fig_line(tx, ty, tx - dx * 14 + i * dy * 14, ty - dy * 14 - i * dx * 14, 9, BG, 1);
}
static void turn_distance(void) {
    // Keep the glyph and the number anchored throughout the countdown. Even
    // 999 m, 525 ft and the 65+ km wire limit fit at the same 80 px size.
    const int y = 348, icon_x = 122;
    char digits[12] = {0};
    const char *unit = distance_text(digits, nav.distance);
    fig_fill_circle(icon_x, y, 45, ACCENT, 1);
    if (nav.turn == 13)
        fig_icon(FIG_I_TARGET, icon_x, y, 62, BG, 1);
    else
        arrow(nav.turn, icon_x, y);
    float w = fig_text_width(FIG_T_NUMERAL_MEDIUM, digits, strlen(digits));
    float u = fig_text_width(FIG_T_TITLE_LARGE, unit, strlen(unit));
    label(FIG_T_NUMERAL_MEDIUM, digits, 181 + w / 2, y, FG);
    label(FIG_T_TITLE_LARGE, unit, 188 + w + u / 2, y + 15, MUTED);
}
FIG_EXPORT(draw) void draw(void) {
    if (!live || !(nav.flags & ACTIVE)) {
        idle();
        return;
    }
    char b[80] = {0};
    int clock = fig_clock(), mins = (nav.seconds + 59) / 60;
    if (clock >= 0) {
        clock_text(b, clock / 60);
        label(FIG_T_BODY_SMALL, b, 233, 28, MUTED);
    }
    b[0] = 0;
    if (nav.flags & ARRIVED) {
        fig_fill_circle(233, 187, 100, ACCENT, .12f);
        fig_fill_circle(233, 187, 74, ACCENT, 1);
        fig_icon(FIG_I_CHECK, 233, 187, 102, BG, 1);
        label(FIG_T_DISPLAY_MEDIUM, "Arrived", 233, 338, FG);
        fig_arc(233, 233, 222, 7, 47, 133, ACCENT, 1);
        return;
    }
    int blocked = map();
    if (mins >= 60) {
        number(b, mins / 60);
        strcat(b, "h ");
    }
    number(b, mins % 60);
    strcat(b, nav.seconds == 65535 ? " min+ · " : " min · ");
    const char *unit = distance_text(b, nav.left);
    strcat(b, " ");
    strcat(b, unit);
    int before_eta = strlen(b);
    if (clock >= 0 && nav.seconds != 65535) {
        strcat(b, " · ");
        clock_text(b, (clock + nav.seconds) / 60);
    }
    if (fig_text_width(FIG_T_BODY_SMALL, b, strlen(b)) > 312)
        b[before_eta] = 0;
    label(FIG_T_BODY_SMALL, b, 233, 65, FG);
    int n = strlen(road);
    while (n && fig_text_width(FIG_T_TITLE_MEDIUM, road, n) > 352) {
        do {
            n--;
        } while (n && (road[n] & 0xc0) == 0x80);
    }
    if (!(nav.flags & FIX))
        label(FIG_T_BODY_SMALL, "Waiting for GPS", 233, 103, FIG_C_WARNING);
    else
        fig_text(FIG_T_TITLE_MEDIUM, road, n, 233, 105, FIG_ALIGN_MIDDLE, ACCENT, 1);
    if (nav.limit) {
        // Keep the exit side of the junction clear for the entire maneuver.
        int x = blocked == 1 ? 395 : blocked == 2 || turn_side(nav.turn) > 0 ? 71 : 395;
        fig_fill_circle(x, 220, 33, FIG_C_ERROR, 1);
        fig_fill_circle(x, 220, 27, FG, 1);
        fig_itoa(nav.limit, b);
        label(nav.limit > 99 ? FIG_T_BODY_SMALL : FIG_T_TITLE_MEDIUM, b, x, 220, BG);
    }
    if (nav.turn == 12)
        label(FIG_T_DISPLAY_SMALL, "Off route", 233, 356, FIG_C_WARNING);
    else
        turn_distance();
    if (nav.after && nav.after <= 13 && nav.after_m <= 500 && nav.distance <= 300 && nav.turn != 12) {
        static const char *names[] = {"",           "ahead",        "slight left", "left",
                                      "sharp left", "slight right", "right",       "sharp right",
                                      "keep left",  "keep right",   "U-turn",      "roundabout",
                                      "off route",  "arrive"};
        strcpy(b, "Then ");
        strcat(b, names[nav.after]);
        label(FIG_T_BODY_SMALL, b, 233, 405, MUTED);
    }
    fig_arc(233, 233, 222, 7, 47, 133, FIG_C_TRACK, 1);
    float fraction = total > nav.left ? 1 - nav.left / total : 0;
    if (fraction > 0)
        fig_arc(233, 233, 222, 7, 133 - 86 * fraction, 133, ACCENT, 1);
}
