#pragma once
/* Whether the plugin may run, when kaiHEN starts it with the console. The guard file is there for its first minute and counts
 * the starts that did not last that long: one can be a restart of the console just then, two in a row are not. Then the
 * plugin puts `manual` there (names.h) and does not run, until somebody starts it in the installer, which removes the guard. */
#define START_TRIES 2
#define START_WELL_S 60.0
int start_bad(const char *guard);                       /* how many so far */
int start_begin(const char *guard, const char *manual); /* 1: run */
