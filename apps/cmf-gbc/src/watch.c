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
#include "single.c"

struct Machine {
    struct GB_Core core;
    uint8_t *cache;
    unsigned slots;
    uint16_t tags[512];
    uint16_t lookup[512];
    unsigned next_slot;
    uint8_t filename[11];
    int fault;
    unsigned pending_cycles;
    int32_t dc;
    size_t samples;
    int16_t audio[544]; // Three frames at 8 kHz, including catch-up frames.
    uint8_t ram[GB_SAVE_SIZE_MAX];
    uint16_t screen[144][160];
};

extern int read_bank(const uint8_t *name, unsigned bank, uint8_t *dest);

// GB_Core is the first field of Machine. Bank zero stays pinned for the header.
// Reserve a separate slot for the switchable lower window on MBC1.
static const unsigned char *map_bank(void *core, unsigned bank, unsigned window) {
    struct Machine *m = core;
    bank %= m->core.cart.rom_bank_max;
    if (!bank || m->slots >= m->core.cart.rom_bank_max)
        return m->cache + bank * 16384;
    // Do not repeatedly evict two hot banks that share a modulo index.
    // Keep the MBC1 lower window separate from the rotating upper cache.
    unsigned slot = window ? m->lookup[bank] : 1;
    if (!slot) {
        slot = m->next_slot++;
        if (m->next_slot == m->slots) m->next_slot = 2;
        m->lookup[m->tags[slot]] = 0;
        m->lookup[bank] = slot;
    }
    uint8_t *dest = m->cache + slot * 16384;
    if (m->tags[slot] != bank) {
        if (read_bank(m->filename, bank, dest) != 16384) {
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
    // Reject the DC component of TotalGB's unsigned channel amplitudes.
    int level = sample * 32;
    machine->dc += (level - machine->dc) / 64;
    if (machine->samples < sizeof(machine->audio) / sizeof(machine->audio[0]))
        machine->audio[machine->samples++] = (int16_t)(level - machine->dc);
}

void speaker(struct Machine *machine, int enabled) {
    machine->dc = 0;
    machine->samples = 0;
    GB_set_apu_callback(&machine->core, enabled ? mix : NULL, machine, enabled ? 8000 : 0);
}

size_t take_audio(struct Machine *machine, uint8_t *out, size_t capacity, size_t extra) {
    size_t n = machine->samples;
    machine->samples = 0;
    if (n == 0) return 0;
    size_t count = n + extra;
    if (count > capacity / 2) count = capacity / 2;
    if (count <= n) {
        memcpy(out, machine->audio, count * 2);
        return count * 2;
    }
    // Interpolate only when the watch cannot keep pace with three frames per refresh.
    uint32_t step = ((n - 1) << 16) / (count - 1);
    uint32_t pos = 0;
    for (size_t i = 0; i < count; ++i, pos += step) {
        size_t j = pos >> 16;
        int a = machine->audio[j];
        int b = machine->audio[j + (j + 1 < n)];
        int value = a + ((b - a) * (int)((pos >> 8) & 255) >> 8);
        out[2*i] = (uint8_t)value;
        out[2*i+1] = (uint8_t)(value >> 8);
    }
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

int boot(struct Machine *machine, uint8_t *rom, size_t length, size_t capacity, const uint8_t *name) {
    machine->cache = rom;
    machine->slots = capacity / 16384;
    machine->fault = 0;
    machine->pending_cycles = 0;
    memset(machine->tags, 0, sizeof(machine->tags));
    memset(machine->lookup, 0, sizeof(machine->lookup));
    machine->next_slot = 2;
    memcpy(machine->filename, name, 11);
    struct GB_Core *gb = &machine->core;
    if (!GB_init(gb)) return 0;
    memset(machine->ram, 0xff, sizeof(machine->ram));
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
    ((struct Machine *)gb)->pending_cycles += dots;
    gb->cycles_left_to_run -= dots;
}

static void run_frame(struct Machine *machine) {
    struct GB_Core *gb = &machine->core;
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
        machine->pending_cycles += gb->queued >> speed;
        unsigned total = gb->queued + cycles;
        gb->queued = 0;
        unsigned dots = total >> speed;
        GB_timer_run(gb, total);
        GB_ppu_run(gb, dots);
        machine->pending_cycles += cycles >> speed;
        if (machine->pending_cycles + gb->apu.next_sample_cycles >= gb->callback.apu_data.freq_reload)
            flush_audio(gb);
        gb->cycles_left_to_run -= cycles >> speed;
    }
    flush_audio(gb);
}

void advance(struct Machine *machine, uint8_t buttons, int render) {
    struct GB_Core *gb = &machine->core;
    uint8_t pressed = (uint8_t)~GB_get_buttons(gb);
    if (pressed != buttons) {
        GB_set_buttons(gb, pressed & ~buttons, false);
        if (buttons & ~pressed) GB_set_buttons(gb, buttons & ~pressed, true);
    }
    GB_set_pixels(gb, render ? machine->screen : NULL, 160, 2);
    run_frame(machine);
}

void blit(const struct Machine *machine, uint16_t *restrict frame) {
    for (int y = 0; y < 144; ++y) {
        // One pixel right of centre keeps both scaled rows word aligned.
        // Each source pixel becomes one word reused for both lines.
        uint32_t *top = (uint32_t *)(frame + (89 + y * 2) * 466 + 74);
        uint32_t *bottom = top + 233;
        const uint16_t *src = machine->screen[y];
        #pragma clang loop unroll_count(8)
        for (int x = 0; x < 160; ++x) {
            uint32_t pair = src[x] * 0x10001u;
            top[x] = bottom[x] = pair;
        }
    }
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
