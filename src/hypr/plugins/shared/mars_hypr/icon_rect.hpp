// mars_hypr: the rect of a dock icon as the shell writes it for a plugin, "x,y,w,h" in global logical pixels.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprutils/math/Box.hpp>

#include <cmath>
#include <cstdio>
#include <optional>
#include <string>
#include <string_view>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline std::optional<Hyprutils::Math::CBox> iconRectOf(std::string_view text) {
        const std::string TEXT{text};
        double            x = 0, y = 0, w = 0, h = 0;
        int               used = 0;
        if (std::sscanf(TEXT.c_str(), " %lf , %lf , %lf , %lf %n", &x, &y, &w, &h, &used) != 4 || static_cast<size_t>(used) != TEXT.size())
            return std::nullopt;
        if (!std::isfinite(x) || !std::isfinite(y) || !std::isfinite(w) || !std::isfinite(h) || w <= 0 || h <= 0)
            return std::nullopt;
        return Hyprutils::Math::CBox{x, y, w, h};
    }

}

#pragma GCC visibility pop
