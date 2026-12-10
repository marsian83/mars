// The three hooks on CWorkspaceSwipeGesture (begin, update, end) and the hook handles they read the originals from.
#include "gesture.hpp"
#include "drive.hpp"
#include "pad.hpp"
#include "spring.hpp"
#include "strip.hpp"

namespace mars_swipe {

using Begin  = void (*)(CWorkspaceSwipeGesture*, const ITrackpadGesture::STrackpadGestureBegin&);
using Update = void (*)(CWorkspaceSwipeGesture*, const ITrackpadGesture::STrackpadGestureUpdate&);
using End    = void (*)(CWorkspaceSwipeGesture*, const ITrackpadGesture::STrackpadGestureEnd&);

void onBegin(CWorkspaceSwipeGesture* self, const ITrackpadGesture::STrackpadGestureBegin& e) {
    const auto ORIGINAL = reinterpret_cast<Begin>(g_beginHook->m_original);

    const auto MON    = Desktop::focusState()->monitor();
    const auto ACTIVE = MON ? MON->m_activeWorkspace : nullptr;
    const bool CAUGHT = springRunning(ACTIVE);
    const bool RUBBER = CAUGHT && tracked(ACTIVE)->rubber;

    if (!CAUGHT && g_enabled->value() && stripBegin(self, e))
        return;

    ORIGINAL(self, e);

    g_swipe = {};
    padWatch(false);
    if (!g_enabled->value() || !self->m_sessionID || !g_pUnifiedWorkspaceSwipe || self->m_sessionID != g_pUnifiedWorkspaceSwipe->sessionID())
        return;

    auto&      uni   = *g_pUnifiedWorkspaceSwipe;
    const auto BEGIN = uni.m_workspaceBegin;
    const auto UMON  = uni.m_monitor.lock();
    if (!BEGIN || !UMON || !BEGIN->m_renderOffset)
        return;

    g_swipe.active  = true;
    g_swipe.session = self->m_sessionID;
    g_swipe.evdev   = padBegin();

    if (!CAUGHT || BEGIN != ACTIVE)
        return;

    const bool   VERTICAL = verticalStyle(BEGIN);
    const double PAGE     = pageSize(UMON, VERTICAL);
    const double D        = swipeDistance();
    const double OFFSET   = axis(BEGIN->m_renderOffset->value(), VERTICAL);
    const double SHOWN    = RUBBER ? unrubber(OFFSET, PAGE) : OFFSET;
    const double RAW      = -SHOWN / PAGE * D;
    if (std::abs(RAW) < 1e-3)
        return;

    g_swipe.raw        = RAW;
    g_swipe.caught     = true;
    g_swipe.caughtSign = sign(RAW);
    uni.m_delta        = RAW;
}

void feed(CWorkspaceSwipeGesture* self, const ITrackpadGesture::STrackpadGestureUpdate& e) {
    const double INVERT = inverted() ? -1.0 : 1.0;
    if (g_swipe.evdev && g_pad.fd >= 0) {
        const IPointer::SSwipeUpdateEvent UNIT_X{.delta = {1.0, 0.0}};
        const IPointer::SSwipeUpdateEvent UNIT_Y{.delta = {0.0, 1.0}};
        const auto UNIT = [&](const IPointer::SSwipeUpdateEvent& u) {
            return self->distance(ITrackpadGesture::STrackpadGestureUpdate{.swipe = &u, .direction = e.direction, .scale = e.scale}) * INVERT;
        };
        g_swipe.gain    = Vector2D{UNIT(UNIT_X), UNIT(UNIT_Y)};
        g_swipe.fingers = e.swipe->fingers;
        return;
    }

    follow(self->distance(e) * INVERT, e.swipe->timeMs * 1000U);
}

void onUpdate(CWorkspaceSwipeGesture* self, const ITrackpadGesture::STrackpadGestureUpdate& e) {
    const auto ORIGINAL = reinterpret_cast<Update>(g_updateHook->m_original);

    if (g_swipe.onStrip) {
        if (g_swipe.active && e.swipe)
            feed(self, e);
        return;
    }

    if (!g_enabled->value() || !sessionMatches(self) || !e.swipe) {
        g_swipe.active = g_swipe.active && g_enabled->value() && sessionMatches(self);
        ORIGINAL(self, e);
        return;
    }

    feed(self, e);
}

void onEnd(CWorkspaceSwipeGesture* self, const ITrackpadGesture::STrackpadGestureEnd& e) {
    const auto ORIGINAL = reinterpret_cast<End>(g_endHook->m_original);

    if (padDriving())
        drainPad();
    padWatch(false);

    if (g_swipe.onStrip) {
        stripEnd(e);
        g_swipe = {};
        ORIGINAL(self, e);
        return;
    }

    if (!g_enabled->value() || !sessionMatches(self)) {
        g_swipe = {};
        ORIGINAL(self, e);
        return;
    }

    auto&      uni   = *g_pUnifiedWorkspaceSwipe;
    const auto MON   = uni.m_monitor.lock();
    const auto BEGIN = uni.m_workspaceBegin;
    if (!MON || !BEGIN || !BEGIN->m_renderOffset) {
        g_swipe = {};
        ORIGINAL(self, e);
        return;
    }

    const auto NEIGHBOR = neighbor(uni);

    const bool     VERTICAL = verticalStyle(BEGIN);
    const double   PAGE     = pageSize(MON, VERTICAL);
    const double   D        = swipeDistance();
    const Vector2D FROM     = BEGIN->m_renderOffset->value();
    const double   OFFSET   = axis(FROM, VERTICAL);
    const double   PROGRESS = -OFFSET / PAGE;
    const double   FINGER_V = releasePagesPerS(e);

    double slope = 1.0;
    if (g_swipe.edge)
        slope = rubberSlope(g_swipe.raw / D * PAGE, PAGE);
    else if (g_swipe.beyond)
        slope = rubberSlope((std::abs(g_swipe.raw) - D) / D * PAGE, PAGE);
    const double PAGES_V   = FINGER_V * slope;
    const double CONTENT_V = -PAGES_V * PAGE;

    const double PROJECTED = PROGRESS + PAGES_V * std::max<double>(g_projection->value(), 0.0);
    const int    SIDE      = sign(uni.m_delta);
    const bool   SAME_SIDE = sign(PROJECTED) == SIDE || (std::abs(PROGRESS) < FLOOR_PROGRESS && sign(PAGES_V) == SIDE);
    const bool   FLICK     = sign(PAGES_V) == SIDE && std::abs(PAGES_V) >= flickPagesPerS();
    const bool   COMMIT    = !g_swipe.edge && SIDE != 0 && ((std::abs(PROJECTED) > 0.5 && SAME_SIDE) || FLICK);
    const bool   RUBBER    = g_swipe.edge;

    if (COMMIT)
        uni.m_delta = SIDE * D;
    else if (g_swipe.edge || SIDE == 0 || D * cancelRatio() <= 2.0)
        uni.m_delta = 0;
    else
        uni.m_delta = SIDE * 2.0;
    uni.m_avgSpeed = 0;

    g_swipe = {};
    ORIGINAL(self, e);

    if (uni.isGestureInProgress() || !MON->m_enabled || BEGIN->m_monitor.lock() != MON || !MON->m_activeWorkspace)
        return;

    const auto     ACTIVE  = MON->m_activeWorkspace;
    const Vector2D GOAL    = BEGIN->m_renderOffset->goal();
    const double   SETTLE  = capVelocity(axis(GOAL - FROM, VERTICAL), CONTENT_V, (ACTIVE != BEGIN ? PAGE_OVERSHOOT : HOME_OVERSHOOT) * PAGE);
    if (ACTIVE != BEGIN) {
        applySpring(BEGIN, FROM, SETTLE, VERTICAL, false);
        applySpring(ACTIVE, FROM - GOAL, SETTLE, VERTICAL, false);
        return;
    }

    applySpring(BEGIN, FROM, SETTLE, VERTICAL, RUBBER);
    if (NEIGHBOR && NEIGHBOR->m_renderOffset && NEIGHBOR->m_renderOffset->isBeingAnimated())
        applySpring(NEIGHBOR, FROM + NEIGHBOR->m_renderOffset->goal(), SETTLE, VERTICAL, false);
}

}
