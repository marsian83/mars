// mars-press: clicking a window presses it in a little.
//
// On a left/right click we remember the window and where on it the click
// landed. For the next ~0.3s, right after Hyprland draws that window into the
// frame, a custom pass element copies the frame and redraws just the circle
// under the click through a small shader that bends the content inward, then
// eases it back out. Only pixels inside that circle (and inside the window)
// are rewritten, so blur, opacity and everything else stay exactly as
// Hyprland drew them.
//
// Cost model:
//   idle     listeners on mouse buttons and touch-down, nothing per frame, no timers
//   pressing a render-stage listener; each finished frame damages the dent's
//            box, which makes Hyprland schedule exactly one more frame (vsync-
//            paced, no timer); per frame two scissored draws over the dent box
//
// (v1 used Hyprland's window transformers instead. That path re-blurs the
// whole screen while active, which visibly darkened everything by ~4%.)

#include "common.hpp"
#include "dent.hpp"
#include "input.hpp"
#include "press.hpp"
#include "shader.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

using namespace mars_press;

// ---------------------------------------------------------------- plugin

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland("mars-press");

    using namespace Config::Values;
    cfg.enabled        = makeShared<CBoolValue>("plugin:mars_press:enabled", "dent windows on click", true);
    cfg.rightClick     = makeShared<CBoolValue>("plugin:mars_press:right_click", "also on right click", true);
    cfg.touch          = makeShared<CBoolValue>("plugin:mars_press:touch", "also on touchscreen taps", true);
    cfg.skipFullscreen = makeShared<CBoolValue>("plugin:mars_press:skip_fullscreen", "leave fullscreen windows alone", true);
    cfg.dent           = makeShared<CFloatValue>("plugin:mars_press:dent", "how deep the dent is", 0.06F, SFloatValueOptions{.min = 0.F, .max = 0.5F});
    cfg.radius         = makeShared<CFloatValue>("plugin:mars_press:radius", "dent radius in px", 160.F, SFloatValueOptions{.min = 10.F, .max = 2000.F});
    cfg.shade          = makeShared<CFloatValue>("plugin:mars_press:shade", "darkening in the dent", 0.F, SFloatValueOptions{.min = 0.F, .max = 1.F});
    cfg.speed          = makeShared<CFloatValue>("plugin:mars_press:speed", "animation speed multiplier", 1.F, SFloatValueOptions{.min = 0.1F, .max = 5.F});
    cfg.debugHold      = makeShared<CFloatValue>("plugin:mars_press:debug_hold", "non-zero freezes the effect at this strength", 0.F, SFloatValueOptions{.min = 0.F, .max = 1.F});
    for (const auto& v : std::initializer_list<SP<IValue>>{cfg.enabled, cfg.rightClick, cfg.touch, cfg.skipFullscreen, cfg.dent, cfg.radius, cfg.shade, cfg.speed, cfg.debugHold})
        HyprlandAPI::addConfigValueV2(PHANDLE, v);
    mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_press:reduced_motion");

    // `hyprctl eval 'hl.plugin.mars_press.poke()'`: press the window under the cursor, as if clicked
    HyprlandAPI::addLuaFunction(PHANDLE, "mars_press", "poke", [](lua_State*) -> int {
        Vector2D   mouse;
        if (const auto W = windowUnderCursor(mouse))
            startPress(W, mouse);
        return 0;
    });

    g_buttonListener = Event::bus()->m_events.input.mouse.button.listen([](const IPointer::SButtonEvent& e, Event::SCallbackInfo&) { onButton(e); });
#ifdef MARS_HL057
    g_touchListener = Event::bus()->m_events.input.touch.down.listen([](const ITouch::SDownEvent& e, Event::SCallbackInfo&) { onTouchDown(e); });
#endif

    return {"mars-press", "windows dent in a little where you click", "marsian", "0.4"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_buttonListener.reset();
    g_touchListener.reset();
    g_stageListener.reset();
    g_unsubscribe.reset(); // cancel a pending deferred call into code that's about to be unmapped
    HyprlandAPI::removeLuaFunction(PHANDLE, "mars_press", "poke");

    // The render pass is only cleared when the *next* frame begins, so the last
    // frame's dent elements are still in it. Their code is about to be unmapped;
    // destroying them later would crash Hyprland.
    renderPass().removeAllOfType(DENT_PASS_NAME);

    for (auto const& p : g_presses)
        damageDent(p); // repaint any dent still on screen
    g_presses.clear();

    if (g_shader) {
        g_pHyprOpenGL->makeEGLCurrent();
        g_shader->destroy();
        g_shader.reset();
    }
}

