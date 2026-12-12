#pragma once
#include "../common.hpp"

namespace mars_float::controls {

    void start();
    void stop();
    void hideAll();
    void forget(const PHLWINDOW& w);
    void onKey(const IKeyboard::SKeyEvent& e);
    bool onMove(const Vector2D& pos);
    bool onButton(const IPointer::SButtonEvent& e);

}
