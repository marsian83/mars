// The state machine: each workspace is Tiled or Floating, and moves between the two in transition().
#pragma once
#include "common.hpp"
#include "mars_hypr/floating_workspaces.hpp"

namespace mars_float {

    enum class eMode : uint8_t {
        TILED,
        FLOATING,
    };

    struct SWorkspaceMode {
        PHLWORKSPACEREF workspace;
        eMode           mode = eMode::TILED;
    };

    inline std::vector<SWorkspaceMode>     g_modes;
    inline mars_hypr::SFloatingWorkspaces g_floating;

    eMode modeOf(const PHLWORKSPACE& ws);
    void  transition(const PHLWORKSPACE& ws, eMode wanted);
    void  followChoice(const PHLWORKSPACE& ws);
    void  followChoiceEverywhere();
    bool  onFloatingWorkspace(const PHLWINDOW& w);
    void  leaveEverywhere();
    void  forgetWorkspace(const PHLWORKSPACEREF& ws);

}
