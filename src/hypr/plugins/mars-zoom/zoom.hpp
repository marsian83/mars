// mars-zoom: hl.plugin.mars_zoom.zoom("in" | "out" | "off"): in and out for the screen the
// pointer is on, answering with its new level, off for every screen.
#pragma once

#include "common.hpp"

namespace mars_zoom {

    int luaZoom(lua_State* L);

}
