#include "screens.hpp"
#include "halves.hpp"
#include "listen.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "placement.hpp"
#include "mars_hypr/top_in_reach.hpp"

#include <hyprland/src/desktop/view/Group.hpp>
#include <hyprland/src/layout/algorithm/Algorithm.hpp>
#include <hyprland/src/state/MonitorState.hpp>

#include <cmath>

namespace mars_float {

    namespace {

        constexpr double SAME_SHOWN_PX2 = 1.0;

        struct SScreen {
            Vector2D origin;
            Vector2D size;
            CBox     area;

            bool     operator==(const SScreen&) const = default;
        };

        struct SHome {
            CBox     box;
            Vector2D screenSize;
        };

        struct SSeen {
            WP<Layout::ITarget>  target;
            SScreen              screen;
            std::optional<SHome> home     = {};
            CBox                 pushedTo = {};
            std::optional<CBox>  tile     = {};
            std::optional<CBox>  spot     = {};
            bool                 filled   = false;
        };

        std::vector<SSeen>     g_seen;

        std::optional<SScreen> screenOf(const PHLWINDOW& w) {
            const auto MONITOR = w->m_workspace->m_monitor.lock();
            if (!MONITOR)
                return std::nullopt;
            const auto WHOLE = MONITOR->logicalBox();
            return SScreen{.origin = WHOLE.pos(), .size = WHOLE.size(), .area = MONITOR->logicalBoxMinusReserved().translate(-WHOLE.pos())};
        }

        void forget(const SP<Layout::ITarget>& target) {
            std::erase_if(g_seen, [&](const SSeen& s) { return s.target.expired() || s.target == target; });
        }

        bool inTabs(const PHLWINDOW& w) {
            const auto GROUP = w->grouping().group();
            return GROUP && GROUP->windows().size() > 1;
        }

        SSeen* seenOf(const PHLWINDOW& w) {
            const auto IT = std::ranges::find_if(g_seen, [&](const SSeen& s) { return s.target == w->layoutTarget(); });
            return IT == g_seen.end() ? nullptr : &*IT;
        }

        bool samePlace(const CBox& a, const CBox& b) {
            return near(a.pos(), b.pos()) && near(a.size(), b.size());
        }

        bool leftWhereItWasPushed(const SSeen& seen, const CBox& box) {
            return seen.home && leftAt(box, seen.pushedTo);
        }

        CBox boxOnScreen(const PHLWINDOW& w, const SSeen& seen, const SScreen& now) {
            if (seen.spot)
                return *seen.spot;
            if (seen.filled || !inTabs(w))
                return goalBox(w).translate(-(seen.filled ? seen.screen.origin : now.origin));
            const auto SIZE = goalBox(w).size();
            w->layoutTarget()->space()->algorithm()->recenter(w->layoutTarget());
            return CBox{goalBox(w).pos() - seen.screen.origin, SIZE};
        }

        bool movedSinceSent(const PHLWINDOW& w, const CBox& spot, const SScreen& now) {
            const auto SENT_TO = spot.pos() + now.origin;
            const auto OVER    = State::monitorState()->query().vec(SENT_TO).run();
            const auto SHIFTED = OVER ? SENT_TO - OVER->m_position + now.origin : SENT_TO;
            const auto AT      = goalBox(w).pos();
            return !near(AT, SENT_TO) && !near(AT, SHIFTED);
        }

        double shown(const CBox& box, const CBox& area) {
            const auto PART = box.intersection(area);
            return PART.w * PART.h;
        }

        bool showsLess(const CBox& box, const CBox& now, const CBox& before) {
            return shown(box, now) + SAME_SHOWN_PX2 < shown(box, before);
        }

        CBox areaAtSize(const SScreen& screen, const Vector2D& size) {
            return CBox{screen.area.pos(), screen.area.size() + size - screen.size};
        }

        CBox pushedInto(const PHLWINDOW& w, const CBox& box, const SScreen& screen) {
            CBox       fitted   = box;
            const auto SMALLEST = w->layoutTarget()->minSize().value_or(Vector2D{});
            fitted.w            = std::max(std::min(box.w, screen.area.w), SMALLEST.x);
            fitted.h            = std::max(std::min(box.h, screen.area.h), SMALLEST.y);
            fitted.x            = std::max(std::min(box.x, screen.area.x + screen.area.w - fitted.w), screen.area.x);
            fitted.y            = std::max(std::min(box.y, screen.area.y + screen.area.h - fitted.h), screen.area.y);
            if (fitted.w > screen.area.w || fitted.h > screen.area.h)
                return fitted;
            const CBox AREA = screen.area.copy().translate(screen.origin);
            return float_place::arrivalBox(AREA, fitted.translate(screen.origin), std::nullopt, float_place::showingParts(AREA, w->m_workspace, w, {})).translate(-screen.origin);
        }

        CBox tileAbove(const PHLWINDOW& w, const CBox& tile, const SScreen& before, const SScreen& now) {
            const double LOST   = before.area.y + before.area.h - now.area.y - now.area.h;
            const CBox   RAISED = {tile.x, tile.y, tile.w, tile.h - LOST};
            return LOST > 0 && RAISED.h >= w->layoutTarget()->minSize().value_or(Vector2D{1, 1}).y ? RAISED : pushedInto(w, tile, now);
        }

        // A window pushed in by a smaller screen and then given a half: with the room back, the half
        // gives it its own place back too.
        void comeHomeInHalf(const PHLWINDOW& w, SSeen& seen, const SScreen& now) {
            const auto HELD = halves::homeOf(w);
            if (!seen.home || !HELD || now.size == seen.screen.size || !leftAt(HELD->copy().translate(-now.origin), seen.pushedTo))
                return;
            if (showsLess(seen.home->box, now.area, areaAtSize(now, seen.home->screenSize)))
                return;
            halves::setHome(w, seen.home->box.copy().translate(now.origin));
            seen.home.reset();
        }

        void fit(const PHLWINDOW& w, SSeen& seen, const SScreen& now) {
            const CBox BOX  = boxOnScreen(w, seen, now);
            const CBox FROM = BOX.copy().translate(seen.screen.origin);
            CBox       to   = BOX;

            const bool PUSHED = leftWhereItWasPushed(seen, BOX);
            if (now.size != seen.screen.size) {
                const SHome HOME = PUSHED ? *seen.home : SHome{.box = BOX, .screenSize = seen.screen.size};
                to               = HOME.box;
                seen.home.reset();
                if (showsLess(HOME.box, now.area, areaAtSize(now, HOME.screenSize))) {
                    to            = pushedInto(w, HOME.box, now);
                    seen.home     = HOME;
                    seen.pushedTo = to;
                }
            } else if (PUSHED && showsLess(BOX, now.area, seen.screen.area)) {
                to            = pushedInto(w, seen.home->box, now);
                seen.pushedTo = to;
            } else if (seen.tile && leftAt(BOX, *seen.tile) && showsLess(BOX, now.area, seen.screen.area)) {
                to        = tileAbove(w, BOX, seen.screen, now);
                seen.tile = to;
            }

            seen.screen = now;
            seen.filled = false;
            if (isMinimized(w))
                seen.spot = to;
            else
                seen.spot.reset();
            g_layoutManager->setTargetGeom(to.copy().translate(now.origin), w->layoutTarget());
            carryStep(w, FROM, goalBox(w));
        }

        bool followed(const PHLWINDOW& w) {
            return w->mapped() && w->isFloating() && !isOverrideRedirect(w) && onFloatingWorkspace(w) && w->layoutTarget() && w->layoutTarget()->space();
        }

    }

    void fitToScreen(const PHLWINDOW& w) {
        if (w->windowTarget() != w->layoutTarget())
            forget(w->windowTarget());
        if (!followed(w)) {
            forget(w->layoutTarget());
            halves::forget(w);
            return;
        }
        const auto NOW = screenOf(w);
        if (!NOW || (w->isHidden() && !isMinimized(w)))
            return;
        auto* seen = seenOf(w);
        if (!seen)
            seen = &g_seen.emplace_back(SSeen{.target = w->layoutTarget(), .screen = *NOW});
        if (isFullscreen(w)) {
            seen->filled = true;
            return;
        }
        if (g_layoutManager->dragController()->target() == w->layoutTarget()) {
            seen->home.reset();
            seen->spot.reset();
            seen->screen = *NOW;
            return;
        }
        if (!isMinimized(w) && halves::refit(w)) {
            comeHomeInHalf(w, *seen, *NOW);
            *seen = {.target = seen->target, .screen = *NOW, .home = seen->home, .pushedTo = seen->pushedTo};
            return;
        }
        if (seen->spot && !seen->filled && !isMinimized(w) && movedSinceSent(w, *seen->spot, *NOW))
            seen->spot.reset();
        if (seen->screen != *NOW || seen->spot)
            fit(w, *seen, *NOW);
        seen->filled = false;
    }

    void leaveScreen(const PHLWINDOW& w) {
        halves::carried(w);
        auto* seen = seenOf(w);
        if (!seen || seen->spot || isFullscreen(w) || g_layoutManager->dragController()->target() == w->layoutTarget())
            return;
        const auto MONITOR = w->m_monitor.lock();
        seen->spot         = goalBox(w).translate(-(MONITOR ? MONITOR->m_position : seen->screen.origin));
    }

    void fitEveryWindowLater() {
        for (const auto& w : Desktop::windowState()->windows())
            if (w && w->mapped() && w->isFloating())
                later(w, eLater::SCREEN_CHANGED);
    }

    void fitPushedLater() {
        for (const auto& s : g_seen)
            if (s.home || s.tile)
                if (const auto TARGET = s.target.lock())
                    later(TARGET->window(), eLater::SCREEN_CHANGED);
        halves::refitLater();
    }

    void parkOnScreen(const PHLWINDOW& w) {
        fitToScreen(w);
        auto* seen = seenOf(w);
        if (!seen)
            return;
        if (const auto NOW = screenOf(w))
            seen->spot = boxOnScreen(w, *seen, *NOW);
    }

    void unpark(const PHLWINDOW& w) {
        fitToScreen(w);
        if (auto* seen = seenOf(w))
            seen->spot.reset();
        halves::giveAgain(w);
    }

    void placedByHand(const PHLWINDOW& w) {
        auto* seen = seenOf(w);
        if (!seen)
            return;
        const CBox BOX  = goalBox(w).translate(-seen->screen.origin);
        const CBox FREE = halves::homeOf(w).value_or(goalBox(w)).translate(-seen->screen.origin);
        if (!samePlace(FREE, seen->pushedTo))
            seen->home.reset();
        if (seen->tile && !samePlace(BOX, *seen->tile))
            seen->tile.reset();
    }

    void keepTopInReach(const PHLWINDOW& w) {
        if (!followed(w) || isFullscreen(w) || w->isHidden())
            return;
        const CBox BOX   = goalBox(w);
        const auto OUTER = BOX.copy().addExtents(w->getWindowExtentsUnified(Desktop::View::RESERVED_EXTENTS));
        const auto KEPT  = mars_hypr::topInReach(OUTER, w->m_workspace);
        if (KEPT.y != OUTER.y)
            g_layoutManager->setTargetGeom(BOX.copy().translate(KEPT.pos() - OUTER.pos()), w->layoutTarget());
    }

    void leftAsTiled(const PHLWINDOW& w) {
        const auto NOW = screenOf(w);
        if (!NOW)
            return;
        forget(w->layoutTarget());
        g_seen.push_back({.target = w->layoutTarget(), .screen = *NOW, .tile = goalBox(w).translate(-NOW->origin)});
    }

    bool wasPushedTo(const PHLWINDOW& w, const CBox& box) {
        const auto* SEEN = seenOf(w);
        return SEEN && leftWhereItWasPushed(*SEEN, box.copy().translate(-SEEN->screen.origin));
    }

    void forgetScreen(const PHLWINDOW& w) {
        if (!inTabs(w))
            forget(w->layoutTarget());
    }

    void forgetScreens() {
        g_seen.clear();
        g_seen.shrink_to_fit();
    }

}
