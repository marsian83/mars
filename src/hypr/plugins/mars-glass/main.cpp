// mars-glass: plugin entry. Options, the Lua table, the hooks and the shader, in and out.
#include "common.hpp"
#include "hooks.hpp"
#include "lens.hpp"
#include "look.hpp"
#include "mars_hypr/version.hpp"
#include "mars_hypr/status.hpp"

using namespace mars_glass;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

namespace {

    bool g_luaIn = false;

    // undoes whatever PLUGIN_INIT got done, for PLUGIN_EXIT and for a failed load: no refresh can hook
    // back in, then unhooked before anything is freed, so no draw can reach the shader after this
    void teardown() {
        g_optionsListener.reset();
        removeHooks();
        if (g_luaIn)
            HyprlandAPI::removeLuaFunction(PHANDLE, "mars_glass", "look");
        g_luaIn = false;

        Render::GL::g_pHyprOpenGL->makeEGLCurrent();
        destroyShader();
    }

} // namespace

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland(PLUGIN);
    mars_hypr::status::add(PHANDLE, PLUGIN, luaStatus);

    try {
        // compiled first, not in the middle of a frame; without the lens the load fails, so no option
        // exists, status() is gone and window-choices.lua leaves the darkening to Hyprland's blur
        Render::GL::g_pHyprOpenGL->makeEGLCurrent();
        if (!compileShader())
            throw std::runtime_error("[mars-glass] the lens shader failed to compile, see the Hyprland log");

        registerOptions();
        createHooks();

        if (!HyprlandAPI::addLuaFunction(PHANDLE, "mars_glass", "look", luaLook))
            throw std::runtime_error("[mars-glass] registering hl.plugin.mars_glass.look failed");
        g_luaIn = true;

        // options change on a reload and on every hl.config at run time (hyprctl eval); both end in a props refresh, between frames
        g_optionsListener = Event::bus()->m_events.config.props_refreshed.listen([](const bool) { syncHooks(); });
    } catch (...) {
        teardown();
        throw;
    }

    return {PLUGIN, "draws blurred backdrops as lens glass: bent edges, a squeezed range, a rim light", "marsian", "0.2"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    teardown();
}
