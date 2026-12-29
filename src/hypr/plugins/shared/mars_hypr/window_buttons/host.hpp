// mars_hypr: what a plugin that shows the window buttons gives them.
#pragma once

#include "holder.hpp"
#include "../spring_shape.hpp"

#include <hyprland/src/plugins/PluginAPI.hpp>

#include <functional>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    struct SHost {
        HANDLE      handle   = nullptr;
        const char* plugin   = "";
        const char* passName = "";
        SSpring     fade;
        SSpring     unfold;

        // Runs it unless the plugin has turned itself off, and turns it off when it throws.
        std::function<void(const char* where, const std::function<void()>& run)> guarded;
        // What shows its buttons with the pointer here, if anything does.
        std::function<SP<IHolder>(const Vector2D& pos)> under;
        // Buttons are on screen, so CButtons::queue is wanted in every frame, or they are gone again.
        std::function<void(bool on)> drawing;
    };

}

#pragma GCC visibility pop
