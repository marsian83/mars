#pragma once
// A window that opens while another one is in use waits behind it, without the keyboard, until it is visited.
#include "cards.hpp"

namespace mars_hyprskeleton {

struct SWaiting {
    PHLWINDOWREF        window;
    std::optional<Fullscreen::eFullscreenMode> fill;
    bool                fullscreenHeldBack = false;
    bool                wantsFullscreen    = false;
    CHyprSignalListener stateRequest;
};

struct SToFill {
    PHLWINDOWREF                               window;
    std::optional<Fullscreen::eFullscreenMode> fill;
};

inline std::vector<SWaiting>            g_waiting;
inline std::vector<CHyprSignalListener> g_waitingListeners;
inline std::vector<SToFill>             g_toFill;
inline UP<SEventLoopDoLaterLock>        g_fillVisited;

void watchArrivals();
void forgetArrivals();
void decideWaiting(Desktop::Rule::CWindowRuleApplicator* rules);
bool holdFillBack(const PHLWINDOW& w, Fullscreen::eFullscreenMode mode);
void allowActivation();
void onVisited(const PHLWINDOW& w);
void putCardBehind(SCard& card, const PHLWINDOW& w);
void putCardsBehind(const PHLWINDOW& w);

}
