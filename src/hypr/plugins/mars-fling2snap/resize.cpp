#include "resize.hpp"
#include "park.hpp"

namespace mars_fling2snap {

    namespace {

        struct SEdges {
            double left, top, right, bottom;
        };

        SEdges edgesOf(const SRect& r) {
            return {r.x, r.y, r.x + r.w, r.y + r.h};
        }

        double stopLow(double now, double was, double limit) {
            return now < was ? std::max(now, std::min(limit, was)) : now;
        }

        double stopHigh(double now, double was, double limit) {
            return now > was ? std::min(now, std::max(limit, was)) : now;
        }

    }

    std::optional<Layout::eRectCorner> edgeUnderPointer(const SP<Layout::ITarget>& target) {
        static auto BORDER   = CConfigValue<Config::INTEGER>("general:border_size");
        static auto EXTEND   = CConfigValue<Config::INTEGER>("general:extend_border_grab_area");
        static auto ROUNDING = CConfigValue<Config::INTEGER>("decoration:rounding");
        const auto  W        = target ? target->window() : nullptr;
        if (!W || !target->floating())
            return std::nullopt;
        const auto   REAL    = W->geometricBox(Desktop::View::IGeometric::GEOMETRIC_CURRENT);
        const auto   POINTER = g_pInputManager->getMouseCoordsInternal();
        if (REAL.containsPoint(POINTER))
            return std::nullopt;
        const double CORNER = sc<double>(*BORDER + *EXTEND + *ROUNDING);
        uint8_t      edge   = Layout::CORNER_NONE;
        if (POINTER.x < REAL.x + CORNER)
            edge |= Layout::CORNER_LEFT;
        else if (POINTER.x > REAL.x + REAL.w - CORNER)
            edge |= Layout::CORNER_RIGHT;
        if (POINTER.y < REAL.y + CORNER)
            edge |= Layout::CORNER_TOP;
        else if (POINTER.y > REAL.y + REAL.h - CORNER)
            edge |= Layout::CORNER_BOTTOM;
        if (edge == Layout::CORNER_NONE)
            return std::nullopt;
        return sc<Layout::eRectCorner>(edge);
    }

    std::optional<SRect> boxBeforeResize(const SP<Layout::ITarget>& target) {
        const auto W = target ? target->window() : nullptr;
        if (!W || !target->floating() || !throwable(W))
            return std::nullopt;
        return outerBox(W);
    }

    std::optional<CBox> keptInside(const SP<Layout::ITarget>& target, const SRect& before) {
        const auto W = target ? target->window() : nullptr;
        if (!W || !throwable(W))
            return std::nullopt;
        const auto AREA  = edgesOf(allowedArea(W));
        const auto WAS   = edgesOf(before);
        const auto OUTER = outerBox(W);
        const auto NOW   = edgesOf(OUTER);
        const SEdges KEPT{
            .left   = stopLow(NOW.left, WAS.left, AREA.left),
            .top    = stopLow(NOW.top, WAS.top, AREA.top),
            .right  = stopHigh(NOW.right, WAS.right, AREA.right),
            .bottom = stopHigh(NOW.bottom, WAS.bottom, AREA.bottom),
        };
        if (KEPT.left == NOW.left && KEPT.top == NOW.top && KEPT.right == NOW.right && KEPT.bottom == NOW.bottom)
            return std::nullopt;
        const auto LOGICAL = target->position();
        const double INSET_LEFT   = LOGICAL.x - OUTER.x;
        const double INSET_TOP    = LOGICAL.y - OUTER.y;
        const double INSET_RIGHT  = NOW.right - (LOGICAL.x + LOGICAL.w);
        const double INSET_BOTTOM = NOW.bottom - (LOGICAL.y + LOGICAL.h);
        CBox box{KEPT.left + INSET_LEFT, KEPT.top + INSET_TOP, KEPT.right - KEPT.left - INSET_LEFT - INSET_RIGHT, KEPT.bottom - KEPT.top - INSET_TOP - INSET_BOTTOM};
        box.round();
        return box;
    }

}
