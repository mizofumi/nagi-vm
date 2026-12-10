PREFIX ?= /usr
DESTDIR ?=
CARGO ?= cargo

BINARIES := nagi-wm nagi-ctl nagi-settings

.PHONY: all build test check clean install uninstall deb dist

all: build

build:
	$(CARGO) build --release --locked

test:
	$(CARGO) test --workspace --locked

check:
	$(CARGO) clippy --workspace --all-targets -- -D warnings

install: build
	install -d "$(DESTDIR)$(PREFIX)/bin"
	@for bin in $(BINARIES); do \
		install -m 0755 "target/release/$$bin" "$(DESTDIR)$(PREFIX)/bin/$$bin"; \
	done
	install -d "$(DESTDIR)$(PREFIX)/share/wayland-sessions"
	install -m 0644 assets/nagi-wm.desktop "$(DESTDIR)$(PREFIX)/share/wayland-sessions/nagi-wm.desktop"
	install -d "$(DESTDIR)$(PREFIX)/share/applications"
	install -m 0644 assets/nagi-settings.desktop "$(DESTDIR)$(PREFIX)/share/applications/nagi-settings.desktop"
	install -d "$(DESTDIR)$(PREFIX)/share/xdg-desktop-portal"
	install -m 0644 assets/nagiwm-portals.conf "$(DESTDIR)$(PREFIX)/share/xdg-desktop-portal/nagiwm-portals.conf"
	install -d "$(DESTDIR)$(PREFIX)/share/nagi-wm/themes"
	install -m 0644 assets/themes/*.toml "$(DESTDIR)$(PREFIX)/share/nagi-wm/themes/"
	install -d "$(DESTDIR)$(PREFIX)/share/doc/nagi-wm"
	install -m 0644 README.md LICENSE "$(DESTDIR)$(PREFIX)/share/doc/nagi-wm/"

uninstall:
	@for bin in $(BINARIES); do \
		rm -f "$(DESTDIR)$(PREFIX)/bin/$$bin"; \
	done
	rm -f "$(DESTDIR)$(PREFIX)/share/wayland-sessions/nagi-wm.desktop"
	rm -f "$(DESTDIR)$(PREFIX)/share/applications/nagi-settings.desktop"
	rm -f "$(DESTDIR)$(PREFIX)/share/xdg-desktop-portal/nagiwm-portals.conf"
	rm -rf "$(DESTDIR)$(PREFIX)/share/nagi-wm"
	rm -rf "$(DESTDIR)$(PREFIX)/share/doc/nagi-wm"

deb:
	./packaging/build-deb.sh

clean:
	$(CARGO) clean
	rm -rf dist
