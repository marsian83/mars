// mars-copilot: hl.plugin.mars_copilot.set{...} and status().
#pragma once

#include "common.hpp"

namespace mars_copilot {

    int luaSet(lua_State* L);
    int luaStatus(lua_State* L);

}
