/* NS2Bench's controller inside the console: a kaiHEN plugin that serves the Bridge's protocol (proto.h, server.h) behind
 * whatever runs. It needs little: one thread of its own, small network buffers, no files but its token. */
#include <kaihen/plugin.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#include "names.h"
#include "proto.h"
#include "server.h"

u32 __nx_applet_type = AppletType_None;
size_t __nx_heap_size = 4u << 20;
u32 __nx_fs_num_sessions = 1;
void __appInit(void) {}
void __appExit(void) {}

static Handle leave = INVALID_HANDLE;
static int stop(void) { return R_SUCCEEDED(svcWaitSynchronizationSingle(leave, 0)); }

static int token(char *out, unsigned size) {
    FILE *f = fopen(CARD TOKEN, "r");
    size_t n = f ? fread(out, 1, size - 1, f) : 0;
    if (f) fclose(f);
    while (n && (out[n - 1] == '\n' || out[n - 1] == '\r' || out[n - 1] == ' ')) n--;
    out[n] = 0;
    return n >= 16;
}
static int touch(const char *path) {
    FILE *f = fopen(path, "w");
    return f && fclose(f) == 0;
}
static Result no_commands(u32 id, const void *in, size_t n, void *out, size_t *out_n, void *ctx) {
    (void)id, (void)in, (void)n, (void)out, (void)ctx;
    *out_n = 0;
    return 0;
}
static Result network(void) {
    SocketInitConfig c = *socketGetDefaultInitConfig();
    c.num_bsd_sessions = 2;
    c.tcp_tx_buf_size = c.tcp_rx_buf_size = 16u << 10;
    c.tcp_tx_buf_max_size = c.tcp_rx_buf_max_size = 32u << 10;
    c.udp_tx_buf_size = c.udp_rx_buf_size = 4u << 10;
    c.sb_efficiency = 2;
    return socketInitialize(&c);
}

int main(void) {
    static PluginService service;
    Handle ready = INVALID_HANDLE, control = INVALID_HANDLE;
    struct stat st;
    int run = 0;
    Result rc = pluginRuntimeInitializeWithService(&ready, &control);
    if (R_FAILED(rc)) return 0;
    rc = pluginServiceStart(&service, control, no_commands, NULL);
    if (R_SUCCEEDED(rc)) rc = pluginServiceAcceptExit(&service, &leave);
    if (R_SUCCEEDED(rc)) rc = fsInitialize();
    if (R_SUCCEEDED(rc)) rc = fsdevMountSdmc();
    if (R_SUCCEEDED(rc)) {
        /* After a bad end it does not start with the console again, until somebody switches it on. */
        if (stat(CARD GUARD, &st) == 0) touch(CARD MANUAL);
        run = touch(CARD GUARD);
    }
    svcSignalEvent(ready);
    if (run) {
        while (!stop() && R_FAILED(rc = network())) svcSleepThread(2000000000);
        if (R_SUCCEEDED(rc)) {
            say("NS2Bench's console plugin is up");
            serve(&(server_t){.port = BRIDGE_PORT, .stop = stop, .token = token});
            socketExit();
        }
        unlink(CARD GUARD);
    }
    fsdevUnmountAll();
    fsExit();
    if (service.started) pluginServiceStop(&service);
    pluginRuntimeExit();
    return 0;
}
