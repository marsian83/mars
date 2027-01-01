#pragma once
// Keeping floating windows on their screen when it shrinks, goes away or comes back.
#include "common.hpp"

namespace mars_float {

    void fitToScreen(const PHLWINDOW& w);
    void leaveScreen(const PHLWINDOW& w);
    void fitEveryWindowLater();
    void fitPushedLater();
    void parkOnScreen(const PHLWINDOW& w);
    void unpark(const PHLWINDOW& w);
    void placedByHand(const PHLWINDOW& w);
    void keepTopInReach(const PHLWINDOW& w);
    void leftAsTiled(const PHLWINDOW& w);
    bool wasPushedTo(const PHLWINDOW& w, const CBox& box);
    void forgetScreen(const PHLWINDOW& w);
    void forgetScreens();

}
