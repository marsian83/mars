// mars_hypr: where the window buttons (minimize, fill, close) sit in the top right corner of a box.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprutils/math/Box.hpp>

#include <algorithm>
#include <cstdint>
#include <optional>

#pragma GCC visibility push(hidden)

namespace mars_hypr::window_buttons {

    enum class eButton : uint8_t {
        CLOSE,
        FILL,
        MINIMIZE,
    };

    inline constexpr double CORNER_W = 172;
    inline constexpr double CORNER_H = 72;
    inline constexpr double INSET    = 4;
    inline constexpr double SLOT     = 32;
    inline constexpr int    BUTTONS  = 3;

    inline constexpr Vector2D SMALLEST_BOX = {180, 80};

    inline bool largeEnough(const Vector2D& size) {
        return size.x >= SMALLEST_BOX.x && size.y >= SMALLEST_BOX.y;
    }

    inline CBox cornerOf(const CBox& box, double scale = 1) {
        return {box.x + box.w - CORNER_W * scale, box.y, CORNER_W * scale, CORNER_H * scale};
    }

    inline std::optional<eButton> buttonAt(const CBox& box, int count, const Vector2D& pos) {
        const double LEFT = box.x + box.w - pos.x;
        const double DOWN = pos.y - box.y;
        if (LEFT <= 0 || DOWN < 0 || DOWN >= INSET + SLOT)
            return std::nullopt;
        const int INDEX = static_cast<int>(std::max(0.0, LEFT - INSET) / SLOT);
        if (INDEX >= count)
            return std::nullopt;
        return static_cast<eButton>(INDEX);
    }

}

#pragma GCC visibility pop
