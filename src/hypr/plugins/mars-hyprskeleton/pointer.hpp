#pragma once
// The pointer over a floating card: the card takes it as the window would, and nothing under it does.
#include "common.hpp"
#include "cards.hpp"

#include <hyprland/src/desktop/state/ViewHitTester.hpp>

namespace mars_hyprskeleton {

inline std::vector<CHyprSignalListener> g_pointerListeners;
inline UP<SEventLoopDoLaterLock>        g_pointerRefresh;
inline Vector2D                         g_pointerWas;

SP<SCard> cardUnderPointer(const Vector2D& pos);
PHLWINDOW onWindowAt(const Desktop::CViewHitTester* self, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow);
void      guardPointer();
void      leavePointer();
void      refreshPointerSoon();
void      forgetPointer();

}
