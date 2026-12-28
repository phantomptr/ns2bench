#include "proto.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#ifndef CONSOLE_HOST
#define CONSOLE_HOST "switch2"
#endif

const pad_state_t PAD_NEUTRAL = {0, 8, 128, 128, 128, 128};
static const kbd_state_t KBD_NEUTRAL;

/* ---- its log: the last lines, asked for by NS2Bench */

#define LINES 64
static struct { unsigned long seq; double at; char text[160]; } ring[LINES];
static unsigned long last_seq;

void say(const char *fmt, ...) {
    va_list ap;
    unsigned i = last_seq % LINES;
    va_start(ap, fmt);
    vsnprintf(ring[i].text, sizeof ring[i].text, fmt, ap);
    va_end(ap);
    ring[i].seq = ++last_seq;
    ring[i].at = uptime_s();
}
unsigned long say_seq(void) { return last_seq; }

/* ---- answers */

static void put(session_t *s, const char *fmt, ...) {
    va_list ap;
    int n;
    va_start(ap, fmt);
    n = vsnprintf(s->out + s->out_n, sizeof s->out - s->out_n, fmt, ap);
    va_end(ap);
    if (n > 0 && (size_t)n < sizeof s->out - s->out_n) s->out_n += (size_t)n;
    else s->out[s->out_n] = 0; /* no room: left out as a whole */
}

static void put_logs(session_t *s, unsigned long after) {
    unsigned long q = last_seq > LINES ? last_seq - LINES : 0;
    const char *comma = "";
    if (q < after) q = after;
    put(s, "{\"logs\":[");
    for (; q < last_seq; q++) {
        char safe[2 * sizeof ring[0].text];
        size_t n = 0;
        if (s->out_n + sizeof safe + 200 > sizeof s->out) break;
        for (const char *p = ring[q % LINES].text; *p; p++) {
            if (*p == '"' || *p == '\\') safe[n++] = '\\';
            safe[n++] = (unsigned char)*p < 32 ? ' ' : *p;
        }
        safe[n] = 0;
        put(s, "%s[%lu,%.3f,\"hidd\",\"%s\"]", comma, ring[q % LINES].seq, ring[q % LINES].at, safe);
        comma = ",";
    }
    put(s, "],\"seq\":%lu,\"now\":%.3f}\n", q, uptime_s());
}

/* ---- one flat JSON object: numbers, words, true/false/null and lists of numbers are all there is */

typedef struct { enum { NUM, STR, WORD, LIST } kind; long num; char *str; size_t len; long list[8]; int count; } value_t;

static char *blank(char *p) {
    while (*p == ' ' || *p == '\t' || *p == '\r') p++;
    return p;
}
static char *number(char *p, long *out) {
    int minus = *p == '-', digits = 0;
    long v = 0;
    if (minus) p++;
    for (; *p >= '0' && *p <= '9'; p++) {
        if (++digits > 10) return NULL;
        v = v * 10 + (*p - '0');
    }
    *out = minus ? -v : v;
    return digits ? p : NULL;
}
/* No escapes: neither a token nor a mode has any. */
static char *string(char *p, char **out, size_t *len) {
    char *q;
    if (*p != '"') return NULL;
    for (q = ++p; *q && *q != '"'; q++)
        if (*q == '\\') return NULL;
    if (!*q) return NULL;
    *out = p;
    *len = (size_t)(q - p);
    *q = 0;
    return q + 1;
}
static char *value(char *p, value_t *v) {
    memset(v, 0, sizeof *v);
    if (*p == '"') return v->kind = STR, string(p, &v->str, &v->len);
    if (*p == '[') {
        v->kind = LIST;
        p = blank(p + 1);
        while (*p != ']') {
            if (v->count == 8 || !(p = number(p, &v->list[v->count++]))) return NULL;
            p = blank(p);
            if (*p == ',') {
                p = blank(p + 1);
                if (*p == ']') return NULL;
            } else if (*p != ']') return NULL;
        }
        return p + 1;
    }
    if (*p == '-' || (*p >= '0' && *p <= '9')) return v->kind = NUM, number(p, &v->num);
    v->kind = WORD;
    if (!strncmp(p, "true", 4)) return v->num = 1, p + 4;
    if (!strncmp(p, "null", 4)) return p + 4;
    if (!strncmp(p, "false", 5)) return p + 5;
    return NULL;
}
static int within(long v, long lo, long hi) { return v >= lo && v <= hi; }

static int same(const char *a, size_t n, const char *b) {
    unsigned char d = 0;
    if (n != strlen(b)) return 0;
    for (size_t i = 0; i < n; i++) d |= (unsigned char)(a[i] ^ b[i]);
    return d == 0;
}

static const char *state(const session_t *s) { return pad_attached() && !s->away ? "configured" : "not attached"; }

static void take_pad(session_t *s, const value_t *v) {
    const long *a = v->list;
    pad_state_t p;
    int ok = v->kind == LIST && v->count == 6 && within(a[0], 0, 0x1FFFF) && within(a[1], 0, 8);
    for (int i = 2; ok && i < 6; i++) ok = within(a[i], 0, 255);
    if (!ok) { put(s, "{\"error\":\"bad pad\"}\n"); return; }
    p = (pad_state_t){(int32_t)a[0], (int32_t)a[1], (int32_t)a[2], (int32_t)a[3], (int32_t)a[4], (int32_t)a[5]};
    ok = pad_set(&p) == 0;
    if (ok) s->pads++;
    /* Said at once, not with the next pong: whoever pressed is told that nothing happened. */
    if (s->away == ok) s->away = !ok, put(s, "{\"udc\":\"%s\"}\n", state(s));
}
static void take_kbd(session_t *s, const value_t *v) {
    kbd_state_t k;
    int ok = v->kind == LIST && v->count == 7 && within(v->list[0], 0, 255);
    for (int i = 1; ok && i < 7; i++) ok = within(v->list[i], 0, 0xE7);
    if (!ok) { put(s, "{\"error\":\"bad kbd\"}\n"); return; }
    k.modifiers = (uint8_t)v->list[0];
    for (int i = 0; i < 6; i++) k.keys[i] = (uint8_t)v->list[i + 1];
    if (kbd_available()) kbd_set(&k);
}

static int hello(session_t *s, const char *token, const value_t *v) {
    uint32_t rc;
    if (v->kind != STR || strlen(token) < 16 || !same(v->str, v->len, token)) {
        put(s, "{\"error\":\"auth\"}\n");
        return 0;
    }
    s->authed = 1;
    rc = pad_attached() ? 0 : pad_attach();
    /* "pro" and "switch2": the console is its own Switch 2 Pro Controller's host, which is what NS2Bench wants to know */
    put(s, "{\"ok\":\"ready\",\"udc\":\"%s\",\"watchdog_s\":1.0,\"devices\":[%s%s],\"log_seq\":%lu,\"mode\":\"pro\",\"host\":\"" CONSOLE_HOST "\",\"via\":\"plugin\"",
        rc ? "not attached" : "configured", rc ? "" : "\"pad\"", !rc && kbd_available() ? ",\"kbd\"" : "", last_seq);
    if (rc) put(s, ",\"devices_error\":\"the console refused a virtual controller: 0x%x\"", (unsigned)rc);
    put(s, "}\n");
    say(rc ? "a client is ready, but there is no controller: 0x%x" : "a client is ready", (unsigned)rc);
    return 1;
}

int proto_line(session_t *s, const char *token, char *line, size_t n) {
    char *p = blank(line);
    int ping = 0, logs = 0;
    long ping_n = 0, logs_n = 0;
    if (strlen(line) != n) return 0; /* a zero byte inside */
    if (!*p) return 1;
    if (*p++ != '{') return 0;
    p = blank(p);
    while (*p != '}') {
        char *key;
        size_t len;
        value_t v;
        if (!(p = string(p, &key, &len)) || *(p = blank(p)) != ':' || !(p = value(blank(p + 1), &v))) return 0;
        p = blank(p);
        if (*p == ',') {
            p = blank(p + 1);
            if (*p != '"') return 0;
        } else if (*p != '}') return 0;
        if (!s->authed) return strcmp(key, "hello") == 0 && hello(s, token, &v);
        if (!strcmp(key, "pad")) take_pad(s, &v);
        else if (!strcmp(key, "kbd")) take_kbd(s, &v);
        else if (!strcmp(key, "ping") && v.kind == NUM) ping = 1, ping_n = v.num;
        else if (!strcmp(key, "logs") && v.kind == NUM) logs = 1, logs_n = v.num < 0 ? 0 : v.num;
        else if (!strcmp(key, "usb_mode")) put(s, "{\"error\":\"the console plugin is always a Pro Controller\"}\n");
    }
    if (*blank(p + 1)) return 0;
    if (!s->authed) return 0;
    if (logs) put_logs(s, (unsigned long)logs_n);
    if (ping) put(s, "{\"pong\":%ld,\"udc\":\"%s\",\"writes\":{\"pad\":%lu},\"mode\":\"pro\",\"host\":\"" CONSOLE_HOST "\"}\n",
                  ping_n, state(s), s->pads);
    return 1;
}

void proto_neutral(void) {
    if (pad_attached()) pad_set(&PAD_NEUTRAL);
    if (kbd_available()) kbd_set(&KBD_NEUTRAL);
}
