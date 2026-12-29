// What voicenotes.c does with sound, the phone's answers and the store, on the computer: make test APP=voicenotes. A fake
// microphone, phone, clock and flash.
#define FIG_APP_NATIVE
#include "voicenotes.c"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

// ----- the watch -----
static double T = 100;
static int clock_s = 36000, date = 20261227;
static struct { uint8_t b[4000]; int n; } kv[100];             // the store, by a key's two digits
static int room_left = 1 << 20, puts_ok = 1, copy_kept = -1, copy_new = -1, confirmed = -1;
static int16_t heard[16000 * 31];
static int heard_n, mic_on, speech = 1;
static uint8_t req[8192], method, rid;                         // the last request, its parts joined
static int req_n, asks, chunks, busy, offline;
static uint8_t sound[BLOCKS_MAX * BLOCK];
static int slot_of_key(const char *k, int n) { assert(n == 3 && k[0] == 'n'); return (k[1] - '0') * 10 + k[2] - '0'; }
double fig_now(void) { return T; }
int fig_clock(void) { return clock_s; }
int fig_date(void) { return date; }
int fig_clock_24h(void) { return 1; }
int fig_store_get(const char *k, int kn, void *b, int cap)
{
    int i = slot_of_key(k, kn);
    if (!kv[i].n) return FIG_ERR_NOT_FOUND;
    memcpy(b, kv[i].b, (size_t)(kv[i].n < cap ? kv[i].n : cap));
    return kv[i].n > cap ? FIG_ERR_TOO_BIG : kv[i].n;
}
int fig_store_put(const char *k, int kn, const void *v, int n)
{
    int i = slot_of_key(k, kn);
    assert(n > 0 && n <= 3968);
    if (!puts_ok) return FIG_ERR_IO;
    if (n - kv[i].n > room_left) return FIG_ERR_QUOTA;
    room_left -= n - kv[i].n;
    memcpy(kv[i].b, v, (size_t)n); kv[i].n = n;
    return FIG_OK;
}
int fig_store_delete(const char *k, int kn) { int i = slot_of_key(k, kn); if (!puts_ok) return FIG_ERR_IO; room_left += kv[i].n; kv[i].n = 0; return FIG_OK; }
static int *setting(const char *k, int n) { return n == 4 ? &copy_kept : &copy_new; }
int fig_setting_get(const char *k, int n, char *b, int cap) { int v = *setting(k, n); (void)cap; if (v < 0) return -1; b[0] = (char)('0' + v); return 1; }
int fig_setting_set(const char *k, int n, const char *v, int vn) { assert(vn == 1); *setting(k, n) = v[0] - '0'; return 1; }
int fig_mic_start(void) { mic_on = 1; return FIG_OK; }
int fig_mic_stop(void) { mic_on = 0; return speech; }
float fig_mic_level(void) { return mic_on ? 0.5f : -1; }
int fig_mic_read(int at, int16_t *out, int bytes)
{
    int n = heard_n - at < bytes / 2 ? heard_n - at : bytes / 2;
    if (n <= 0) return 0;
    memcpy(out, heard + at, (size_t)n * 2);
    return n;
}
int fig_phone_send(const void *v, int n)
{
    const uint8_t *m = v;
    if (busy) { busy--; return FIG_ERR_BUSY; }
    if (offline) return FIG_ERR_OFFLINE;
    assert(n > 5 && n <= FIG_PHONE_MSG && !memcmp(m, "R1Q", 3) && m[3]);
    if (m[4] == 0x42 && m[5] == 1) {                            // sound: under the stream's id, in order, no answer
        int seq = m[6] | m[7] << 8;
        assert(m[3] == rid && method == 0x42 && seq == chunks && n == 8 + BLOCK);
        memcpy(sound + chunks++ * BLOCK, m + 8, BLOCK);
        return FIG_OK;
    }
    int at = m[4] == 0xA3 || m[4] == 0x61 ? 7 : 5;
    if (at == 5 || !m[5]) { req_n = 0; rid = m[3]; method = m[4]; asks++; if (m[4] == 0x42 && !m[5]) chunks = 0; }
    else assert(m[3] == rid && m[4] == method && req_n == m[5] * RECORD);
    assert(at == 5 || (m[6] >= 1 && m[6] <= 32 && m[5] < m[6]));
    memcpy(req + req_n, m + at, (size_t)(n - at)); req_n += n - at;
    return FIG_OK;
}
int fig_phone_recv(void *m, int cap) { (void)m; (void)cap; return 0; }
float fig_text_width(int t, const char *s, int n) { (void)t; assert(n >= 0 && n <= 127); int w = 0; for (int i = 0; i < n; i++) w += ((uint8_t)s[i] & 0xC0) != 0x80; return (float)w * 16; }
void fig_edge_button(const char *l, int n, int i) { (void)l; (void)i; assert(n <= 11); }
void fig_top_bar(const char *l, int n, int i, int t) { (void)l; (void)n; (void)i; (void)t; }
void fig_menu_row(const char *l, int n, const char *s, int sn, int i) { (void)l; (void)s; (void)i; assert(n <= 27 && sn <= 27); }
void fig_list(const int *r, int n, int top) { (void)top; assert(n <= 64 * 4); for (int i = 0; i < n / 4; i++) assert(r[i]); }
void fig_sfx(int k) { (void)k; }
void fig_vibrate(int ms, float s) { (void)ms; (void)s; }
void fig_keep_on(int on) { (void)on; }
void fig_swipe_content(int on) { (void)on; }
void fig_confirm(int ok, const char *s, int n) { (void)s; (void)n; confirmed = ok; }
void fig_fill_circle(float x, float y, float r, int c, float a) { (void)x; (void)y; (void)r; (void)c; (void)a; }
void fig_fill_rrect(float x, float y, float w, float h, float r, int c, float a) { (void)x; (void)y; (void)w; (void)h; (void)r; (void)c; (void)a; }
void fig_arc(float x, float y, float r, float w, float d, float e, int c, float a) { (void)x; (void)y; (void)r; (void)w; (void)d; (void)e; (void)c; (void)a; }
void fig_line(float x, float y, float u, float v, float w, int c, float a) { (void)x; (void)y; (void)u; (void)v; (void)w; (void)c; (void)a; }
void fig_icon(int i, float x, float y, float s, int c, float a) { (void)i; (void)x; (void)y; (void)s; (void)c; (void)a; }
static void whole(const char *s, int n) { assert(n >= 0 && (!n || ((uint8_t)s[0] & 0xC0) != 0x80)); }   // (a character isn't begun in its middle)
float fig_text(int t, const char *s, int n, float x, float y, int l, int c, float a) { (void)t; (void)x; (void)y; (void)l; (void)c; (void)a; whole(s, n); assert(n <= 127); return 0; }
float fig_text_box(int t, const char *s, int n, float x, float y, float w, int m, int l, int c, float a) { (void)t; (void)x; (void)y; (void)w; (void)l; (void)c; (void)a; whole(s, n); assert(n <= 255 && m <= 8 && w > 0); return 30; }

// ----- the phone's side -----
static void frames(int n)                                       // with everything drawn that can be
{
    while (n--) {
        T += 1 / 30.0;
        step(1 / 30.0f); draw();
        for (int i = 0; i < nrows; i++) list_row(i, 414, 100, 36, 0);
        for (int m = 0; m < 4; m++) for (int i = 0; i < menu_count(m); i++) menu_item(m, i);
    }
}
static void answer(int st, int i, int total, const void *r, int n)
{
    uint8_t m[128] = { 'R', '1', 'A', rid, (uint8_t)st, (uint8_t)i, (uint8_t)total };
    assert(n <= RECORD);
    memcpy(m + 7, r, (size_t)n);
    take(m, 7 + n);
}
static void started(void) { uint8_t o[16] = "0123456789abcde"; assert(method == 0x42 && req_n == 2 && req[0] == 0 && req[1] == 1); answer(0, 0, 1, o, 16); }
static void transcript(const char *w)                           // its records last to first
{
    int n = LEN(w), total = 1 + (n + RECORD - 1) / RECORD;
    assert(method == 0x42 && req_n == 17 && (req[0] == 2 || req[0] == 4) && !memcmp(req + 1, "0123456789abcde", 16));
    for (int i = total - 1; i > 0; i--) answer(0, i, total, w + (i - 1) * RECORD, n - (i - 1) * RECORD > RECORD ? RECORD : n - (i - 1) * RECORD);
    answer(0, 0, total, "\1", 1);
}
static void talk(double s)                                      // said into the watch as it records
{
    int n = (int)(s * 16000);
    for (int i = 0; i < n; i++) heard[i] = (int16_t)(8000 * sin(i * 2 * M_PI * 440 / 16000));
    for (heard_n = 0; heard_n < n; ) { heard_n = heard_n + 533 < n ? heard_n + 533 : n; frames(1); }
}
static void file(int k, uint32_t rev)                           // the phone's record of a file
{
    uint8_t r[24] = { 0 };
    memset(r + 1, k, 16); memcpy(r + 17, &rev, 4); r[21] = 1; r[22] = 'n';
    answer(0, 0, 1, r, 23);
}
static void stored(int on) { assert(method == 0x60 && req_n == 4 && !memcmp(req, "copy", 4)); uint8_t n[2] = { 1, 0 }; answer(0, 0, 2, n, 2); answer(0, 1, 2, on ? "1" : "0", 1); }
static void open_app(void) { memset(N, 0, sizeof N); loaded = 0; cur = -1; enter(); frames(1); }   // as after an unload
static void say(int to, const char *w)
{
    rec_start(to); frames(1); started(); talk(1.5); rec_stop(1); frames(20); transcript(w); frames(1);
    assert(view == NOTE && !blocks && !wordsN);
}
static int same(int i, const char *w) { return N[i].h.len == LEN(w) && kv[i].n == HEAD + LEN(w) && !memcmp(kv[i].b + HEAD, w, strlen(w)); }

// ----- ADPCM: the phone's own test vectors (WireKit's rpc-vectors.json), and what a decoder makes of a tone -----
static const int16_t PCM[SAMPLES] = {
    -1404, 1050, 3143, 4600, 5297, 5285, 4772, 4058, 3457, 3206, 3402, 3978, 4717, 5315, 5461, 4926, 3627, 1657,
    -733, -3191, -5350, -6912, -7725, -7806, -7340, -6614, -5948, -5597, -5688, -6183, -6890, -7513, -7738,
    -7314, -6128, -4242, -1880, 618, 2880, 4592, 5568, 5797, 5435, 4757, 4082, 3683, 3716, 4172, 4884, 5571,
    5914, 5644, 4622, 2874, 600, -1877, -4184, -5990, -7082, -7416, -7120, -6451, -5729, -5241, -5166, -5530,
    -6189, -6880, -7284, -7118, -6211, -4561, -2338, 154, 2543, 4484, 5739, 6230, 6056, 5456, 4744, 4220, 4088,
    4401, 5048, 5781, 6284, 6262, 5519, 4021, 1906, -540, -2951, -4972, -6338, -6942, -6850, -6281, -5542,
    -4940, -4704, -4916, -5494, -6209, -6754, -6822, -6194, -4804, -2759, -324, 2146, 4285, 5807, 6574, 6620,
    6141, 5432, 4809, 4520, 4676, 5224, 5960, 6584, 6782, 6315, 5084, 3167, 802, -1666, -3865, -5491, -6374,
    -6516, -6088, -5373, -4690, -4302, -4353, -4817, -5515, -6160, -6432, -6074, -4958, -3128, -797, 1704, 4002,
    5774, 6820, 7114, 6795, 6132, 5444, 5012, 5003, 5426, 6125, 6827, 7213, 7008, 6056, 4368, 2130, -344, -2682,
    -4544, -5706, -6106, -5857, -5210, -4479, -3960, -3845, -4172, -4814, -5516, -5958, -5853, -5016, -3430,
    -1247, 1235, 3649, 5643, 6966, 7525, 7403, 6829, 6114, 5562, 5390, 5665, 6290, 7028, 7565, 7601, 6928, 5495,
    3426 };
static const uint8_t CODED[BLOCK] = {
    0x00, 0x00, 0x00, 0x7f, 0x77, 0x77, 0x47, 0x89, 0x10, 0x12, 0xa0, 0xed, 0xdb, 0xaa, 0x09, 0x10, 0x01, 0x90,
    0xaa, 0x29, 0x65, 0x44, 0x22, 0x01, 0x98, 0x99, 0x10, 0x22, 0x91, 0xfc, 0xbc, 0xac, 0x99, 0x01, 0x02, 0x80,
    0xaa, 0x1a, 0x64, 0x35, 0x24, 0x02, 0x90, 0x99, 0x08, 0x22, 0x82, 0xfb, 0xcd, 0xbb, 0x8a, 0x18, 0x12, 0x80,
    0xaa, 0x8a, 0x73, 0x36, 0x34, 0x02, 0x90, 0x99, 0x08, 0x31, 0x02, 0xea, 0xbe, 0xad, 0x9a, 0x18, 0x11, 0x80,
    0xa8, 0x9a, 0x51, 0x46, 0x43, 0x12, 0x80, 0x99, 0x88, 0x21, 0x12, 0xd8, 0xdd, 0xcb, 0xaa, 0x08, 0x11, 0x01,
    0xa8, 0x9a, 0x48, 0x56, 0x43, 0x22, 0x81, 0x99, 0x89, 0x20, 0x22, 0xb0, 0xdf, 0x0e, 0x08, 0x08, 0x08, 0x08,
    0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08, 0x08 };
static void code(const int16_t *x, int n, uint8_t *b)
{
    b[0] = (uint8_t)adPred; b[1] = (uint8_t)(adPred >> 8); b[2] = (uint8_t)adIdx;
    for (int i = 0; i < n; i++) { int c = adpcm(x[i]); if (i & 1) b[3 + i / 2] |= (uint8_t)(c << 4); else b[3 + i / 2] = (uint8_t)c; }
}
static void decode(const uint8_t *b, int16_t *x)                // a plain IMA decoder: each block stands alone
{
    static const int8_t TURN[16] = { -1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8 };
    int p = (int16_t)(b[0] | b[1] << 8), k = b[2];
    for (int i = 0; i < SAMPLES; i++) {
        int c = i & 1 ? b[3 + i / 2] >> 4 : b[3 + i / 2] & 15, st = STEP[k], d = st >> 3;
        if (c & 4) d += st;
        if (c & 2) d += st >> 1;
        if (c & 1) d += st >> 2;
        p += c & 8 ? -d : d;
        p = p > 32767 ? 32767 : p < -32768 ? -32768 : p;
        k += TURN[c]; k = k < 0 ? 0 : k > 88 ? 88 : k;
        x[i] = (int16_t)p;
    }
}
static void test_sound(void)
{
    uint8_t b[BLOCK];
    adPred = adIdx = 0;
    code(PCM, SAMPLES, b);
    assert(!memcmp(b, CODED, BLOCK));
    static const int16_t FOUR[] = { 1000, -2000, 30000, -30000 };
    adPred = -1234; adIdx = 40;
    code(FOUR, 4, b);
    assert(!memcmp(b, "\x2e\xfb\x28\xf7\xf7", 5));

    open_app(); stored(0);                                      // 3 s of 440 Hz through the app itself
    rec_start(-1); frames(1); started(); talk(3); rec_stop(1); frames(20);
    int want = (48000 + 2 * SAMPLES - 1) / (2 * SAMPLES);
    assert(chunks == want && blocks == want && up == U_FINISH);
    double err = 0, sig = 0;
    for (int k = 0; k < chunks - 1; k++) {
        int16_t x[SAMPLES];
        decode(sound + k * BLOCK, x);
        for (int i = k ? 0 : 40; i < SAMPLES; i++) {            // (the low-pass is 1.5 samples late)
            double s = 8000 * sin(((k * SAMPLES + i) * 2 + 1.5) * 2 * M_PI * 440 / 16000), e = x[i] - s;
            sig += s * s; err += e * e;
        }
    }
    printf("440 Hz through the watch's encoder: %.1f dB over its noise\n", 10 * log10(sig / err));
    assert(sig > err * 300);
    edge_tap();                                                 // Cancel: the phone is told, nothing is kept
    assert(method == 0x42 && req[0] == 3 && !blocks && !live && view == LIST);

    rec_start(-1); frames(1); started(); talk(0.3); rec_stop(1); frames(20);   // a word: silence after it makes a second
    assert(chunks == BLOCKS_MIN && BLOCKS_MIN * SAMPLES >= 8000);
    transcript(" \n "); assert(view == LIST && !live && !blocks && confirmed == 0);
    rec_start(-1); frames(1); speech = 0; talk(1); rec_stop(1); speech = 1;     // nobody spoke
    assert(view == LIST && !blocks && !live);
    rec_start(-1); frames(1); started(); talk(31); frames(120);                 // 30 s are the most, and it goes on by itself
    assert(!recording && blocks == BLOCKS_MAX && chunks == BLOCKS_MAX && up == U_FINISH);
    forget(); show(LIST);
}

static void test_words(void)
{
    char b[64], s[] = "  Two\r\n\r\nlines\tand  a tab. ";
    int n = tidy(s, LEN(s));
    assert(n == 20 && !memcmp(s, "Two\nlines and a tab.", 20));
    assert(utf8_cut("a\u2019b", 5, 2) == 1 && utf8_cut("a\u2019b", 5, 4) == 4);
    assert(title_of("Call Anna. Then the rest", 24) == 10);
    for (int i = 0; i < 40; i++) memcpy(b + i % 20 * 3, "\u8a9e", 3);
    int l = fit(FIG_T_BODY_LARGE, b, 60, 0, 160);
    assert(l == 30);                                            // a word wider than the line: whole characters
    assert(days_of(1970, 1, 1) == 0 && days_of(2026, 12, 27) == 20814);
    uint32_t d = (uint32_t)days_of(2026, 12, 27) * 86400u + 36120;
    b[put_when(b, d, 0)] = 0; assert(!strcmp(b, "10:02"));
    b[put_when(b, d - 86400, 0)] = 0; assert(!strcmp(b, "Yesterday"));
    b[put_when(b, d - 30 * 86400, 1)] = 0; assert(!strcmp(b, "27 Nov 10:02"));
    b[put_when(b, 5, 1)] = 0; assert(!strcmp(b, "Note"));
}

static void test_store(void)
{
    open_app(); stored(0);
    say(-1, "Milk and eggs");
    say(cur, "Bread");
    assert(live == 1 && same(cur, "Milk and eggs\nBread") && N[cur].h.ver == 2);
    static char big[2500]; memset(big, 'a', sizeof big - 1); for (int i = 5; i < 2499; i += 6) big[i] = ' ';
    say(cur, big); int was = cur;
    say(cur, big);                                              // full: a note of its own
    assert(live == 2 && cur != was && N[cur].h.len == 2499);
    open_app(); assert(live == 2 && !memcmp(N[was].pre, "Milk and eggs\nBread", 19)); stored(0);   // read again as written

    // a write that fails: the words stay, the note there is unharmed, and Try again keeps them
    puts_ok = 0;
    int i = was, len = N[was].h.len;
    rec_start(i); frames(1); started(); talk(1.5); rec_stop(1); frames(20); transcript("Butter"); frames(1);
    assert(view == FAILED && trouble == T_STORE && wordsN == 6 && N[i].h.len == len && kv[i].n == HEAD + len);
    to_list(); frames(2); list_tap(0); assert(view == FAILED);  // held at the top of the list
    puts_ok = 1; edge_tap(); assert(view == NOTE && !wordsN && N[i].h.len == len + 7);
    room_left = 10;                                             // the store is full
    rec_start(-1); frames(1); started(); talk(1.5); rec_stop(1); frames(20); transcript("One more thing"); frames(1);
    assert(view == FAILED && trouble == T_FULL && live == 2 && wordsN == 14);
    room_left = 1 << 20; edge_tap(); assert(live == 3 && view == NOTE);
    to_list();
    while (live < NOTES_MAX) { memcpy(words, "again", 5); wordsN = 5; appendTo = -1; assert(!keep_words()); }
    confirmed = -1; show(LIST); rec_start(-1); assert(!recording && confirmed == 0 && nrows == 51);   // 50 are the most
    puts_ok = 0; menu_pick(M_ALL, 1); frames(2); assert(live == NOTES_MAX && !wiping && confirmed == 0);
    puts_ok = 1; menu_pick(M_ALL, 1); frames(20); assert(!live && confirmed == 1 && view == LIST && !nrows);
    for (int k = 0; k < 100; k++) assert(!kv[k].n);
}

static void test_phone(void)
{
    // the answers it has to stand: too short, another's, a chunk refused, silence, a transcript that isn't whole
    open_app(); stored(0);
    take((const uint8_t *)"R1A", 3);
    rec_start(-1); busy = 2; frames(1); assert(up == U_START && job == J_NONE); frames(20); started();
    talk(1.5); answer(1, 0, 0, "", 0); assert(up == U_IDLE && recording);   // refused in the middle: all over again after
    rec_stop(1); frames(1); started(); frames(20); assert(up == U_FINISH && chunks == blocks);
    answer(0, 0, 200, "\1", 1); answer(0, 9, 3, "x", 1); assert(up == U_FINISH && !live);
    answer(0, 0, 1, "\0", 1); frames(30); assert(req[0] == 4);   // pending: asked for the result
    frames(30 * 60); assert(view == FAILED && trouble == T_SILENT && blocks);
    for (int k = 0; k < 30 * 11 && (up != U_START || job != J_SPEECH); k++) frames(1);
    started(); assert(view == BUSY); frames(20);   // tried again by itself
    transcript("After all"); assert(live == 1 && same(cur, "After all"));
    menu_pick(M_ONE, 1); assert(!live);
}

static void test_files(void)
{
    open_app(); stored(1); assert(copyOn && copy_kept == 1);
    static char w[701]; for (int i = 0; i < 700; i++) w[i] = i % 9 ? 'e' : ' '; w[0] = 'A';
    say(-1, w); int i = cur;
    frames(1); assert(method == 0xA2 && req[16] == req_n - 17 && !memcmp(req + req_n - 3, ".md", 3));
    uint8_t made[16]; memcpy(made, req, 16);
    frames(30 * 9); assert(job == J_NONE && docTrouble == T_SILENT);
    for (int n = asks; asks == n; ) frames(1);
    assert(method == 0xA2 && !memcmp(made, req, 16));      // asked again: the same operation
    file(7, 1); frames(3);
    assert(method == 0xA3 && req_n == 36 + 700 && !memcmp(req + 36, w, 700) && req[16] == 7 && req[32] == 1 && memcmp(made, req, 16));
    file(7, 2); assert(!waiting() && N[i].h.synced == N[i].h.ver);
    open_app(); assert(!waiting()); stored(1);                              // (as kept)
    open_note(i); show(NOTE);
    say(i, "More"); frames(3); assert(method == 0xA3 && req[32] == 2 && req_n == 36 + 705);
    answer(6, 0, 0, "", 0);                                                 // changed on the phone: left alone, a new file
    frames(40); assert(method == 0xA2); file(8, 1); frames(3); assert(method == 0xA3 && req[16] == 8); file(8, 2);
    assert(!waiting());
    open_note(i); show(NOTE); menu_pick(M_ONE, 1); assert(!live && N[i].used);
    frames(2); assert(method == 0xA5 && req_n == 36 && req[16] == 8 && req[32] == 2);
    file(8, 2); assert(!N[i].used && !kv[i].n);
    // the switch: turned off here, it's written on the phone before the phone's is read again
    menu_pick(M_SETTINGS, 0); frames(1); assert(!copyOn && copy_new == 1 && method == 0x61 && req_n == 6 && !memcmp(req, "\4copy0", 6));
    open_app(); assert(method == 0x61 && !copyOn); answer(0, 0, 0, "", 0); assert(copy_new == 0);
    take((const uint8_t *)"R1C", 3); frames(1); stored(1); assert(copyOn);  // changed on the phone's page
}

int main(void)
{
    test_sound();
    test_words();
    test_store();
    test_phone();
    test_files();
    puts("voicenotes: ok");
}
