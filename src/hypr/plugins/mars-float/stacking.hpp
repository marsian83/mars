// Which windows sit over a maximized or fullscreen one on a floating workspace: those opened or used
// after it. Going back to it puts it in front of them again. With several filled, that is the front one.
#pragma once
#include "common.hpp"

#include <hyprland/src/devices/ITouch.hpp>

namespace mars_float {

    PHLWINDOW filledOn(const PHLWORKSPACE& ws);
    void      restack(const PHLWINDOW& w);
    void      bringForward(const PHLWINDOW& w);
    void      stackFocused(const PHLWINDOW& w, Desktop::eFocusReason reason);
    void      stackPressed(const Vector2D& pos);
    void      stackTouched(const ITouch::SDownEvent& e);
    void      stackArrived(const PHLWINDOW& w);

}
