// Editorial: minimalist day/night face inspired by clean round-dial layouts.
#include <math.h>
#include "figos_app.h"

FIG_APP("editorial", "Editorial", "111111", "timelapse");
FIG_ICON("editorial.icon");

static void draw_arc_seg(float cx, float cy, float r, float thick, float a0, float a1, int color)
{
    int steps = 48;
    float prev_x = 0, prev_y = 0;
    for (int i = 0; i <= steps; i++) {
        float t = (float)i / (float)steps;
        float deg = a0 + (a1 - a0) * t;
        float rad = deg * 0.0174532925f;
        float x = cx + r * sinf(rad);
        float y = cy - r * cosf(rad);
        if (i > 0) fig_line(prev_x, prev_y, x, y, thick, color, 1);
        prev_x = x;
        prev_y = y;
    }
}

static void two_digits(int n, char out[2])
{
    out[0] = (char)('0' + (n / 10) % 10);
    out[1] = (char)('0' + n % 10);
}

FIG_EXPORT(face_draw) void face_draw(void)
{
    int t = fig_clock();
    if (t < 0) return;

    int h = (t / 3600) % 24;
    int m = (t / 60) % 60;
    int day = (h >= 6 && h < 18);

    int bg = day ? FIG_RGB(0xEAE7E0) : FIG_RGB(0x0A0A0C);
    int ink = day ? FIG_RGB(0x18181A) : FIG_RGB(0xF3F2EE);
    int muted = day ? FIG_RGB(0x5C5B57) : FIG_RGB(0x9C9B96);

    fig_fill_circle(233, 233, 233, bg, 1);

    // Outer minute ring + progress arc (clockwise from top)
    fig_arc(233, 233, 214, 2, 0, 360, muted, 1);
    if (m > 0) {
        draw_arc_seg(233, 233, 214, 4, 0.0f, m * 6.0f, ink);
    }

    // Top "60" marker + minute readout near end of arc
    fig_text(FIG_T_LABEL_SMALL, FIG_S("60"), 233, 34, FIG_ALIGN_MIDDLE, ink, 1);
    char m_buf[2];
    two_digits(m, m_buf);
    float m_rad = (m * 6.0f) * 0.0174532925f;
    float mx = 233 + 190 * sinf(m_rad);
    float my = 233 - 190 * cosf(m_rad);
    fig_fill_circle(mx, my, 16, bg, 1);
    fig_text(FIG_T_LABEL_SMALL, m_buf, 2, mx, my, FIG_ALIGN_MIDDLE, ink, 1);

    // Sun / moon glyph above the big hour
    if (day) {
        fig_fill_circle(233, 102, 10, ink, 1);
        for (int i = 0; i < 8; i++) {
            float a = i * 0.78539816f;
            fig_line(233 + 15 * cosf(a), 102 + 15 * sinf(a),
                     233 + 22 * cosf(a), 102 + 22 * sinf(a), 2, ink, 1);
        }
    } else {
        fig_fill_circle(233, 102, 12, ink, 1);
        fig_fill_circle(240, 97, 11, bg, 1);
    }

    // Big centered hour
    int shown_h = fig_clock_24h() ? h : ((h % 12) ? (h % 12) : 12);
    char h_buf[2];
    two_digits(shown_h, h_buf);
    fig_text(FIG_T_NUMERAL_EXTRA_LARGE, h_buf, 2, 233, 218, FIG_ALIGN_MIDDLE, ink, 1);

    // Date + greeting / name stack below
    int d = fig_date();
    if (d > 0) {
        int mo = (d / 100) % 100;
        int dd = d % 100;
        static const char *months[12] = {
            "JAN","FEB","MAR","APR","MAY","JUN",
            "JUL","AUG","SEP","OCT","NOV","DEC"
        };
        char date_str[16];
        int idx = (mo >= 1 && mo <= 12) ? (mo - 1) : 0;
        int n = 0;
        const char *mname = months[idx];
        for (int i = 0; i < 3; i++) date_str[n++] = mname[i];
        date_str[n++] = ' ';
        date_str[n++] = (char)('0' + (dd / 10) % 10);
        date_str[n++] = (char)('0' + dd % 10);
        fig_text(FIG_T_LABEL_SMALL, date_str, n, 88, 233, FIG_ALIGN_MIDDLE, muted, 1);
    }

    const char *hi = (h < 5) ? "GOOD NIGHT" : (h < 12) ? "GOOD MORNING" : (h < 18) ? "GOOD AFTERNOON" : "GOOD EVENING";
    int len = 0;
    while (hi[len]) len++;
    fig_text(FIG_T_LABEL_SMALL, hi, len, 233, 326, FIG_ALIGN_MIDDLE, ink, 1);

    // Right-side compact status / battery readout
    int bat = fig_battery();
    if (bat >= 0) {
        char b_buf[8];
        int bn = fig_itoa(bat, b_buf);
        b_buf[bn++] = '%';
        fig_text(FIG_T_LABEL_SMALL, b_buf, bn, 376, 233, FIG_ALIGN_MIDDLE, muted, 1);
    }
}
