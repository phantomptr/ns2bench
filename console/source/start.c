#include "start.h"

#include <stdio.h>
#include <sys/stat.h>

static int put(const char *path, int n) {
    FILE *f = fopen(path, "w");
    int ok = f && (n == 0 || fputc('0' + n, f) != EOF);
    return f && fclose(f) == 0 && ok;
}
int start_bad(const char *guard) {
    FILE *f = fopen(guard, "r");
    int c = f ? fgetc(f) : '0';
    if (f) fclose(f);
    return c >= '0' && c <= '9' ? c - '0' : 1; /* there but empty: written by 0.0.47, or cut off */
}
int start_begin(const char *guard, const char *manual) {
    struct stat st;
    int bad = start_bad(guard);
    if (bad >= START_TRIES && stat(manual, &st) != 0) {
        put(manual, 0);
        return 0;
    }
    return put(guard, bad < 9 ? bad + 1 : 9);
}
