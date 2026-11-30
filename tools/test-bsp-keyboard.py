#!/usr/bin/env python3
"""Exercise the patched vendor modifier FSM with real event-order regressions.

Usage: python3 tools/test-bsp-keyboard.py /path/to/patched/m5stack-source
Compiles the source itself against only stub LED/input callbacks. It does not
load a kernel module, mutate input devices, or package tests for the device.
"""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


HARNESS = r'''
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include FSM_SOURCE

static int pressed[3], released[3], leds[3];
void emit_key_pres_status(tca8418_t *m) { pressed[m->id]++; }
void emit_key_release_status(tca8418_t *m) { released[m->id]++; }
void led_ON(tca8418_t *m) { leds[m->id] = 1; }
void led_OFF(tca8418_t *m) { leds[m->id] = 0; }
void led_BLINK(tca8418_t *m) { leds[m->id] = 2; }
void led_FAST(tca8418_t *m) { leds[m->id] = 3; }

#define P EV_KEY_PRES
#define R EV_KEY_RELE
#define K EV_OTHER_KEY_PRES
#define U EV_OTHER_KEY_RELE
#define T EV_TIMEOUT_300

static void check(const char *name, const Event *events, size_t count,
                  State state, int active)
{
    tca8418_t m = {0};
    memset(pressed, 0, sizeof(pressed));
    memset(released, 0, sizeof(released));
    memset(leds, 0, sizeof(leds));
    tca8418_ctor(&m, 0);
    for (size_t i = 0; i < count; i++)
        tca8418_dispatch(&m, events[i]);
    if (m.state != state || m.layer_active != active ||
        pressed[0] - released[0] != active || (!active && leds[0])) {
        fprintf(stderr, "%s: state=%d layer=%d presses=%d releases=%d led=%d\n",
                name, m.state, m.layer_active, pressed[0], released[0], leds[0]);
        exit(1);
    }
    puts(name);
}

#define CASE(name, state, active, ...) do { \
    const Event seq[] = { __VA_ARGS__ }; \
    check(name, seq, sizeof(seq) / sizeof(seq[0]), state, active); \
} while (0)

int main(void)
{
    CASE("fast tap consumes the layer", ST_IDLE, 0, P, R, K, U);
    CASE("chord releases modifier first", ST_IDLE, 0, P, K, R, U);
    CASE("chord releases ordinary key first", ST_IDLE, 0, P, K, U, R);
    CASE("held key across 300ms cannot rearm one-shot", ST_IDLE, 0, P, R, K, T);
    CASE("late all-keys-up gate cannot rearm one-shot", ST_IDLE, 0, P, R, K, K, T, U);
    CASE("delayed tap still arms one-shot", ST_ONESHOT, 1, P, R, T);
    CASE("delayed one-shot is consumed on release", ST_IDLE, 0, P, R, T, K, U);
    CASE("pre-held key release does not consume a new tap", ST_ONESHOT, 1, K, P, U, R, T);
    CASE("hold activates until modifier release", ST_HOLD, 1, P, T, K, U);
    CASE("hold releases cleanly", ST_IDLE, 0, P, T, K, U, R);
    CASE("double tap locks through ordinary keys", ST_LOCKED_WAIT_LEAVE, 1, P, R, P, R, K, U);
    CASE("locked modifier unlocks", ST_IDLE, 0, P, R, P, R, P, R);

    /* The driver has one FSM for each Sym/Fn/Aa modifier. */
    tca8418_t mods[3] = {{0}};
    for (int i = 0; i < 3; i++) {
        tca8418_ctor(&mods[i], i);
        tca8418_dispatch(&mods[i], P);
        tca8418_dispatch(&mods[i], R);
    }
    tca8418_dispatch(&mods[1], K);
    tca8418_dispatch(&mods[1], T);
    if (mods[1].state != ST_IDLE || !mods[0].layer_active || !mods[2].layer_active)
        return 1;
    puts("modifier instances are independent");
    puts("PASS: 13 keyboard FSM scenarios");
    return 0;
}
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("--cc", default="cc")
    args = parser.parse_args()
    source = (args.source / "modules/tca8418-1.0/tca8418_fsm.c").resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="alcard-keyboard-fsm-") as temp:
        work = Path(temp)
        (work / "linux").mkdir()
        for header in ("kernel.h", "input-event-codes.h", "string.h"):
            (work / "linux" / header).write_text("/* No kernel API used by this FSM. */\n")
        (work / "harness.c").write_text(HARNESS)
        subprocess.run([
            args.cc, "-std=c11", "-Wall", "-Wextra", "-Werror",
            "-I", str(work), "-DFSM_SOURCE=" + json.dumps(str(source)),
            str(work / "harness.c"), "-o", str(work / "fsm-test"),
        ], check=True)
        subprocess.run([str(work / "fsm-test")], check=True)


if __name__ == "__main__":
    main()
