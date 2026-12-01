#include "emu.h"
#include "cpu.h"
#include "bus.h"
#include "asic.h"
#include "usb/device.h"
#include "mem.h"
#include "interrupt.h"
#include "schedule.h"
#include "keypad.h"
#include "lcd.h"

#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static uint64_t remaining;
static uint64_t traced;
static uint32_t fuzz_state;
static uint64_t fuzz_start;
static uint64_t fuzz_interval;
static uint64_t on_press;
static uint64_t on_release;

#define FUZZ_ADDRESS 0xD10000u
#define FUZZ_BYTES 512u
#define OPCODE_HALT 0x76u
#define OPCODE_NOP 0x00u

static uint32_t fuzz_next(void) {
    fuzz_state ^= fuzz_state << 13;
    fuzz_state ^= fuzz_state >> 17;
    fuzz_state ^= fuzz_state << 5;
    return fuzz_state;
}

static void fuzz_block(void) {
    for (uint32_t offset = 0; offset < FUZZ_BYTES; offset++) {
        uint8_t value = (uint8_t)fuzz_next();
        if (value == OPCODE_HALT) {
            value = OPCODE_NOP;
        }
        mem_poke_byte(FUZZ_ADDRESS + offset, value);
    }
    cpu_flush(FUZZ_ADDRESS, true);
}

void lockstep_trace(void) {
    uint32_t record[16];
    uint64_t total = cpu.baseCycles + cpu.cycles;
    record[0] = cpu.registers.PC;
    record[1] = cpu.registers.AF;
    record[2] = cpu.registers.BC;
    record[3] = cpu.registers.DE;
    record[4] = cpu.registers.HL;
    record[5] = cpu.registers.IX;
    record[6] = cpu.registers.IY;
    record[7] = cpu.registers.SPS;
    record[8] = cpu.registers.SPL;
    record[9] = cpu.registers.I | (uint32_t)cpu.registers.R << 16 | (uint32_t)cpu.registers.MBASE << 24;
    record[10] = cpu.ADL | cpu.MADL << 1 | cpu.IEF1 << 2 | cpu.IEF2 << 3 | cpu.IM << 4 | cpu.halted << 6;
    record[11] = (uint32_t)total;
    record[12] = (uint32_t)(total >> 32);
    record[13] = cpu.next > cpu.cycles ? cpu.next - cpu.cycles : 0;
    record[14] = intrpt[0].status & intrpt[0].enabled;
    record[15] = sched.event.next;
    if (fwrite(record, sizeof record, 1, stdout) != 1 || --remaining == 0) {
        exit(0);
    }
    traced++;
    if (on_press && traced == on_press) {
        emu_keypad_event(2, 0, true);
    }
    if (on_release && traced == on_release) {
        emu_keypad_event(2, 0, false);
    }
    if (fuzz_interval && traced >= fuzz_start && (traced - fuzz_start) % fuzz_interval == 0) {
        fuzz_block();
    }
}

void gui_console_clear(void) {}

void gui_console_printf(const char *format, ...) {
    va_list args;
    va_start(args, format);
    vfprintf(stderr, format, args);
    va_end(args);
}

void gui_console_err_printf(const char *format, ...) {
    va_list args;
    va_start(args, format);
    vfprintf(stderr, format, args);
    va_end(args);
}

asic_rev_t gui_handle_reset(const boot_ver_t *boot_ver, asic_rev_t loaded_rev, asic_rev_t default_rev, emu_device_t device, bool *python) {
    (void)boot_ver;
    (void)loaded_rev;
    (void)device;
    *python = false;
    return default_rev;
}

void gui_debug_open(int reason, uint32_t data) {
    (void)reason;
    (void)data;
}

void gui_debug_close(void) {}

int usb_physical_device(usb_event_t *event) {
    return usb_disconnected_device(event);
}

int main(int argc, char **argv) {
    if (argc != 3 && argc != 6) {
        fprintf(stderr, "usage: harness ROM INSTRUCTIONS [SEED START INTERVAL]\n");
        return 1;
    }
    if (argc == 6) {
        fuzz_state = (uint32_t)strtoul(argv[3], NULL, 10);
        fuzz_start = strtoull(argv[4], NULL, 10);
        fuzz_interval = strtoull(argv[5], NULL, 10);
    }
    remaining = strtoull(argv[2], NULL, 10);
    if (getenv("LOCKSTEP_ON_PRESS")) {
        on_press = strtoull(getenv("LOCKSTEP_ON_PRESS"), NULL, 10);
    }
    if (getenv("LOCKSTEP_ON_RELEASE")) {
        on_release = strtoull(getenv("LOCKSTEP_ON_RELEASE"), NULL, 10);
    }
    if (emu_load(EMU_DATA_ROM, argv[1]) != EMU_STATE_VALID) {
        fprintf(stderr, "failed to load %s\n", argv[1]);
        return 1;
    }
    bus_init_rand(1, 2, 3);
    if (!getenv("LOCKSTEP_NO_DMA")) {
        emu_set_lcd_dma(1);
    }
    for (;;) {
        emu_run(1);
    }
}
