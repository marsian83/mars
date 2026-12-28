#pragma once
// What the person last did by hand: the window they typed or clicked in, and when they last asked for something.
#include "common.hpp"

#include <hyprland/src/devices/ITouch.hpp>
#include <hyprland/src/devices/Tablet.hpp>

namespace mars_hyprskeleton {

constexpr auto QUICK_LAUNCH     = std::chrono::seconds(1);
constexpr int  PARENTS_FOLLOWED = 16;

struct SInUse {
    PHLWINDOWREF    window;
    Time::steady_tp pressedAt;
    Time::steady_tp typedAt;
};

struct SVisited {
    PHLWINDOWREF    window;
    Time::steady_tp touchedAt;
};

struct SAsked {
    Time::steady_tp outsideWindows;
    Time::steady_tp anywhere;
};

inline SInUse                           g_inUse;
inline SAsked                           g_asked;
inline std::vector<SVisited>            g_visited;
inline std::vector<CHyprSignalListener> g_handListeners;

void watchHands();
void forgetHands();
void forgetUse();
bool belongsTo(const PHLWINDOW& w, const PHLWINDOW& owner);
bool sameApp(const PHLWINDOW& a, const PHLWINDOW& b);
bool visitedApp(pid_t pid);
Time::steady_tp lastTouched(pid_t pid);
PHLWINDOW windowUsedSince(const Time::steady_tp& asked);

}
