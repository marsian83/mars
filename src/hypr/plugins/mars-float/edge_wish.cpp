#include "edge_wish.hpp"
#include "halves.hpp"
#include "modes.hpp"
#include "outline.hpp"
#include "mars_hypr/release_speed.hpp"

#include <hyprland/src/state/MonitorState.hpp>

#include <chrono>

namespace mars_float::edge_wish {

    namespace {

        using Clock = std::chrono::steady_clock;
        using outline::eWhich;

        constexpr double SIDE_REACH_PX  = 24;
        constexpr double HINT_REACH_PX  = 90;
        constexpr double HINT_TOP_PX    = 48;
        constexpr double HINT_DEPTH_PX  = 40;
        constexpr double SLIVER_LONG_PX = 360;
        constexpr double SLIVER_WIDE_PX = 600;
        constexpr double SLIVER_OFF_PX  = 24;
        constexpr double PASSING_SPEED  = 900;
        constexpr auto   ASKED_FOR      = std::chrono::milliseconds(120);
        constexpr auto   LOOK_AGAIN     = std::chrono::milliseconds(40);

        struct SAsking {
            PHLWINDOWREF             window; // none for an app that isn't open yet
            Vector2D                 pointer;
            PHLMONITORREF            monitor;
            std::optional<Wish>      wish;
            bool                     showing   = false;
            bool                     dismissed = false;
            mars_hypr::CReleaseSpeed speed;
        };

        std::optional<SAsking> g_asking;
        SP<CEventLoopTimer>    g_asked;

        double seconds() {
            return std::chrono::duration<double>(Clock::now().time_since_epoch()).count();
        }

        // An app isn't opened over a fullscreen one; a dragged window is on that workspace already.
        bool isTaken(const PHLWORKSPACE& ws) {
            return g_asking->window.expired() && Fullscreen::controller()->getFullscreenModes(ws).internal == Fullscreen::FSMODE_FULLSCREEN;
        }

        std::optional<SGround> groundUnder(const Vector2D& pointer) {
            const auto MONITOR = State::monitorState()->query().vec(pointer).run();
            const auto WS      = MONITOR && !MONITOR->m_activeSpecialWorkspace ? MONITOR->m_activeWorkspace : nullptr;
            if (!WS || !WS->space() || modeOf(WS) != eMode::FLOATING || isTaken(WS))
                return std::nullopt;
            return SGround{.monitor = MONITOR, .workspace = WS};
        }

        std::optional<Wish> wishNear(const SGround& ground, double reach, double topReach) {
            return wishAt(g_asking->pointer, ground.monitor->logicalBox(), ground.monitor->logicalBoxMinusReserved(), reach, topReach);
        }

        // The strip of the edge under the pointer, `depth` into the screen: where the outline grows from.
        CBox sliverOf(const SGround& ground, const Wish& wish, const Vector2D& pointer, double depth) {
            const CBox SCREEN = ground.monitor->logicalBox();
            const CBox AREA   = ground.workspace->space()->workArea(true);
            const auto ALONG  = [](double at, double length, double from, double room) { return std::clamp(at - length / 2, from, std::max(from, from + room - length)); };
            const auto* PART  = std::get_if<SPart>(&wish);
            if (!PART)
                return {ALONG(pointer.x, SLIVER_WIDE_PX, AREA.x, AREA.w), AREA.y - SLIVER_OFF_PX, SLIVER_WIDE_PX, SLIVER_OFF_PX + depth};
            const double LENGTH = PART->rows == eRows::BOTH ? SLIVER_LONG_PX : AREA.h / 4;
            const double TOP    = PART->rows == eRows::TOP ? AREA.y : PART->rows == eRows::BOTTOM ? AREA.y + AREA.h - LENGTH : ALONG(pointer.y, LENGTH, AREA.y, AREA.h);
            const double LEFT   = PART->side == eSide::LEFT ? SCREEN.x - SLIVER_OFF_PX : SCREEN.x + SCREEN.w - depth;
            return {LEFT, TOP, SLIVER_OFF_PX + depth, LENGTH};
        }

        outline::SPlace placeOf(const SGround& ground, const CBox& box) {
            const auto W = g_asking->window.lock();
            return W ? outline::placeLike(W, ground.monitor, box) : outline::placeOn(ground.monitor, box);
        }

        void showAt(const SGround& ground, const CBox& box, const CBox& from) {
            if (!outline::shown(eWhich::WINDOW))
                outline::startFrom(eWhich::WINDOW, placeOf(ground, from));
            outline::moveTo(eWhich::WINDOW, placeOf(ground, box));
        }

        void showWish(const SGround& ground) {
            showAt(ground, boxOf(ground, *g_asking->wish, g_asking->window.lock()), sliverOf(ground, *g_asking->wish, g_asking->pointer, 0));
            g_asking->showing = true;
        }

        double nearness(const SGround& ground, const Wish& wish, const Vector2D& pointer) {
            const CBox   SCREEN = ground.monitor->logicalBox();
            const auto*  PART   = std::get_if<SPart>(&wish);
            const double AWAY   = !PART ? (pointer.y - ground.monitor->logicalBoxMinusReserved().y) / HINT_TOP_PX :
                PART->side == eSide::LEFT ? (pointer.x - SCREEN.x) / HINT_REACH_PX :
                                            (SCREEN.x + SCREEN.w - pointer.x) / HINT_REACH_PX;
            return 1 - std::clamp(AWAY, 0.0, 1.0);
        }

        // Near an edge the outline peeps out of it, further the nearer the pointer is.
        void hint(const SGround& ground) {
            const auto NEAR = wishNear(ground, HINT_REACH_PX, HINT_TOP_PX);
            if (!NEAR) {
                outline::hide(eWhich::WINDOW);
                return;
            }
            const double CLOSE = nearness(ground, *NEAR, g_asking->pointer);
            showAt(ground, sliverOf(ground, *NEAR, g_asking->pointer, CLOSE * CLOSE * HINT_DEPTH_PX), sliverOf(ground, *NEAR, g_asking->pointer, 0));
        }

        // Someone on the way past an edge, to another screen perhaps, is not asking for it.
        void onAsked() {
            if (!g_asking || !g_asking->wish || g_asking->showing)
                return;
            if (g_asking->speed.at(seconds()).length() > PASSING_SPEED) {
                g_asked->updateTimeout(LOOK_AGAIN);
                return;
            }
            if (const auto GROUND = groundUnder(g_asking->pointer))
                showWish(*GROUND);
        }

    }

    void start() {
        if (g_asked)
            return;
        g_asked = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
            if (!g_broken)
                guarded("waiting at a screen edge", [] { onAsked(); });
        }, nullptr);
        g_pEventLoopManager->addTimer(g_asked);
    }

    void stop() {
        g_asking.reset();
        if (g_asked)
            g_pEventLoopManager->removeTimer(g_asked);
        g_asked.reset();
    }

    void begin(const PHLWINDOW& w) {
        g_asking.emplace();
        g_asking->window = w;
        outline::drawUnder(w);
    }

    void end() {
        if (!g_asking)
            return;
        g_asking.reset();
        outline::hide(eWhich::WINDOW);
    }

    void nothing() {
        if (!g_asking)
            return;
        g_asking->wish.reset();
        g_asking->showing = false;
        outline::hide(eWhich::WINDOW);
    }

    void dismiss() {
        if (!g_asking)
            return;
        g_asking->dismissed = true;
        nothing();
    }


    void follow(const Vector2D& pointer) {
        if (!g_asking)
            return;
        g_asking->pointer = pointer;
        g_asking->speed.add({pointer.x, pointer.y}, seconds());
        const auto GROUND = cfg.edges->value() && !g_asking->dismissed ? groundUnder(pointer) : std::nullopt;
        if (!GROUND) {
            nothing();
            return;
        }
        const auto WISH        = wishNear(*GROUND, SIDE_REACH_PX, 0);
        const bool SAME_SCREEN = std::exchange(g_asking->monitor, GROUND->monitor) == GROUND->monitor;
        if (!SAME_SCREEN)
            outline::hide(eWhich::WINDOW);
        if (!WISH) {
            g_asking->wish.reset();
            g_asking->showing = false;
            hint(*GROUND);
            return;
        }
        if (g_asking->wish == WISH && SAME_SCREEN)
            return;
        g_asking->wish = WISH;
        if (g_asking->showing && SAME_SCREEN)
            showWish(*GROUND);
        else {
            g_asking->showing = false;
            g_asked->updateTimeout(ASKED_FOR);
        }
    }

    std::optional<SAnswer> answer() {
        const auto GROUND = g_asking && g_asking->showing && g_asking->wish ? groundUnder(g_asking->pointer) : std::nullopt;
        return GROUND ? std::optional{SAnswer{.ground = *GROUND, .wish = *g_asking->wish}} : std::nullopt;
    }

    CBox boxOf(const SGround& ground, const Wish& wish, const PHLWINDOW& w) {
        if (const auto* PART = std::get_if<SPart>(&wish))
            return halves::boxFor(w, ground.workspace, *PART, halves::splitOn(ground.workspace));
        return ground.workspace->space()->workArea(true);
    }

}
