/* Puts the plugin on the card, starts and stops it, and takes it away again. A switches on that it starts with the console;
 * as it comes it does not, and an update keeps the choice.
 * A key given as its first word (nxlink) is saved; without one it makes a new one and shows it. */
#include <kaihen.h>
#include <stdio.h>
#include <string.h>
#include <switch.h>
#include <sys/stat.h>
#include <unistd.h>

#include "../source/names.h"
#include "../source/start.h"
#include "plugin_nso.h"

static Service ro, hen;

static int put(const char *path, const void *p, size_t n) {
    char part[128];
    FILE *f;
    int ok;
    snprintf(part, sizeof part, "%s.new", path);
    f = fopen(part, "wb");
    ok = f && fwrite(p, 1, n, f) == n;
    if (f) ok = fclose(f) == 0 && ok;
    if (ok) unlink(path);
    ok = ok && rename(part, path) == 0;
    if (!ok) printf("Could not write %s\n", path);
    return ok;
}
static int running(void) {
    HenPluginName name = {.name = NAME};
    HenPluginProcess p = {0};
    return R_SUCCEEDED(henGetPluginProcess(&hen, &name, &p)) && p.process_id;
}
static int act(HenPluginAction a, const char *what) {
    HenPluginName name = {.name = NAME};
    HenPluginActionStatus s = {0};
    Result rc = henRunPluginAction(&hen, &name, a);
    for (int i = 0; R_SUCCEEDED(rc) && i < 200; i++) {
        svcSleepThread(100000000);
        rc = henGetPluginActionStatus(&hen, &s);
        if (s.phase == HenPluginActionPhase_Finished) break;
    }
    printf("%s: 0x%x, result 0x%x, outcome %u\n", what, rc, s.result, s.outcome);
    consoleUpdate(NULL);
    return R_SUCCEEDED(rc) && !s.result;
}
static void halt(void) {
    if (running() && !act(HenPluginAction_Stop, "Stop")) act(HenPluginAction_ForceStop, "Force stop");
}
static int key(const char *given) {
    char now[65] = "";
    FILE *f;
    if (given && strlen(given) >= 16 && strlen(given) <= 64) return put(CARD TOKEN, given, strlen(given));
    if ((f = fopen(CARD TOKEN, "r"))) {
        size_t n = fread(now, 1, sizeof now - 1, f);
        fclose(f);
        if (n >= 16) return 1;
    }
    unsigned char r[16];
    randomGet(r, sizeof r);
    for (int i = 0; i < 16; i++) snprintf(now + 2 * i, 3, "%02x", r[i]);
    printf("Key for NS2Bench: %s\n", now);
    return put(CARD TOKEN, now, 32);
}
static int there(const char *path) {
    struct stat st;
    return stat(path, &st) == 0;
}
static void start(HenPluginAction a, const char *what) {
    unlink(CARD GUARD); /* somebody asks for it: earlier bad starts are forgotten */
    act(a, what);
}
static void with_console(void) {
    if (!there(CARD MANUAL)) put(CARD MANUAL, "", 0);
    else if (running()) unlink(CARD GUARD), unlink(CARD MANUAL);
    else printf("Start it first (X): only what runs may start with the console.\n");
}
static void install(const char *given) {
    int update = there(CARD DIR "/" NAME ".nso"), bad = !update ? 0 : start_bad(CARD GUARD);
    if (bad >= START_TRIES && there(CARD MANUAL)) printf("It ended soon after its start %d times, so it no longer starts with the console.\n", bad);
    halt();
    mkdir(CARD "/kaihen/plugins", 0755), mkdir(CARD DIR, 0755), mkdir(CARD DIR "/flags", 0755);
    mkdir(CARD "/config", 0755), mkdir(CARD CONFIG, 0755);
    /* A new one, the flag first: the console does not start it by itself until somebody says so. */
    if ((update || put(CARD MANUAL, "", 0)) && key(given) && put(CARD DIR "/" NAME ".nso", plugin_nso, plugin_nso_size)) start(HenPluginAction_Start, "Start");
}
static void take_away(void) {
    static const char *const files[] = {DIR "/" NAME ".nso", DIR "/" NAME ".nsp", MANUAL, TOKEN, GUARD};
    halt();
    for (unsigned i = 0; i < sizeof files / sizeof *files; i++) {
        char p[128];
        snprintf(p, sizeof p, CARD "%s", files[i]);
        unlink(p);
    }
    rmdir(CARD DIR "/flags"), rmdir(CARD CONFIG);
    printf("Taken away: %s\n", rmdir(CARD DIR) == 0 ? "yes" : "NO");
}
static void state(void) {
    u32 ip = 0;
    if (R_SUCCEEDED(nifmInitialize(NifmServiceType_User))) nifmGetCurrentIpAddress(&ip), nifmExit();
    printf("The plugin is %s. This console: %u.%u.%u.%u, port 7631\nStarts with the console: %s\n\nA  Switch that %s\nX  Start again    Y  Stop    -  Take it away    +  Close (it goes on)\n\n",
           running() ? "running" : "NOT running", ip & 255, ip >> 8 & 255, ip >> 16 & 255, ip >> 24,
           there(CARD MANUAL) ? "no" : "YES", there(CARD MANUAL) ? "on" : "off");
}

int main(int argc, char **argv) {
    PadState pad;
    Result rc;
    HenStatus st = {0};
    consoleInit(NULL);
    padConfigureInput(8, HidNpadStyleSet_NpadStandard); /* with one player the plugin's controller would be sent away */
    padInitializeAny(&pad);
    socketInitializeDefault();
    printf("NS2Bench console plugin (test)\n\n");
    rc = kaihenGetRoSession(&ro);
    if (R_SUCCEEDED(rc)) rc = kaihenOpenHomebrewSession(&ro, &hen);
    int have = R_SUCCEEDED(rc);
    if (have) rc = henGetStatus(&hen, &st);
    printf("kaiHEN: 0x%x, protocol %u (built for %u)\n", rc, st.protocol_version, HEN_PROTOCOL_VERSION);
    if (have) install(argc > 1 ? argv[1] : NULL), svcSleepThread(1000000000), state();
    padUpdate(&pad); /* the A that opened this may still be held */
    while (appletMainLoop()) {
        u64 k;
        padUpdate(&pad);
        k = padGetButtonsDown(&pad);
        if (k) printf("%llx from players %x\n", (unsigned long long)k, pad.active_id_mask);
        if (k & HidNpadButton_Plus) break;
        if (have && (k & HidNpadButton_A)) with_console(), state();
        if (have && (k & HidNpadButton_X)) start(HenPluginAction_Restart, "Restart"), state();
        if (have && (k & HidNpadButton_Y)) halt(), state();
        if (have && (k & HidNpadButton_Minus)) take_away(), state();
        consoleUpdate(NULL);
    }
    if (have) serviceClose(&hen);
    socketExit();
    consoleExit(NULL);
    return 0;
}
