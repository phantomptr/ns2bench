# The console plugin for kaiHEN, inside its installer (ns2bench-plugin.nro). From a PC: `make console`. `make test` here needs only gcc.
BUILD := build
KAIHEN := third_party/libkaihen
ifneq ($(DEVKITPRO),)
include $(DEVKITPRO)/libounce/switch2_rules
ARCH := $(SWITCH2_CPU) -mtp=soft -fPIE -ftls-model=local-exec
# Ours before the image's own copy of libkaihen, which is older.
CFLAGS := -I$(KAIHEN)/include -g -O2 -std=gnu11 -Wall -Wextra -ffunction-sections -fdata-sections $(ARCH) $(CPPFLAGS) -D_GNU_SOURCE -I$(LIBNX)/include
LDFLAGS := -specs=$(LIBNX)/switch.specs $(ARCH) -Wl,--gc-sections
endif

$(BUILD)/ns2bench-plugin.nro: $(BUILD)/installer.elf
	nacptool --create "NS2Bench console plugin" "phantomptr" "$(shell cat ../VERSION)" $(BUILD)/installer.nacp
	elf2nro $< $@ --nacp=$(BUILD)/installer.nacp --icon=$(LIBNX)/default_icon.jpg
$(BUILD)/installer.elf: installer/main.c source/start.c source/names.h source/start.h $(BUILD)/plugin_nso.s
	$(CC) $(CFLAGS) -I$(BUILD) $(LDFLAGS) $(filter-out %.h,$^) -o $@ -L$(LIBNX)/lib -lnx
$(BUILD)/plugin_nso.s: $(BUILD)/plugin.nso
	cd $(BUILD) && bin2s -a 8 -H plugin_nso.h plugin.nso > plugin_nso.s
$(BUILD)/plugin.nso: $(BUILD)/plugin.elf
	elf2nso $< $@
# Without libounce's large allocator, whose fixed costs do not fit into a plugin.
$(BUILD)/plugin.elf: $(patsubst %,$(BUILD)/%.o,main start proto server pad_nx plugin_runtime plugin_server)
	$(CC) $(LDFLAGS) $^ -o $@ -L$(LIBNX)/lib -lounce_core
$(BUILD)/%.o: source/%.c $(wildcard source/*.h) Makefile
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@
$(BUILD)/plugin_%.o: $(KAIHEN)/source/plugin_%.cpp
	@mkdir -p $(BUILD)
	$(CXX) -std=gnu++20 -g -O2 -Wno-missing-field-initializers -fno-exceptions -fno-rtti -ffunction-sections -fdata-sections $(ARCH) $(CPPFLAGS) -I$(LIBNX)/include -c $< -o $@

PC := gcc -std=gnu11 -g -O1 -Wall -Wextra -Werror -fsanitize=address,undefined
host:
	@mkdir -p $(BUILD)
	$(PC) tests/pad_host.c source/proto.c source/server.c -o $(BUILD)/plugin-host
test: host
	$(PC) tests/proto_test.c source/proto.c -o $(BUILD)/proto_test && $(BUILD)/proto_test
	$(PC) tests/start_test.c source/start.c -o $(BUILD)/start_test && $(BUILD)/start_test
clean:
	rm -rf $(BUILD)
.PHONY: host test clean
