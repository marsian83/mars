// mars-scanout: a fullscreen app's frame that its screen has refused once is not offered to it again.
#include <hyprland/src/includes.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/plugins/HookSystem.hpp>
#include <hyprland/src/plugins/PluginAPI.hpp>
#include <hyprland/src/protocols/core/Compositor.hpp>

#include <aquamarine/backend/DRM.hpp>

#include "mars_hypr/hooks.hpp"
#include "mars_hypr/version.hpp"

namespace mars_scanout {

    constexpr const char* PLUGIN = "mars-scanout";

    inline CFunctionHook* g_attemptHook = nullptr;

    using AttemptDirectScanout = bool (*)(Monitor::CMonitor*);

    bool refusedBefore(const Monitor::CMonitor& monitor) {
        const auto WINDOW = monitor.m_solitaryClient.lock();
        if (!WINDOW)
            return false;
        const auto SURFACE = WINDOW->getSolitaryResource();
        if (!SURFACE || !SURFACE->m_current.buffer)
            return false;
        return SURFACE->m_current.buffer->attachments.has<Aquamarine::CDRMBufferUnimportable>();
    }

    bool attemptDirectScanout(Monitor::CMonitor* monitor) {
        if (refusedBefore(*monitor))
            return false;
        return reinterpret_cast<AttemptDirectScanout>(g_attemptHook->m_original)(monitor);
    }

}

using namespace mars_scanout;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    mars_hypr::requireSameHyprland(PLUGIN);
    g_attemptHook = mars_hypr::hookOrThrow(handle, PLUGIN, "attemptDirectScanout", "Monitor::CMonitor::attemptDirectScanout()",
                                           reinterpret_cast<void*>(&attemptDirectScanout));

    return {PLUGIN, "a fullscreen app's frame its screen has refused is not offered to it again", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {}
