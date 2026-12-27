// Test only: a scripted three-finger swipe, and what Hyprland keeps of each workspace afterwards.
#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/devices/IPointer.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/state/WorkspaceState.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>

#include <lua.hpp>

#include "mars_hypr/version.hpp"

#include <chrono>
#include <format>
#include <fstream>

namespace {

    constexpr uint32_t                  FINGERS = 3;
    constexpr std::chrono::milliseconds BETWEEN{8};

    struct SMove {
        double dx   = 0;
        int    left = 0;
    };

    SP<CEventLoopTimer> g_timer;
    SMove               g_move;

    uint32_t nowMs() {
        timespec t{};
        clock_gettime(CLOCK_MONOTONIC, &t);
        return sc<uint32_t>(t.tv_sec * 1000 + t.tv_nsec / 1000000);
    }

    void moveOn() {
        if (g_move.left <= 0)
            return;
        g_move.left--;
        g_pInputManager->onSwipeUpdate({.timeMs = nowMs(), .fingers = FINGERS, .delta = {g_move.dx, 0.0}});
        g_timer->updateTimeout(BETWEEN);
    }

    int down(lua_State*) {
        g_pInputManager->onSwipeBegin({.timeMs = nowMs(), .fingers = FINGERS});
        return 0;
    }

    // move(dx, times)
    int move(lua_State* L) {
        g_move = {.dx = luaL_checknumber(L, 1), .left = sc<int>(luaL_checkinteger(L, 2))};
        g_timer->updateTimeout(BETWEEN);
        return 0;
    }

    // nudge(dx): one move, at once
    int nudge(lua_State* L) {
        g_pInputManager->onSwipeUpdate({.timeMs = nowMs(), .fingers = FINGERS, .delta = {luaL_checknumber(L, 1), 0.0}});
        return 0;
    }

    int up(lua_State*) {
        g_move = {};
        g_pInputManager->onSwipeEnd({.timeMs = nowMs(), .cancelled = false});
        return 0;
    }

    // One line for each thing about a workspace that a finished swipe should have put back: `drawn` though it isn't open, or
    // moved or see-through while it is.
    int leftBehind(lua_State* L) {
        std::ofstream out(luaL_checkstring(L, 1));
        for (const auto& ws : State::Workspace::state()->workspaces()) {
            if (ws->m_forceRendering && !ws->visible())
                out << std::format("{} drawn\n", ws->addressableName());
            if (ws->visible() && ws->m_renderOffset->value() != Vector2D{})
                out << std::format("{} moved\n", ws->addressableName());
            if (ws->visible() && ws->m_alpha->value() != 1.F)
                out << std::format("{} see-through\n", ws->addressableName());
        }
        return 0;
    }

}

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    mars_hypr::requireSameHyprland("mars-swipe rig");
    g_timer = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) { moveOn(); }, nullptr);
    g_pEventLoopManager->addTimer(g_timer);
    for (const auto& [name, fn] : std::initializer_list<std::pair<const char*, lua_CFunction>>{{"down", down}, {"move", move}, {"nudge", nudge}, {"up", up}, {"left_behind", leftBehind}})
        HyprlandAPI::addLuaFunction(handle, "mars_swipe_rig", name, fn);
    return {"mars-swipe-rig", "scripted fingers for mars-swipe's rig test", "Mars", "1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_pEventLoopManager->removeTimer(g_timer);
    g_timer.reset();
}
