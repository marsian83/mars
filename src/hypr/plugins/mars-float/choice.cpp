#include "choice.hpp"

#include <hyprutils/string/String.hpp>

namespace mars_float {

    constexpr std::string_view EVERY_WORKSPACE = "*";

    bool SChoice::none() const {
        return !every && names.empty();
    }

    bool SChoice::floats(const PHLWORKSPACE& ws) const {
        if (!ws || ws->type() == Workspace::eWorkspaceType::SPECIAL)
            return false;
        return every || std::ranges::contains(names, ws->addressableName());
    }

    SChoice readChoice(const std::string& text) {
        SChoice choice;
        for (const auto PART : std::views::split(text, ',')) {
            const auto NAME = Hyprutils::String::trim(std::string{PART.begin(), PART.end()});
            if (NAME == EVERY_WORKSPACE)
                choice.every = true;
            else if (!NAME.empty())
                choice.names.push_back(NAME);
        }
        return choice;
    }

}
