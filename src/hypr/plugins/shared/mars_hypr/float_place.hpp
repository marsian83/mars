// mars_hypr: where mars-float puts a new window of an app on a floating workspace, so mars-hyprskeleton draws its launch card on the same spot: the app's remembered place, else the middle, a step down and right of the app's newest window there, and further steps while it would hide another window.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowMetadata.hpp>
#include <hyprland/src/desktop/history/WindowHistoryTracker.hpp>
#include <hyprland/src/desktop/rule/windowRule/WindowRuleApplicator.hpp>
#include <hyprland/src/desktop/state/WindowState.hpp>
#include <hyprland/src/helpers/TagKeeper.hpp>
#include <hyprland/src/helpers/math/Math.hpp>
#include <hyprland/src/managers/fullscreen/FullscreenController.hpp>

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <optional>
#include <ranges>
#include <sstream>
#include <string>
#include <vector>

#pragma GCC visibility push(hidden)

namespace mars_hypr::float_place {

    inline constexpr double CASCADE_STEP_PX = 32.0;
    inline constexpr double SHOWING_PX      = 24.0;

    // on a window while it opens: its launch card was put there by hand, so its spot is chosen
    inline const std::string PLACED_BY_HAND_TAG = "mars-placed-by-hand";

    // on a window that fills a half or a quarter of a floating workspace, which is not a place to remember or throw it from
    inline const std::string HALF_TAG = "mars-half";

    struct SPlace {
        Vector2D offset;
        Vector2D size;
    };

    struct SEntry {
        std::string appClass;
        SPlace      place;
    };

    inline std::filesystem::path placesFile() {
        const std::filesystem::path RELATIVE = std::filesystem::path{"mars"} / "float-places";
        if (const char* stateHome = std::getenv("XDG_STATE_HOME"); stateHome && stateHome[0] == '/')
            return std::filesystem::path{stateHome} / RELATIVE;
        if (const char* home = std::getenv("HOME"); home && home[0] == '/')
            return std::filesystem::path{home} / ".local" / "state" / RELATIVE;
        return {};
    }

    inline std::optional<SEntry> entryOf(const std::string& line) {
        std::istringstream in{line};
        double             x = 0, y = 0, w = 0, h = 0;
        if (!(in >> x >> y >> w >> h) || w < 1 || h < 1)
            return std::nullopt;
        std::string appClass;
        std::getline(in >> std::ws, appClass);
        if (appClass.empty())
            return std::nullopt;
        return SEntry{.appClass = std::move(appClass), .place = {.offset = {x, y}, .size = {w, h}}};
    }

    inline CBox clampInto(const CBox& box, const CBox& area) {
        const double W = std::min(box.w, area.w);
        const double H = std::min(box.h, area.h);
        return CBox{std::clamp(box.x, area.x, area.x + area.w - W), std::clamp(box.y, area.y, area.y + area.h - H), W, H};
    }

    inline std::optional<CBox> newestOfClass(const std::string& appClass, const PHLWORKSPACE& ws, const PHLWINDOW& arriving, const CBox& unfilledSpot) {
        const auto HISTORY = Desktop::History::windowTracker()->historyForWorkspace(ws);
        for (const auto& ref : HISTORY | std::views::reverse) {
            const auto W = ref.lock();
            if (W && W != arriving && W->mapped() && !W->isHidden() && W->isFloating() && W->metadata().appID() == appClass)
                return Fullscreen::controller()->isFullscreen(W) || W->m_ruleApplicator->m_tagKeeper.isTagged(HALF_TAG, true) ? unfilledSpot : W->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
        }
        return std::nullopt;
    }

    inline bool coversAll(const Vector2D& size, const CBox& area) {
        return size.x >= area.w && size.y >= area.h;
    }

    inline CBox preferredBox(const CBox& area, const Vector2D& size, const std::optional<SPlace>& remembered) {
        const CBox BOX = remembered && !coversAll(remembered->size, area) ? CBox{area.pos() + remembered->offset, remembered->size} : CBox{area.middle() - size / 2.0, size};
        return clampInto(BOX, area);
    }

    using SShowing = std::vector<CBox>;

    inline bool canBeSeen(double w, double h) {
        return w >= SHOWING_PX && h >= SHOWING_PX;
    }

    inline std::vector<SShowing> showingParts(const CBox& area, const PHLWORKSPACE& ws, const PHLWINDOW& arriving, const std::vector<CBox>& onTop) {
        CRegion covered;
        for (const auto& box : onTop)
            covered.add(box);

        std::vector<PHLWINDOW> standing;
        for (const auto& w : Desktop::windowState()->windows()) {
            if (!w || w == arriving || w->m_workspace != ws || !w->mapped() || w->isHidden() || w->isBlockedByFullscreen() ||
                (w->backend().isX11() && w->backend().traits().overrideRedirect))
                continue;
            if (w->m_state & Desktop::View::WINDOW_STATE_PINNED)
                covered.add(w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL));
            else
                standing.push_back(w);
        }

        std::vector<SShowing> found;
        const auto            NOTE = [&](CRegion region) {
            SShowing parts;
            region.intersect(CRegion{area}).forEachRect([&](const auto& r) {
                if (canBeSeen(r.x2 - r.x1, r.y2 - r.y1))
                    parts.emplace_back(r.x1, r.y1, r.x2 - r.x1, r.y2 - r.y1);
            });
            if (!parts.empty())
                found.push_back(std::move(parts));
        };
        for (const auto& box : onTop)
            NOTE(CRegion{box});
        for (const auto& w : standing | std::views::reverse) {
            const CBox BOX = w->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
            NOTE(CRegion{BOX}.subtract(covered));
            covered.add(BOX);
        }
        return found;
    }

    inline bool stillShows(const CBox& part, const CBox& over) {
        const double LEFT  = std::min(over.x, part.x + part.w) - part.x;
        const double RIGHT = part.x + part.w - std::max(over.x + over.w, part.x);
        const double ABOVE = std::min(over.y, part.y + part.h) - part.y;
        const double BELOW = part.y + part.h - std::max(over.y + over.h, part.y);
        return canBeSeen(std::max(LEFT, RIGHT), part.h) || canBeSeen(part.w, std::max(ABOVE, BELOW));
    }

    struct SHidden {
        size_t windows = 0;
        size_t behind  = 0;

        bool   betterThan(const SHidden& other) const {
            return windows != other.windows ? windows < other.windows : behind > other.behind;
        }
    };

    inline SHidden hiddenBy(const CBox& box, const std::vector<SShowing>& frontToBack) {
        SHidden hidden;
        for (size_t i = 0; i < frontToBack.size(); ++i) {
            if (std::ranges::any_of(frontToBack[i], [&](const CBox& part) { return stillShows(part, box); }))
                continue;
            if (hidden.windows++ == 0)
                hidden.behind = i;
        }
        return hidden;
    }

    inline CBox arrivalBox(const CBox& area, const CBox& preferred, const std::optional<CBox>& newest, const std::vector<SShowing>& showing) {
        const Vector2D STEP{CASCADE_STEP_PX, CASCADE_STEP_PX};
        const auto     MOVED = [&](const CBox& box, const Vector2D& by) { return clampInto(CBox{box.pos() + by, box.size()}, area); };
        const CBox     FIRST = newest ? MOVED(CBox{newest->pos(), preferred.size()}, STEP) : preferred;

        CBox           best   = FIRST;
        SHidden        hidden = hiddenBy(FIRST, showing);
        for (const auto& by : {STEP, -STEP}) {
            CBox from = FIRST;
            CBox to   = MOVED(from, by);
            while (hidden.windows > 0 && to.pos() != from.pos()) {
                if (const auto HIDDEN = hiddenBy(to, showing); HIDDEN.betterThan(hidden)) {
                    best   = to;
                    hidden = HIDDEN;
                }
                from = to;
                to   = MOVED(to, by);
            }
        }
        return best;
    }

}

#pragma GCC visibility pop
