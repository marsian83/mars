// mars_hypr: the plugin:mars_<name>:reduced_motion option, which hypr/motion.lua sets while Reduce motion is on.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/config/values/types/BoolValue.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline SP<Config::Values::CBoolValue> g_reducedMotion;

    // Hyprland keeps the pointer to the name.
    inline void addReducedMotion(HANDLE handle, const char* name) {
        g_reducedMotion = makeShared<Config::Values::CBoolValue>(name, "nothing moves that fingers don't move, and what they let go of never passes its place", false);
        HyprlandAPI::addConfigValueV2(handle, g_reducedMotion);
    }

    inline bool reducedMotion() {
        return g_reducedMotion && g_reducedMotion->value();
    }

}

#pragma GCC visibility pop
