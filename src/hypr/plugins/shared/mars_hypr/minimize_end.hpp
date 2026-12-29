// mars_hypr: where a box goes when it is minimized: into its dock icon, or a little toward the bottom middle of its screen when no icon is known.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprutils/math/Box.hpp>

#include <algorithm>
#include <optional>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    struct SMinimizeEnd {
        Vector2D centre;
        double   scale = 1;
    };

    inline SMinimizeEnd minimizeEnd(const CBox& box, const std::optional<CBox>& icon, const std::optional<CBox>& screen) {
        constexpr double PLAIN_SCALE = 0.85;
        const Vector2D   CENTRE      = box.middle();
        if (icon)
            return {.centre = icon->middle(), .scale = std::min({icon->w / box.w, icon->h / box.h, 1.0})};
        if (!screen)
            return {.centre = CENTRE, .scale = PLAIN_SCALE};
        const Vector2D PIVOT = {screen->x + screen->w / 2, screen->y + screen->h};
        return {.centre = PIVOT + (CENTRE - PIVOT) * PLAIN_SCALE, .scale = PLAIN_SCALE};
    }

}

#pragma GCC visibility pop
