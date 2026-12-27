/* The console's own virtual controller (hid:dbg). It exists beside the real ones and works in every program. */
#include <stdlib.h>
#include <string.h>
#include <switch.h>

#include "proto.h"

/* 35: a Switch 2 Pro Controller, the only one whose C button does something (reported by sshd-switch2, issue 2).
 * 3: the Switch 1's Pro Controller, for a system that does not know 35. */
#define TYPE_PRO2 35
#define TYPE_PRO HidDeviceType_FullKey3
/* Seen on a Switch 2 (23.0.1): what the console has for a Switch 2 Pro Controller while these are pressed. A program sees
 * GL and GR only as the buttons the person has given them in the console's settings. */
#define BUTTON_C BITL(41)
#define BUTTON_GL BITL(42)
#define BUTTON_GR BITL(43)

static HiddbgHdlsHandle handle;
static HiddbgHdlsSessionId work;
static int open_, has_work, attached;
static u8 buffer[0x1000] __attribute__((aligned(0x1000)));

double uptime_s(void) { return (double)armTicksToNs(armGetSystemTick()) / 1e9; }

static void close_all(void) {
    if (has_work) hiddbgReleaseHdlsWorkBuffer(work);
    if (open_) hiddbgExit();
    has_work = open_ = attached = 0;
}

uint32_t pad_attach(void) {
    static const u8 types[] = {TYPE_PRO2, TYPE_PRO};
    Result rc = 0;
    if (attached) return 0;
    if (!open_) {
        rc = hiddbgInitialize();
        if (R_FAILED(rc)) return say("hid:dbg: 0x%x", rc), rc;
        open_ = 1;
    }
    if (!has_work) {
        rc = hiddbgAttachHdlsWorkBuffer(&work, buffer, sizeof buffer);
        if (R_FAILED(rc)) return say("virtual controllers: 0x%x", rc), close_all(), rc;
        has_work = 1;
    }
    for (unsigned i = 0; i < sizeof types; i++) {
        HiddbgHdlsDeviceInfo info = {.deviceType = types[i], .npadInterfaceType = HidNpadInterfaceType_Bluetooth,
                                     .singleColorBody = RGBA8_MAXALPHA(45, 45, 45), .singleColorButtons = RGBA8_MAXALPHA(230, 230, 230),
                                     .colorLeftGrip = RGBA8_MAXALPHA(10, 185, 230), .colorRightGrip = RGBA8_MAXALPHA(10, 185, 230)};
        rc = hiddbgAttachHdlsVirtualDevice(&handle, &info);
        say("a virtual controller of type %u: 0x%x", types[i], rc);
        if (R_SUCCEEDED(rc)) {
            /* Seen on a Switch 2 (23.0.1): it takes no state yet right after it was added (0x1c24ca) */
            int tries = 0;
            for (attached = 1; R_FAILED(rc = hiddbgSetHdlsState(handle, &(HiddbgHdlsState){.battery_level = 4, .flags = 1})) && tries < 100; tries++) svcSleepThread(10000000);
            say("it takes input after %d ms: 0x%x", tries * 10, rc);
            if (R_SUCCEEDED(rc)) return 0;
            hiddbgDetachHdlsVirtualDevice(handle);
            attached = 0;
        }
    }
    close_all();
    return rc;
}
void pad_detach(void) {
    if (attached) hiddbgDetachHdlsVirtualDevice(handle);
    close_all();
}
int pad_attached(void) { return attached; }

static s32 axis(int32_t v) { return v == 128 ? 0 : v < 128 ? (v - 128) * 256 + 1 : (v - 128) * 32767 / 127; }

uint32_t pad_set(const pad_state_t *s) {
    static const u64 bits[17] = {HidNpadButton_Y, HidNpadButton_B, HidNpadButton_A, HidNpadButton_X, HidNpadButton_L, HidNpadButton_R,
                                 HidNpadButton_ZL, HidNpadButton_ZR, HidNpadButton_Minus, HidNpadButton_Plus, HidNpadButton_StickL,
                                 HidNpadButton_StickR, HiddbgNpadButton_Home, HiddbgNpadButton_Capture, BUTTON_C, BUTTON_GL, BUTTON_GR};
    static const u64 up = HidNpadButton_Up, right = HidNpadButton_Right, down = HidNpadButton_Down, left = HidNpadButton_Left;
    const u64 hats[9] = {up, up | right, right, right | down, down, down | left, left, left | up, 0};
    HiddbgHdlsState h = {.battery_level = 4, .flags = 1};
    static int refused;
    static double since;
    static double tried = -10;
    Result rc;
    if (!attached) {
        /* The console sends a controller away when a program wants fewer players: a press brings it back. */
        if (!s->buttons && s->hat == 8 && !memcmp(&s->lx, &PAD_NEUTRAL.lx, 4 * sizeof s->lx)) return 1;
        if (uptime_s() - tried < 2) return 1;
        tried = uptime_s();
        if ((rc = pad_attach())) return rc;
    }
    for (int i = 0; i < 17; i++) if (s->buttons & (1 << i)) h.buttons |= bits[i];
    h.buttons |= hats[s->hat];
    h.analog_stick_l = (HidAnalogStickState){axis(s->lx), -axis(s->ly)};
    h.analog_stick_r = (HidAnalogStickState){axis(s->rx), -axis(s->ry)};
    rc = hiddbgSetHdlsState(handle, &h);
    if (R_FAILED(rc)) {
        if (!refused++) since = uptime_s(), say("a press was refused: 0x%x", rc);
        if (refused > 3 && uptime_s() - since > 2) {
            say("the controller is gone");
            refused = 0;
            pad_detach(); /* the next login makes a new one; until then NS2Bench sees that there is none */
        }
    } else refused = 0;
    return rc;
}

/* A virtual keyboard takes the real one's place in the whole system: only once somebody has tried it. */
int kbd_available(void) { return 0; }
uint32_t kbd_set(const kbd_state_t *s) { return (void)s, 1; }
