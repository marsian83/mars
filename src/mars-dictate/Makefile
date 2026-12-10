# The dictation code in lib/mars/dictate: the mars_dictate package and install.sh, which makes
# each account's venv and fetches its models when dictation is turned on (mars-dictate install)
PREFIX ?= /usr
DEST    = $(DESTDIR)$(PREFIX)/lib/mars/dictate

install:
	install -Dm755 -t $(DEST) install.sh
	install -Dm644 -t $(DEST) fetch.py requirements.txt
	install -Dm644 -t $(DEST)/mars_dictate mars_dictate/*.py
	install -Dm644 -t $(DEST)/tests tests/*.txt

.PHONY: install
