#pragma once
// A window that opens while another one is in use waits behind it, without the keyboard, until it is visited.
#include "cards.hpp"

namespace mars_hyprskeleton {

struct SWaiting {
    PHLWINDOWREF        window;
    bool                fullscreenHeldBack = false;
    bool                wantsFullscreen    = false;
    CHyprSignalListener stateRequest;
};

inline std::vector<SWaiting>            g_waiting;
inline std::vector<CHyprSignalListener> g_waitingListeners;
inline std::vector<PHLWINDOWREF>        g_toFill;
inline UP<SEventLoopDoLaterLock>        g_fillVisited;

void watchArrivals();
void forgetArrivals();
void decideWaiting(Desktop::Rule::CWindowRuleApplicator* rules);
void allowActivation();
void onVisited(const PHLWINDOW& w);
void putCardBehind(SCard& card, const PHLWINDOW& w);
void putCardsBehind(const PHLWINDOW& w);

}
