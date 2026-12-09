// mars-press: clicks and touches that start a press.
#pragma once

#include "common.hpp"

namespace mars_press {

    PHLWINDOW windowUnderCursor(Vector2D& mouse);
    void      onButton(const IPointer::SButtonEvent& e);
#ifdef MARS_HL057
    void onTouchDown(const ITouch::SDownEvent& e);
#endif

} // namespace mars_press
