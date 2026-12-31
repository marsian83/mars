// Choosing a place with the keys: while the modifiers of the shortcut stay down, its arrows move an
// outline and nothing else; Tab picks a window for the other half. Letting go does it, Escape forgets it.
#pragma once
#include "common.hpp"
#include "part.hpp"

namespace mars_float::chooser {

    void start();
    void stop();
    bool press(eArrow arrow);
    bool onKey(const IKeyboard::SKeyEvent& e);
    void cancel();
    void cancelUnless(const PHLWINDOW& focused);
    void cancelFor(const PHLWINDOW& w);

}
