// mars-fling2snap: the allowed area, outer boxes, and parked windows kept against their edge while the screen around them changes.
#include "park.hpp"
#include "spring.hpp"

namespace mars_fling2snap {

    namespace {

        constexpr double DRIFT_SLACK_PX = 0.5;

        struct SParked {
            PHLWINDOWREF        window;
            PHLWORKSPACEREF     workspace;
            PHLMONITORREF       monitor;
            SParkSpot           spot;
            Vector2D            localPos;
            Vector2D            size;
            CHyprSignalListener resized;
        };

        std::vector<SParked>      g_parked;
        UP<SEventLoopDoLaterLock> g_reparkLater;

        bool plainFloating(const PHLWINDOW& w) {
            if (!Desktop::View::validMapped(w) || !w->isFloating() || w->grouping().group())
                return false;
            const auto TARGET = w->layoutTarget();
            return TARGET && TARGET->space() && !Fullscreen::controller()->isFullscreen(w);
        }

        Config::CCssGapData outerGaps(const PHLWORKSPACE& ws) {
            static auto PGAPSOUT = CConfigValue<Config::IComplexConfigValue>("general:gaps_out");
            const auto  GENERAL  = *sc<Config::CCssGapData*>(PGAPSOUT.ptr());
            if (!ws)
                return GENERAL;
            const auto RULE = Config::workspaceRuleMgr()->getWorkspaceRuleFor(ws);
            return RULE && RULE->m_gapsOut ? *RULE->m_gapsOut : GENERAL;
        }

        SBoxExtents decorationExtents(const PHLWINDOW& w) {
            return w->getWindowExtentsUnified(Desktop::View::RESERVED_EXTENTS);
        }

        SParkSpot onMonitor(SParkSpot spot, const PHLMONITOR& mon) {
            spot.height += mon->m_position.y;
            return spot;
        }

        SParkSpot offMonitor(SParkSpot spot, const PHLMONITOR& mon) {
            spot.height -= mon->m_position.y;
            return spot;
        }

        void remember(SParked& p, const PHLWINDOW& w, const PHLMONITOR& mon) {
            const auto BOX = w->layoutTarget()->position();
            p.localPos     = BOX.pos() - mon->m_position;
            p.size         = BOX.size();
        }

        bool stillParked(const SParked& p, const PHLWINDOW& w, const PHLMONITOR& mon) {
            return w && mon && plainFloating(w) && w->m_monitor.lock() == mon && w->m_workspace && w->m_workspace == p.workspace.lock();
        }

        bool movedBySomethingElse(const SParked& p, const CBox& box, const PHLMONITOR& mon) {
            const Vector2D DRIFT  = box.pos() - mon->m_position - p.localPos;
            const Vector2D GROWTH = box.size() - p.size;
            return std::abs(DRIFT.x) > std::abs(GROWTH.x) + DRIFT_SLACK_PX || std::abs(DRIFT.y) > std::abs(GROWTH.y) + DRIFT_SLACK_PX;
        }

        Vector2D restAt(const SParked& p, const PHLWINDOW& w, const PHLMONITOR& mon, const Vector2D& size) {
            const auto     EXTENTS = decorationExtents(w);
            const Vector2D OUTER   = size + EXTENTS.topLeft + EXTENTS.bottomRight;
            return toLogical(w, mars_hypr::restFor(onMonitor(p.spot, mon), {OUTER.x, OUTER.y}, allowedArea(w)));
        }

        bool repark(SParked& p) {
            const auto W   = p.window.lock();
            const auto MON = p.monitor.lock();
            if (!stillParked(p, W, MON))
                return false;

            const CBox BOX = W->layoutTarget()->position();
            if (movedBySomethingElse(p, BOX, MON))
                return false;

            const Vector2D REST = restAt(p, W, MON, BOX.size());
            const Vector2D GOAL{std::round(REST.x), std::round(REST.y)};
            if (GOAL != BOX.pos()) {
                const bool RESIZED = BOX.size() != p.size && W->sizeAnimation();
                const auto RESTED  = RESIZED ? followSize(W, restAt(p, W, MON, W->sizeAnimation()->begun()), REST) : glide(W, REST, {});
                if (!RESTED)
                    return false;
            }

            remember(p, W, MON);
            return true;
        }

        void reparkAll() {
            std::erase_if(g_parked, [](SParked& p) { return !repark(p); });
        }

    }

    bool throwable(const PHLWINDOW& w) {
        return plainFloating(w) && w->m_workspace && !w->m_monitor.expired() &&
            Fullscreen::controller()->getFullscreenModes(w->m_workspace).internal != Fullscreen::FSMODE_FULLSCREEN;
    }

    SRect allowedArea(const PHLWINDOW& w) {
        const auto MON = w->m_monitor.lock();
        if (!MON)
            return {};
        const auto GAPS = outerGaps(w->m_workspace);
        const auto AREA = Desktop::CReservedArea{sc<double>(GAPS.m_top), sc<double>(GAPS.m_right), sc<double>(GAPS.m_bottom), sc<double>(GAPS.m_left)}.apply(
            MON->logicalBoxMinusReserved());
        return {AREA.x, AREA.y, AREA.w, AREA.h};
    }

    SRect outerBox(const PHLWINDOW& w) {
        const auto TARGET = w->layoutTarget();
        if (!TARGET)
            return {};
        auto box = TARGET->position();
        box.addExtents(decorationExtents(w));
        return {box.x, box.y, box.w, box.h};
    }

    Vector2D toLogical(const PHLWINDOW& w, const SVec& outerPos) {
        return Vector2D{outerPos.x, outerPos.y} + decorationExtents(w).topLeft;
    }

    void park(const PHLWINDOW& w, const SParkSpot& spot) {
        unpark(w);
        const auto MON = w->m_monitor.lock();
        if (!MON || !w->m_workspace || !w->layoutTarget())
            return;

        auto& entry     = g_parked.emplace_back();
        entry.window    = w;
        entry.workspace = w->m_workspace;
        entry.monitor   = MON;
        entry.spot      = offMonitor(spot, MON);
        remember(entry, w, MON);
        entry.resized = w->m_events.resize.listen([] {
            if (!g_broken)
                guarded("window resize", [] { scheduleRepark(); });
        });
    }

    bool anyParked() {
        return !g_parked.empty();
    }

    void scheduleRepark() {
        if (g_parked.empty() || g_reparkLater || !g_pEventLoopManager)
            return;
        g_reparkLater = g_pEventLoopManager->doLaterLock([] {
            if (g_reparkLater)
                g_reparkLater->seq = 0;
            g_reparkLater.reset();
            if (!g_broken)
                guarded("re-park", [] { reparkAll(); });
        });
    }

    void followWorkspace(const PHLWORKSPACE& ws, const PHLMONITOR& mon) {
        if (!ws || !mon)
            return;
        for (auto& p : g_parked) {
            const auto W = p.window.lock();
            if (!W || p.workspace.lock() != ws || !W->layoutTarget())
                continue;
            p.monitor = mon;
            remember(p, W, mon);
        }
        scheduleRepark();
    }

    void unpark(const PHLWINDOW& w) {
        std::erase_if(g_parked, [&w](const SParked& p) { return p.window.expired() || p.window.lock() == w; });
    }

    void forgetParked() {
        g_reparkLater.reset();
        g_parked.clear();
    }

}
