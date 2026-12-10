// Where a window arriving on a floating workspace goes: its app's remembered spot, else the middle,
// a step down and right from the newest window of the same app.
#pragma once
#include "common.hpp"

namespace mars_float {

    bool floatsOnItsOwn(const PHLWINDOW& w);
    void placeArrival(const PHLWINDOW& w);

}
