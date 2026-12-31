// Dragging a window to a side of the screen: a corner gives it a quarter, the rest of the side a half,
// the bar the whole screen. The outline shows which before it is let go. Dragging one out of a half
// gives it its own size back under the pointer.
#pragma once
#include "common.hpp"

namespace mars_float::edge_drag {

    void start();
    void stop();
    void moved(const PHLWINDOW& w);
    void letGo();
    void forget(const PHLWINDOW& w);
    void onKey(const IKeyboard::SKeyEvent& e);

}
