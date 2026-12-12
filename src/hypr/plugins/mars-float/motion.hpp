// The minimize motion: a window shrinking into its dock icon while it fades, and back out, drawn by a render-time scale on the window's own fade.
#pragma once
#include "common.hpp"

#include <string_view>

namespace mars_float {

    void setTargets(std::string_view text);
    bool playLeaving(const PHLWINDOW& w);
    bool playArriving(const PHLWINDOW& w, bool fromHidden);
    bool leaving(const PHLWINDOW& w);
    bool inMotion(const PHLWINDOW& w);
    void finishLeaving(const PHLWINDOW& w);
    void stopMotion(const PHLWINDOW& w);
    void dropMotionOfClosed(const PHLWINDOW& w);
    void stopEveryMotion();

}
