#include "figos_app.h"

FIG_APP("drum", "Rolling Drum", "E52B3F", "timelapse");

static void d2(int v, char out[2]) { out[0] = '0' + (v / 10) % 10; out[1] = '0' + v % 10; }

static void render(int ink, int red, float a) {
    int t = fig_clock();
    int hr = t >= 0 ? (t / 3600) % 24 : 9;
    int mn = t >= 0 ? (t / 60) % 60 : 48;
    char b[2];

    d2(hr, b);
    fig_text(FIG_T_NUMERAL_EXTRA_LARGE, b, 2, 124, 233, FIG_ALIGN_MIDDLE, ink, a);
    fig_text(FIG_T_NUMERAL_EXTRA_LARGE, FIG_S(":"), 224, 226, FIG_ALIGN_MIDDLE, ink, a);

    for (int d = -2; d <= 2; d++) {
        d2((mn + d + 60) % 60, b);
        fig_text(FIG_T_NUMERAL_EXTRA_LARGE, b, 2, 322, 233 + d * 106, FIG_ALIGN_MIDDLE, ink, a);
    }
    fig_line(20, 336, 446, 336, 2, red, a);
}

FIG_EXPORT(face_draw) void face_draw(void) { render(FIG_RGB(0xDADCE0), FIG_RGB(0xE52521), 1.0f); }
FIG_EXPORT(face_aod)  void face_aod(void)  { render(FIG_RGB(0x7A7C80), FIG_RGB(0x8A1A18), 1.0f); }
