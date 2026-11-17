CARGO ?= cargo
BINARY := cyz

.PHONY: all build test clean install

all: build

build:
	$(CARGO) build --release

test:
	$(CARGO) test

clean:
	$(CARGO) clean
	rm -f $(BINARY)

install: build
	install -Dm755 target/release/$(BINARY) $(DESTDIR)/usr/bin/$(BINARY)
