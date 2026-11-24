CARGO ?= cargo
BINARY := cyz

.PHONY: all build test bench clean install

all: build

build:
	$(CARGO) build --release

test:
	$(CARGO) test

bench:
	@for f in bench/*.cyz; do echo "=== $$f ==="; ./target/release/cyz $$f -o /tmp/$$(basename $$f .cyz) && /tmp/$$(basename $$f .cyz); done

clean:
	$(CARGO) clean
	rm -f $(BINARY)

install: build
	install -Dm755 target/release/$(BINARY) $(DESTDIR)/usr/bin/$(BINARY)
