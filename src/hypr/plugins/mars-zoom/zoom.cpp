#include "zoom.hpp"
#include "levels.hpp"

#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/pointer/PointerManager.hpp>
#include <hyprland/src/state/MonitorState.hpp>
#include <hyprland/src/version.h>

#include <chrono>
#include <string_view>
#include <unordered_map>

namespace mars_zoom {

    namespace {

        // Hyprland 0.57 only looks for the pointer again when the level differs from the one it last
        // drew. Without the glide (Reduce motion) a zoom to the same level shows the old place.
        constexpr bool  KEEPS_OLD_PLACE = std::string_view{GIT_TAG}.starts_with("v0.57.");
        constexpr float HAIR            = 0.001F;

        float           startOfZoom(MONITORID screen, float level) {
            if constexpr (!KEEPS_OLD_PLACE)
                return level;
            static std::unordered_map<MONITORID, bool> hairs;
            bool&                                      hair = hairs[screen];
            hair                                            = !hair;
            return hair ? level + HAIR : level;
        }

        float stepped(bool in, MONITORID screen, float now) {
            if (!in)
                return levelOut(now);
            return now == NOT_ZOOMED ? startOfZoom(screen, levelIn(now)) : levelIn(now);
        }

    }

    int luaZoom(lua_State* L) {
        const std::string_view way = lua_type(L, 1) == LUA_TSTRING ? lua_tostring(L, 1) : "";
        if (way == "off") {
            for (const auto& m : State::monitorState()->monitors())
                *m->m_cursorZoom = NOT_ZOOMED;
            return 0;
        }
        if (way != "in" && way != "out")
            return luaL_error(L, "zoom takes \"in\", \"out\" or \"off\"");
        const bool IN = way == "in";

        const auto MONITOR = State::monitorState()->query().vec(Pointer::mgr()->untransformedPosition()).run();
        if (!MONITOR)
            return 0;

        static CHeldSteps held;
        if (held.take(IN, std::chrono::steady_clock::now()))
            *MONITOR->m_cursorZoom = stepped(IN, MONITOR->m_id, MONITOR->m_cursorZoom->goal());
        lua_pushnumber(L, MONITOR->m_cursorZoom->goal());
        return 1;
    }

}
