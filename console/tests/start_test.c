/* Starting with the console: what counts as a bad start, and when it switches itself off. */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#include "../source/start.h"

int main(void) {
    char dir[] = "build/start-XXXXXX", guard[64], manual[64];
    assert(mkdtemp(dir));
    snprintf(guard, sizeof guard, "%s/running", dir), snprintf(manual, sizeof manual, "%s/manual.flag", dir);
    /* restarts of the console after a good minute never count */
    for (int i = 0; i < 5; i++) {
        assert(start_begin(guard, manual) && start_bad(guard) == 1);
        unlink(guard);
    }
    /* one short start is forgiven, and forgotten after a good one */
    assert(start_begin(guard, manual) && start_begin(guard, manual) && start_bad(guard) == 2);
    unlink(guard);
    assert(start_begin(guard, manual));
    /* two in a row: off, and it does not run */
    assert(start_begin(guard, manual) && access(manual, F_OK) != 0);
    assert(!start_begin(guard, manual) && access(manual, F_OK) == 0);
    /* started by hand it runs all the same */
    assert(start_begin(guard, manual));
    /* a file without a number (0.0.47's) is one */
    unlink(guard), unlink(manual);
    fclose(fopen(guard, "w"));
    assert(start_bad(guard) == 1 && start_begin(guard, manual) && start_bad(guard) == 2);
    /* a card that cannot be written: it does not run */
    assert(!start_begin("/nowhere/at/all", manual));
    unlink(guard), unlink(manual), rmdir(dir);
    puts("start: ok");
    return 0;
}
