#pragma once
#include "buttons.hpp"

namespace mars_float::controls {

    void startCorners(void (*onMoved)());
    void stopCorners();
    void clearCorners();
    void dropCorner(const PHLWINDOW& w);
    void showCorner(const PHLWINDOW& w);
    void hideCorner(const PHLWINDOW& w);
    void pointCorner(const PHLWINDOW& w, std::optional<eButton> over, bool pressed);

}
