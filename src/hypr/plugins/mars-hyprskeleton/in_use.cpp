// What the person last did by hand: the window they typed or clicked in, and when they last asked for something.
#include "in_use.hpp"
#include "hand.hpp"
#include "pointer.hpp"
#include "waiting.hpp"
#include "mars_hypr/above_windows.hpp"

#include <hyprland/src/managers/SeatManager.hpp>

#include <xkbcommon/xkbcommon-keysyms.h>

namespace mars_hyprskeleton {

constexpr uint32_t XKB_OFFSET  = 8;
constexpr uint32_t VENDOR_KEYS = 0xFFFF0000;
constexpr uint32_t XF86_KEYS   = 0x10080000;

enum class eKey : uint8_t {
    IGNORED = 0,
    TYPED,
    ASKED,
    ASKED_OUTSIDE,
};

xkb_keysym_t symbolOf(uint32_t keycode) {
    for (const auto& keyboard : g_pInputManager->m_keyboards) {
        if (!keyboard->m_xkbState)
            continue;
        if (const auto SYM = xkb_state_key_get_one_sym(keyboard->m_xkbState, keycode + XKB_OFFSET); SYM != XKB_KEY_NoSymbol)
            return SYM;
    }
    return XKB_KEY_NoSymbol;
}

bool isModifier(xkb_keysym_t sym) {
    return (sym >= XKB_KEY_Shift_L && sym <= XKB_KEY_Hyper_R) || (sym >= XKB_KEY_ISO_Lock && sym <= XKB_KEY_ISO_Level5_Lock) || sym == XKB_KEY_Mode_switch ||
        sym == XKB_KEY_Num_Lock || sym == XKB_KEY_Scroll_Lock;
}

bool isMediaKey(xkb_keysym_t sym) {
    return (sym & VENDOR_KEYS) == XF86_KEYS;
}

eKey keyKind(uint32_t keycode) {
    using namespace Input;
    const auto SYM = symbolOf(keycode);
    if (SYM == XKB_KEY_NoSymbol || isModifier(SYM) || isMediaKey(SYM))
        return eKey::IGNORED;
    const ModifierMask HELD = g_pInputManager->getModsFromAllKBs();
    if (HELD & HL_MODIFIER_META)
        return eKey::ASKED_OUTSIDE;
    if ((HELD & (HL_MODIFIER_CTRL | HL_MODIFIER_ALT)) || SYM == XKB_KEY_Return || SYM == XKB_KEY_KP_Enter || SYM == XKB_KEY_Escape)
        return eKey::ASKED;
    return eKey::TYPED;
}

SVisited& visitTo(const PHLWINDOW& w) {
    std::erase_if(g_visited, [](const auto& seen) { return !validMapped(seen.window); });
    const auto IT = std::ranges::find(g_visited, w, &SVisited::window);
    return IT != g_visited.end() ? *IT : g_visited.emplace_back(SVisited{.window = w, .touchedAt = {}});
}

void nowUsing(const PHLWINDOW& w) {
    if (g_inUse.window.lock() != w)
        g_inUse = {.window = w, .pressedAt = {}, .typedAt = {}};
}

PHLWINDOW windowWithKeyboard() {
    const auto SURFACE = g_pSeatManager->m_state.keyboardFocus.lock();
    if (!SURFACE || g_pSessionLockManager->isSessionLocked() || Desktop::viewState()->query().type(Desktop::View::VIEW_TYPE_LAYER_SURFACE).surface(SURFACE).runLayer())
        return nullptr;
    return Desktop::focusState()->window();
}

void onKey(const IKeyboard::SKeyEvent& e) {
    if (e.state != WL_KEYBOARD_KEY_STATE_PRESSED)
        return;
    const auto KIND = keyKind(e.keycode);
    const auto NOW  = Time::steadyNow();
    if (KIND == eKey::ASKED_OUTSIDE)
        g_asked = {.outsideWindows = NOW, .anywhere = NOW};
    const auto W = windowWithKeyboard();
    if (KIND == eKey::ASKED_OUTSIDE || (KIND == eKey::ASKED && !W))
        allowActivation();
    if (!W)
        return;
    if (KIND == eKey::ASKED || KIND == eKey::TYPED)
        visitTo(W).touchedAt = NOW;
    if (KIND == eKey::ASKED)
        g_asked.anywhere = NOW;
    if (KIND != eKey::TYPED)
        return;
    nowUsing(W);
    g_inUse.typedAt = NOW;
    putCardsBehind(W);
}

void onPressed(const Vector2D& pos) {
    using namespace Desktop::View;
    const auto NOW  = Time::steadyNow();
    const auto CARD = cardUnderPointer(pos);
    if (CARD)
        return forgetUse();
    g_asked.anywhere = NOW;
    const auto W     = mars_hypr::aboveWindowsAt(pos) ? nullptr : Desktop::viewState()->hitTest().windowAt(pos, RESERVED_EXTENTS | INPUT_EXTENTS | ALLOW_FLOATING);
    if (!W) {
        g_asked.outsideWindows = NOW;
        allowActivation();
        return;
    }
    visitTo(W).touchedAt = NOW;
    nowUsing(W);
    g_inUse.pressedAt = NOW;
    putCardsBehind(W);
}

void onTouched(const ITouch::SDownEvent& e) {
    const auto BOUND   = e.device && !e.device->m_boundOutput.empty() ? State::monitorState()->query().name(e.device->m_boundOutput).run() : nullptr;
    const auto MONITOR = BOUND ? BOUND : Desktop::focusState()->monitor();
    if (MONITOR)
        onPressed(MONITOR->m_position + e.pos * MONITOR->m_size);
}

void watchHands() {
    auto& bus = Event::bus()->m_events;
    g_handListeners.push_back(bus.input.keyboard.key.listen([](IKeyboard::SKeyEvent e, Event::SCallbackInfo&) {
        letCardGo();
        onKey(e);
    }));
    g_handListeners.push_back(bus.input.mouse.button.listen([](IPointer::SButtonEvent e, Event::SCallbackInfo&) {
        letCardGo();
        if (e.state == WL_POINTER_BUTTON_STATE_PRESSED)
            onPressed(g_pInputManager->getMouseCoordsInternal());
    }));
    g_handListeners.push_back(bus.input.touch.down.listen([](ITouch::SDownEvent e, Event::SCallbackInfo&) { onTouched(e); }));
    g_handListeners.push_back(bus.input.tablet.tip.listen([](CTablet::STipEvent e, Event::SCallbackInfo&) {
        letCardGo();
        if (e.in)
            onPressed(g_pInputManager->getMouseCoordsInternal());
    }));
    g_handListeners.push_back(bus.window.active.listen([](PHLWINDOW w, Desktop::eFocusReason) {
        if (!w)
            return;
        visitTo(w);
        onVisited(w);
    }));
}

void forgetHands() {
    g_handListeners.clear();
    g_visited.clear();
    forgetUse();
}

void forgetUse() {
    g_inUse = {};
}

bool belongsTo(const PHLWINDOW& w, const PHLWINDOW& owner) {
    auto ancestor = w;
    for (int i = 0; ancestor && i <= PARENTS_FOLLOWED; ++i) {
        if (ancestor == owner)
            return true;
        ancestor = ancestor->backend().parent();
    }
    return false;
}

bool sameApp(const PHLWINDOW& a, const PHLWINDOW& b) {
    return belongsTo(a, b) || (a->backend().pid() > 0 && a->backend().pid() == b->backend().pid());
}

bool visitedApp(pid_t pid) {
    return std::ranges::any_of(g_visited, [&](const auto& seen) { return validMapped(seen.window) && seen.window->backend().pid() == pid; });
}

Time::steady_tp lastTouched(pid_t pid) {
    Time::steady_tp last{};
    for (const auto& seen : g_visited)
        if (validMapped(seen.window) && seen.window->backend().pid() == pid)
            last = std::max(last, seen.touchedAt);
    return last;
}

PHLWINDOW windowUsedSince(const Time::steady_tp& asked) {
    const auto W = g_inUse.window.lock();
    if (!validMapped(W) || !W->m_workspace || !W->m_workspace->visible())
        return nullptr;
    return g_inUse.pressedAt > asked || g_inUse.typedAt > asked + QUICK_LAUNCH ? W : nullptr;
}

}
