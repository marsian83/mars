// Keyboard focus held on a card while its window is on the way.
#include "focus.hpp"
#include "hooks.hpp"
#include "reserve.hpp"
#include "scroll.hpp"

namespace mars_hyprskeleton {

bool                    g_focusing = false;

void showFocus(SCard& c, bool on, bool instantly) {
    if (instantly)
        c.focus->setValueAndWarp(on ? 1.F : 0.F);
    else
        *c.focus = on ? 1.F : 0.F;
    ensureStageListener();
}

void focusWindow(const PHLWINDOW& w) {
    g_focusing = true;
    Desktop::focusState()->rawWindowFocus(w, Desktop::FOCUS_REASON_OTHER);
    g_focusing = false;
}

SP<SCard> cardWithFocus() {
    const auto CARD = g_hold.card.lock();
    return CARD && !CARD->claimed && !CARD->leaveAt ? CARD : nullptr;
}

// The card the focused-window keys act on.
SP<SCard> cardHoldingFocus() {
    const auto CARD = cardWithFocus();
    const auto WS   = CARD ? CARD->workspace.lock() : nullptr;
    if (!WS || !WS->visible() || !g_hold.takenAt || Desktop::focusState()->window() || !find(CARD->token))
        return nullptr;
    return CARD;
}

void stopHold() {
    if (g_hold.retry) {
        g_hold.retry->cancel();
        g_pEventLoopManager->removeTimer(g_hold.retry);
    }
    g_hold     = {};
    g_holdTidy = g_pEventLoopManager->doLaterLock([] {
        if (g_hold.card.lock())
            return;
        g_activeListener.reset();
        setFocusedCardHooks(false);
    });
}

void takeFocus();

void retryHoldIn(int ms) {
    if (!g_hold.retry) {
        g_hold.retry = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) { takeFocus(); }, nullptr);
        g_pEventLoopManager->addTimer(g_hold.retry);
    }
    g_hold.retry->updateTimeout(std::chrono::milliseconds(ms));
}

void takeFocus() {
    const auto CARD = g_hold.card.lock();
    if (!CARD || CARD->claimed || CARD->leaveAt)
        return stopHold();
    const bool WAS_TAKEN = g_hold.takenAt.has_value();
    if (!g_pInputManager->m_exclusiveKeyboardLSes.empty()) {
        if (sinceMs(g_hold.since, Time::steadyNow()) > LAYER_WAIT_MS)
            return stopHold();
        return retryHoldIn(RETRY_MS);
    }
    if (const auto NOW_FOCUSED = Desktop::focusState()->window())
        g_hold.previous = NOW_FOCUSED;
    focusWindow(nullptr);
    if (Desktop::focusState()->window())
        return retryHoldIn(RETRY_MS);
    if (!WAS_TAKEN)
        g_hold.takenAt = Time::steadyNow();
    scrollIntoView(CARD);
    setFocusedCardHooks(true);
    if (!WAS_TAKEN)
        showFocus(*CARD, true, sinceMs(CARD->bornAt, *g_hold.takenAt) < 1);
}

bool userMovedFocus(Desktop::eFocusReason reason) {
    using namespace Desktop;
    constexpr uint32_t USER = FOCUS_REASON_KEYBIND | FOCUS_REASON_CLICK | FOCUS_REASON_DISPATCH_FOCUSWINDOW | FOCUS_REASON_DISPATCH_MOVEWINDOWINTOGROUP |
        FOCUS_REASON_WORKSPACE_CHANGE | FOCUS_REASON_TOGGLE_SPECIAL_WORKSPACE | FOCUS_REASON_SWITCH_TO_WINDOW_SOFT | FOCUS_REASON_SWITCH_TO_WINDOW_HARD;
    return reason & USER;
}

void onActive(const PHLWINDOW& w, Desktop::eFocusReason reason) {
    if (g_focusing || !w)
        return;
    const auto CARD = g_hold.card.lock();
    if (!CARD || CARD->claimed)
        return;
    const bool SETTLING = !g_hold.takenAt || (g_hold.settles && sinceMs(*g_hold.takenAt, Time::steadyNow()) < SETTLE_MS);
    if (SETTLING && !userMovedFocus(reason)) {
        g_hold.previous = w;
        return retryHoldIn(0);
    }
    if (g_hold.takenAt)
        showFocus(*CARD, false, false);
    stopHold();
}

void holdFocus(const SP<SCard>& card, bool settles) {
    const auto NOW_FOCUSED = Desktop::focusState()->window();
    const auto BEFORE      = g_hold.takenAt ? g_hold.previous.lock() : nullptr;
    if (const auto HELD = g_hold.card.lock(); HELD && HELD != card)
        showFocus(*HELD, false, false);
    stopHold();
    g_holdTidy.reset();
    g_hold.card     = card;
    g_hold.previous = NOW_FOCUSED ? NOW_FOCUSED : BEFORE;
    g_hold.since    = Time::steadyNow();
    g_hold.settles  = settles;
    if (!g_activeListener)
        g_activeListener = Event::bus()->m_events.window.active.listen([](PHLWINDOW w, Desktop::eFocusReason reason) { onActive(w, reason); });
    takeFocus();
}

PHLWINDOW endHold(const SP<SCard>& card) {
    if (!card || g_hold.card.lock() != card)
        return nullptr;
    const auto PREV = g_hold.takenAt ? g_hold.previous.lock() : nullptr;
    stopHold();
    return PREV;
}

void giveFocusBack(const PHLWINDOW& w) {
    if (!Desktop::focusState()->window() && validMapped(w) && w->m_workspace && w->m_workspace->visible())
        focusWindow(w);
}

void letFocusGo(const SP<SCard>& card, bool restore) {
    if (const auto PREV = endHold(card); PREV && restore)
        giveFocusBack(PREV);
}

void giveFocusBackLater(const PHLWINDOW& w) {
    g_focusBack = g_pEventLoopManager->doLaterLock([WEAK = PHLWINDOWREF{w}] { giveFocusBack(WEAK.lock()); });
}

}
