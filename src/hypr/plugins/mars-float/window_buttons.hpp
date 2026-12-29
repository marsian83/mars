// The window buttons on floating windows: which windows take them, and what each one does. How they look and answer is shared (mars_hypr/window_buttons).
#pragma once
#include "common.hpp"

namespace mars_float::buttons {

    void start();
    void stop();
    void hideAll();
    void forget(const PHLWINDOW& w);
    void onKey(const IKeyboard::SKeyEvent& e);
    bool onMove(const Vector2D& pos);
    bool onButton(const IPointer::SButtonEvent& e);

}
