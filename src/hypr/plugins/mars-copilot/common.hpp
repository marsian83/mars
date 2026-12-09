// mars-copilot: includes, the plugin handle and the guard every part uses.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/plugins/HookSystem.hpp>
#include <hyprland/src/devices/IKeyboard.hpp>
#include <hyprland/src/devices/IPointer.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/helpers/time/Time.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopTimer.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/managers/SeatManager.hpp>
#include <lua.hpp>
#include "mars_hypr/guard.hpp"

#include <string>
#include <utility>

namespace mars_copilot {

    constexpr const char* PLUGIN = "mars-copilot";
    constexpr const char* LUA_NS = "mars_copilot";

    inline HANDLE PHANDLE  = nullptr;
    inline bool   g_broken = false;

    void disableAfterError(const char* where, const char* what) noexcept;

    template <typename Fn>
    bool guarded(const char* where, Fn&& fn) noexcept {
        return mars_hypr::guarded(where, std::forward<Fn>(fn), disableAfterError);
    }

}
