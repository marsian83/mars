# Mars's install layout (docs/INSTALL-LAYOUT.md); tools/install does the work.
#   make install [PREFIX=/usr] [DESTDIR=...] [PROJECTS="mars-nightlight hypr/plugins/mars-glass"|all]
#       the desktop's files, then each project's own `make install` (none unless PROJECTS names them)
#   make install-desktop | install-projects     one half of that
#   make install-system [DESTDIR=...]           the root side (root/), for the mars-system package;
#                                               PREFIX /usr only, /etc files listed for its backup=
#   make dev-install [PREFIX=~/.local/share/mars/dev]   the same tree as links into this checkout
#   make dev-uninstall [PREFIX=...]             removes what dev-install made
# PREFIX is left empty here so each target picks its own default.
PREFIX     ?=
DESTDIR    ?=
SYSCONFDIR ?=
PROJECTS   ?=
export PREFIX DESTDIR SYSCONFDIR PROJECTS

install: install-desktop install-projects

install-desktop:
	tools/install desktop

install-projects:
	tools/install projects

install-system:
	tools/install system

dev-install:
	tools/install dev-install

dev-uninstall:
	tools/install dev-uninstall

.PHONY: install install-desktop install-projects install-system dev-install dev-uninstall
