// mars-capture: the screen captures under way, each with the process that asked for it.
#pragma once

#include "client_process.hpp"
#include "common.hpp"

namespace mars_capture {

    struct SCapture {
        uint64_t                             id = 0;
        WP<Screenshare::CScreenshareSession> session;
        SClientProcess                       process;
        std::string                          kind;
        std::string                          target;
    };

    struct SCaptures {
        std::vector<SCapture> live;
        uint64_t              nextId = 1;
        SP<CEventLoopTimer>   waitingCheck;
        CHyprSignalListener   stateListener;
    };

    inline SCaptures g_captures;

    void        followSessions();
    std::string liveLines();
    bool        stopCapture(uint64_t id);
    void        stopFollowing();

}
