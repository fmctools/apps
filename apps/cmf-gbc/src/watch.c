static const unsigned char *map_bank(void *core, unsigned bank, unsigned window);
#define CMF_BANK map_bank
#define CMF_RGB565 1
struct GB_Core;
static void flush_audio(struct GB_Core *gb);
#define CMF_FLUSH_AUDIO flush_audio
static unsigned poll_ly(struct GB_Core *gb);
#define CMF_POLL_LY poll_ly
static void sync_clocks(struct GB_Core *gb);
#define CMF_SYNC sync_clocks
#include <stdint.h>
static unsigned first_changed(struct GB_Core *gb, unsigned y, const uint32_t *line);
#define CMF_FIRST_CHANGED first_changed
// All transient acceleration state lives outside the serialized GB_State.
struct TileRow {
    uint32_t key, revision;
    uint32_t pixels[8];
};
struct VideoCache {
    struct TileRow rows[128];
    uint32_t revision[8], bursts, updates;
    uint8_t count[144], objects[144][10], height;
};
static struct VideoCache *video_cache(struct GB_Core *gb);
#define CMF_VIDEO video_cache
#include "single.c"

struct Machine {
    struct GB_Core core;
    uint8_t *cache;
    unsigned slots, pinned;
    uint32_t bank_crc[512];
    uint16_t tags[512];
    uint16_t lookup[512];
    unsigned next_slot;
    uint8_t referenced[512];
    struct VideoCache video;
    uint8_t filename[11];
    int fault;
    unsigned pending_cycles;
    int32_t dc;
    int32_t gain_q8;
    unsigned sample_phase;
    size_t samples;
    int16_t audio[272]; // Drained after each frame, including catch-up frames.
    uint8_t ram[GB_SAVE_SIZE_MAX];
    _Alignas(4) uint16_t screen[144][160];
    uint8_t scanlines;
    uint8_t changed;
    uint16_t dirty[2][144]; // Ten 16-pixel strips per line, per back buffer.
    uint32_t reads, blocks;
    uint8_t dense[144];
};

static struct VideoCache *video_cache(struct GB_Core *gb) {
    return &((struct Machine *)gb)->video;
}

extern int read_bank(const uint8_t *name, unsigned bank, uint8_t *dest, int cached, uint32_t expected);

// GB_Core is the first field of Machine. Bank zero stays pinned for the header.
// Reserve a separate slot for the switchable lower window on MBC1.
static const unsigned char *map_bank(void *core, unsigned bank, unsigned window) {
    struct Machine *m = core;
    bank %= m->core.cart.rom_bank_max;
    if (bank < m->pinned || m->slots >= m->core.cart.rom_bank_max)
        return m->cache + bank * 16384;
    // Do not repeatedly evict two hot banks that share a modulo index.
    // Keep the MBC1 lower window separate from the rotating upper cache.
    unsigned slot = window ? m->lookup[bank] : m->pinned;
    if (!slot) {
        // Second-chance replacement. Preserve frequently reused banks when
        // streaming through large areas, without speculative storage reads.
        for (;;) {
            slot = m->next_slot++;
            if (m->next_slot == m->slots) m->next_slot = m->pinned + 1;
            if (!m->referenced[slot]) break;
            m->referenced[slot] = 0;
        }
        m->lookup[m->tags[slot]] = 0;
        m->lookup[bank] = slot;
    }
    else if (window) m->referenced[slot] = 1;
    uint8_t *dest = m->cache + slot * 16384;
    if (m->tags[slot] != bank) {
        m->reads++;
        if (read_bank(m->filename, bank, dest, m->pinned > 1, m->bank_crc[bank]) != 16384) {
            m->fault = 1;
            return m->cache;
        }
        m->tags[slot] = bank;
    }
    return dest;
}

int bank_failed(const struct Machine *m) {
    return m->fault;
}

static void mix(void *user, struct GB_ApuCallbackData *channels) {
    struct Machine *machine = user;
    int sample = 0;
    for (int side = 0; side < 2; ++side) {
        sample += channels->ch1[side] + channels->ch2[side]
                + channels->ch3[side] + channels->ch4[side];
    }
    // Remove DC bias with one inexpensive high-pass stage at 8 kHz.
    int level = (sample * machine->gain_q8) >> 8;
    machine->dc += (level - machine->dc) / 16;
    if (machine->samples < sizeof(machine->audio) / sizeof(machine->audio[0]))
        machine->audio[machine->samples++] = (int16_t)(level - machine->dc);

    // 4,194,304 / 8,000 = 524 + 36/125 cycles per sample.
    // Carry the remainder across frames, independent of display timing.
    machine->sample_phase += 36;
    unsigned carry = machine->sample_phase >= 125;
    machine->sample_phase -= carry * 125;
    machine->core.callback.apu_data.freq_reload = 524 + carry;
}

void speaker(struct Machine *machine, int volume) {
    // The hardware gain has coarse steps. Apply a squared app-local level
    // so the lower settings stay useful on the small speaker.
    const int enabled = volume > 0;
    machine->pending_cycles = 0; // Never replay muted time when audio resumes.
    machine->gain_q8 = (volume * volume * 28 * 256 + 50) / 100;
    machine->dc = 0;
    machine->samples = 0;
    machine->sample_phase = 36; // First interval is already scheduled below.
    GB_set_apu_callback(&machine->core, enabled ? mix : NULL, machine, enabled ? 8000 : 0);
    if (enabled) {
        machine->core.callback.apu_data.freq_reload = 524;
        machine->core.apu.next_sample_cycles %= 524;
    }
}

size_t take_audio(struct Machine *machine, uint8_t *out, size_t capacity) {
    size_t count = machine->samples;
    machine->samples = 0;
    if (count > capacity / 2) count = capacity / 2;
    memcpy(out, machine->audio, count * 2);
    return count * 2;
}

size_t machine_size(void) {
    return sizeof(struct Machine);
}

static uint32_t rgb565(void *user, enum GB_ColourCallbackType type,
                       uint8_t r, uint8_t g, uint8_t b) {
    return (r << 11) | (g << 6) | ((g >> 4) << 5) | b;
}

// LCD enable can occur midway through a CPU budget. End that first
// frame inside vertical blank so a skipped frame never splits a scanline set.
static void align_video(void *user) {
    struct GB_Core *gb = user;
    if (gb->cycles_left_to_run > 4500) gb->cycles_left_to_run = 2048;
}

uint8_t *page_index(struct Machine *m) { return (uint8_t *)m->bank_crc; }

int boot(struct Machine *machine, uint8_t *rom, size_t length, size_t capacity, const uint8_t *name, unsigned pinned) {
    machine->cache = rom;
    machine->slots = capacity / 16384;
    machine->fault = 0;
    machine->pending_cycles = 0;
    memset(machine->tags, 0, sizeof(machine->tags));
    memset(machine->lookup, 0, sizeof(machine->lookup));
    machine->pinned = pinned;
    machine->next_slot = pinned + 1;
    memset(machine->referenced, 0, sizeof(machine->referenced));
    machine->reads = 0;
    memset(&machine->video, 0, sizeof(machine->video));
    memcpy(machine->filename, name, 11);
    struct GB_Core *gb = &machine->core;
    if (!GB_init(gb)) return 0;
    memset(machine->ram, 0xff, sizeof(machine->ram));
    machine->scanlines = 0;
    memset(machine->screen, 0, sizeof(machine->screen));
    GB_set_sram(gb, machine->ram, sizeof(machine->ram));
    GB_set_vblank_callback(gb, align_video, gb);
    GB_set_colour_callback(gb, rgb565, NULL);
    GB_set_pixels(gb, machine->screen, 160, 2);
    if (!GB_loadrom(gb, rom, length)) return 0;
    if (!GB_is_system_gbc(gb)) {
        const uint32_t shades[] = {0xeff6, 0x97cf, 0x448c, 0x10e5};
        for (int i = 0; i < 4; i++) {
            gb->palette.BG[i] = gb->palette.OBJ0[i] = gb->palette.OBJ1[i] = shades[i];
        }
        GB_update_all_colours_gb(gb);
    }
    return 1;
}

// Advance oscillators in batches, synchronizing before register access,
// frame sequencer edges and the instruction that produces the next sample.
static void flush_audio(struct GB_Core *gb) {
    struct Machine *machine = (struct Machine *)gb;
    if (machine->pending_cycles) {
        GB_apu_run(gb, machine->pending_cycles);
        machine->pending_cycles = 0;
    }
}

// During HALT, stop at the next observable timer, LCD or sample boundary.
// DIV must never advance across two upper-byte ticks in one timer update.
static unsigned idle_cycles(struct Machine *machine) {
    struct GB_Core *gb = &machine->core;
    unsigned speed = gb->cpu.double_speed;
    unsigned cycles = 256 - IO_DIV_LOWER;
    if (is_timer_enabled(gb)) {
        int timer = TAC_FREQ[IO_TAC & 3] - gb->timer.next_cycles;
        if (timer <= 0) return 4;
        if ((unsigned)timer < cycles) cycles = timer;
    }
    int dots = gb->cycles_left_to_run;
    if (GB_is_lcd_enabled(gb) && gb->ppu.next_cycles < dots)
        dots = gb->ppu.next_cycles;
    if (gb->callback.apu_data.freq_reload) {
        int sample = gb->callback.apu_data.freq_reload - gb->apu.next_sample_cycles
                     - (int)machine->pending_cycles;
        if (sample < dots) dots = sample;
    }
    if (dots <= 0) return 4;
    if (((unsigned)dots << speed) < cycles) cycles = (unsigned)dots << speed;
    return (cycles + 3) & ~3u;
}

// LDH A,(LY) / CP n / JR cc,-6 is a common LCD wait loop.
// Fold only complete taken iterations before the earliest hardware event.
// The caller executes CP once so all condition flags match the normal path.
static unsigned poll_ly(struct GB_Core *gb) {
    unsigned pc = gb->cpu.PC;
    if (pc < 2 || pc >= 0x7ffd || (pc & 4095) > 4092 ||
        gb->cpu.ime_delay || (gb->cpu.ime && (IO_IF & IO_IE & 31))) return 0;
    const uint8_t *code = gb->mmap[pc >> 12].ptr + (pc & 4095);
    if (code[0] != 0xfe || code[3] != 0xfa) return 0;
    unsigned ly = IO_LY;
    switch (code[2]) {
        case 0x20: if (ly == code[1]) return 0; break;
        case 0x28: if (ly != code[1]) return 0; break;
        case 0x30: if (ly < code[1]) return 0; break;
        case 0x38: if (ly >= code[1]) return 0; break;
        default: return 0;
    }
    return (gb->deadline - gb->queued) & ~31u;
}

// Only whole instructions strictly before the next hardware edge are queued.
// No divider carry, interrupt, LCD transition or sample can occur here.
// Register writes, speed changes and wave RAM reads terminate a batch.
static void sync_clocks(struct GB_Core *gb) {
    unsigned cycles = gb->queued;
    gb->deadline = 0;
    gb->queued = 0;
    if (!cycles) return;
    unsigned dots = cycles >> gb->cpu.double_speed;
    IO_DIV_LOWER += cycles;
    if (is_timer_enabled(gb)) gb->timer.next_cycles += cycles;
    if (GB_is_lcd_enabled(gb)) gb->ppu.next_cycles -= dots;
    if (gb->callback.apu_data.freq_reload) ((struct Machine *)gb)->pending_cycles += dots;
    gb->cycles_left_to_run -= dots;
}

static void run_frame(struct Machine *machine) {
    struct GB_Core *gb = &machine->core;
    // speaker() changes the callback only between frames. At volume zero,
    // DIV still clocks length, sweep and envelopes in timers.c, but no
    // oscillator work is queued for register accesses or frame boundaries.
    const int synth = gb->callback.apu_data.freq_reload != 0;
    gb->cycles_left_to_run += 70224;
    while (gb->cycles_left_to_run > 0) {
        gb->deadline = idle_cycles(machine);
        unsigned cycles;
        for (;;) {
            cycles = GB_cpu_run(gb, 0);
            if (gb->cpu.halt && cycles == 4 && !(IO_IF & IO_IE & 31) && gb->deadline)
                cycles = gb->deadline - gb->queued;
            if (gb->queued + cycles >= gb->deadline) break;
            gb->queued += cycles;
        }
        // Account for earlier instructions before a possible DIV/APU edge.
        unsigned speed = gb->cpu.double_speed;
        // The vblank callback may shorten the frame. Let it see exactly
        // the budget remaining before the instruction that crossed the edge.
        gb->cycles_left_to_run -= gb->queued >> speed;
        if (synth) machine->pending_cycles += gb->queued >> speed;
        unsigned total = gb->queued + cycles;
        gb->queued = 0;
        unsigned dots = total >> speed;
        GB_timer_run(gb, total);
        GB_ppu_run(gb, dots);
        if (synth) {
            machine->pending_cycles += cycles >> speed;
            if (machine->pending_cycles + gb->apu.next_sample_cycles >= gb->callback.apu_data.freq_reload)
                flush_audio(gb);
        }
        gb->cycles_left_to_run -= cycles >> speed;
    }
    if (synth) flush_audio(gb);
}

int advance(struct Machine *machine, uint8_t buttons, int render) {
    machine->changed = !machine->scanlines;
    struct GB_Core *gb = &machine->core;
    uint8_t pressed = (uint8_t)~GB_get_buttons(gb);
    if (pressed != buttons) {
        GB_set_buttons(gb, pressed & ~buttons, false);
        if (buttons & ~pressed) GB_set_buttons(gb, buttons & ~pressed, true);
    }
    GB_set_pixels(gb, render ? machine->screen : NULL, 160, 2);
    run_frame(machine);
    return machine->changed;
}

void start_video(struct Machine *machine, int scanlines) {
    machine->scanlines = scanlines;
    memset(machine->dirty, 0xff, sizeof(machine->dirty));
    memset(&machine->video, 0, sizeof(machine->video));
    machine->reads = 0;
    machine->blocks = 0;
    memset(machine->dense, 0, sizeof(machine->dense));
}

// Compare against the native 160x144 image before overwriting it. Ignore the
// priority metadata in the high half of each PPU pixel. Never rely on a hash.
static unsigned first_changed(struct GB_Core *gb, unsigned y, const uint32_t *line) {
    struct Machine *m = (struct Machine *)gb;
    if (!m->scanlines) return 0;
    const uint16_t *old = m->screen[y];
    unsigned mask = 0;
    // In scrolling areas a change in the first 16 pixels predicts a long
    // run. Prefer a contiguous write until motion subsides.
    if (m->dense[y]) {
        for (unsigned j = 0; j < 16; j += 2) {
            uint32_t pair;
            __builtin_memcpy(&pair, old+j, sizeof(pair));
            if (pair != ((uint16_t)line[j] | (line[j+1] << 16))) {
                m->changed = 1;
                m->dirty[0][y] = m->dirty[1][y] = 0x3ff;
                --m->dense[y];
                return 0;
            }
        }
        m->dense[y] = 0;
    }
    for (unsigned i = 0; i < 160; i += 16) {
        uint32_t diff = 0;
        #pragma clang loop unroll(full)
        for (unsigned j = 0; j < 16; j += 2) {
            uint32_t pair;
            __builtin_memcpy(&pair, old+i+j, sizeof(pair));
            diff |= pair ^ ((uint16_t)line[i+j] | (line[i+j+1] << 16));
        }
        if (diff) {
            mask |= 1u << (i / 16);
            // Stop comparing a scrolling row after two consecutive changes.
            if (i && (mask & (1u << (i / 16 - 1)))) {
                if (i == 16) m->dense[y] = 6;
                mask |= (0x3ffu << (i / 16)) & 0x3ffu;
                break;
            }
        }
    }
    if (!mask) return 160;
    m->changed = 1;
    m->dirty[0][y] |= mask;
    m->dirty[1][y] |= mask;
    return __builtin_ctz(mask) * 16;
}

void blit(struct Machine *machine, uint16_t *restrict frame, unsigned buffer, int fresh) {
    // Each back buffer gets its own black gaps on first use. The 466-pixel
    // stride includes the side controls, so clear only the game rectangle.
    if (fresh && machine->scanlines) {
        for (unsigned row = 0; row < 288; ++row)
            memset(frame + (89 + row) * 466 + 74, 0, 320 * sizeof(*frame));
    }
    unsigned blocks = 0;
    for (unsigned y = 0; y < 144; ++y) {
        unsigned bits = 0x3ff;
        if (machine->scanlines) {
            if (!fresh) bits = machine->dirty[buffer][y] & 0x3ff;
            machine->dirty[buffer][y] = 0;
        }
        if (!bits) continue;
        uint32_t *top = (uint32_t *)(frame + (89 + y * 2) * 466 + 74);
        const uint16_t *src = machine->screen[y];
        if (bits == 0x3ff) {
            // The full-row path avoids dirty-strip bounds and bookkeeping.
            #pragma clang loop unroll_count(8)
            for (unsigned x = 0; x < 160; ++x)
                top[x] = src[x] * 0x10001u;
            if (!machine->scanlines) memcpy(top + 233, top, 160 * sizeof(*top));
            blocks += 10;
            continue;
        }
        // Only scanlines can have a partial strip mask.
        do {
            unsigned left = __builtin_ctz(bits);
            unsigned right = left + __builtin_ctz(~(bits >> left));
            bits &= ~((1u << right) - 1);
            blocks += right - left;
            #pragma clang loop unroll_count(8)
            for (unsigned x = left * 16; x < right * 16; ++x) {
                uint32_t pair = src[x] * 0x10001u;
                top[x] = pair;
            }
        } while (bits);
    }
    machine->blocks += blocks;
}

void video_stats(struct Machine *m, uint32_t out[4]) {
    out[0] = m->reads;
    out[1] = m->video.bursts;
    out[2] = m->video.updates;
    out[3] = m->blocks;
    m->reads = m->video.bursts = m->video.updates = m->blocks = 0;
}

size_t battery_size(struct Machine *machine) {
    return GB_has_save(&machine->core) ? GB_calculate_savedata_size(&machine->core) : 0;
}

uint8_t *battery(struct Machine *machine) {
    return machine->ram;
}

size_t snapshot_size(void) {
    return sizeof(struct GB_State);
}

int snapshot(struct Machine *machine, struct GB_State *data, int restore) {
    if (restore) {
        if (!GB_loadstate(&machine->core, data)) return 0;
        machine->core.cycles_left_to_run = 0;
        return 1;
    }
    return GB_savestate(&machine->core, data);
}

// Renew only an already scheduled stock input timeout. The firmware owns
// both the work item and its callback, so app memory is never queued.
void renew_input_boost(void) {
    // Only the known WP2 firmware has this input work item. Leave WP3 to its loader.
    if (*(const volatile uint32_t *)0x1014a978 != 0x38013078) return;
    static unsigned checked;
    if (!checked) {
        const volatile uint16_t *work_init = (void *)0x1014a946;
        const volatile uint32_t *schedule = (void *)0x101be22c;
        const volatile uint32_t *callback = (void *)0x1014a770;
        checked = (work_init[0] == 0x6828 && work_init[1] == 0x490c
                   && schedule[1] == 0xea21bf13 && callback[0] == 0xf04fb538
                   && *(const volatile uint32_t *)0x1014a978 == 0x38013078) ? 1 : 2;
    }
    if (checked != 1) return;
    volatile uint8_t *input = (void *)0x38013078;
    if (*(volatile uint8_t **)0x38037d74 != input) return;
    void *work = (void *)(input + 0x168);
    unsigned old;
    __asm__ volatile("mrs %0, basepri\nmsr basepri_max, %1\nisb"
                     : "=&r"(old) : "r"(0x20) : "memory");
    // Zephyr delayed flag, idle desired state, and currently held boost.
    // Checking inside the interrupt lock prevents reviving expired work.
    if (*(volatile uint32_t *)(input + 0x16c) == 0x1014a771
        && input[0x162] == 0 && input[0x163] == 1
        && (*(volatile uint32_t *)(input + 0x174) & 8u)) {
        ((int (*)(void *, int))0x101be22f)(work, 2000);
    }
    __asm__ volatile("msr basepri, %0\nisb" :: "r"(old) : "memory");
}
