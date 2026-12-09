TARGET = $(or $(XDG_CACHE_HOME),$(HOME)/.cache)/mars/core-target

all:
	cargo build --release --locked --target-dir $(TARGET)

test:
	cargo test --target-dir $(TARGET)

.PHONY: all test
