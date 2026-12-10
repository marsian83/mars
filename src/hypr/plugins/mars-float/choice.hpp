// Which workspaces float: the `workspaces` option read as nothing, every workspace, or a list of names.
#pragma once
#include "common.hpp"

namespace mars_float {

    struct SChoice {
        bool                     every = false;
        std::vector<std::string> names;

        bool                     none() const;
        bool                     floats(const PHLWORKSPACE& ws) const;
    };

    SChoice readChoice(const std::string& text);

    inline SChoice g_choice;

}
