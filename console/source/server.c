/* One client at a time. A new one takes over once it has said the right token: after a lost connection the old one can
 * look alive for minutes. Silent for a second: every button is let go. */
#include "server.h"

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#include "proto.h"

#define SILENT_S 1.0
#define HELLO_S 3.0
#define KEEP_PAD_S 60.0   /* the controller stays that long after the last client: a game asks for one when it goes */
#define LISTEN_AGAIN_S 30.0

typedef struct {
    int fd, held;
    double since, heard;
    size_t n;
    char in[PROTO_LINE + 1];
    session_t s;
} client_t;

static client_t now_, next_; /* the one that is served, and one that has yet to say its token */

static void drop(client_t *c, const char *why) {
    if (c->fd < 0) return;
    close(c->fd);
    c->fd = -1;
    if (c == &now_) {
        proto_neutral();
        say("the client is gone: %s", why);
    }
}

static int listen_on(int port) {
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons((uint16_t)port)};
    int one = 1, fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    if (bind(fd, (struct sockaddr *)&a, sizeof a) == 0 && listen(fd, 2) == 0 && fcntl(fd, F_SETFL, O_NONBLOCK) == 0) return fd;
    close(fd);
    return -1;
}

static void take(int listener) {
    int one = 1, fd = accept(listener, NULL, NULL);
    if (fd < 0) return;
    if (next_.fd >= 0) { /* one waits already: it has HELLO_S, so nobody can keep the door shut */
        close(fd);
        return;
    }
    fcntl(fd, F_SETFL, O_NONBLOCK);
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
    memset(&next_, 0, sizeof next_);
    next_.fd = fd;
    next_.since = next_.heard = uptime_s();
}

/* What it has to say, in one go: its answers are far smaller than a socket's room, so one that does not take them is stuck. */
static int answer(client_t *c) {
    size_t at = 0;
    while (at < c->s.out_n) {
        ssize_t n = send(c->fd, c->s.out + at, c->s.out_n - at, MSG_NOSIGNAL);
        if (n <= 0) return 0;
        at += (size_t)n;
    }
    c->s.out_n = 0;
    return 1;
}

/* NULL: go on. */
static const char *hear(client_t *c, const char *token) {
    ssize_t n = recv(c->fd, c->in + c->n, PROTO_LINE - c->n, 0);
    char *line = c->in, *end;
    if (n < 0) return errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR ? NULL : "its connection broke";
    if (n == 0) return "it closed the connection";
    c->n += (size_t)n;
    c->heard = uptime_s();
    while ((end = memchr(line, '\n', c->n - (size_t)(line - c->in)))) {
        int on, was = c->s.authed;
        *end = 0;
        on = proto_line(&c->s, token, line, (size_t)(end - line));
        if (!answer(c)) return "it does not listen";
        if (!on) return c->s.authed ? "it said something else" : "wrong token";
        line = end + 1;
        if (!was && c->s.authed) break; /* the rest is read when it is the one that is served */
    }
    c->n -= (size_t)(line - c->in);
    memmove(c->in, line, c->n);
    return c->n == PROTO_LINE ? "a line too long" : NULL;
}

/* Lines that came with the token, and any later: also when no new bytes arrive. */
static const char *hear_rest(client_t *c, const char *token) {
    char *end;
    while ((end = memchr(c->in, '\n', c->n))) {
        size_t len = (size_t)(end - c->in);
        *end = 0;
        int on = proto_line(&c->s, token, c->in, len);
        if (!answer(c)) return "it does not listen";
        if (!on) return "it said something else";
        c->n -= len + 1;
        memmove(c->in, end + 1, c->n);
    }
    return NULL;
}

void serve(const server_t *cfg) {
    int listener = -1, silent = 0;
    double tried = -1e9, last = uptime_s();
    char token[129];
    now_.fd = next_.fd = -1;
    while (!cfg->stop()) {
        struct pollfd p[3];
        double t = uptime_s();
        const char *why;
        /* After sleep a listener can be there and hear nothing. A new one costs nothing while nobody is connected. */
        if (listener >= 0 && now_.fd < 0 && next_.fd < 0 && t - tried > LISTEN_AGAIN_S) {
            close(listener);
            listener = -1;
        }
        if (listener < 0 && (t - tried > 2.0 || t < tried)) {
            static int told;
            listener = listen_on(cfg->port);
            tried = t;
            if (listener < 0 && !told++) say("no network yet (%d); trying again", errno);
            if (listener >= 0) told = 0;
        }
        p[0] = (struct pollfd){.fd = listener, .events = POLLIN};
        p[1] = (struct pollfd){.fd = now_.fd, .events = POLLIN};
        p[2] = (struct pollfd){.fd = next_.fd, .events = POLLIN};
        if (listener < 0 && now_.fd < 0 && next_.fd < 0) usleep(100000);
        else if (poll(p, 3, 100) < 0 && errno != EINTR) usleep(100000);
        t = uptime_s();
        if (p[0].revents & (POLLERR | POLLNVAL)) {
            close(listener);
            listener = -1;
        } else if (p[0].revents & POLLIN) take(listener);
        if (next_.fd >= 0 && p[2].fd == next_.fd && p[2].revents) {
            if (cfg->token(token, sizeof token) == 0) token[0] = 0;
            if ((why = hear(&next_, token))) {
                /* a connection without a word is only a look whether the plugin is up */
                if (!next_.s.authed && next_.n) say("a login was refused: %s", why);
                drop(&next_, why);
            } else if (next_.s.authed) {
                drop(&now_, "another one took over");
                now_ = next_;
                next_.fd = -1;
                p[1].revents = 0;
                silent = 0;
                if ((why = hear_rest(&now_, token))) drop(&now_, why);
            }
            memset(token, 0, sizeof token);
        }
        if (next_.fd >= 0 && t - next_.since > HELLO_S) drop(&next_, "no token");
        if (now_.fd >= 0 && p[1].revents && (why = hear(&now_, ""))) drop(&now_, why);
        if (now_.fd >= 0) {
            last = t;
            if (t - now_.heard > SILENT_S && !silent) proto_neutral(), silent = 1;
            else if (t - now_.heard <= SILENT_S) silent = 0;
            if (t - now_.heard > 15.0) drop(&now_, "silent for 15 s");
        } else if (pad_attached() && t - last > KEEP_PAD_S) {
            pad_detach();
            say("nobody is there: the controller is taken away");
        }
    }
    drop(&now_, "the plugin closes");
    drop(&next_, "");
    if (listener >= 0) close(listener);
    pad_detach();
}
