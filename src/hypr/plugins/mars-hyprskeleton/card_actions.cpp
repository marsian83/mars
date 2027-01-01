// What a card can be asked to do for the window it waits for (fill, minimize, close, come back), and handing that to the window when it opens.
#include "card_actions.hpp"
#include "focus.hpp"
#include "hand.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "waiting.hpp"

namespace mars_hyprskeleton {

namespace {

std::optional<CBox> filledBox(const SCard& c, Fullscreen::eFullscreenMode mode) {
    const auto WS  = c.workspace.lock();
    const auto MON = WS ? WS->m_monitor.lock() : nullptr;
    if (!MON || !WS->space())
        return std::nullopt;
    if (mode == Fullscreen::FSMODE_FULLSCREEN)
        return MON->logicalBox().round().expand(borderSize());
    return WS->space()->workArea(true).copy().round();
}

void leaveFill(SCard& c) {
    const auto BEFORE = c.fill->before;
    const auto WS     = c.workspace.lock();
    c.fill.reset();
    slideAsWindow(c, WS && WS->space() ? keptOnScreen(BEFORE, WS->space()->workArea(true)) : BEFORE);
}

}

void closeCard(const SP<SCard>& card) {
    const auto TOKEN = card->token;
    drop(TOKEN, true);
    post("cancelled," + TOKEN);
}

void toggleFill(const SP<SCard>& card, Fullscreen::eFullscreenMode mode) {
    if (!card->floating || !standing(*card))
        return;
    if (inHand(card))
        letCardGo();
    if (card->fill && card->fill->mode == mode)
        leaveFill(*card);
    else if (const auto BOX = filledBox(*card, mode)) {
        card->fill = SFill{.mode = mode, .before = boxToOpenIn(*card)};
        slideAsWindow(*card, *BOX);
    }
    refreshPointerSoon();
    tellMoved(*card);
}

void openFilled(SCard& c) {
    const auto MODE = Fullscreen::FSMODE_MAXIMIZED;
    if (const auto BOX = filledBox(c, MODE)) {
        c.fill = SFill{.mode = MODE, .before = c.box};
        c.box  = *BOX;
    }
}

void refill(SCard& c) {
    const auto BOX = filledBox(c, c.fill->mode);
    if (!BOX || *BOX == c.box)
        return;
    slideAsWindow(c, *BOX);
    tellMoved(c);
}

bool canMinimize(const SCard& c) {
    return c.floating && standing(c) && floatsWindows(c.workspace.lock());
}

bool minimizeCard(const SP<SCard>& card) {
    if (!canMinimize(*card))
        return false;
    if (inHand(card))
        letCardGo();
    card->minimized = true;
    tuck(*card, true);
    letFocusGo(card, true);
    refreshPointerSoon();
    return true;
}

bool bringBack(const SP<SCard>& card) {
    const auto WS = card ? card->workspace.lock() : nullptr;
    if (!WS || !card->minimized || card->claimed || card->leaveAt)
        return false;
    card->minimized = false;
    tuck(*card, false);
    if (!WS->visible())
        std::ignore = Config::Actions::changeWorkspace(WS);
    focusCard(card, true);
    refreshPointerSoon();
    return true;
}

void fillAsCard(const SCard& c, const PHLWINDOW& w) {
    if (!c.fill || holdFillBack(w, c.fill->mode))
        return;
    Fullscreen::controller()->setFullscreenMode(w, c.fill->mode);
    if (const auto TARGET = w->layoutTarget())
        TARGET->warpPositionSize();
}

// What a taskbar's minimize request is to Hyprland; mars-float answers it.
void minimizeAsCard(const PHLWINDOW& w) {
    if (const auto CARD = cardBecoming(w); CARD && CARD->minimized)
        Event::bus()->m_events.window.minimize.emit(w, true);
}

}
