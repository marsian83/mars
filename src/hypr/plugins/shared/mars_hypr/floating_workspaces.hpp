// mars_hypr: which workspaces float, as mars-float's `workspaces` option names them: none, every one, or a list of names.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>
#include <hyprutils/string/String.hpp>

#include <algorithm>
#include <ranges>
#include <string>
#include <string_view>
#include <vector>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline constexpr const char*      FLOATING_WORKSPACES_OPTION = "plugin:mars_float:workspaces";
    inline constexpr std::string_view EVERY_WORKSPACE            = "*";

    struct SFloatingWorkspaces {
        bool                     every = false;
        std::vector<std::string> names;

        bool                     none() const {
            return !every && names.empty();
        }

        bool includes(const PHLWORKSPACE& ws) const {
            if (!ws || ws->type() == Workspace::eWorkspaceType::SPECIAL)
                return false;
            return every || std::ranges::contains(names, ws->addressableName());
        }
    };

    inline SFloatingWorkspaces readFloatingWorkspaces(const std::string& text) {
        SFloatingWorkspaces found;
        for (const auto PART : std::views::split(text, ',')) {
            const auto NAME = Hyprutils::String::trim(std::string{PART.begin(), PART.end()});
            if (NAME == EVERY_WORKSPACE)
                found.every = true;
            else if (!NAME.empty())
                found.names.push_back(NAME);
        }
        return found;
    }

}

#pragma GCC visibility pop
