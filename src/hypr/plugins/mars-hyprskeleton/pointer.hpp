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
SP<SCard> slotUnderPointer(const Vector2D& pos);
void      focusCard(const SP<SCard>& card, bool settles = false);
PHLWINDOW onWindowAt(const Desktop::CViewHitTester* self, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow);
void      guardPointer();
void      leavePointer();
void      refreshPointerSoon();
void      forgetPointer();

}
