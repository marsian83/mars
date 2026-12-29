#pragma once
// Keyboard focus held on a card while its window is on the way.
#include "common.hpp"
#include "cards.hpp"

namespace mars_hyprskeleton {

struct SFocusHold {
    WP<SCard>           card;
    PHLWINDOWREF        previous;
    Time::steady_tp     since;
    std::optional<Time::steady_tp> takenAt;
    bool                settles = true;
    SP<CEventLoopTimer> retry;
};

inline SFocusHold              g_hold;
inline CHyprSignalListener     g_activeListener;
inline UP<SEventLoopDoLaterLock> g_holdTidy;
inline UP<SEventLoopDoLaterLock> g_focusBack;

SP<SCard> cardWithFocus();
SP<SCard> cardHoldingFocus();
void stopHold();
void holdFocus(const SP<SCard>& card, bool settles = true);
PHLWINDOW endHold(const SP<SCard>& card);
void letFocusGo(const SP<SCard>& card, bool restore);
void giveFocusBackLater(const PHLWINDOW& w);

}
