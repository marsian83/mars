// mars_hypr: where mars-float puts a new window of an app on a floating workspace, so mars-hyprskeleton draws its launch card on the same spot: the app's remembered place, else the middle, a step down and right of the app's newest window there.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowMetadata.hpp>
#include <hyprland/src/desktop/history/WindowHistoryTracker.hpp>
#include <hyprland/src/helpers/math/Math.hpp>

#include <algorithm>
#include <cstdlib>
#include <filesystem>
#include <optional>
#include <ranges>
#include <sstream>
#include <string>

#pragma GCC visibility push(hidden)

namespace mars_hypr::float_place {

    inline constexpr double CASCADE_STEP_PX = 32.0;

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

    inline std::optional<CBox> newestOfClass(const std::string& appClass, const PHLWORKSPACE& ws, const PHLWINDOW& arriving) {
        const auto HISTORY = Desktop::History::windowTracker()->historyForWorkspace(ws);
        for (const auto& ref : HISTORY | std::views::reverse) {
            const auto W = ref.lock();
            if (W && W != arriving && W->mapped() && !W->isHidden() && W->isFloating() && W->metadata().appID() == appClass)
                return W->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
        }
        return std::nullopt;
    }

    inline CBox arrivalBox(const CBox& area, const Vector2D& size, const std::optional<SPlace>& remembered, const std::optional<CBox>& newest) {
        CBox box = remembered ? CBox{area.pos() + remembered->offset, remembered->size} : CBox{area.middle() - size / 2.0, size};
        if (newest)
            box = CBox{newest->pos() + Vector2D{CASCADE_STEP_PX, CASCADE_STEP_PX}, box.size()};
        return clampInto(box, area);
    }

}

#pragma GCC visibility pop
