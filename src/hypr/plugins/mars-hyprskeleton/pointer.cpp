#include "pointer.hpp"
#include "card_buttons.hpp"
#include "focus.hpp"
#include "hand.hpp"
#include "hooks.hpp"
#include "in_use.hpp"
#include "mars_hypr/above_windows.hpp"

#include <hyprland/src/managers/SeatManager.hpp>
#include <hyprland/src/protocols/core/DataDevice.hpp>
#include <hyprland/src/layout/supplementary/DragController.hpp>

namespace mars_hyprskeleton {

constexpr float HAND_MOTION_S = 0.5F;

using WindowAtFn = PHLWINDOW (*)(const Desktop::CViewHitTester*, const Vector2D&, uint16_t, PHLWINDOW);

bool isInFront(const SCard& c, const PHLMONITOR& mon) {
    const auto WS   = c.workspace.lock();
    const auto HOME = WS ? WS->m_monitor.lock() : nullptr;
    return HOME && frontWorkspace(HOME) == WS && (HOME == mon || (c.floating && !mon->m_activeSpecialWorkspace));
}

SP<SCard> cardAt(const Vector2D& pos, bool floating) {
    const auto MON = State::monitorState()->query().vec(pos).run();
    if (!MON)
        return nullptr;
    for (const auto& c : g_cards | std::views::reverse)
        if (c->floating == floating && standing(*c) && isInFront(*c, MON) && c->box.containsPoint(pos))
            return c;
    return nullptr;
}

bool isOver(const PHLWINDOW& w, const SCard& card) {
    const auto UNDER = card.under.lock();
    if (!UNDER)
        return false;
    const auto& WINDOWS = Desktop::windowState()->windows();
    return std::ranges::find(WINDOWS, w) >= std::ranges::find(WINDOWS, UNDER);
}

bool covers(const SCard& card, const PHLWINDOW& w) {
    const auto WS = card.workspace.lock();
    if (WS == w->m_workspace)
        return !isOver(w, card);
    return WS && w->m_workspace && WS->m_monitor != w->m_workspace->m_monitor;
}

PHLWINDOW onWindowAt(const Desktop::CViewHitTester* self, const Vector2D& pos, uint16_t properties, PHLWINDOW ignoreWindow) {
    const auto W = reinterpret_cast<WindowAtFn>(g_windowAtHook->m_original)(self, pos, properties, ignoreWindow);
    if (!W || !(properties & Desktop::View::ALLOW_FLOATING) || (W->m_state & Desktop::View::WINDOW_STATE_PINNED) || W->priorityFocus())
        return W;
    const auto CARD = cardAt(pos, true);
    return CARD && covers(*CARD, W) ? nullptr : W;
}

SP<SCard> uncoveredCardAt(const Vector2D& pos, bool floating) {
    using namespace Desktop::View;
    const auto CARD = cardAt(pos, floating);
    if (!CARD || mars_hypr::aboveWindowsAt(pos) || Desktop::viewState()->hitTest().windowAt(pos, RESERVED_EXTENTS | INPUT_EXTENTS | ALLOW_FLOATING))
        return nullptr;
    return CARD;
}

SP<SCard> cardUnderPointer(const Vector2D& pos) {
    return uncoveredCardAt(pos, true);
}

SP<SCard> slotUnderPointer(const Vector2D& pos) {
    return uncoveredCardAt(pos, false);
}

bool pointerIsBusy() {
    return g_grip || g_layoutManager->dragController()->target() || PROTO::data->dndActive() || g_pInputManager->isConstrained() ||
        (g_pInputManager->hasHeldButtons() && g_pSeatManager->m_state.pointerFocus);
}

bool overFilledWindow(const SCard& c) {
    return Fullscreen::controller()->hasFullscreen(c.workspace.lock());
}

void takePointer() {
    if (!g_pSeatManager->m_state.pointerFocus)
        return;
    g_pSeatManager->setPointerFocus(nullptr, {});
    g_pHyprRenderer->setCursorFromName("left_ptr");
}

void refreshPointer() {
    if (const auto CARD = cardUnderPointer(g_pInputManager->getMouseCoordsInternal()); CARD && overFilledWindow(*CARD))
        takePointer();
    else
        g_pInputManager->refocusPointer();
}

void refreshPointerSoon() {
    g_pointerRefresh = g_pEventLoopManager->doLaterLock([] {
        if (!pointerIsBusy())
            refreshPointer();
    });
}

void focusCard(const SP<SCard>& card, bool settles) {
    if (g_hold.card.lock() == card)
        return;
    if (const auto MON = card->workspace->m_monitor.lock(); MON != Desktop::focusState()->monitor())
        Desktop::focusState()->rawMonitorFocus(MON);
    card->under.reset();
    forgetUse();
    holdFocus(card, settles);
}

bool pointerMovedByHand() {
    return g_pInputManager->m_forcedFocus.expired() && g_pInputManager->m_lastCursorMovement.getSeconds() < HAND_MOTION_S;
}

void onPointerMoved(const Vector2D& pos, Event::SCallbackInfo& info) {
    static auto PFOLLOWMOUSE = CConfigValue<Config::INTEGER>("input:follow_mouse");
    const bool  MOVED        = std::exchange(g_pointerWas, pos) != pos;
    if (card_buttons::onMove(pos)) {
        info.cancelled = true;
        return;
    }
    if (pointerIsBusy())
        return;
    const auto CARD = cardUnderPointer(pos);
    if (!CARD)
        return;
    if (MOVED && *PFOLLOWMOUSE == 1 && pointerMovedByHand())
        focusCard(CARD);
    if (!overFilledWindow(*CARD))
        return;
    takePointer();
    info.cancelled = true;
}

void onPointerButton(const IPointer::SButtonEvent& e, Event::SCallbackInfo& info) {
    if (card_buttons::onButton(e)) {
        info.cancelled = true;
        return;
    }
    if (e.state != WL_POINTER_BUTTON_STATE_PRESSED || pointerIsBusy())
        return;
    const auto CARD = cardUnderPointer(g_pInputManager->getMouseCoordsInternal());
    if (!CARD)
        return;
    focusCard(CARD);
    refreshPointer();
}

void onPointerGiven() {
    if (!g_pSeatManager->m_state.pointerFocus)
        return;
    if (const auto CARD = cardUnderPointer(g_pInputManager->getMouseCoordsInternal()); CARD && overFilledWindow(*CARD))
        refreshPointerSoon();
}

void guardPointer() {
    if (!g_pointerListeners.empty() || std::ranges::none_of(g_cards, [](const auto& c) { return c->floating; }))
        return;
    setHook(g_windowAtHook, true);
    card_buttons::start();
    g_pointerWas = g_pInputManager->getMouseCoordsInternal().floor();
    auto& input  = Event::bus()->m_events.input;
    g_pointerListeners.push_back(input.mouse.move.listen([](Vector2D pos, Event::SCallbackInfo& info) { onPointerMoved(pos, info); }));
    g_pointerListeners.push_back(input.mouse.button.listen([](IPointer::SButtonEvent e, Event::SCallbackInfo& info) { onPointerButton(e, info); }));
    g_pointerListeners.push_back(input.keyboard.key.listen([](IKeyboard::SKeyEvent e, Event::SCallbackInfo&) { card_buttons::onKey(e); }));
    g_pointerListeners.push_back(g_pSeatManager->m_events.pointerFocusChange.listen([] { onPointerGiven(); }));
}

void leavePointer() {
    g_pointerListeners.clear();
    card_buttons::stop();
    setHook(g_windowAtHook, false);
}

void forgetPointer() {
    const bool GUARDED = !g_pointerListeners.empty();
    g_pointerListeners.clear();
    card_buttons::stop();
    g_pointerRefresh.reset();
    if (GUARDED)
        g_pInputManager->refocusPointer();
}

}
