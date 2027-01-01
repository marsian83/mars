// mars_hypr: the place an app dragged out of the dock was let go over, as mars-float tells it and mars-hyprskeleton opens it there: "KIND x,y,w,h WORKSPACE".
#pragma once

#include "icon_rect.hpp"

#include <hyprland/src/desktop/rule/windowRule/WindowRuleApplicator.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/helpers/TagKeeper.hpp>
#include <hyprland/src/state/workspace/Resolver.hpp>

#include <algorithm>
#include <array>
#include <format>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    // The box of a half or a quarter is where it lies, that of `whole` the usable area, that of `here` one pixel under the pointer.
    struct SOpenPlace {
        std::string                kind;
        Hyprutils::Math::CBox      box;
        std::string                workspace;
    };

    inline constexpr const char*                OPEN_WHOLE = "whole";
    inline constexpr const char*                OPEN_HERE  = "here";
    inline constexpr std::array<const char*, 6> OPEN_PARTS = {"left", "left-top", "left-bottom", "right", "right-top", "right-bottom"};

    inline bool isOpenPart(std::string_view kind) {
        return std::ranges::find(OPEN_PARTS, kind) != OPEN_PARTS.end();
    }

    inline std::string textOf(const SOpenPlace& place) {
        return std::format("{} {},{},{},{} {}", place.kind, place.box.x, place.box.y, place.box.w, place.box.h, place.workspace);
    }

    inline std::optional<SOpenPlace> openPlaceOf(std::string_view text) {
        const auto KIND_ENDS = text.find(' ');
        const auto BOX_ENDS  = KIND_ENDS == text.npos ? text.npos : text.find(' ', KIND_ENDS + 1);
        if (BOX_ENDS == text.npos || BOX_ENDS + 1 == text.size())
            return std::nullopt;
        const auto KIND = text.substr(0, KIND_ENDS);
        const auto BOX  = iconRectOf(text.substr(KIND_ENDS + 1, BOX_ENDS - KIND_ENDS - 1));
        if (!BOX || !(isOpenPart(KIND) || KIND == OPEN_WHOLE || KIND == OPEN_HERE))
            return std::nullopt;
        return SOpenPlace{.kind = std::string{KIND}, .box = *BOX, .workspace = std::string{text.substr(BOX_ENDS + 1)}};
    }

    // As a window rule names a workspace.
    inline std::string ruleNameOf(const PHLWORKSPACE& ws) {
        if (ws->type() == Workspace::eWorkspaceType::SPECIAL || ws->numberedID())
            return ws->addressableName();
        return "name:" + ws->addressableName();
    }

    inline PHLWORKSPACE workspaceNamed(const std::string& name) {
        const auto TARGET = State::Workspace::resolver()->getWorkspaceTargetFromString(name);
        return TARGET.valid() ? State::Workspace::state()->find(TARGET) : nullptr;
    }

    // A half or a quarter, and the size the window has once it is taken out of it.
    struct SOpenPart {
        std::string             name;
        Hyprutils::Math::Vector2D usual;
    };

    inline constexpr std::string_view OPENS_IN = "mars-opens-in:";

    // On a window only while it opens, from its launch card: mars-float gives it that half or quarter.
    inline std::string opensInTag(const SOpenPart& part) {
        return std::format("{}{}:0,0,{},{}", OPENS_IN, part.name, part.usual.x, part.usual.y);
    }

    inline std::optional<SOpenPart> partOpenedIn(const PHLWINDOW& w) {
        for (const std::string_view tag : w->m_ruleApplicator->m_tagKeeper.getTags()) {
            if (!tag.starts_with(OPENS_IN))
                continue;
            const auto PART  = tag.substr(OPENS_IN.size());
            const auto COLON = PART.find(':');
            const auto USUAL = COLON == PART.npos ? std::nullopt : iconRectOf(PART.substr(COLON + 1));
            if (USUAL)
                return SOpenPart{.name = std::string{PART.substr(0, COLON)}, .usual = USUAL->size()};
        }
        return std::nullopt;
    }

}

#pragma GCC visibility pop
