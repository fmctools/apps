#include "ppu.h"
#include "../internal.h"
#include "../gb.h"
#include "types.h"

#include <assert.h>
#include <stdint.h>
#include <string.h>

#if GBC_ENABLE

#define GBC_PPU PPU.system.gbc

// store a 1 when bg / win writes to the screen
// this is used by obj rendering to check firstly if
// the bg always has priority.
// if it does, then it checks this buffer for a 1
// at the same xpos, if its 1, rendering that pixel is skipped.
struct GbcPrioBuf
{
    // 1 = prio, 0 = no prio
    bool prio[GB_SCREEN_WIDTH];
    // 0-3
    uint8_t colour_id[GB_SCREEN_WIDTH];
};

static inline void gbc_update_colours(struct GB_Core* gb, bool dirty[8], uint32_t map[8][4], const uint8_t palette_mem[64])
{
    if (gb->callback.colour == NULL)
    {
        memset(dirty, 0, sizeof(bool) * 8);
        return;
    }

    for (uint8_t palette = 0; palette < 8; ++palette)
    {
        if (dirty[palette] == true)
        {
            dirty[palette] = false;
            #ifdef CMF_VIDEO
            CMF_VIDEO(gb)->updates++;
            if (map == GBC_PPU.bg_colours) {
                struct VideoCache *v = CMF_VIDEO(gb);
                if (++v->revision[palette] == 0)
                    memset(v->rows, 0, sizeof(v->rows));
            }
            #endif

            for (uint8_t colours = 0, pos = 0; colours < 4; colours++, pos += 2)
            {
                const uint8_t col_a = palette_mem[(palette * 8) + pos + 0];
                const uint8_t col_b = palette_mem[(palette * 8) + pos + 1];

                const uint16_t pair = (col_b << 8) | col_a;

                const uint8_t r = (pair >> 0x0) & 0x1F;
                const uint8_t g = (pair >> 0x5) & 0x1F;
                const uint8_t b = (pair >> 0xA) & 0x1F;

                #ifdef CMF_VIDEO
                // The watch palette is always RGB565, including the replicated green bit.
                map[palette][colours] = (r << 11) | (g << 6) | ((g >> 4) << 5) | b;
                #else
                map[palette][colours] = gb->callback.colour(gb->callback.user_colour, GB_ColourCallbackType_GBC, r, g, b);
                #endif
                #ifdef CMF_RGB565
                // RGB565 uses only the low half. Cache the colour index once
                // per palette change for background/sprite priority tests.
                if (map == GBC_PPU.bg_colours)
                    map[palette][colours] |= (uint32_t)colours << 16;
                #endif
            }
        }
    }
}

static inline bool is_bcps_auto_increment(const struct GB_Core* gb)
{
    return (IO_BCPS & 0x80) > 0;
}

static inline bool is_ocps_auto_increment(const struct GB_Core* gb)
{
    return (IO_OCPS & 0x80) > 0;
}

static inline uint8_t get_bcps_index(const struct GB_Core* gb)
{
    return IO_BCPS & 0x3F;
}

static inline uint8_t get_ocps_index(const struct GB_Core* gb)
{
    return IO_OCPS & 0x3F;
}

static inline void bcps_increment(struct GB_Core* gb)
{
    if (is_bcps_auto_increment(gb) == true)
    {
        // only increment the lower 5 bits.
        // set back the increment bit after.
        IO_BCPS = ((IO_BCPS + 1) & 0x3F) | (0xC0);
    }
}

static inline void ocps_increment(struct GB_Core* gb)
{
    if (is_ocps_auto_increment(gb) == true)
    {
        // only increment the lower 5 bits.
        // set back the increment bit after.
        IO_OCPS = ((IO_OCPS + 1) & 0x3F) | (0xC0);
    }
}

void GBC_on_bcpd_update(struct GB_Core* gb)
{
    IO_BCPD = GBC_PPU.bg_palette[get_bcps_index(gb)];
}

void GBC_on_ocpd_update(struct GB_Core* gb)
{
    IO_OCPD = GBC_PPU.obj_palette[get_ocps_index(gb)];
}

void GB_bcpd_write(struct GB_Core* gb, uint8_t value)
{
    const uint8_t index = get_bcps_index(gb);

    // this is 0-7
    assert((index >> 3) <= 7);
    PPU.dirty_bg[index >> 3] |= GBC_PPU.bg_palette[index] != value;

    GBC_PPU.bg_palette[index] = value;
    bcps_increment(gb);

    GBC_on_bcpd_update(gb);
}

void GB_ocpd_write(struct GB_Core* gb, uint8_t value)
{
    const uint8_t index = get_ocps_index(gb);

    // this is 0-7
    assert((index >> 3) <= 7);
    PPU.dirty_obj[index >> 3] |= GBC_PPU.obj_palette[index] != value;

    GBC_PPU.obj_palette[index] = value;
    ocps_increment(gb);

    GBC_on_ocpd_update(gb);
}

bool GB_is_hdma_active(const struct GB_Core* gb)
{
    return PPU.hdma_length > 0;
}

static FORCE_INLINE uint8_t hdma_read(const struct GB_Core* gb, const uint16_t addr)
{
    const struct GB_MemMapEntry* entry = &gb->mmap[addr >> 12];

    return entry->ptr[addr & entry->mask];
}

static FORCE_INLINE void hdma_write(struct GB_Core* gb, const uint16_t addr, const uint8_t value)
{
    PPU.vram[IO_VBK][addr & 0x1FFF] = value;
}

// CGB DMA is normally 16-byte aligned. Resolve the mapping once per
// burst, keeping the byte path for mirrors, wraparound and VRAM aliases.
static inline void transfer_burst(struct GB_Core *gb)
{
    #ifdef CMF_VIDEO
    CMF_VIDEO(gb)->bursts++;
    #endif
    const uint16_t src = PPU.hdma_src_addr;
    const uint16_t dst = PPU.hdma_dst_addr;
    const struct GB_MemMapEntry *entry = &gb->mmap[src >> 12];
    if (!((src | dst) & 15) && (entry->mask & 15) == 15 &&
        (src < 0x8000 || (src >= 0xa000 && src < 0xe000))) {
        __builtin_memcpy(&PPU.vram[IO_VBK][dst & 0x1fff], entry->ptr + (src & entry->mask), 16);
        PPU.hdma_src_addr += 16;
        PPU.hdma_dst_addr += 16;
    } else {
        for (unsigned i = 0; i < 16; ++i)
            hdma_write(gb, PPU.hdma_dst_addr++, hdma_read(gb, PPU.hdma_src_addr++));
    }
}

void perform_hdma(struct GB_Core* gb)
{
    assert(GB_is_hdma_active(gb) == true);
    transfer_burst(gb);
    PPU.hdma_length -= 0x10;

    --IO_HDMA5;

    // finished!
    if (PPU.hdma_length == 0)
    {
        PPU.hdma_length = 0;

        IO_HDMA5 = 0xFF;
    }
}

uint8_t GB_hdma5_read(const struct GB_Core* gb)
{
    return IO_HDMA5;
}

void GB_hdma5_write(struct GB_Core* gb, uint8_t value)
{
    // lower 6-bits are the length + 1 * 0x10
    const uint16_t dma_len = ((value & 0x7F) + 1) * 0x10;

    // by checking bit-7 of value, it returns the type of dma to perform.
    const uint8_t mode = value & 0x80;

    enum GB_HDMA5Mode
    {
        GDMA = 0x00,
        HDMA = 0x80
    };

    if (mode == GDMA)
    {
        // setting bit-7 = 0 whilst a HDMA is currently active
        // actually disables that transfer
        if (GB_is_hdma_active(gb) == true)
        {
            IO_HDMA5 = ((PPU.hdma_length >> 4) - 1) | 0x80;
            PPU.hdma_length = 0;
        }
        else
        {
            // GDMA are performed immediately
            for (uint16_t i = 0; i < dma_len; i += 16)
                transfer_burst(gb);

            // it's unclear if all HDMA regs are set to 0xFF post transfer,
            // HDMA5 is, but not sure about the rest.
            IO_HDMA5 = 0xFF;
        }
    }
    else
    {
        PPU.hdma_length = dma_len;

        // set that the transfer is active.
        IO_HDMA5 = value & 0x7F;
    }
}

struct GBC_BgAttribute
{
    bool prio;
    bool yflip;
    bool xflip;
    uint8_t bank;
    uint8_t pal;
};

struct GBC_BgAttributes
{
    struct GBC_BgAttribute a[32];
};

static FORCE_INLINE struct GBC_BgAttribute gbc_get_bg_attr(const uint8_t v)
{
    return (struct GBC_BgAttribute)
    {
        .prio   = (v & 0x80) > 0,
        .yflip  = (v & 0x40) > 0,
        .xflip  = (v & 0x20) > 0,
        .bank   = (v & 0x08) > 0,
        .pal    = (v & 0x07),
    };
}

static inline struct GBC_BgAttributes gbc_fetch_bg_attr(const struct GB_Core* gb, uint16_t map, uint8_t tile_y)
{
    struct GBC_BgAttributes attrs = {0};

    const uint8_t* ptr = &PPU.vram[1][(map + (tile_y * 32)) & 0x1FFF];

    for (size_t i = 0; i < ARRAY_SIZE(attrs.a); ++i)
    {
        attrs.a[i] = gbc_get_bg_attr(ptr[i]);
    }

    return attrs;
}

struct GBC_Sprite
{
    int16_t y;
    int16_t x;
    uint8_t i;
    // gbc sprite and bg attr have the same layout
    struct GBC_BgAttribute a;
};

struct GBC_Sprites
{
    struct GBC_Sprite sprite[10];
    uint8_t count;
};

static inline struct GBC_Sprites gbc_sprite_fetch(const struct GB_Core* gb)
{
    struct GBC_Sprites sprites = {0};

    const uint8_t sprite_size = GB_get_sprite_size(gb);
    const uint8_t ly = IO_LY;

    #ifdef CMF_VIDEO
    struct VideoCache *v = CMF_VIDEO((struct GB_Core *)gb);
    if (v->height != sprite_size) {
        memset(v->count, 0, sizeof(v->count));
        // Preserve OAM order and the ten-object limit, even for hidden X.
        for (unsigned i = 0; i < sizeof(PPU.oam); i += 4) {
            int top = (int)PPU.oam[i] - 16;
            int end = top + sprite_size;
            if (end > 144) end = 144;
            for (int y = top < 0 ? 0 : top; y < end; ++y)
                if (v->count[y] < 10) v->objects[y][v->count[y]++] = i;
        }
        v->height = sprite_size;
    }
    sprites.count = v->count[ly];
    for (unsigned n = 0; n < sprites.count; ++n) {
        const uint8_t *obj = &PPU.oam[v->objects[ly][n]];
        sprites.sprite[n] = (struct GBC_Sprite){
            .y = obj[0]-16, .x = obj[1]-8, .i = obj[2], .a = gbc_get_bg_attr(obj[3])
        };
    }
    #else
    for (size_t i = 0; i < ARRAY_SIZE(PPU.oam); i += 4)
    {
        const int16_t sprite_y = PPU.oam[i + 0] - 16;

        // check if the y is in bounds!
        if (ly >= sprite_y && ly < (sprite_y + sprite_size))
        {
            struct GBC_Sprite* sprite = &sprites.sprite[sprites.count];

            sprite->y = sprite_y;
            sprite->x = PPU.oam[i + 1] - 8;
            sprite->i = PPU.oam[i + 2];
            sprite->a = gbc_get_bg_attr(PPU.oam[i + 3]);

            ++sprites.count;

            // only 10 sprites per line!
            if (sprites.count == 10)
            {
                break;
            }
        }
    }

    #endif
    return sprites;
}

#ifdef CMF_RGB565
// Expand four bits into alternating positions. The two bitplanes together
// give eight consecutive two-bit palette indices in display order.
#define EXPAND4(n) (((n)&1) | (((n)&2)<<1) | (((n)&4)<<2) | (((n)&8)<<3))
#define PLANE_ROW(h) \
    EXPAND4(h)*256+0, EXPAND4(h)*256+1, EXPAND4(h)*256+4, EXPAND4(h)*256+5, \
    EXPAND4(h)*256+16, EXPAND4(h)*256+17, EXPAND4(h)*256+20, EXPAND4(h)*256+21, \
    EXPAND4(h)*256+64, EXPAND4(h)*256+65, EXPAND4(h)*256+68, EXPAND4(h)*256+69, \
    EXPAND4(h)*256+80, EXPAND4(h)*256+81, EXPAND4(h)*256+84, EXPAND4(h)*256+85
static const uint16_t plane[256] = {
    PLANE_ROW(0), PLANE_ROW(1), PLANE_ROW(2), PLANE_ROW(3),
    PLANE_ROW(4), PLANE_ROW(5), PLANE_ROW(6), PLANE_ROW(7),
    PLANE_ROW(8), PLANE_ROW(9), PLANE_ROW(10), PLANE_ROW(11),
    PLANE_ROW(12), PLANE_ROW(13), PLANE_ROW(14), PLANE_ROW(15)
};
#undef PLANE_ROW
#undef EXPAND4

// Eight guard pixels at either end allow whole-tile stores even for
// fractional scrolling and windows beginning to the left of the LCD.
static void cmf_tiles(struct GB_Core* gb, uint32_t *line, unsigned map,
                      uint8_t y, unsigned column, int x, int end)
{
    unsigned row = (map + (y >> 3) * 32) & 0x1fff;
    const uint8_t *tiles = &PPU.vram[0][row];
    const uint8_t *attrs = &PPU.vram[1][row];
    for (; x < end; x += 8, ++column) {
        unsigned i = column & 31;
        unsigned attr = attrs[i];
        unsigned dy = (y & 7) ^ ((attr & 64) ? 7 : 0);
        unsigned addr = GB_get_tile_offset(gb, tiles[i], dy) & 0x1fff;
        const uint8_t *src = &PPU.vram[(attr >> 3) & 1][addr];
        const uint32_t *pal = GBC_PPU.bg_colours[attr & 7];
        unsigned priority = (attr & 128) << 11;
        // A solid row needs a single lookup, including nonzero colours.
        if ((uint8_t)(src[0] + 1) <= 1 && (uint8_t)(src[1] + 1) <= 1) {
            uint32_t colour = pal[(src[0] & 1) | (src[1] & 2)] | priority;
            #pragma clang loop unroll(full)
            for (int n = 0; n < 8; ++n)
                line[x+n] = colour;
            continue;
        }
        #ifdef CMF_VIDEO
        // Validate the two live bytes, palette revision, flip and priority.
        // This also covers DMA writes without hooks on each VRAM access.
        struct VideoCache *v = CMF_VIDEO(gb);
        unsigned key = src[0] | (src[1] << 8) | ((attr & 0xa7) << 16) | 0x1000000;
        struct TileRow *cached = &v->rows[((addr >> 1) ^ (addr >> 8) ^ attr) & 127];
        unsigned rev = v->revision[attr & 7];
        if (cached->key == key && cached->revision == rev) {
            __builtin_memcpy(line+x, cached->pixels, sizeof(cached->pixels));
            continue;
        }
        #endif
        unsigned lo = plane[src[0]], hi = plane[src[1]];
        // RBIT reverses the bit order inside each pair too.
        unsigned ids = (attr & 32) ? lo | (hi << 1)
                                   : __builtin_bitreverse32(hi | (lo << 1)) >> 16;
        #pragma clang loop unroll(full)
        for (int n = 0; n < 8; ++n) {
            unsigned id = (ids >> (2*n)) & 3;
            // Upper bits are discarded by the RGB565 output stage.
            line[x+n] = pal[id] | priority;
        }
        #ifdef CMF_VIDEO
        cached->key = key;
        cached->revision = rev;
        __builtin_memcpy(cached->pixels, line+x, sizeof(cached->pixels));
        #endif
    }
}
#else
static void render_bg_gbc(struct GB_Core* gb, uint32_t pixels[160], struct GbcPrioBuf* prio_buf)
{
    const uint8_t scanline = IO_LY;
    const uint8_t base_tile_x = IO_SCX >> 3;
    const uint8_t sub_tile_x = (IO_SCX & 7);
    const uint8_t pixel_y = (scanline + IO_SCY);
    const uint8_t tile_y = pixel_y >> 3;
    const uint8_t sub_tile_y = (pixel_y & 7);

    /* array maps */
    const uint8_t* vram_map = &PPU.vram[0][(GB_get_bg_map_select(gb) + (tile_y * 32)) & 0x1FFF];
    const struct GBC_BgAttributes attr_map = gbc_fetch_bg_attr(gb, GB_get_bg_map_select(gb), tile_y);

    for (uint8_t tile_x = 0; tile_x <= 20; ++tile_x)
    {
        const int16_t x_index_offset = (tile_x * 8) - sub_tile_x;

        // rest of the tiles won't be drawn onscreen
        // this only happens if sub_tile_x == 0
        if (x_index_offset >= GB_SCREEN_WIDTH)
        {
            break;
        }

        /* calc the map index */
        const uint8_t map_x = (base_tile_x + tile_x) & 31;

        /* fetch the tile number and attributes */
        const uint8_t tile_num = vram_map[map_x];
        const struct GBC_BgAttribute* attr = &attr_map.a[map_x];

        const uint16_t offset = GB_get_tile_offset(gb, tile_num, attr->yflip ? 7 - sub_tile_y : sub_tile_y);

        const uint8_t byte_a = GB_vram_read(gb, offset + 0, attr->bank);
        const uint8_t byte_b = GB_vram_read(gb, offset + 1, attr->bank);

        const uint8_t* bit = attr->xflip ? PIXEL_BIT_GROW : PIXEL_BIT_SHRINK;

        for (uint8_t x = 0; x < 8; ++x)
        {
            const int16_t x_index = x_index_offset + x;

            if (x_index >= GB_SCREEN_WIDTH)
            {
                break;
            }

            if (x_index < 0)
            {
                continue;
            }

            const uint8_t colour_id = ((!!(byte_b & bit[x])) << 1) | (!!(byte_a & bit[x]));

            /* set priority */
            prio_buf->prio[x_index] = attr->prio;
            prio_buf->colour_id[x_index] = colour_id;

            const uint32_t colour = GBC_PPU.bg_colours[attr->pal][colour_id];

            pixels[x_index] = colour;
        }
    }
}

static void render_win_gbc(struct GB_Core* gb, uint32_t pixels[160], struct GbcPrioBuf* prio_buf)
{
    const uint8_t base_tile_x = 20 - (IO_WX >> 3);
    const int16_t sub_tile_x = IO_WX - 7;
    const uint8_t pixel_y = PPU.window_line;
    const uint8_t tile_y = pixel_y >> 3;
    const uint8_t sub_tile_y = (pixel_y & 7);

    bool did_draw = false;

    const uint8_t* vram_map = &PPU.vram[0][(GB_get_win_map_select(gb) + (tile_y * 32)) & 0x1FFF];
    const struct GBC_BgAttributes attr_map = gbc_fetch_bg_attr(gb, GB_get_win_map_select(gb), tile_y);

    for (uint8_t tile_x = 0; tile_x <= base_tile_x; ++tile_x)
    {
        const uint8_t x_index_offset = (tile_x * 8) + sub_tile_x;

        // skip this one as it'll never be drawn
        if (x_index_offset >= GB_SCREEN_WIDTH && x_index_offset <= 255-7)
        {
            continue;
        }

        /* fetch the tile number and attributes */
        const uint8_t tile_num = vram_map[tile_x];
        const struct GBC_BgAttribute* attr = &attr_map.a[tile_x];

        const uint16_t offset = GB_get_tile_offset(gb, tile_num, attr->yflip ? 7 - sub_tile_y : sub_tile_y);

        const uint8_t byte_a = GB_vram_read(gb, offset + 0, attr->bank);
        const uint8_t byte_b = GB_vram_read(gb, offset + 1, attr->bank);

        const uint8_t* bit = attr->xflip ? PIXEL_BIT_GROW : PIXEL_BIT_SHRINK;

        for (uint8_t x = 0; x < 8; ++x)
        {
            const uint8_t x_index = x_index_offset + x;

            if (x_index >= GB_SCREEN_WIDTH)
            {
                continue; // we don't break because the screen scrolls in from the right
            }

            did_draw |= true;

            const uint8_t colour_id = ((!!(byte_b & bit[x])) << 1) | (!!(byte_a & bit[x]));

            /* set priority */
            prio_buf->prio[x_index] = attr->prio;
            prio_buf->colour_id[x_index] = colour_id;

            const uint32_t colour = GBC_PPU.bg_colours[attr->pal][colour_id];

            pixels[x_index] = colour;
        }
    }

    if (did_draw)
    {
        ++PPU.window_line;
    }
}

#endif

static void render_obj_gbc(struct GB_Core* gb, uint32_t pixels[160], const struct GbcPrioBuf* prio_buf)
{
    const uint8_t scanline = IO_LY;
    const uint8_t sprite_size = GB_get_sprite_size(gb);

    /* check if the bg always has prio over obj */
    const bool bg_prio = (IO_LCDC & 0x1) > 0;

    const struct GBC_Sprites sprites = gbc_sprite_fetch(gb);
    if (sprites.count == 0) return;

    /* gbc uses oam prio rather than x-pos */
    /* so we need to keep track if a obj has already */
    /* been written to from a previous oam entry! */
    bool oam_priority[GB_SCREEN_WIDTH] = {0};

    for (uint8_t i = 0; i < sprites.count; ++i)
    {
        const struct GBC_Sprite* sprite = &sprites.sprite[i];

        /* check if the sprite has a chance of being on screen */
        /* + 8 because thats the width of each sprite (8 pixels) */
        if (sprite->x == -8 || sprite->x >= GB_SCREEN_WIDTH)
        {
            continue;
        }

        const uint8_t sprite_line = sprite->a.yflip ? sprite_size - 1 - (scanline - sprite->y) : scanline - sprite->y;
        /* when in 8x16 size, bit-0 is ignored of the tile_index */
        const uint8_t tile_index = sprite_size == 16 ? sprite->i & 0xFE : sprite->i;
        const uint16_t offset = (((sprite_line) << 1) + (tile_index << 4));

        const uint8_t byte_a = GB_vram_read(gb, offset + 0, sprite->a.bank);
        const uint8_t byte_b = GB_vram_read(gb, offset + 1, sprite->a.bank);

        const uint8_t* bit = sprite->a.xflip ? PIXEL_BIT_GROW : PIXEL_BIT_SHRINK;

        for (int8_t x = 0; x < 8; ++x)
        {
            const int16_t x_index = sprite->x + x;

            /* sprite is offscreen, exit loop now */
            if (x_index >= GB_SCREEN_WIDTH)
            {
                break;
            }

            /* ensure that we are in bounds */
            if (x_index < 0)
            {
                continue;
            }

            /* check if this has already been written to */
            /* from a previous oam entry */
            if (oam_priority[x_index])
            {
                continue;
            }

            const uint8_t colour_id = ((!!(byte_b & bit[x])) << 1) | (!!(byte_a & bit[x]));

            /* this tests if the obj is transparrent */
            if (colour_id == 0)
            {
                continue;
            }

            if (bg_prio == 1)
            {
                #ifdef CMF_RGB565
                const unsigned bg = pixels[x_index] >> 16;
                if ((bg & 3) && ((bg & 4) || sprite->a.prio)) continue;
                #else
                /* this tests if bg always has priority over obj */
                if (prio_buf->prio[x_index] && prio_buf->colour_id[x_index])
                {
                    continue;
                }

                /* this tests if bg col 1-3 has priority, */
                /* then checks if the col is non-zero, if yes, skip */
                if (sprite->a.prio && prio_buf->colour_id[x_index])
                {
                    continue;
                }
                #endif
            }

            /* save that we have already written to this xpos so the next */
            /* oam entries cannot overwrite this pixel! */
            oam_priority[x_index] = true;

            const uint32_t colour = GBC_PPU.obj_colours[sprite->a.pal][colour_id];

            pixels[x_index] = colour;
        }
    }
}

void GBC_render_scanline(struct GB_Core* gb)
{
    #ifdef CMF_RGB565
    uint32_t padded[176];
    uint32_t *scanline = padded + 8;
    #else
    struct GbcPrioBuf prio_buf = {0};
    uint32_t scanline[160] = {0};
    #endif

    // update the bg colour palettes
    gbc_update_colours(gb, PPU.dirty_bg, GBC_PPU.bg_colours, GBC_PPU.bg_palette);
    // update the obj colour palettes
    gbc_update_colours(gb, PPU.dirty_obj, GBC_PPU.obj_colours, GBC_PPU.obj_palette);

    #ifdef CMF_RGB565
    const int split = GB_is_win_enabled(gb) && IO_WX <= 166 && IO_WY <= IO_LY
                      ? (int)IO_WX - 7 : 160;
    if (split > 0)
        cmf_tiles(gb, scanline, GB_get_bg_map_select(gb), IO_LY + IO_SCY,
                  IO_SCX >> 3, -(int)(IO_SCX & 7), split);
    if (split < 160)
        cmf_tiles(gb, scanline, GB_get_win_map_select(gb), PPU.window_line++, 0, split, 160);
    if (GB_is_obj_enabled(gb))
        render_obj_gbc(gb, scanline, NULL);
    #else
    render_bg_gbc(gb, scanline, &prio_buf);

    /* WX=0..166, WY=0..143 */
    if ((GB_is_win_enabled(gb)) && (IO_WX <= 166) && (IO_WY <= 143) && (IO_WY <= IO_LY))
    {
        render_win_gbc(gb, scanline, &prio_buf);
    }

    if (LIKELY(GB_is_obj_enabled(gb)))
    {
        render_obj_gbc(gb, scanline, &prio_buf);
    }

    #endif
    write_scanline_to_frame(gb, scanline);
}

#undef GBC_PPU

#endif // #if GBC_ENABLE
