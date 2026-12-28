/* The Bridge of the plugin on a PC: instead of a virtual controller, a line for everything that comes. PORT TOKEN [refuse] */
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "../source/proto.h"
#include "../source/server.h"

static int attached, refuse;
static volatile sig_atomic_t one_player; /* SIGUSR1: a program that takes one controller only opens, or closes again */
static const char *secret;
static volatile sig_atomic_t over;

uint32_t pad_attach(void) { return refuse ? 0x1015 : (attached = 1, puts("attach"), 0); }
void pad_detach(void) { if (attached) puts("detach"); attached = 0; }
int pad_attached(void) { return attached; }
uint32_t pad_set(const pad_state_t *s) {
    int fresh = !attached && (s->buttons || s->hat != 8) && pad_attach() == 0;
    /* seen on a Switch 2: a new controller takes one state, then it is sent away too */
    if (one_player && !fresh) return pad_detach(), 0x1c24ca;
    return !attached ? 1 : printf("pad %d %d %d %d %d %d\n", s->buttons, s->hat, s->lx, s->ly, s->rx, s->ry), 0;
}
int kbd_available(void) { return 0; }
uint32_t kbd_set(const kbd_state_t *s) { return printf("kbd %d %d\n", s->modifiers, s->keys[0]), 0; }
double uptime_s(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
}
static int stop(void) { return over; }
static int token(char *out, unsigned size) { return snprintf(out, size, "%s", secret) < (int)size; }
static void program(int s) { (void)s, one_player = !one_player; }
static void end(int s) { (void)s, over = 1; }

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    setvbuf(stdout, NULL, _IOLBF, 0);
    signal(SIGTERM, end), signal(SIGINT, end), signal(SIGUSR1, program);
    secret = argv[2];
    refuse = argc > 3;
    serve(&(server_t){.port = atoi(argv[1]), .stop = stop, .token = token});
    puts("closed");
    return 0;
}
