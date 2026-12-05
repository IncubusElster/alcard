// SPDX-License-Identifier: GPL-3.0-or-later
// Freestanding U-Boot "go" application for the standard BCM2837 Cardputer Zero.
// No heap, interrupts, Linux services or persistent writes.
#include <stdbool.h>
#include <stdint.h>
#include "assets.h"

#define GPIO ((volatile uint32_t *)0x3f200000UL)
#define SPI0 ((volatile uint32_t *)0x3f204000UL)
#define BSC1 ((volatile uint32_t *)0x3f804000UL)
#define TIMER_LOW (*(volatile uint32_t *)0x3f003004UL)
enum { BSC_CTRL, BSC_STATUS, BSC_LEN, BSC_ADDR, BSC_FIFO, BSC_DIV };
enum { BSC_DONE = 2, BSC_ERR = 0x300, BSC_CLEAR = 0x30, BSC_START = 0x80, BSC_EN = 0x8000 };
enum { SDA = 2, SCL = 3, CS = 8, MOSI = 10, SCLK = 11, DC = 25 };
enum { KEYPAD = 0x34, EXPANDER = 0x4f, ENTER_PRESS = 0x80 + 30,
       F_PRESS = 0x80 + 24, X_PRESS = 0x80 + 34 };
enum { WIDTH = 320, HEIGHT = 170, ROW_OFFSET = 35 };

static void delay_us(uint32_t duration)
{
    uint32_t start = TIMER_LOW;
    while ((uint32_t)(TIMER_LOW - start) < duration) {}
}

static void pin_mode(unsigned pin, unsigned mode)
{
    unsigned shift = 3 * (pin % 10);
    GPIO[pin / 10] = (GPIO[pin / 10] & ~(7u << shift)) | (mode << shift);
}

static void pin_write(unsigned pin, bool high)
{
    GPIO[high ? 7 : 10] = 1u << pin;
}

// The expander and keypad accept a register address followed by a STOP/read.
static bool i2c_transfer(unsigned addr, uint8_t *data, unsigned len, bool read)
{
    BSC1[BSC_CTRL] = BSC_EN | BSC_CLEAR;
    BSC1[BSC_STATUS] = BSC_ERR | BSC_DONE;
    BSC1[BSC_ADDR] = addr;
    BSC1[BSC_LEN] = len;
    if (!read)
        for (unsigned i = 0; i < len; ++i) BSC1[BSC_FIFO] = data[i];
    BSC1[BSC_CTRL] = BSC_EN | BSC_START | (read ? 1u : 0u);
    uint32_t start = TIMER_LOW;
    uint32_t status;
    do {
        status = BSC1[BSC_STATUS];
        if ((status & BSC_ERR) || (uint32_t)(TIMER_LOW - start) > 10000) {
            BSC1[BSC_CTRL] = BSC_CLEAR;
            return false;
        }
    } while (!(status & BSC_DONE));
    if (read) {
        if (!(status & (1u << 5))) return false; // RXD
        data[0] = BSC1[BSC_FIFO];
    }
    return true;
}

static bool reg_write(unsigned addr, uint8_t reg, uint8_t value)
{
    uint8_t message[] = {reg, value};
    bool ok = i2c_transfer(addr, message, 2, false);
    if (addr == EXPANDER) delay_us(1000);
    return ok;
}

static bool reg_read(unsigned addr, uint8_t reg, uint8_t *value)
{
    if (!i2c_transfer(addr, &reg, 1, false)) return false;
    if (addr == EXPANDER) delay_us(100);
    return i2c_transfer(addr, value, 1, true);
}

// SPI0, mode 0, native CE0. Each chunk fits in both 16-byte FIFOs.
static bool panel_write(bool data, const uint8_t *bytes, unsigned len)
{
    if (len > 16) return false;
    pin_write(DC, data);
    SPI0[0] = 0x30; // clear TX and RX
    SPI0[0] = 1u << 7; // transfer active
    for (unsigned i = 0; i < len; ++i) SPI0[1] = bytes[i];
    uint32_t start = TIMER_LOW;
    while (!(SPI0[0] & (1u << 16))) {
        if ((uint32_t)(TIMER_LOW - start) > 10000) {
            SPI0[0] = 0;
            return false;
        }
    }
    SPI0[0] = 0;
    return true;
}

static bool command(uint8_t cmd, const uint8_t *params, unsigned count)
{
    return panel_write(false, &cmd, 1) && (!count || panel_write(true, params, count));
}

static bool panel_start(void)
{
    pin_mode(CS, 4);
    pin_mode(SCLK, 4);
    pin_mode(MOSI, 4);
    pin_mode(DC, 1);
    SPI0[0] = 0;
    SPI0[2] = 32;
    if (!command(0x01, 0, 0)) return false;
    delay_us(150000);
    for (unsigned i = 0; i < sizeof(panel_init);) {
        uint8_t cmd = panel_init[i++];
        unsigned n = panel_init[i++];
        if (cmd == 0) delay_us(panel_init[i] * 1000u);
        else if (!command(cmd, panel_init + i, n)) return false;
        i += n;
    }
    return true;
}

enum { FOREGROUND = 0xffff, BACKGROUND = 0x10a4, HIGHLIGHT = 0x2671, ROW_HEIGHT = 18 };
enum { PRIMARY, RESERVE, FAT };
struct menu {
    unsigned count;
    char label[3][37];
};

// Only display the bounded ASCII release ID supplied by the deployment.
static void deployment_label(char *label, unsigned role, const char *args)
{
    const char key[] = "alcard.version=";
    label[0] = '0' + role;
    label[1] = ' ';
    char *out = label + 2;
    const char *name = "Alcard";
    while (*name) *out++ = *name++;
    while (*args) {
        while (*args == ' ') ++args;
        unsigned i = 0;
        while (key[i] && args[i] == key[i]) ++i;
        if (!key[i]) {
            args += i;
            *out++ = ' ';
            while (*args && *args != ' ' && out < label + 36) {
                char c = *args++;
                if (!((c >= '0' && c <= '9') || c == '.' || c == '-' || c == 'r' || c == 'c')) break;
                *out++ = c;
            }
            break;
        }
        while (*args && *args != ' ') ++args;
    }
    *out = 0;
}

// Draw opaque rows so a selection change or timer tick replaces the old pixels.
static bool draw_rows(unsigned y, unsigned height, const char *text, bool highlight)
{
    const uint8_t columns[] = {0, 0, (WIDTH - 1) >> 8, (WIDTH - 1) & 255};
    const uint8_t rows[] = {0, ROW_OFFSET + y, 0, ROW_OFFSET + y + height - 1};
    if (!command(0x2a, columns, sizeof(columns)) ||
        !command(0x2b, rows, sizeof(rows)) || !command(0x2c, 0, 0)) return false;
    const unsigned top = (height - 8) / 2;
    for (unsigned row = 0; row < height; ++row) {
        const char *cursor = text;
        for (unsigned col = 0; col < WIDTH / 8; ++col) {
            uint8_t bits = 0;
            if (col >= 3 && cursor && *cursor && row >= top && row < top + 8)
                bits = font_rows[((unsigned char)*cursor++ - 32) * 8 + row - top];
            uint16_t paper = highlight && col >= 2 && col < WIDTH / 8 - 2 ? HIGHLIGHT : BACKGROUND;
            uint8_t pixels[16];
            for (unsigned bit = 0; bit < 8; ++bit) {
                uint16_t color = bits & (0x80u >> bit) ? FOREGROUND : paper;
                pixels[2 * bit] = color >> 8;
                pixels[2 * bit + 1] = color & 0xff;
            }
            if (!panel_write(true, pixels, sizeof(pixels))) return false;
        }
    }
    return true;
}

static bool draw_entries(const struct menu *menu, unsigned selected)
{
    for (unsigned i = 0; i < menu->count; ++i) {
        if (!draw_rows(50 + i * ROW_HEIGHT, ROW_HEIGHT, menu->label[i], i == selected))
            return false;
    }
    return true;
}

static bool read_event(uint8_t *event)
{
    uint8_t count;
    *event = 0;
    if (!reg_read(KEYPAD, 3, &count)) return false;
    return !(count & 0x0f) || reg_read(KEYPAD, 4, event);
}

static unsigned choose_entry(const struct menu *menu)
{
    unsigned selected = PRIMARY;
    if (!draw_rows(0, HEIGHT, 0, false) || !draw_rows(18, ROW_HEIGHT, "Alcard U-Boot", false) ||
        !draw_entries(menu, selected) || !draw_rows(107, ROW_HEIGHT, "F Up   X Down   Enter Boot", false))
        return menu->count;

    unsigned displayed = 0;
    bool automatic = true;
    uint32_t start = TIMER_LOW;
    for (;;) {
        if (automatic) {
            unsigned elapsed = (uint32_t)(TIMER_LOW - start) / 1000000u;
            if (elapsed >= 5) return PRIMARY;
            unsigned remaining = 5 - elapsed;
            if (remaining != displayed) {
                char countdown[] = "Auto boot in 5s";
                countdown[sizeof(countdown) - 3] = '0' + remaining;
                if (!draw_rows(132, ROW_HEIGHT, countdown, false)) return menu->count;
                displayed = remaining;
            }
        }
        uint8_t event;
        if (!read_event(&event)) return menu->count;
        if (event == ENTER_PRESS) return selected;
        if (event == F_PRESS || event == X_PRESS) {
            selected = (selected + (event == F_PRESS ? menu->count - 1 : 1)) % menu->count;
            if (!draw_entries(menu, selected)) return menu->count;
            if (automatic && !draw_rows(132, ROW_HEIGHT, "Auto boot paused", false)) return menu->count;
            automatic = false;
        }
        delay_us(10000);
    }
}

static bool expander_bit(unsigned reg, unsigned mask, bool enable)
{
    uint8_t value;
    return reg_read(EXPANDER, reg, &value) &&
           reg_write(EXPANDER, reg, enable ? value | mask : value & ~mask);
}

__attribute__((section(".text.entry")))
int menu_main(int argc, char *const argv[])
{
    // Managed boots must distinguish a working menu from a hardware error.
    bool strict = argc > 1 && argv[argc - 1][0] == '!' && argv[argc - 1][1] == '\0';
    if (strict) --argc;
    pin_mode(SDA, 4); // ALT0: BSC1
    pin_mode(SCL, 4);
    BSC1[BSC_DIV] = 2500;
    // The expander numbers IO1 as bit 0. IO10 drives the backlight MOSFET.
    // Disable PWM4 and drive only IO10 high until Linux takes over the PWM.
    const unsigned light = 1u << (9 - 8);
    if (!reg_write(EXPANDER, 0x22, 0) || !expander_bit(0x06, light, true) ||
        !expander_bit(0x14, light, false) || !expander_bit(0x04, light, true))
        return strict;
    if (!panel_start()) return strict;

    // TCA8418 key matrix: five rows, ten columns, key-event FIFO enabled.
    if (!reg_write(KEYPAD, 0x1d, 0x1f) || !reg_write(KEYPAD, 0x1e, 0xff) ||
        !reg_write(KEYPAD, 0x1f, 3) || !reg_write(KEYPAD, 1, 1))
        return strict;
    // A warm restart can leave old events in the ten-entry keypad FIFO.
    uint8_t pending, discarded;
    if (!reg_read(KEYPAD, 3, &pending)) return strict;
    for (unsigned i = 0; i < (pending & 0x0f) && i < 10; ++i) {
        if (!reg_read(KEYPAD, 4, &discarded)) return strict;
    }
    // The script supplies a RAM address for the selection. U-Boot's go
    // command reduces every nonzero return code to the same shell status.
    // Keep the original two-entry calling convention for older scripts.
    struct menu menu;
    menu.count = 2;
    __builtin_memcpy(menu.label[0], "Alcard Linux", sizeof("Alcard Linux"));
    __builtin_memcpy(menu.label[1], "FAT recovery", sizeof("FAT recovery"));
    if (argc >= 3) {
        deployment_label(menu.label[0], PRIMARY, argv[2]);
        if (argc == 4) {
            deployment_label(menu.label[1], RESERVE, argv[3]);
            __builtin_memcpy(menu.label[2], "FAT recovery", sizeof("FAT recovery"));
            menu.count = 3;
        }
    }
    unsigned selected = choose_entry(&menu);
    if (selected == menu.count) return strict;
    bool recovery = selected == menu.count - 1;
    // The LCD holds the last frame until the Linux driver takes over.
    if (draw_rows(48, HEIGHT - 48, 0, false))
        draw_rows(65, ROW_HEIGHT, recovery ? "Starting FAT recovery..." :
                  "Starting Alcard Linux...", false);
    if (argc >= 3 && !recovery) {
        uintptr_t addr = 0;
        const char *p = argv[1];
        if (p[0] == '0' && (p[1] | 32) == 'x') p += 2;
        for (; *p; ++p) {
            unsigned d = (unsigned char)*p;
            if (d >= '0' && d <= '9') d -= '0';
            else if ((d | 32u) >= 'a' && (d | 32u) <= 'f') d = (d | 32u) - 'a' + 10;
            else return 1;
            addr = addr * 16 + d;
        }
        if (!addr) return 1;
        *(volatile uint8_t *)addr = selected;
    }
    return recovery;
}
