// Listening only while some workspace floats: the events the plugin acts on, each window's state
// requests, and the work put off until Hyprland has finished the change that caused it.
#pragma once
#include "common.hpp"

namespace mars_float {

    enum class eLater : uint8_t {
        ARRIVED,
        FULLSCREEN_CHANGED,
        FLOATING_CHANGED,
        PLACED_BY_HAND,
        FOCUSED_WHILE_MINIMIZED,
        LEFT,
        RESTORED_FILLED,
        BROUGHT_FORWARD,
        RESTACK,
        SCREEN_CHANGED,
    };

    struct SLater {
        PHLWINDOWREF window;
        eLater       what = eLater::ARRIVED;
    };

    struct SWatched {
        PHLWINDOWREF        window;
        CHyprSignalListener stateRequest;
    };

    struct SListening {
        std::vector<CHyprSignalListener> events;
        std::vector<SWatched>            watched;
        std::vector<SLater>              due;
        PHLWINDOWREF                     dragged;
        bool                             resized = false;
        SP<CEventLoopTimer>              dueTimer;
    };

    inline std::optional<SListening> g_listening;

    bool listening();
    void startListening();
    void stopListening();
    void later(const PHLWINDOW& w, eLater what);
    void dropLater();

}
