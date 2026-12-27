// mars-zoom: the keys that zoom the screen go on from where it is, a pinch included.
#include "common.hpp"
#include "zoom.hpp"
#include "mars_hypr/version.hpp"

#include <stdexcept>

using namespace mars_zoom;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland(PLUGIN);
    if (!HyprlandAPI::addLuaFunction(PHANDLE, LUA_NS, "zoom", luaZoom))
        throw std::runtime_error("[mars-zoom] registering hl.plugin.mars_zoom.zoom failed");

    return {PLUGIN, "the keys that zoom the screen go on from where it is", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {}
