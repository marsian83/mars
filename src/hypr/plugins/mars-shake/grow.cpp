// The size of the cursor over time: a spring that grows it while the pointer shakes and brings it back when the shaking stops.
#include "grow.hpp"
#include "look.hpp"
#include "mars_hypr/motion.hpp"

#include <numbers>

namespace mars_shake {

    constexpr double FIRST_SHARE     = 0.45;
    constexpr double STEP_SHARE      = 0.12;
    constexpr double GROW_RESPONSE   = 0.22;
    constexpr double GROW_DAMPING    = 0.62;
    constexpr double SHRINK_RESPONSE = 0.32;
    constexpr double SHRINK_DAMPING  = 1.0;
    constexpr double REST_SCALE      = 0.01;
    constexpr double REST_SPEED      = 0.1;
    constexpr double LONGEST_STEP_MS = 50;
    constexpr int    SHRINK_DEADLINE = 2000;

    struct SGrow {
        bool                       active    = false;
        bool                       shrinking = false;
        double                     scale     = 1;
        double                     velocity  = 0;
        double                     target    = 1;
        Clock::time_point          stepped;
        CBox                       drawn;
        std::vector<PHLMONITORREF> locked;
        CHyprSignalListener        frame;
        CHyprSignalListener        frameDone;
        CHyprSignalListener        cursorChanged;
        SP<CEventLoopTimer>        holdTimer;
        UP<SEventLoopDoLaterLock>  finishing;
    };

    SGrow g;

    void shrink();

    bool growing() {
        return g.active;
    }

    double cursorScale() {
        return g.scale;
    }

    bool atRest() {
        return g.scale == g.target && g.velocity == 0;
    }

    bool drawsOn(const PHLMONITOR& mon) {
        return g.active && std::ranges::any_of(g.locked, [&](const PHLMONITORREF& ref) { return ref == mon; });
    }

    std::chrono::milliseconds holdTime() {
        return std::chrono::milliseconds(sc<int>(cfg.hold->value() * 1000));
    }

    bool allowed() {
        if (g_broken || !cfg.enabled->value() || !g_pHyprRenderer->shouldRenderCursor())
            return false;
        if (g_pInputManager->isConstrained() || g_pInputManager->isLocked() || g_pInputManager->hasHeldButtons())
            return false;
        const auto WINDOW = Desktop::focusState()->window();
        return !(cfg.skipFullscreen->value() && WINDOW && Fullscreen::controller()->isFullscreen(WINDOW, Fullscreen::FSMODE_FULLSCREEN));
    }

    void step(Clock::time_point now) {
        const double MS = std::clamp(msBetween(g.stepped, now), 0.0, LONGEST_STEP_MS);
        g.stepped       = now;
        if (mars_hypr::reducedMotion()) {
            g.scale    = g.target;
            g.velocity = 0;
        }
        if (MS <= 0 || atRest())
            return;

        const double W0    = 2.0 * std::numbers::pi / (g.shrinking ? SHRINK_RESPONSE : GROW_RESPONSE);
        const double ZETA  = g.shrinking ? SHRINK_DAMPING : GROW_DAMPING;
        const int    STEPS = sc<int>(std::ceil(MS));
        const double H     = MS / STEPS / 1000.0;
        for (int i = 0; i < STEPS; i++) {
            g.velocity += (-W0 * W0 * (g.scale - g.target) - 2.0 * ZETA * W0 * g.velocity) * H;
            g.scale += g.velocity * H;
        }

        if (std::abs(g.scale - g.target) < REST_SCALE && std::abs(g.velocity) < REST_SPEED) {
            g.scale    = g.target;
            g.velocity = 0;
        }
        if (g.scale < 1) {
            g.scale    = 1;
            g.velocity = std::max(g.velocity, 0.0);
        }
    }

    void damageOn(const PHLMONITOR& mon, const CBox& box) {
        if (mon && mon->m_enabled && !box.empty() && box.overlaps(mon->logicalBox()))
            mon->addDamage(toLocal(box, mon));
    }

    void damageCursor(bool always) {
        const CBox NOW = cursorBoxGlobal(g.scale);
        if (!always && NOW == g.drawn && atRest())
            return;
        for (const auto& mon : State::monitorState()->monitors()) {
            damageOn(mon, g.drawn);
            damageOn(mon, NOW);
        }
        g.drawn = NOW;
    }

    void stopNow() {
        if (!g.active)
            return;
        g.frame.reset();
        g.frameDone.reset();
        g.cursorChanged.reset();
        g.finishing.reset();
        if (g.holdTimer)
            g.holdTimer->updateTimeout(std::nullopt);

        const CBox LAST = g.drawn;
        g.active        = false;
        g.shrinking     = false;
        g.scale         = 1;
        g.velocity      = 0;
        g.target        = 1;

        for (const auto& ref : g.locked) {
            if (const auto MON = ref.lock())
                Pointer::mgr()->unlockSoftwareForMonitor(MON);
        }
        g.locked.clear();

        for (const auto& mon : State::monitorState()->monitors())
            damageOn(mon, LAST);
        releaseLook();
    }

    void onFrame() {
        if (!g.active)
            return;
        step(Clock::now());
        prepareLook();
        damageCursor(!atRest());
        if (atRest() && g.target == 1 && !g.finishing)
            g.finishing = g_pEventLoopManager->doLaterLock([] { guarded("finishing", stopNow); });
    }

    void keepFramesComing(const PHLMONITOR& mon) {
        if (g.active && !atRest())
            damageOn(mon, g.drawn);
    }

    void onHoldTimer() {
        if (!g.active)
            return;
        if (g.shrinking)
            stopNow();
        else
            shrink();
    }

    void start() {
        g.active    = true;
        g.shrinking = false;
        g.scale     = 1;
        g.velocity  = 0;
        g.target    = 1;
        g.stepped   = Clock::now();
        g.finishing.reset();

        for (const auto& mon : State::monitorState()->monitors()) {
            Pointer::mgr()->lockSoftwareForMonitor(mon);
            g.locked.emplace_back(mon);
        }

        prepareLook();
        g.drawn         = cursorBoxGlobal(1);
        g.frame         = Event::bus()->m_events.render.pre.listen([](PHLMONITOR) { guarded("frame", onFrame); });
        g.frameDone     = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
            if (e.stage == RENDER_POST)
                guarded("frame end", [&] { keepFramesComing(e.monitor); });
        });
        g.cursorChanged = Pointer::mgr()->m_events.cursorChanged.listen([] { guarded("cursor change", [] { damageCursor(true); }); });
    }

    void shrink() {
        g.shrinking = true;
        g.target    = 1;
        g.holdTimer->updateTimeout(std::chrono::milliseconds(SHRINK_DEADLINE));
        damageCursor(true);
    }

    void onWarming() {
        if (allowed())
            prepareLook();
    }

    void onShake(double strength) {
        if (!g.active && !allowed())
            return;
        if (!g.active)
            start();

        const double MAX   = std::max<double>(cfg.maxScale->value(), 1.0);
        const double STEP  = (MAX - 1) * STEP_SHARE * std::clamp(strength, 0.6, 1.6);
        const bool   FRESH = g.shrinking || g.target <= 1;
        g.shrinking        = false;
        g.target           = std::min(MAX, FRESH ? std::max(1 + (MAX - 1) * FIRST_SHARE, g.scale + STEP) : g.target + STEP);
        g.finishing.reset();

        g.holdTimer->updateTimeout(holdTime());
        damageCursor(true);
    }

    void onSway() {
        if (g.active && !g.shrinking)
            g.holdTimer->updateTimeout(holdTime());
    }

    void onClick() {
        if (g.active && !g.shrinking)
            shrink();
    }

    void initGrow() {
        g.holdTimer = makeShared<CEventLoopTimer>(
            std::nullopt,
            [](SP<CEventLoopTimer>, void*) { guarded("hold timer", onHoldTimer); },
            nullptr);
        g_pEventLoopManager->addTimer(g.holdTimer);
    }

    void exitGrow() {
        stopNow();
        if (g.holdTimer) {
            g_pEventLoopManager->removeTimer(g.holdTimer);
            g.holdTimer.reset();
        }
    }

}
