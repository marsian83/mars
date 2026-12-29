// Several maximized or fullscreen windows on one floating workspace: the last of them in the window
// list is in front, the others stay filled behind it. Function hooks, in only while something floats.
#pragma once
#include "common.hpp"

namespace mars_float {

    void startLayering();
    void stopLayering();
    void openingNow(const PHLWINDOW& w);
    void showFront(const PHLWORKSPACE& ws, const PHLWINDOW& changed = nullptr);
    void keepFrontOnly(const PHLWORKSPACE& ws);
    void keepFrontOnlyEverywhere();

}
