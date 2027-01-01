// mars-float: workspaces chosen in `workspaces` float their windows; off, the plugin listens to nothing but its option.
#include "common.hpp"
#include "aim.hpp"
#include "chooser.hpp"
#include "expected.hpp"
#include "filled.hpp"
#include "halves.hpp"
#include "held_layer.hpp"
#include "listen.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "motion.hpp"
#include "outline.hpp"
#include "places.hpp"
#include "put_in_place.hpp"
#include "window_buttons.hpp"
#include "windows.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

#include <lua.hpp>

#include <format>
#include <stdexcept>

namespace mars_float {

    namespace {

        CHyprSignalListener g_optionListener;
        std::optional<std::string> g_appliedChoice;

        void turnOn() {
            places::load();
            startListening();
        }

        void turnOff() {
            leaveEverywhere();
            tileStrays();
            restoreEveryMinimized();
            stopListening();
            places::drop();
        }

        void applyChoice() {
            const auto TEXT = cfg.workspaces->value();
            if (TEXT == g_appliedChoice)
                return;
            g_appliedChoice = TEXT;
            g_floating      = mars_hypr::readFloatingWorkspaces(TEXT);
            if (g_floating.none()) {
                if (listening())
                    turnOff();
                else
                    tileStrays();
                return;
            }
            if (!listening())
                turnOn();
            followChoiceEverywhere();
            tileStrays();
        }

        void stopAfterError() {
            dropLater();
            dropExpected();
            buttons::hideAll();
            chooser::cancel();
            aim::end();
            held_layer::letGo();
            outline::stop();
            halves::clear();
            restoreEveryMinimized();
            keepFrontOnlyEverywhere();
        }

        std::string addressOf(const PHLWINDOW& w) {
            return std::format("0x{:x}", rc<uintptr_t>(w.get()));
        }

        PHLWINDOW windowNamed(std::string_view address) {
            for (const auto& w : Desktop::windowState()->windows())
                if (w->mapped() && addressOf(w) == address)
                    return w;
            return nullptr;
        }

        int luaMinimize(lua_State* L) {
            const auto WINDOW = lua_isnoneornil(L, 1) ? Desktop::focusState()->window() : windowNamed(luaL_checkstring(L, 1));
            bool       done   = false;
            if (WINDOW && !g_broken)
                guarded("minimizing from Lua", [&] {
                    minimize(WINDOW);
                    done = isMinimized(WINDOW);
                });
            lua_pushboolean(L, done);
            return 1;
        }

        int luaFloats(lua_State* L) {
            const auto WINDOW  = Desktop::focusState()->window();
            const auto MONITOR = Desktop::focusState()->monitor();
            const auto WS      = WINDOW ? WINDOW->m_workspace : MONITOR ? MONITOR->getCurrentWorkspace() : nullptr;
            lua_pushboolean(L, WS && !g_broken && modeOf(WS) == eMode::FLOATING);
            return 1;
        }

        int luaChoose(lua_State* L) {
            static constexpr const char* NAMES[] = {"left", "right", "up", "down", nullptr};
            static constexpr eArrow      GOES[]  = {eArrow::LEFT, eArrow::RIGHT, eArrow::UP, eArrow::DOWN};
            const auto                   ARROW   = GOES[luaL_checkoption(L, 1, nullptr, NAMES)];
            bool                         took    = false;
            if (!g_broken)
                guarded("choosing a place", [&] { took = chooser::press(ARROW); });
            lua_pushboolean(L, took);
            return 1;
        }

        // aim(true) once an app's icon is out of the dock, aim(false) when it is back over it
        int luaAim(lua_State* L) {
            const bool ON = lua_toboolean(L, 1);
            if (!g_broken)
                guarded("aiming an app", [&] { ON ? aim::begin() : aim::end(); });
            return 0;
        }

        // where it was let go, for reserve() or put(); "" when that was called off
        int luaAimed(lua_State* L) {
            std::string place;
            if (!g_broken)
                guarded("reading where an app was let go", [&] { place = aim::taken(); });
            lua_pushlstring(L, place.data(), place.size());
            return 1;
        }

        int luaPut(lua_State* L) {
            const char* const PLACE  = luaL_checkstring(L, 2);
            const auto        WINDOW = windowNamed(luaL_checkstring(L, 1));
            bool              done   = false;
            if (WINDOW && !g_broken)
                guarded("putting a window in a place", [&] { done = putInPlace(WINDOW, PLACE); });
            lua_pushboolean(L, done);
            return 1;
        }

        int luaMinimized(lua_State* L) {
            std::string lines;
            for (const auto& entry : g_minimized)
                if (const auto W = entry.window.lock())
                    lines += addressOf(W) + "\n";
            lua_pushlstring(L, lines.data(), lines.size());
            return 1;
        }

        int luaTargets(lua_State* L) {
            size_t      length = 0;
            const char* text   = luaL_optlstring(L, 1, "", &length);
            guarded("reading the minimize targets", [&] { setTargets({text, length}); });
            lua_pushboolean(L, true);
            return 1;
        }

        void addLua(const char* name, PLUGIN_LUA_FN fn) {
            if (!HyprlandAPI::addLuaFunction(PHANDLE, "mars_float", name, fn))
                throw std::runtime_error(std::string{"[mars-float] registering hl.plugin.mars_float."} + name + " failed");
        }

    }

    void disableAfterError(const char* where, const char* what) noexcept {
        mars_hypr::turnOffAfterError(PHANDLE, PLUGIN_NAME, g_broken, where, what, stopAfterError);
    }

}

using namespace mars_float;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland(PLUGIN_NAME);

    cfg.workspaces = makeShared<Config::Values::CStringValue>("plugin:mars_float:workspaces",
                                                              "workspaces whose windows float: empty for none, * for every one, else a comma list of workspace names", "");
    HyprlandAPI::addConfigValueV2(PHANDLE, cfg.workspaces);
    cfg.edges = makeShared<Config::Values::CBoolValue>("plugin:mars_float:edges", "dragging a window to a side of the screen gives it a half, a corner a quarter, the bar the whole screen", true);
    HyprlandAPI::addConfigValueV2(PHANDLE, cfg.edges);
    cfg.accent = makeShared<Config::Values::CColorValue>("plugin:mars_float:accent", "the outline of where a window would go, the scheme's accent", 0xFFFF8A4C);
    cfg.bg     = makeShared<Config::Values::CColorValue>("plugin:mars_float:bg", "behind the names on the outlines, the scheme's background", 0xFF121212);
    cfg.fg     = makeShared<Config::Values::CColorValue>("plugin:mars_float:fg", "the names on the outlines, the scheme's foreground", 0xFFE0E0E0);
    for (const auto& colour : {cfg.accent, cfg.bg, cfg.fg})
        HyprlandAPI::addConfigValueV2(PHANDLE, colour);
    mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_float:reduced_motion");
    addLua("minimize", luaMinimize);
    addLua("minimized", luaMinimized);
    addLua("floats", luaFloats);
    addLua("choose", luaChoose);
    addLua("targets", luaTargets);
    addLua("aim", luaAim);
    addLua("aimed", luaAimed);
    addLua("put", luaPut);

    g_optionListener = Event::bus()->m_events.config.props_refreshed.listen([](const bool) {
        if (!g_broken)
            guarded("reading the workspaces option", [] { applyChoice(); });
    });

    return {PLUGIN_NAME, "floating workspaces: windows float where they were tiled, open where their app last sat, and minimize", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_optionListener.reset();
    try {
        restoreEveryMinimized();
        keepFrontOnlyEverywhere();
        stopListening();
        places::drop();
        g_modes.clear();
    } catch (...) {}
}
