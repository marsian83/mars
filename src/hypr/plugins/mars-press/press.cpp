// mars-press: the presses going on, their animation and where a window is drawn.
#include "press.hpp"
#include "mars_hypr/motion.hpp"

#include "dent.hpp"

namespace mars_press {

    // in quickly, back out smoothly, no overshoot (overshoot reads as a ripple)
    double pressAmount(double t) {
        if (t <= 0 || t >= LENGTH)
            return 0;
        if (t < ATTACK) {
            const double x = t / ATTACK;
            return 1.0 - (1.0 - x) * (1.0 - x) * (1.0 - x); // ease-out cubic
        }
        const double x = (t - ATTACK) / RELEASE;
        return 1.0 - x * x * (3.0 - 2.0 * x); // smoothstep down
    }

    // The window's main box as it's drawn this frame (workspace slide and
    // floating offset included), in global logical coords. Both drawing and
    // damage use this, so they always agree.
    CBox drawnBox(const PHLWINDOW& w) {
#ifdef MARS_HL057
        // already accounts for pinned windows (no workspace offset)
        const auto PRES = w->presentation().renderPresentation();
        Vector2D   pos  = w->positionAnimation()->value() + PRES.floatingOffset + PRES.workspaceOffset;
#else
        Vector2D pos = w->positionAnimation()->value() + w->m_floatingOffset;
        if (w->m_workspace && !w->m_pinned)
            pos += w->m_workspace->m_renderOffset->value();
#endif
        return {pos, w->sizeAnimation()->value()};
    }

    void damageDent(const SPress& p) {
        const auto W = p.window.lock();
        if (!W)
            return;
        const CBox     BOX    = drawnBox(W);
        const Vector2D CENTER = BOX.pos() + p.rel * BOX.size();
        const double   R      = cfg.radius->value() + 2;
        g_pHyprRenderer->damageBox(CBox{CENTER - Vector2D{R, R}, {2 * R, 2 * R}});
    }

    namespace {

    // after each finished frame: ask for one more while any press is running
    void afterFrame() {
        std::erase_if(g_presses, [](const SPress& p) {
            if (!p.window.lock())
                return true;
            damageDent(p); // schedules the next frame; on the last one it repaints flat
            return p.done();
        });

        // Nothing left: stop listening to render stages. Not from inside this
        // signal's own emit, though; the lock cancels it if we're unloaded first.
        if (g_presses.empty())
            g_unsubscribe = g_pEventLoopManager->doLaterLock([] {
                if (g_presses.empty())
                    g_stageListener.reset();
            });
    }

    void onRenderStage(eRenderStage stage, RenderCtx* ctx) {
        switch (stage) {
            case RENDER_BEGIN: g_frame++; break;
            case RENDER_POST: afterFrame(); break;
            case RENDER_POST_WINDOW: {
                if (!ctx)
                    break;
                auto& rd = renderData(*ctx);
                auto  w  = rd.currentWindow.lock();
                auto  m  = rd.pMonitor.lock();
                if (w && m && !g_presses.empty())
                    queueDent(*ctx, w, m);
                break;
            }
            default: break;
        }
    }

    } // namespace

    void startPress(const PHLWINDOW& w, const Vector2D& mouse) {
        if (mars_hypr::reducedMotion())
            return;
        const CBox BOX = drawnBox(w);
        if (BOX.w < 1 || BOX.h < 1)
            return;

        // presses that never got a frame (e.g. screen off) don't pile up
        std::erase_if(g_presses, [](const SPress& p) { return !p.window.lock() || p.done(); });

        const Vector2D REL = ((mouse - BOX.pos()) / BOX.size()).clamp({0, 0}, {1, 1});

        auto it = std::ranges::find_if(g_presses, [&](const SPress& p) { return p.window.lock() == w; });
        if (it == g_presses.end())
            g_presses.push_back(SPress{.window = w, .rel = REL, .start = Clock::now(), .lastFrame = 0});
        else {
            damageDent(*it); // the old spot, in case the new click is elsewhere
            it->rel   = REL;
            it->start = Clock::now();
        }

        if (!g_stageListener)
#ifdef MARS_HL057
            g_stageListener = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
                onRenderStage(e.stage, e.context ? &e.context->get() : nullptr);
            });
#else
            g_stageListener = Event::bus()->m_events.render.stage.listen([](eRenderStage stage) {
                RenderCtx ctx;
                onRenderStage(stage, &ctx);
            });
#endif

        for (auto const& p : g_presses)
            damageDent(p); // kicks off the first frame
    }

} // namespace mars_press
