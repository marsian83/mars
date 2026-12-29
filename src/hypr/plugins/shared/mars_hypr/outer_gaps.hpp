// mars_hypr: the gap a workspace keeps between its windows and the edge of the usable area: its own rule's, else general:gaps_out.
#pragma once

#include <hyprland/src/includes.hpp>
#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/shared/complex/ComplexDataTypes.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRule.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRuleManager.hpp>
#include <hyprland/src/workspace/HLWorkspace.hpp>

#pragma GCC visibility push(hidden)

namespace mars_hypr {

    inline Config::CCssGapData outerGaps(const PHLWORKSPACE& ws) {
        static auto PGAPSOUT = CConfigValue<Config::IComplexConfigValue>("general:gaps_out");
        const auto  GENERAL  = *sc<Config::CCssGapData*>(PGAPSOUT.ptr());
        if (!ws)
            return GENERAL;
        const auto RULE = Config::workspaceRuleMgr()->getWorkspaceRuleFor(ws);
        return RULE && RULE->m_gapsOut ? *RULE->m_gapsOut : GENERAL;
    }

}

#pragma GCC visibility pop
