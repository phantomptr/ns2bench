#pragma once
#define BRIDGE_PORT 7631

/* Serves until stop() says so, looking at it 10 times a second at least. token() fills in what is on the card now. */
typedef struct {
    int port;
    int (*stop)(void);
    int (*token)(char *out, unsigned size);
} server_t;
void serve(const server_t *cfg);
