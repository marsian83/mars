// mars-capture: which process holds a capture's Wayland connection, told so its pid can't be a
// reused one: the pid, its start time and its parent, read while a pidfd shows it alive.
#pragma once

#include "common.hpp"

namespace mars_capture {

    struct SClientProcess {
        pid_t    pid     = 0;
        uint64_t started = 0;
        pid_t    parent  = 0;
    };

    SClientProcess processOf(wl_client* client);

}
