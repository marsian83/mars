// mars-capture: shared includes and the plugin's handle.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/ipc/s2/S2.hpp>
#include <hyprland/src/managers/screenshare/ScreenshareManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include "mars_hypr/guard.hpp"
#include "mars_hypr/reach.hpp"

#include <lua.hpp>

#include <chrono>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace mars_capture {

    inline constexpr const char* PLUGIN = "mars-capture";
    inline constexpr const char* LUA_SPACE = "mars_capture";
    inline constexpr const char* EVENT  = "marscapture";

    inline HANDLE PHANDLE  = nullptr;
    inline bool   g_broken = false;

    void disableAfterError(const char* where, const char* what) noexcept;

    template <typename Fn>
    bool guarded(const char* where, Fn&& fn) noexcept {
        return mars_hypr::guarded(where, std::forward<Fn>(fn), disableAfterError);
    }

}
