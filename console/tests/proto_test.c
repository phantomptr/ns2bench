/* The parser: what it takes, what it refuses, and a few hundred thousand broken lines under the sanitizers. */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../source/proto.h"

#define TOKEN "0123456789abcdef"
static int attached;
static pad_state_t got;
uint32_t pad_attach(void) { return attached = 1, 0; }
void pad_detach(void) { attached = 0; }
int pad_attached(void) { return attached; }
uint32_t pad_set(const pad_state_t *s) {
    assert(s->buttons >= 0 && s->buttons <= 0x1FFFF && s->hat >= 0 && s->hat <= 8 && s->lx >= 0 && s->lx <= 255 && s->ry >= 0 && s->ry <= 255);
    return got = *s, 0;
}
int kbd_available(void) { return 1; }
uint32_t kbd_set(const kbd_state_t *s) { return (void)s, 0; }
double uptime_s(void) { return 12.5; }

static session_t s;
static int line(const char *text) {
    char *own = strdup(text); /* its own piece of memory, so that reading past the end is seen */
    int on;
    s.out_n = 0, s.out[0] = 0;
    on = proto_line(&s, TOKEN, own, strlen(own));
    free(own);
    return on;
}

int main(void) {
    static const char *const lines[] = {"{\"pad\":[4,8,128,128,0,255]}", "{\"kbd\":[2,4,0,0,0,0,0]}", "{\"ping\": 7, \"logs\": 0}",
                                        "{\"usb_mode\":\"pro\",\"save\":false}", "{\"hello\":\"" TOKEN "\"}", "{\"mouse\":[0,-5,5,0]}"};
    assert(!line("{\"pad\":[1,8,128,128,128,128]}") && !attached); /* not before the token */
    assert(!line("{\"hello\":\"0123456789abcdeX\"}") && strstr(s.out, "auth") && !attached);
    assert(!line("{\"hello\":\"\"}") && !line("{\"hello\":5}"));
    s.out_n = 0;
    { char t[] = "{\"hello\":\"\"}"; assert(!proto_line(&s, "", t, strlen(t))); } /* no token on the card lets nobody in */
    assert(line("{\"hello\":\"" TOKEN "\"}") && strstr(s.out, "\"ready\"") && strstr(s.out, "\"configured\"") && attached);
    assert(line(lines[0]) && got.buttons == 4 && got.lx == 128 && got.ry == 255 && s.out_n == 0);
    assert(line("{\"pad\":[131072,8,0,0,0,0]}") && strstr(s.out, "bad pad") && got.buttons == 4);
    assert(line("{\"pad\":[1,8,0,0,0]}") && strstr(s.out, "bad pad"));
    assert(line("{\"ping\": 7, \"logs\": 0}") && strstr(s.out, "\"pong\":7") && strstr(s.out, "\"now\":12.500") && strstr(s.out, "a client is ready"));
    assert(line("") && line(" {} ") && line("{\"new\":[1,2],\"thing\":null}"));
    assert(!line("{\"pad\":[1,2") && !line("pad") && !line("{\"a\":{}}") && !line("{} x") && !line("{\"ping\":99999999999}"));
    say("a \"quoted\" \\ line\n");
    assert(line("{\"logs\":1}") && strstr(s.out, "a \\\"quoted\\\" \\\\ line "));
    for (int i = 0; i < 200; i++) say("%0150d", i);
    assert(line("{\"logs\":0}") && s.out[s.out_n - 1] == '\n' && s.out_n < PROTO_OUT);
    srand(1);
    for (int i = 0; i < 400000; i++) {
        char b[128];
        snprintf(b, sizeof b, "%s", lines[rand() % 6]);
        for (int k = rand() % 4; k >= 0; k--) b[(size_t)rand() % strlen(lines[0])] = (char)(rand() % 3 ? "{}[],:\"\\-0129 "[rand() % 14] : 1 + rand() % 255);
        s.authed = rand() % 8 != 0;
        line(b);
    }
    puts("proto ok");
    return 0;
}
