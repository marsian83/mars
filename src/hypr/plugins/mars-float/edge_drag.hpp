// Dragging a window to a side of the screen gives it what edge_wish says there. Dragging one out of a
// half gives it its own size back under the pointer.
#pragma once
#include "common.hpp"

namespace mars_float::edge_drag {

    void stop();
    void moved(const PHLWINDOW& w);
    void letGo();
    void forget(const PHLWINDOW& w);
    void onKey(const IKeyboard::SKeyEvent& e);

}
