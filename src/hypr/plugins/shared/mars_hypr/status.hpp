// mars_hypr: hl.plugin.mars_<name>.status(), what a plugin can do now beyond being loaded, and the
// socket2 line `marsstatus>>mars-<name>` that tells mars-core to read it again when that changes.
// Load and unload need neither: Hyprland reloads its config after both, and mars-core reads every
// plugin again on `configreloaded`.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/ipc/s2/S2.hpp>

#include <lua.hpp>

#include <algorithm>
#include <initializer_list>
#include <stdexcept>
#include <string>

#pragma GCC visibility push(hidden)

namespace mars_hypr::status {

    struct SField {
        const char* key;
        bool        on;
    };

    inline int pushed(lua_State* L, std::initializer_list<SField> fields) {
        lua_createtable(L, 0, int(fields.size()));
        for (const auto& f : fields) {
            lua_pushboolean(L, f.on);
            lua_setfield(L, -2, f.key);
        }
        return 1;
    }

    // `plugin` is the name Hyprland lists (mars-glass); its Lua table is that name with _ for -
    // (hl.plugin.mars_glass). Hyprland drops the function when it unloads the plugin.
    inline void add(HANDLE handle, const char* plugin, PLUGIN_LUA_FN status) {
        std::string space{plugin};
        std::ranges::replace(space, '-', '_');
        if (!HyprlandAPI::addLuaFunction(handle, space, "status", status))
            throw std::runtime_error(std::string{"["} + plugin + "] registering hl.plugin." + space + ".status failed");
    }

    inline void announce(const char* plugin) {
        if (const auto& s = IPC::Socket2::sock())
            s->postEvent({.event = "marsstatus", .data = plugin});
    }

}

#pragma GCC visibility pop
