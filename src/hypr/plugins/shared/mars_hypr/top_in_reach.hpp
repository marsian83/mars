// mars_hypr: a floating window or launch card let go by hand keeps its top where it can be taken hold of again: not behind the bar, not behind the dock.
#pragma once

#include "outer_gaps.hpp"

#include <hyprland/src/helpers/math/Math.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/state/MonitorState.hpp>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline constexpr double TOP_SHOWING_PX = 40.0;

    inline bool topShowsElsewhere(const CBox& outer, const PHLMONITOR& mon) {
        const Vector2D BELOW_TOP{outer.middle().x, outer.y + TOP_SHOWING_PX};
        const auto     THERE = State::monitorState()->query().vec(BELOW_TOP).run();
        return THERE && THERE != mon && THERE->logicalBox().containsPoint(BELOW_TOP);
    }

    // outer: with its border and group bar
    inline CBox topInReach(const CBox& outer, const PHLWORKSPACE& ws) {
        const auto MON = ws ? ws->m_monitor.lock() : nullptr;
        if (!MON || topShowsElsewhere(outer, MON))
            return outer;
        const auto   AREA   = MON->logicalBoxMinusReserved();
        const double LOWEST = AREA.y + AREA.h - TOP_SHOWING_PX;
        CBox         box    = outer;
        if (box.y < AREA.y)
            box.y = AREA.y + sc<double>(outerGaps(ws).m_top);
        else if (box.y > LOWEST)
            box.y = LOWEST;
        return box;
    }

}

#pragma GCC visibility pop
