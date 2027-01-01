// The halves and quarters of a workspace's usable area: where each one lies, which one the pointer
// asks for at a screen edge, and where an arrow key goes from one. No state; `make test` runs it.
#pragma once
#include <hyprutils/math/Box.hpp>

#include <algorithm>
#include <array>
#include <cmath>
#include <optional>
#include <string>
#include <string_view>
#include <variant>

namespace mars_float {

    enum class eSide : uint8_t {
        LEFT,
        RIGHT,
    };

    enum class eRows : uint8_t {
        BOTH,
        TOP,
        BOTTOM,
    };

    enum class eArrow : uint8_t {
        LEFT,
        RIGHT,
        UP,
        DOWN,
    };

    struct SPart {
        eSide side = eSide::LEFT;
        eRows rows = eRows::BOTH;

        bool  operator==(const SPart&) const = default;
    };

    // The left side's share of the width, and the top quarter's share of the height on each side.
    struct SSplit {
        double                across = 0.5;
        std::array<double, 2> down   = {0.5, 0.5};

        bool                  operator==(const SSplit&) const = default;
    };

    struct SOwnPlace {
        bool operator==(const SOwnPlace&) const = default;
    };

    struct SWhole {
        bool operator==(const SWhole&) const = default;
    };

    using Wish = std::variant<SOwnPlace, SWhole, SPart>;

    struct SChoice {
        Wish   wish;
        SSplit split;
    };

    inline constexpr double SMALLEST_SHARE = 0.15;
    inline constexpr double CORNER_SHARE   = 0.24;
    inline constexpr double TOP_REACH_PX   = 12;

    inline bool isHalf(const Wish& wish) {
        const auto* PART = std::get_if<SPart>(&wish);
        return PART && PART->rows == eRows::BOTH;
    }

    inline std::string nameOf(const SPart& part) {
        const std::string SIDE = part.side == eSide::LEFT ? "left" : "right";
        return part.rows == eRows::BOTH ? SIDE : SIDE + (part.rows == eRows::TOP ? "-top" : "-bottom");
    }

    inline std::optional<SPart> partNamed(std::string_view name) {
        for (const auto side : {eSide::LEFT, eSide::RIGHT})
            for (const auto rows : {eRows::BOTH, eRows::TOP, eRows::BOTTOM})
                if (const SPart PART{.side = side, .rows = rows}; nameOf(PART) == name)
                    return PART;
        return std::nullopt;
    }

    inline eSide opposite(eSide side) {
        return side == eSide::LEFT ? eSide::RIGHT : eSide::LEFT;
    }

    inline Hyprutils::Math::CBox boxOf(const SPart& part, const SSplit& split, const Hyprutils::Math::CBox& area, double gap) {
        auto         box   = area;
        const double WIDTH = std::round((area.w - gap) * split.across);
        box.w              = part.side == eSide::LEFT ? WIDTH : area.w - gap - WIDTH;
        if (part.side == eSide::RIGHT)
            box.x += WIDTH + gap;
        if (part.rows == eRows::BOTH)
            return box;
        const double HEIGHT = std::round((area.h - gap) * split.down[static_cast<size_t>(part.side)]);
        box.h               = part.rows == eRows::TOP ? HEIGHT : area.h - gap - HEIGHT;
        if (part.rows == eRows::BOTTOM)
            box.y += HEIGHT + gap;
        return box;
    }

    // The split after a window filling `part` had its box pulled to `box`: only its inner edges count.
    inline SSplit pulledTo(const SPart& part, SSplit split, const Hyprutils::Math::CBox& box, const Hyprutils::Math::CBox& area, double gap) {
        const auto SHARE = [&](double edge, double length) { return std::clamp(edge / std::max(length - gap, 1.0), SMALLEST_SHARE, 1 - SMALLEST_SHARE); };
        split.across     = SHARE(part.side == eSide::LEFT ? box.x + box.w - area.x : box.x - gap - area.x, area.w);
        if (part.rows != eRows::BOTH)
            split.down[static_cast<size_t>(part.side)] = SHARE(part.rows == eRows::TOP ? box.y + box.h - area.y : box.y - gap - area.y, area.h);
        return split;
    }

    enum class eEdges : uint8_t {
        INNER,
        OUTER,
    };

    // Whether one of a part's edges moved: the inner ones, shared with its neighbours, or the outer ones.
    inline bool edgeMoved(const SPart& part, eEdges edges, const Hyprutils::Math::CBox& from, const Hyprutils::Math::CBox& to, double slack) {
        const auto MOVED  = [&](double a, double b) { return std::abs(a - b) > slack; };
        const bool LEFT   = MOVED(from.x, to.x);
        const bool RIGHT  = MOVED(from.x + from.w, to.x + to.w);
        const bool TOP    = MOVED(from.y, to.y);
        const bool BOTTOM = MOVED(from.y + from.h, to.y + to.h);
        const bool INNER  = edges == eEdges::INNER;
        return ((part.side == eSide::RIGHT) == INNER && LEFT) || ((part.side == eSide::LEFT) == INNER && RIGHT) || ((part.rows == eRows::BOTTOM) == INNER && TOP) ||
            ((part.rows == eRows::TOP) == INNER && BOTTOM);
    }

    // What the pointer asks for within `reach` of a side of the screen, or up at the bar.
    inline std::optional<Wish> wishAt(const Hyprutils::Math::Vector2D& pointer, const Hyprutils::Math::CBox& screen, const Hyprutils::Math::CBox& area, double reach,
                                      double topReach) {
        if (!screen.containsPoint(pointer))
            return std::nullopt;
        const bool LEFT  = pointer.x < screen.x + reach;
        const bool RIGHT = pointer.x >= screen.x + screen.w - reach;
        if (LEFT || RIGHT) {
            const double CORNER = area.h * CORNER_SHARE;
            const auto   ROWS   = pointer.y < area.y + CORNER ? eRows::TOP : pointer.y >= area.y + area.h - CORNER ? eRows::BOTTOM : eRows::BOTH;
            return SPart{.side = LEFT ? eSide::LEFT : eSide::RIGHT, .rows = ROWS};
        }
        if (pointer.y < std::max(area.y, screen.y + TOP_REACH_PX) + topReach)
            return SWhole{};
        return std::nullopt;
    }

    inline double nextShare(double share) {
        constexpr double SAME = 0.01;
        if (std::abs(share - 0.5) < SAME)
            return 2.0 / 3;
        return std::abs(share - 2.0 / 3) < SAME ? 1.0 / 3 : 0.5;
    }

    inline SChoice towardSide(SChoice from, eSide side) {
        auto* part = std::get_if<SPart>(&from.wish);
        if (!part) {
            from.wish = SPart{.side = side};
            return from;
        }
        if (part->side != side) {
            part->side = side;
            return from;
        }
        const bool LEFT   = side == eSide::LEFT;
        const double NEXT = nextShare(LEFT ? from.split.across : 1 - from.split.across);
        from.split.across = LEFT ? NEXT : 1 - NEXT;
        return from;
    }

    inline Wish above(const Wish& wish) {
        const auto* PART = std::get_if<SPart>(&wish);
        if (!PART || PART->rows == eRows::TOP)
            return SWhole{};
        return SPart{.side = PART->side, .rows = PART->rows == eRows::BOTTOM ? eRows::BOTH : eRows::TOP};
    }

    inline Wish below(const Wish& wish) {
        const auto* PART = std::get_if<SPart>(&wish);
        if (!PART || PART->rows == eRows::BOTTOM)
            return SOwnPlace{};
        return SPart{.side = PART->side, .rows = PART->rows == eRows::TOP ? eRows::BOTH : eRows::BOTTOM};
    }

    inline SChoice step(const SChoice& from, eArrow arrow) {
        switch (arrow) {
            case eArrow::LEFT: return towardSide(from, eSide::LEFT);
            case eArrow::RIGHT: return towardSide(from, eSide::RIGHT);
            case eArrow::UP: return {.wish = above(from.wish), .split = from.split};
            case eArrow::DOWN: return {.wish = below(from.wish), .split = from.split};
        }
        return from;
    }

}
