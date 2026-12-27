// The workspace swipe while Reduce motion is on: both workspaces stay in place and one fades into the other under the fingers.
#include "fade.hpp"
#include "landing.hpp"
#include "mix.hpp"
#include "mars_hypr/guard.hpp"

#include <hyprland/src/managers/SessionLockManager.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>

#include <hyprland/src/version.h>

#include <cstdio>
#include <limits>

namespace mars_swipe {

namespace {

    constexpr double UNSEEN = 0.5 / 255.0;
    // Too little to change a pixel, enough to keep a fullscreen game from being shown without drawing the frame.
    constexpr float  ALL_BUT_OPAQUE = 1.F - std::numeric_limits<float>::epsilon();

    struct SLanding {
        CLanding way;
        Vector2D otherRests;
    };

    struct SShown {
        PHLMONITORREF           monitor;
        PHLWORKSPACEREF         active;
        PHLWORKSPACEREF         other;
        int                     side  = 0;
        double                  shown = 0;
        std::optional<SLanding> landing;
    };

    struct SHeld {
        SP<Render::IFramebuffer>  picture;
        CHyprSignalListener       pre;
        CHyprSignalListener       stage;
        CHyprSignalListener       unplugged;
        UP<SEventLoopDoLaterLock> drop;
    };

    std::optional<SShown> g_shown;
    SHeld                 g_held;
    bool                  g_broken = false;

    // Said on stderr, which is the journal: Hyprland's own log is off unless asked for.
    void noMoreFades(const char* why, const char* what) {
        std::fprintf(stderr, "[mars-swipe] a swipe changes the workspace without a fade from now on: %s %s\n", why, what);
        g_broken = true;
        fadeStop();
    }

    void failed(const char*, const char* what) {
        noMoreFades("error:", what);
    }

    bool fades() {
        if (!g_broken && !mixes())
            noMoreFades("not checked on Hyprland", GIT_TAG);
        return !g_broken;
    }

    bool onScreen(const SShown& s) {
        const auto MON    = s.monitor.lock();
        const auto ACTIVE = s.active.lock();
        const auto OTHER  = s.other.lock();
        return MON && MON->m_enabled && ACTIVE && MON->m_activeWorkspace == ACTIVE && (!OTHER || OTHER->m_monitor == MON) && !g_pSessionLockManager->isSessionLocked() &&
            (s.landing || (g_pUnifiedWorkspaceSwipe && g_pUnifiedWorkspaceSwipe->m_workspaceBegin == ACTIVE));
    }

    // Hyprland's shares and screenshots black out a hidden window where its workspace stands, so both stand where they
    // are seen for as long as they are, and only the drawing of the frame leaves the second one out.
    void leaveOutOther(bool out) {
        if (const auto OTHER = g_shown->other.lock())
            OTHER->m_forceRendering = !out;
    }

    void draw(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
        if (g_shown->shown <= 0.0 || mon->m_activeSpecialWorkspace)
            return;
        if (!drawMix(ctx, mon, g_shown->other.lock(), g_shown->shown, g_held.picture))
            throw std::runtime_error("no picture of the frame");
    }

    void onFrame(const PHLMONITOR& mon) {
        if (!g_shown)
            return;
        if (!onScreen(*g_shown)) {
            fadeStop();
            return;
        }
        if (!g_shown->landing || g_shown->monitor != mon)
            return;
        g_shown->shown = g_shown->landing->way.step();
        if (g_shown->shown <= 0.0)
            fadeStop();
        else
            g_pHyprRenderer->damageMonitor(mon);
    }

    void onStage(const Event::SRenderStageEvent& e) {
        if (!g_shown || g_shown->monitor != e.monitor)
            return;
        if (e.stage == RENDER_BEGIN)
            leaveOutOther(true);
        else if (e.stage == RENDER_LAST_MOMENT && e.context) {
            leaveOutOther(false);
            draw(e.context->get(), e.monitor);
        } else if (e.stage == RENDER_POST && g_shown->landing)
            g_pHyprRenderer->damageMonitor(e.monitor);
    }

    void listen() {
        g_held.drop.reset();
        if (g_held.pre)
            return;
        g_held.pre       = Event::bus()->m_events.render.pre.listen([](PHLMONITOR mon) { mars_hypr::guarded("fade", [&] { onFrame(mon); }, failed); });
        g_held.stage     = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) { mars_hypr::guarded("fade", [&] { onStage(e); }, failed); });
        g_held.unplugged = Event::bus()->m_events.monitor.preRemoved.listen([](PHLMONITOR mon) {
            if (g_shown && g_shown->monitor == mon)
                fadeStop();
        });
    }

    // Not at once: a listener may be running, and a landing that follows uses the picture again.
    void letGoSoon() {
        if (g_held.pre && !g_held.drop)
            g_held.drop = g_pEventLoopManager->doLaterLock([] { g_held = {}; });
    }

    void show(const SFade& fade) {
        if (!fades()) {
            if (fade.other)
                fade.other->m_forceRendering = false;
            return;
        }
        if (!g_shown)
            g_shown.emplace();
        g_shown->monitor = fade.active->m_monitor;
        g_shown->active  = fade.active;
        g_shown->other   = fade.other;
        g_shown->side    = fade.side;
        g_shown->shown   = fade.shown;
        if (Fullscreen::controller()->hasFullscreen(fade.active))
            fade.active->m_alpha->setValueAndWarp(ALL_BUT_OPAQUE);
        listen();
        g_pHyprRenderer->damageMonitor(fade.active->m_monitor.lock());
    }

    void keepInPlace(const PHLWORKSPACE& ws) {
        ws->m_renderOffset->setValueAndWarp(Vector2D{});
        ws->updateWindowDecos();
    }

}

double fadeShown(const CUnifiedWorkspaceSwipeGesture& uni) {
    return std::clamp(uni.m_delta / swipeDistance(), -1.0, 1.0);
}

void fadeFrom(CUnifiedWorkspaceSwipeGesture& uni, const SFade& fade) {
    if (g_shown && (g_shown->landing || g_shown->active != fade.active))
        fadeStop();
    for (const auto& ws : {fade.active, fade.other}) {
        if (!ws)
            continue;
        uni.setPreviewOffset(ws, Vector2D{});
        ws->updateWindowDecos();
    }
    show(fade);
}

void fadeFollow(CUnifiedWorkspaceSwipeGesture& uni) {
    const double SHOWN = fadeShown(uni);
    fadeFrom(uni, {.active = uni.m_workspaceBegin, .other = neighbor(uni), .side = sign(SHOWN), .shown = std::abs(SHOWN)});
}

void fadeLand(const SFade& fade, double speed) {
    fadeStop();
    SLanding landing{.way = CLanding{fade.shown, -speed, UNSEEN}, .otherRests = {}};
    keepInPlace(fade.active);
    if (!fades()) {
        if (fade.other)
            fade.other->m_renderOffset->setValueAndWarp(fade.other->m_renderOffset->goal());
        return;
    }
    if (fade.other) {
        landing.otherRests           = fade.other->m_renderOffset->goal();
        fade.other->m_forceRendering = true;
        keepInPlace(fade.other);
    }
    show(fade);
    g_shown->landing = landing;
}

std::optional<SFade> fadeCatch(const PHLWORKSPACE& active) {
    if (!g_shown || !g_shown->landing || !active)
        return std::nullopt;
    if (g_shown->active != active || !onScreen(*g_shown)) {
        // Hyprland's swipe is about to note how the workspaces stand, to put them back at its end.
        fadeStop();
        return std::nullopt;
    }
    const SFade FADE{.active = active, .other = g_shown->other.lock(), .side = g_shown->side, .shown = g_shown->shown};
    fadeStop();
    return FADE;
}

void fadeStop() {
    if (!g_shown)
        return;
    const auto SHOWN = *g_shown;
    g_shown.reset();
    letGoSoon();

    if (const auto ACTIVE = SHOWN.active.lock(); ACTIVE && ACTIVE->m_alpha->value() == ALL_BUT_OPAQUE)
        ACTIVE->m_alpha->setValueAndWarp(1.F);
    if (const auto OTHER = SHOWN.other.lock(); OTHER) {
        OTHER->m_forceRendering = false;
        if (SHOWN.landing && !OTHER->visible() && OTHER->m_renderOffset->goal() == Vector2D{})
            OTHER->m_renderOffset->setValueAndWarp(SHOWN.landing->otherRests);
        OTHER->updateWindowDecos();
    }
    if (const auto MON = SHOWN.monitor.lock())
        g_pHyprRenderer->damageMonitor(MON);
}

void fadeExit() {
    fadeStop();
    g_held = {};
}

}
