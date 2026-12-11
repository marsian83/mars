DESTDIR ?=
THEME = $(DESTDIR)/usr/share/plymouth/themes/mars
HOOKS = $(DESTDIR)/usr/share/libalpm/hooks

install:
	install -Dm644 -t $(THEME) mars.plymouth mars.script
	install -Dm644 -t $(THEME)/1x 1x/*.png
	install -Dm644 -t $(THEME)/2x 2x/*.png
	install -Dm644 mars-plymouth.hook $(HOOKS)/91-mars-plymouth.hook

.PHONY: install
