// Where a window arriving on a floating workspace goes: its app's remembered spot, else the middle,
// a step down and right from the newest window of the same app, and more steps while it would hide a
// window. A spot it was only stepped to is not one to remember.
#pragma once
#include "common.hpp"

namespace mars_float {

    bool isDialog(const PHLWINDOW& w);
    bool floatsOnItsOwn(const PHLWINDOW& w);
    void placeArrival(const PHLWINDOW& w);
    bool whereItStepped(const PHLWINDOW& w, const CBox& box);
    void carryStep(const PHLWINDOW& w, const CBox& from, const CBox& to);
    void forgetStep(const PHLWINDOW& w);
    void forgetSteps();

}
