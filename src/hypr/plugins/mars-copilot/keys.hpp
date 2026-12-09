// mars-copilot: the key path. Two hooks hide the sequence from Hyprland, and the chosen keys are
// delivered in its place, as if the keyboard had sent them.
#pragma once

#include "common.hpp"
#include "sequence.hpp"

#include <optional>
#include <string>

namespace mars_copilot {

    // finds both functions and hooks them once (throws when it can't), then leaves them out
    void createHooks();
    // the recorded keyboard's sequence rewritten by `setup` from now on (hooks in), or, with none,
    // not at all (held keys flushed, its keys let go, hooks out); false when hooking failed
    bool rewrite(const std::string& device, std::optional<SSetup> setup);
    bool rewriting();
    // PLUGIN_EXIT and a failed load: rewriting stopped, then the hooks removed
    void removeHooks();

}
