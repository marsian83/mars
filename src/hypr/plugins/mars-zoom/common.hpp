// mars-zoom: includes and the plugin's handle.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <lua.hpp>

namespace mars_zoom {

    inline constexpr const char* PLUGIN = "mars-zoom";
    inline constexpr const char* LUA_NS = "mars_zoom";

    inline HANDLE PHANDLE = nullptr;

}
