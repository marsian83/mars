// A card held by the person's own window move or resize bind, and the window that opens under that hand.
#include "hand.hpp"
#include "draw.hpp"
#include "hooks.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "card_actions.hpp"
#include "mars_hypr/top_in_reach.hpp"

#include <hyprland/src/keybinds/Manager.hpp>
#include <hyprland/src/managers/SessionLockManager.hpp>
#include <hyprland/src/pointer/cursor/CursorShapeOverrideController.hpp>
#include <hyprland/src/state/MonitorState.hpp>

#include <array>

namespace mars_hyprskeleton {

using MouseActionFn = Config::Actions::ActionResult (*)(const std::string&);

constexpr double SMALLEST_CARD_W = 200;
constexpr double SMALLEST_CARD_H = 160;

bool inHand(const SP<SCard>& card) {
    return card && g_grip && g_grip->card.lock() == card;
}

eMouseBindMode modeOf(const std::string& action) {
    if (action == "movewindow")
        return MBIND_MOVE;
    if (action.ends_with(" 1"))
        return MBIND_RESIZE_FORCE_RATIO;
    return action.ends_with(" 2") ? MBIND_RESIZE_BLOCK_RATIO : MBIND_RESIZE;
}

Layout::eRectCorner cornerOf(const SCard& c, const CBox& drawn, const Vector2D& pos) {
    using namespace Layout;
    static auto          PCORNER = CConfigValue<Config::INTEGER>("general:resize_corner");
    constexpr std::array CORNERS = {CORNER_TOPLEFT, CORNER_TOPRIGHT, CORNER_BOTTOMRIGHT, CORNER_BOTTOMLEFT};
    if (c.floating && *PCORNER >= 1 && *PCORNER <= 4)
        return CORNERS[*PCORNER - 1];
    return cornerFromBox(drawn, pos);
}

std::string cursorOf(eMouseBindMode mode, Layout::eRectCorner corner) {
    if (mode == MBIND_MOVE)
        return "grabbing";
    return std::string{Layout::edgeTop(corner) ? "n" : "s"} + (Layout::edgeLeft(corner) ? "w" : "e") + "-resize";
}

CBox movedBox(const CBox& from, const Vector2D& by) {
    return {(from.pos() + by).round(), from.size()};
}

CBox resizedBox(const CBox& from, const Vector2D& by, Layout::eRectCorner corner, bool keepRatio) {
    const bool     LEFT = Layout::edgeLeft(corner), TOP = Layout::edgeTop(corner);
    const Vector2D LEAST{std::min(SMALLEST_CARD_W, from.w), std::min(SMALLEST_CARD_H, from.h)};
    const Vector2D WANTED = from.size() + Vector2D{LEFT ? -by.x : by.x, TOP ? -by.y : by.y};
    Vector2D       size{std::max(WANTED.x, LEAST.x), std::max(WANTED.y, LEAST.y)};
    if (keepRatio)
        size = from.size() * std::max(size.x / from.w, size.y / from.h);
    CBox box{from.x + (LEFT ? from.w - size.x : 0), from.y + (TOP ? from.h - size.y : 0), size.x, size.y};
    return box.round();
}

void useIconAt(SCard& c, const std::string& path, double scale) {
    if (!c.iconPixels || c.iconScale == scale)
        return;
    const auto PIXELS = rasterIcon(path, scale);
    if (!PIXELS)
        return;
    c.iconPixels = PIXELS;
    c.iconScale  = scale;
    c.iconTex.reset();
}

bool wouldFloatOn(const SCard& c, const PHLWORKSPACE& ws) {
    const auto PLAN = placementFor(c.appClass, ws, true);
    return PLAN && PLAN->floating && Fullscreen::controller()->getFullscreenModes(ws).internal != Fullscreen::FSMODE_FULLSCREEN;
}

void followScreen(SCard& c) {
    const auto MON = State::monitorState()->query().vec(c.box.middle()).run();
    const auto WS  = MON ? frontWorkspace(MON) : nullptr;
    auto*      r   = find(c.token);
    if (!WS || !WS->space() || !r || WS == c.workspace.lock() || WS == g_grip->refusedBy.lock())
        return;
    if (!wouldFloatOn(c, WS)) {
        g_grip->refusedBy = WS;
        return;
    }
    damageCard(c);
    c.workspace  = WS;
    r->floatArea = WS->space()->workArea(true);
    useIconAt(c, r->launch.icon, MON->m_scale);
    r->home = WS;
    Desktop::focusState()->rawMonitorFocus(MON);
    damageCard(c);
}

void dragFloating(SCard& c, const Vector2D& by) {
    if (by == Vector2D{} && c.box == g_grip->grabbed)
        return;
    c.letGoAt.reset();
    if (g_grip->mode == MBIND_MOVE) {
        placeCard(c, movedBox(g_grip->grabbed, by));
        c.movedByHand = true;
    } else {
        placeCard(c, resizedBox(g_grip->grabbed, by, g_grip->corner, g_grip->mode == MBIND_RESIZE_FORCE_RATIO));
        c.sizedByHand = true;
    }
    followScreen(c);
}

double frameMs() {
    const auto FASTEST = g_pHyprRenderer->m_mostHzMonitor.lock();
    return 1000.0 / (FASTEST && FASTEST->m_refreshRate > 0 ? FASTEST->m_refreshRate : 60.0);
}

void stepSlot(SGrip& grip, SCard& c, const Vector2D& pos) {
    const auto  STEP = pos - grip.steppedAt;
    const auto* r    = find(c.token);
    if (!r || !r->target || (std::abs(STEP.x) < 1 && std::abs(STEP.y) < 1))
        return;
    grip.steppedAt  = pos;
    grip.stepped    = Time::steadyNow();
    const auto SLOT = r->target;
    const auto WAS  = SLOT->box();
    SLOT->resizeBy(STEP, grip.corner);
    if (SLOT->box() != WAS)
        c.sizedByHand = true;
}

void dragSlot(SCard& c, const Vector2D& pos) {
    if (!c.workspace->visible())
        return letCardGo();
    if (sinceMs(g_grip->stepped, Time::steadyNow()) >= frameMs())
        stepSlot(*g_grip, c, pos);
}

void finishSlot(SGrip& grip) {
    const auto CARD = grip.card.lock();
    if (CARD && !CARD->floating && !CARD->claimed && !CARD->leaveAt && CARD->workspace.lock())
        stepSlot(grip, *CARD, g_pInputManager->getMouseCoordsInternal());
}

void onGripMotion(Event::SCallbackInfo& info) {
    if (!g_grip)
        return;
    const auto CARD = g_grip->card.lock();
    if (!CARD || CARD->claimed || CARD->leaveAt || !CARD->workspace.lock() || g_pSessionLockManager->isSessionLocked())
        return letCardGo();
    info.cancelled = true;
    const auto POS = g_pInputManager->getMouseCoordsInternal();
    if (CARD->floating)
        dragFloating(*CARD, POS - g_grip->grabbedAt);
    else
        dragSlot(*CARD, POS);
}

void pickUpAsDrawn(SCard& c, const CBox& drawn, const Vector2D& pos) {
    if (!c.fill && !opensInPart(c) && (drawn == c.box || !drawn.containsPoint(pos)))
        return;
    const auto SIZE    = opensInPart(c) ? c.part->usual : boxToOpenIn(c).size();
    const auto HELD_AT = ((pos - drawn.pos()) / drawn.size()).clamp(Vector2D{0, 0}, Vector2D{1, 1});
    c.fill.reset();
    moveCard(c, CBox{(pos - HELD_AT * SIZE).round(), SIZE});
    endSlide(c);
    c.movedByHand = true;
}

void grab(const SP<SCard>& card, eMouseBindMode mode, const Vector2D& pos) {
    focusCard(card);
    if (!find(card->token))
        return;
    const CBox DRAWN  = shownBox(*card, Time::steadyNow());
    const auto CORNER = cornerOf(*card, DRAWN, pos);
    if (mode == MBIND_MOVE || card->fill)
        pickUpAsDrawn(*card, DRAWN, pos);
    g_grip = SGrip{.card = card, .mode = mode, .corner = CORNER, .grabbedAt = pos, .grabbed = card->box, .steppedAt = pos, .stepped = Time::steadyNow()};
    g_gripTidy.reset();
    if (!g_gripMotion)
        g_gripMotion = Event::bus()->m_events.input.mouse.move.listen([](Vector2D, Event::SCallbackInfo& info) { onGripMotion(info); });
    Pointer::Cursor::overrideController->setOverride(cursorOf(mode, CORNER), Pointer::Cursor::CURSOR_OVERRIDE_SPECIAL_ACTION);
    Keybinds::mgr()->shadowBinds();
}

bool takeCard(eMouseBindMode mode) {
    if (g_layoutManager->dragController()->target())
        return false;
    letCardGo();
    const auto POS  = g_pInputManager->getMouseCoordsInternal();
    auto       card = cardUnderPointer(POS);
    if (!card && mode != MBIND_MOVE)
        card = slotUnderPointer(POS);
    if (!card || !find(card->token))
        return false;
    grab(card, mode, POS);
    return true;
}

Config::Actions::ActionResult onMouseAction(const std::string& action) {
    if (Config::Actions::state()->m_passPressed != 1)
        letCardGo();
    else if (takeCard(modeOf(action)))
        return {};
    return reinterpret_cast<MouseActionFn>(g_mouseActionHook->m_original)(action);
}

void letCardGo() {
    if (!g_grip)
        return;
    auto grip = *std::exchange(g_grip, std::nullopt);
    finishSlot(grip);
    Pointer::Cursor::overrideController->unsetOverride(Pointer::Cursor::CURSOR_OVERRIDE_SPECIAL_ACTION);
    g_gripTidy = g_pEventLoopManager->doLaterLock([] {
        if (!g_grip)
            g_gripMotion.reset();
    });
    refreshPointerSoon();
    const auto CARD = grip.card.lock();
    if (!CARD || !CARD->floating || CARD->claimed || !placedByHand(*CARD))
        return;
    if (const auto* r = find(CARD->token); r && CARD->workspace.lock() && CARD->workspace->space()) {
        keepOnScreen(*CARD, r->floatArea);
        const auto KEPT = mars_hypr::topInReach(CARD->box, CARD->workspace.lock());
        if (r->floating && r->floating->byMarsFloat && KEPT != CARD->box)
            slideAsWindow(*CARD, KEPT);
    }
    tellMoved(*CARD);
}

void forgetGrip() {
    letCardGo();
    g_gripMotion.reset();
    g_gripTidy.reset();
}

std::string opensInTag(const SCard& c) {
    return mars_hypr::opensInTag({.name = c.part->name, .usual = c.part->usual - Vector2D{2, 2} * borderSize()});
}

Vector2D windowSizeFrom(const SCard& card, Desktop::View::CWindow& w) {
    return boxToOpenIn(card).copy().expand(-borderSize()).size().clamp(w.minSize().value_or(Vector2D{MIN_WINDOW_SIZE, MIN_WINDOW_SIZE}), w.maxSize().value_or(Math::VECTOR2D_MAX));
}

CBox boxWithBorder(const PHLWINDOW& w) {
    return w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_CURRENT).copy().expand(borderSize());
}

CBox windowBoxFrom(const SCard& c, const PHLWINDOW& w, bool carried) {
    const CBox INNER = boxToOpenIn(c).copy().expand(-borderSize());
    const auto SIZE  = c.sizedByHand ? windowSizeFrom(c, *w) : w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL).size();
    if (!carried && c.letGoAt && w->m_workspace)
        return boxAround(*c.letGoAt, SIZE + Vector2D{2, 2} * borderSize(), w->m_workspace).expand(-borderSize());
    if (!carried)
        return {INNER.pos(), SIZE};
    const auto POS     = g_pInputManager->getMouseCoordsInternal();
    const auto HELD_AT = ((POS - INNER.pos()) / INNER.size()).clamp(Vector2D{0, 0}, Vector2D{1, 1});
    return {(POS - HELD_AT * SIZE).round(), SIZE};
}

void dragOnWithWindow(SCard& c, const PHLWINDOW& w, const SGrip& grip) {
    if (c.floating) {
        moveCard(c, boxWithBorder(w));
        c.handedOver = true;
    }
    g_layoutManager->beginDragTarget(w->layoutTarget(), grip.mode, grip.mode == MBIND_MOVE ? std::nullopt : std::optional{grip.corner});
}

void openAsLeft(const PHLWINDOW& w) {
    const auto CARD = cardBecoming(w);
    if (!CARD)
        return;
    const auto GRIP = inHand(CARD) ? g_grip : std::nullopt;
    if (GRIP)
        letCardGo();
    w->m_ruleApplicator->m_tagKeeper.applyTag("-" + PLACED_BY_HAND_TAG);
    if (CARD->part)
        w->m_ruleApplicator->m_tagKeeper.applyTag("-" + opensInTag(*CARD));
    const auto TARGET = w->layoutTarget();
    if (!TARGET || !TARGET->space() || Fullscreen::controller()->isFullscreen(w))
        return;
    const bool CARRIED = GRIP && GRIP->mode == MBIND_MOVE;
    if (TARGET->floating() && (CARRIED || placedByHand(*CARD))) {
        g_layoutManager->setTargetGeom(windowBoxFrom(*CARD, w, CARRIED), TARGET);
        TARGET->warpPositionSize();
    }
    if (TARGET->floating())
        fillAsCard(*CARD, w);
    if (GRIP)
        dragOnWithWindow(*CARD, w, *GRIP);
}

void followHandedOver() {
    for (const auto& c : g_cards) {
        const auto W = c->handedOver ? c->handoff.lock() : nullptr;
        if (validMapped(W))
            placeCard(*c, boxWithBorder(W));
    }
}

}
