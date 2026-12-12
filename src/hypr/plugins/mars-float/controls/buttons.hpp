#pragma once
#include "../common.hpp"

namespace mars_float::controls {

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

    bool                   takesControls(const PHLWINDOW& w);
    int                    buttonCount(const PHLWINDOW& w);
    CBox                   cornerOf(const CBox& window, double scale = 1);
    std::optional<eButton> buttonAt(const PHLWINDOW& w, const Vector2D& pos);
    void                   press(const PHLWINDOW& w, eButton button);

}
