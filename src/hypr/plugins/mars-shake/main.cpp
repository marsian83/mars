// mars-shake: shake the pointer and the cursor grows so you can find it, then settles back.
#include "common.hpp"
#include "detect.hpp"
#include "grow.hpp"
#include "look.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/version.hpp"

namespace mars_shake {
    using SLastInputMouse = mars_hypr::SPrivate<struct LastInputMouse, bool CInputManager::*>;
}

template struct mars_hypr::SReach<mars_shake::SLastInputMouse, &CInputManager::m_lastInputMouse>;

namespace mars_shake {

    using RenderSoftwareCursors = void (*)(Pointer::CPointerManager*, Render::CRenderContext&, PHLMONITOR, const Time::steady_tp&, CRegion&, std::optional<Vector2D>, bool,
                                           bool);

    CFunctionHook*      g_renderHook = nullptr;
    CShakeDetector      g_detector;
    CHyprSignalListener g_moveListener;
    CHyprSignalListener g_buttonListener;

    void disableAfterError(const char* where, const char* what) noexcept {
        mars_hypr::turnOffAfterError(PHANDLE, "mars-shake", g_broken, where, what, stopNow);
    }

    bool movedByHand() {
        return g_pInputManager.get()->*reach(SLastInputMouse{});
    }

    void onMove(const Vector2D& pos) {
        if (!cfg.enabled->value()) {
            if (growing())
                stopNow();
            return;
        }
        if (!movedByHand()) {
            g_detector.reset();
            return;
        }
        g_detector.setEngaged(growing());
        const auto VERDICT = g_detector.feed(pos, Clock::now());
        if (VERDICT.kind == eVerdict::WARMING)
            onWarming();
        else if (VERDICT.kind == eVerdict::SHAKE)
            onShake(VERDICT.strength);
        else if (VERDICT.kind == eVerdict::SWAY)
            onSway();
    }

    void drawGrown(Pointer::CPointerManager* self, Render::CRenderContext& ctx, const PHLMONITOR& mon, const Time::steady_tp& now) {
        if (const auto PLACED = placeCursor(mon, cursorScale()); PLACED && PLACED->box.overlaps(CBox{{}, mon->m_size})) {
            CTexPassElement::SRenderData data;
            data.tex = PLACED->texture;
            data.box = PLACED->box.copy().scale(mon->m_scale);
            if (cursorScale() == 1)
                data.box.round();
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CTexPassElement>(std::move(data)));
        }

        const auto& IMAGE = self->currentCursorImage();
        if (IMAGE.surface && IMAGE.surface->resource() && !ctx.m_blockSurfaceFeedback)
            IMAGE.surface->resource()->frame(now);
    }

    void onRenderSoftwareCursors(Pointer::CPointerManager* self, Render::CRenderContext& ctx, PHLMONITOR mon, const Time::steady_tp& now, CRegion& damage,
                                 std::optional<Vector2D> overridePos, bool screencopy, bool forceRender) {
        if (!g_broken && mon && !screencopy && !overridePos && drawsOn(mon) && guarded("drawing", [&] { drawGrown(self, ctx, mon, now); }))
            return;
        reinterpret_cast<RenderSoftwareCursors>(g_renderHook->m_original)(self, ctx, mon, now, damage, overridePos, screencopy, forceRender);
    }

}

using namespace mars_shake;

APICALL EXPORT std::string PLUGIN_API_VERSION() {
    return HYPRLAND_API_VERSION;
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE handle) {
    PHANDLE = handle;

    mars_hypr::requireSameHyprland("mars-shake");

    using namespace Config::Values;
    cfg.enabled        = makeShared<CBoolValue>("plugin:mars_shake:enabled", "shaking the pointer makes the cursor grow", true);
    cfg.skipFullscreen = makeShared<CBoolValue>("plugin:mars_shake:skip_fullscreen", "never grow over a fullscreen window (games, videos)", true);
    cfg.maxScale       = makeShared<CFloatValue>("plugin:mars_shake:max_scale", "the largest the cursor grows, times its size", 4.F, SFloatValueOptions{.min = 1.5F, .max = 8.F});
    cfg.hold           = makeShared<CFloatValue>("plugin:mars_shake:hold", "seconds the cursor stays big after the shaking stops", 0.7F, SFloatValueOptions{.min = 0.F, .max = 5.F});
    for (const auto& v : std::initializer_list<SP<IValue>>{cfg.enabled, cfg.skipFullscreen, cfg.maxScale, cfg.hold})
        HyprlandAPI::addConfigValueV2(PHANDLE, v);
    mars_hypr::addReducedMotion(PHANDLE, "plugin:mars_shake:reduced_motion");

    g_renderHook = mars_hypr::hookOrThrow(PHANDLE, "mars-shake", "renderSoftwareCursorsFor", "Pointer::CPointerManager::renderSoftwareCursorsFor(", rc<void*>(&onRenderSoftwareCursors));

    initGrow();

    g_moveListener = Event::bus()->m_events.input.mouse.move.listen([](Vector2D pos, Event::SCallbackInfo&) {
        if (!g_broken)
            guarded("pointer motion", [&] { onMove(pos); });
    });

    g_buttonListener = Event::bus()->m_events.input.mouse.button.listen([](IPointer::SButtonEvent e, Event::SCallbackInfo&) {
        if (g_broken || e.state != WL_POINTER_BUTTON_STATE_PRESSED)
            return;
        guarded("click", [] {
            g_detector.reset();
            onClick();
        });
    });

    return {"mars-shake", "shake the pointer and the cursor grows so you can find it", "marsian", "0.1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    g_moveListener.reset();
    g_buttonListener.reset();
    try {
        exitGrow();
        releaseLook();
    } catch (...) {}
}
