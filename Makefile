PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
APPDIR ?= $(PREFIX)/share/applications
ICONDIR ?= $(PREFIX)/share/icons/hicolor/scalable/apps

.PHONY: build test check install uninstall

build:
	cargo build --release

test:
	cargo test

check:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo test

install: build
	install -Dm755 target/release/hudbar "$(DESTDIR)$(BINDIR)/hudbar"
	install -Dm644 packaging/hudbar.desktop "$(DESTDIR)$(APPDIR)/hudbar.desktop"
	install -Dm644 packaging/hudbar.svg "$(DESTDIR)$(ICONDIR)/hudbar.svg"

uninstall:
	rm -f "$(DESTDIR)$(BINDIR)/hudbar"
	rm -f "$(DESTDIR)$(APPDIR)/hudbar.desktop"
	rm -f "$(DESTDIR)$(ICONDIR)/hudbar.svg"
