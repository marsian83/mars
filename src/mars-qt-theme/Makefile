# mars-qt-theme: the Qt 6 platform theme plugin that gives Qt apps the Mars look (CONTEXT.md).
# One build folder per Qt version: the plugin is built on Qt's private headers, whose folder
# carries the version, so an update starts over. install -C keeps an unchanged file.
CACHE   = $(or $(XDG_CACHE_HOME),$(HOME)/.cache)/mars
QT     := $(shell qmake6 -query QT_VERSION)
BUILD   = $(CACHE)/qt-theme-build/$(QT)
PLUGIN  = $(HOME)/.local/lib/qt6/plugins/platformthemes/libmars-qt-theme.so

all:
	@test -n "$(QT)" || { echo "mars-qt-theme: qmake6 (qt6-base) is missing" >&2; exit 1; }
	@find "$(CACHE)/qt-theme-build" -mindepth 1 -maxdepth 1 ! -name "$(QT)" -exec rm -rf {} + 2>/dev/null || true
	@test -e "$(BUILD)/build.ninja" || cmake -S . -B "$(BUILD)" -G Ninja -DCMAKE_BUILD_TYPE=Release >/dev/null
	cmake --build "$(BUILD)"

install: all
	install -C -Dm755 "$(BUILD)/libmars-qt-theme.so" "$(PLUGIN)"

clean:
	rm -rf "$(CACHE)/qt-theme-build"

.PHONY: all install clean
