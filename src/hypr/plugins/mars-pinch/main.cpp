// mars-pinch: pinch four or five fingers in and the desktop shrinks into the workspace overview, spread them on a card to go back in.
#include "common.hpp"
#include "draw.hpp"
#include "gesture.hpp"
#include "state.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

namespace mars_pinch {

    CHyprSignalListener g_beginListener;
    CHyprSignalListener g_updateListener;
    CHyprSignalListener g_endListener;

    void disableAfterError(const char* where, const char* what) noexcept {
        mars_hypr::turnOffAfterError(PHANDLE, PLUGIN_NAME, g_broken, where, what, dropGesture);
    }

}

using namespace mars_pinch;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland(PLUGIN_NAME);

    using namespace Config::Values;
    cfg.enabled = makeShared<CBoolValue>("plugin:mars_pinch:enabled", "a four- or five-finger pinch shrinks the desktop into the overview", true);
    cfg.reach   = makeShared<CFloatValue>("plugin:mars_pinch:reach", "how far the pinch scale falls for the whole zoom", 0.45F, SFloatValueOptions{.min = 0.1F, .max = 1.F});
    cfg.dim     = makeShared<CColorValue>("plugin:mars_pinch:dim", "the backdrop's colour over the blurred desktop, the theme's background", 0x8C1E1E2E);
    for (const auto& v : std::initializer_list<SP<IValue>>{cfg.enabled, cfg.reach, cfg.dim})
        HyprlandAPI::addConfigValueV2(PHANDLE, v);
    mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_pinch:reduced_motion");

    g_mirrorHook = mars_hypr::hookOrThrow(PHANDLE, PLUGIN_NAME, "saveBufferForMirror", "Render::GL::CHyprOpenGLImpl::saveBufferForMirror(", rc<void*>(&onSaveBufferForMirror));

    openState();
    initGesture();

    auto& pinchEvents = Event::bus()->m_events.gesture.pinch;
    g_beginListener   = pinchEvents.begin.listen([](IPointer::SPinchBeginEvent e, Event::SCallbackInfo& info) { onPinchBegin(e, info); });
    g_updateListener  = pinchEvents.update.listen([](IPointer::SPinchUpdateEvent e, Event::SCallbackInfo& info) { onPinchUpdate(e, info); });
    g_endListener     = pinchEvents.end.listen([](IPointer::SPinchEndEvent e, Event::SCallbackInfo& info) { onPinchEnd(e, info); });

    return {PLUGIN_NAME, "pinch four or five fingers in and the desktop shrinks into the workspace overview", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_beginListener.reset();
    g_updateListener.reset();
    g_endListener.reset();
    try {
        exitDraw();
    } catch (...) {}
    try {
        exitGesture();
    } catch (...) {}
    try {
        closeState();
    } catch (...) {}
}
