/* The Bridge's language (native/crates/board/src/hidd.rs): JSON lines over TCP. Each line has the whole state, so a lost
 * one cannot leave a button stuck. Plain C, the same on the console and on a PC, where it is tested. */
#pragma once
#include <stddef.h>
#include <stdint.h>

#define PROTO_LINE 4096
#define PROTO_OUT 8192

typedef struct { int32_t buttons, hat, lx, ly, rx, ry; } pad_state_t; /* 17 buttons, hat 0-8, axes 0-255 (up and left are 0) */
typedef struct { uint8_t modifiers, keys[6]; } kbd_state_t;           /* a USB keyboard's codes */

extern const pad_state_t PAD_NEUTRAL;

/* What it drives: the console's virtual controller (pad_nx.c), or a list of what came (tests/pad_host.c). 0 is success. */
uint32_t pad_attach(void);
void pad_detach(void);
int pad_attached(void);
uint32_t pad_set(const pad_state_t *s);
int kbd_available(void);
uint32_t kbd_set(const kbd_state_t *s);

/* The clock counts from the console's start, so that NS2Bench can tell a lost connection from a restarted console. */
double uptime_s(void);

void say(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
unsigned long say_seq(void);

typedef struct {
    int authed, away; /* away: the console took no press lately, because it sent the controller away */
    unsigned long pads;
    char out[PROTO_OUT];
    size_t out_n;
} session_t;

/* One line, without its end. 0: the session is over (its answer, if any, is still to be sent). */
int proto_line(session_t *s, const char *token, char *line, size_t n);
void proto_neutral(void);
