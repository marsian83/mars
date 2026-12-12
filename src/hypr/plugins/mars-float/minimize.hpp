// Minimize on floating workspaces: an app's request hides its window, which stays mapped but leaves
// drawing and input; focusing or activating it brings it back.
#pragma once
#include "common.hpp"

namespace mars_float {

    struct SMinimized {
        PHLWINDOWREF window;
        bool         filled = false;
    };

    inline std::vector<SMinimized>   g_minimized;
    inline std::vector<PHLWINDOWREF> g_activated;
    inline std::vector<PHLWINDOWREF> g_closedHidden;

    bool isMinimized(const PHLWINDOW& w);
    bool canMinimize(const PHLWINDOW& w);
    void minimize(const PHLWINDOW& w);
    void restoreMinimized(const PHLWINDOW& w, bool animate = false);
    void hideMinimized(const PHLWINDOW& w);
    void restoreMinimizedOn(const PHLWORKSPACE& ws);
    void restoreEveryMinimized();
    void onFocused(const PHLWINDOW& w, Desktop::eFocusReason reason);
    void moveFocusOffHidden(const PHLWINDOW& w);
    void onActivated(const PHLWINDOW& w);
    void forgetClosed(const PHLWINDOW& w);
    void showReopened(const PHLWINDOW& w);
    void fillAgain(const PHLWINDOW& w);
    void setMinimized(const PHLWINDOW& w, bool minimized);

}
