// mars-fling2snap: the lift, a held window drawn slightly larger about the grab point with a soft shadow under it.
#include "lift.hpp"
#include "mars_hypr/motion.hpp"

#include <hyprland/src/config/shared/complex/ComplexDataTypes.hpp>
#include <hyprland/src/desktop/view/window/Window.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/event/EventBus.hpp>
#include <hyprland/src/managers/eventLoop/EventLoopManager.hpp>
#include <hyprland/src/output/Monitor.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/Renderer.hpp>
#include <hyprland/src/render/WindowRenderPresentation.hpp>
#include <hyprland/src/render/decorations/DecorationPositioner.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>
#include <hyprland/src/state/MonitorState.hpp>
#include <hyprutils/animation/Spring.hpp>
#include <hyprutils/utils/ScopeGuard.hpp>

#include <any>
#include <array>
#include <numbers>

namespace mars_fling2snap {

    namespace {

        using Modifier = std::pair<Render::SRenderModifData::eRenderModifType, std::any>;

        constexpr double      REST_OFFSET       = 0.0002;
        constexpr double      REST_SPEED        = 0.01;
        constexpr double      SMALLEST_LIFT     = 0.001;
        constexpr double      SHADOW_DROP       = 8;
        constexpr double      SHADOW_RANGE      = 24;
        constexpr float       SHADOW_PEAK       = 0.45F;
        constexpr double      DAMAGE_MARGIN     = 2;
        constexpr const char* SCALE_PASS_NAME   = "CMarsFling2SnapLiftScale";
        constexpr const char* SHADOW_PASS_NAME  = "CMarsFling2SnapLiftShadow";
        constexpr const char* RESTORE_PASS_NAME = "CMarsFling2SnapLiftRestore";

        struct SLift {
            PHLWINDOWREF window;
            Vector2D     grab        = {}; // in a window of `size`: mars-float gives one its own size back mid-drag
            Vector2D     size        = {};
            double       scale       = 1;
            double       velocity    = 0;
            double       goal        = 1;
            double       peak        = 1;
            CBox         drawn       = {};
            uint64_t     shadowFrame = 0;
        };

        struct SModifierBeforeLift {
            Render::SRenderModifData value;
            bool                     saved = false;
        };

        struct SLiftShadow {
            PHLWINDOWREF                      window;
            CBox                              box;
            Config::CGradientValueData        color;
            int                               round         = 0;
            float                             roundingPower = 2;
            int                               range         = 0;
            float                             alpha         = 0;
            Render::SWindowRenderPresentation presentation;
        };

        struct SLifting {
            std::vector<SLift>        lifts;
            Clock::time_point         stepped;
            uint64_t                  frame           = 0;
            int                       listenersActive = 0;
            int                       elementsDrawing = 0;
            SP<SModifierBeforeLift>   open;
            CHyprSignalListener       framePre;
            CHyprSignalListener       frameStage;
            UP<SEventLoopDoLaterLock> releasing;
        };

        SLifting lifting;

        template <typename Fn>
        void drawGuarded(const char* where, Fn&& fn) {
            ++lifting.elementsDrawing;
            guarded(where, fn);
            --lifting.elementsDrawing;
        }

        class CLiftScaleElement : public IPassElement {
          public:
            CLiftScaleElement(SP<SModifierBeforeLift> before, float scale, const Vector2D& pivot) : m_before(std::move(before)), m_scale(scale), m_pivot(pivot) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                drawGuarded("lift scale", [&] { liftInto(ctx.m_data.renderModif); });
                return {};
            }
            bool needsLiveBlur(Render::CRenderContext&) override {
                return false;
            }
            bool needsPrecomputeBlur(Render::CRenderContext&) override {
                return false;
            }
            bool undiscardable(Render::CRenderContext&) override {
                return true;
            }
            bool disableSimplification(Render::CRenderContext&) override {
                return true;
            }
            const char* passName() override {
                return SCALE_PASS_NAME;
            }
            ePassElementType type() override {
                return EK_CUSTOM;
            }

          private:
            SP<SModifierBeforeLift> m_before;
            float                   m_scale;
            Vector2D                m_pivot;

            void                    liftInto(Render::SRenderModifData& modif) {
                m_before->value = modif;
                m_before->saved = true;
                const std::array<Modifier, 2> LIFT = {
                    Modifier{Render::SRenderModifData::RMOD_TYPE_SCALE, m_scale},
                    Modifier{Render::SRenderModifData::RMOD_TYPE_TRANSLATE, m_pivot * (1.0 - m_scale)},
                };
                modif.modifs.insert(modif.modifs.begin(), LIFT.begin(), LIFT.end());
            }
        };

        class CLiftRestoreElement : public IPassElement {
          public:
            explicit CLiftRestoreElement(SP<SModifierBeforeLift> before) : m_before(std::move(before)) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                drawGuarded("lift restore", [&] {
                    if (m_before->saved)
                        ctx.m_data.renderModif = m_before->value;
                });
                return {};
            }
            bool needsLiveBlur(Render::CRenderContext&) override {
                return false;
            }
            bool needsPrecomputeBlur(Render::CRenderContext&) override {
                return false;
            }
            bool undiscardable(Render::CRenderContext&) override {
                return true;
            }
            const char* passName() override {
                return RESTORE_PASS_NAME;
            }
            ePassElementType type() override {
                return EK_CUSTOM;
            }

          private:
            SP<SModifierBeforeLift> m_before;
        };

        class CLiftShadowElement : public IPassElement {
          public:
            explicit CLiftShadowElement(SLiftShadow shadow) : m_shadow(std::move(shadow)) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                drawGuarded("lift shadow", [&] { drawShadow(ctx); });
                return {};
            }
            bool needsLiveBlur(Render::CRenderContext&) override {
                return false;
            }
            bool needsPrecomputeBlur(Render::CRenderContext&) override {
                return false;
            }
            const char* passName() override {
                return SHADOW_PASS_NAME;
            }
            ePassElementType type() override {
                return EK_CUSTOM;
            }

          private:
            SLiftShadow m_shadow;

            void        drawShadow(Render::CRenderContext& ctx) {
                const PHLWINDOWREF            OWNER = ctx.m_data.currentWindow;
                Hyprutils::Utils::CScopeGuard restoreOwner([&] { ctx.m_data.currentWindow = OWNER; });
                ctx.m_data.currentWindow = m_shadow.window;
                g_pHyprRenderer->disableScissor();
                g_pHyprRenderer->drawShadow(ctx, m_shadow.box, m_shadow.round, m_shadow.roundingPower, m_shadow.range, m_shadow.color, m_shadow.alpha, m_shadow.presentation);
            }
        };

        Vector2D drawnOffset(const PHLWINDOW& w) {
            const auto PRESENTATION = w->presentation().renderPresentation();
            return PRESENTATION.floatingOffset + PRESENTATION.workspaceOffset;
        }

        CBox drawnMainBox(const PHLWINDOW& w) {
            return w->getWindowMainSurfaceBox().translate(drawnOffset(w));
        }

        CBox extraShadowBox(const PHLWINDOW& w) {
            return g_pDecorationPositioner->getBoxWithIncludedDecos(w).translate(drawnOffset(w)).translate(Vector2D{0.0, SHADOW_DROP}).expand(SHADOW_RANGE);
        }

        double extraShadowRounding(const PHLWINDOW& w) {
            auto&        look = w->presentation();
            const double BASE = look.rounding();
            if (BASE <= 0)
                return 0;
            const double BORDER = look.borderSize();
            return BASE + BORDER - BORDER * (std::numbers::sqrt2 - 1) * std::max(2.0 - look.roundingPower(), 0.0);
        }

        Vector2D pivotOf(const SLift& lift, const PHLWINDOW& w) {
            const CBox MAIN = drawnMainBox(w);
            return MAIN.pos() + Vector2D{lift.grab.x * MAIN.w / lift.size.x, std::min(lift.grab.y, MAIN.h)};
        }

        CBox scaledAbout(const CBox& box, const Vector2D& pivot, double scale) {
            return {pivot + (box.pos() - pivot) * scale, box.size() * scale};
        }

        CBox boundsOf(const CBox& a, const CBox& b) {
            const double LEFT   = std::min(a.x, b.x);
            const double TOP    = std::min(a.y, b.y);
            const double RIGHT  = std::max(a.x + a.w, b.x + b.w);
            const double BOTTOM = std::max(a.y + a.h, b.y + b.h);
            return {LEFT, TOP, RIGHT - LEFT, BOTTOM - TOP};
        }

        CBox reachOf(const SLift& lift, const PHLWINDOW& w) {
            const CBox PAINTED = boundsOf(w->getFullWindowBoundingBox().translate(drawnOffset(w)), extraShadowBox(w));
            return scaledAbout(PAINTED, pivotOf(lift, w), std::max(lift.scale, 1.0)).expand(DAMAGE_MARGIN);
        }

        CBox monitorPixels(const CBox& global, const PHLMONITOR& mon) {
            return global.copy().translate(-mon->m_position).scale(mon->m_scale).round();
        }

        bool showsOn(const PHLMONITOR& mon, const CBox& global) {
            return mon && mon->m_enabled && !global.empty() && global.overlaps(mon->logicalBox());
        }

        bool holdsPivot(const PHLMONITOR& mon, const SLift& lift, const PHLWINDOW& w) {
            return mon->logicalBox().containsPoint(pivotOf(lift, w));
        }

        void damageEverywhere(const CBox& global, const PHLMONITOR& rendering) {
            for (const auto& mon : State::monitorState()->monitors()) {
                if (!showsOn(mon, global))
                    continue;
                const CBox LOCAL = monitorPixels(global, mon);
                if (mon == rendering)
                    mon->m_damage.damage(LOCAL);
                else
                    mon->addDamage(LOCAL);
            }
        }

        SLift* liftOf(const PHLWINDOW& w) {
            const auto IT = std::ranges::find_if(lifting.lifts, [&](const SLift& lift) { return lift.window.lock() == w; });
            return IT == lifting.lifts.end() ? nullptr : &*IT;
        }

        bool atRest(const SLift& lift) {
            return lift.scale == lift.goal && lift.velocity == 0;
        }

        bool settledDown(const SLift& lift) {
            return atRest(lift) && lift.scale == 1;
        }

        double shadowStrength(const SLift& lift) {
            return lift.peak > 1 ? std::clamp((lift.scale - 1) / (lift.peak - 1), 0.0, 1.0) : 0.0;
        }

        void settle(SLift& lift) {
            if (std::abs(lift.scale - lift.goal) < REST_OFFSET && std::abs(lift.velocity) < REST_SPEED) {
                lift.scale    = lift.goal;
                lift.velocity = 0;
            }
        }

        void stepSpring(SLift& lift, const Hyprutils::Animation::SSpringCurve& curve, double seconds) {
            const double SPAN     = std::max(lift.peak - 1, SMALLEST_LIFT);
            float        progress = sc<float>(1 + (lift.scale - lift.goal) / SPAN);
            float        speed    = sc<float>(lift.velocity / SPAN);
            Hyprutils::Animation::advanceSpring(progress, speed, curve, std::chrono::duration<float>(seconds));
            lift.scale    = lift.goal + (progress - 1) * SPAN;
            lift.velocity = speed * SPAN;
            settle(lift);
        }

        void advanceSprings() {
            const auto   NOW = Clock::now();
            const double MS  = msBetween(lifting.stepped, NOW);
            lifting.stepped  = NOW;
            if (MS <= 0)
                return;
            const auto CURVE = mars_hypr::springCurve(throwSpring(), 1);
            for (auto& lift : lifting.lifts) {
                if (!atRest(lift))
                    stepSpring(lift, CURVE, MS / 1000.0);
            }
        }

        void wakeClock() {
            if (std::ranges::all_of(lifting.lifts, atRest))
                lifting.stepped = Clock::now();
        }

        void moveDrawn(SLift& lift, const CBox& now, const PHLMONITOR& rendering) {
            if (now == lift.drawn)
                return;
            damageEverywhere(lift.drawn, rendering);
            damageEverywhere(now, rendering);
            lift.drawn = now;
        }

        bool stillLifted(SLift& lift, const PHLMONITOR& rendering) {
            const auto W = lift.window.lock();
            if (!W || !W->mapped() || settledDown(lift)) {
                damageEverywhere(lift.drawn, rendering);
                return false;
            }
            moveDrawn(lift, reachOf(lift, W), rendering);
            return true;
        }

        void coverWholeLiftsInPendingDamage(const PHLMONITOR& mon) {
            const CRegion PENDING = mon->m_damage.getBufferDamage(1);
            if (PENDING.empty())
                return;
            for (const auto& lift : lifting.lifts) {
                const auto W = lift.window.lock();
                if (!W || !holdsPivot(mon, lift, W))
                    continue;
                const CBox LOCAL = monitorPixels(lift.drawn, mon);
                if (!PENDING.copy().intersect(CRegion{LOCAL}).empty())
                    mon->m_damage.damage(LOCAL);
            }
        }

        void releaseListeners() {
            lifting.framePre.reset();
            lifting.frameStage.reset();
        }

        void releaseSoon() {
            if (lifting.listenersActive == 0) {
                releaseListeners();
                lifting.releasing.reset();
                return;
            }
            if (!lifting.releasing)
                lifting.releasing = g_pEventLoopManager->doLaterLock([] {
                    guarded("lift release", [] {
                        if (lifting.lifts.empty())
                            releaseListeners();
                    });
                });
        }

        void onFrameStart(const PHLMONITOR& mon) {
            if (!mon)
                return;
            advanceSprings();
            std::erase_if(lifting.lifts, [&](SLift& lift) { return !stillLifted(lift, mon); });
            coverWholeLiftsInPendingDamage(mon);
            if (lifting.lifts.empty())
                releaseSoon();
        }

        void keepFramesComing(const PHLMONITOR& mon) {
            for (const auto& lift : lifting.lifts) {
                if (!atRest(lift) && showsOn(mon, lift.drawn))
                    mon->addDamage(monitorPixels(lift.drawn, mon));
            }
        }

        bool drawsLifts(const Render::CRenderContext& ctx) {
            return ctx.m_mode == Render::RENDER_MODE_NORMAL && !ctx.m_renderingSnapshot;
        }

        Config::CGradientValueData themeShadowColor() {
            static auto PCOLOR = CConfigValue<Config::IComplexConfigValue>("decoration:shadow:color");
            return *sc<Config::CGradientValueData*>(PCOLOR.ptr());
        }

        void addExtraShadow(Render::CRenderContext& ctx, const SLift& lift, const PHLWINDOW& w, const PHLMONITOR& mon) {
            const double STRENGTH = shadowStrength(lift);
            const CBox   BOX      = monitorPixels(extraShadowBox(w), mon);
            if (STRENGTH <= 0 || BOX.w < 1 || BOX.h < 1)
                return;

            const auto PRESENTATION = w->presentation().renderPresentation();
            Render::IHyprRenderer::addPassElement(ctx,
                                                  makeUnique<CLiftShadowElement>(SLiftShadow{
                                                      .window        = w,
                                                      .box           = BOX,
                                                      .color         = themeShadowColor(),
                                                      .round         = sc<int>(std::round(extraShadowRounding(w) * mon->m_scale)),
                                                      .roundingPower = w->presentation().roundingPower(),
                                                      .range         = sc<int>(std::round(SHADOW_RANGE * mon->m_scale)),
                                                      .alpha         = sc<float>(STRENGTH * SHADOW_PEAK * PRESENTATION.alpha * PRESENTATION.fadeAlpha),
                                                      .presentation  = PRESENTATION,
                                                  }));
        }

        void onWindowStart(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            lifting.open.reset();
            const auto W    = ctx.m_data.currentWindow.lock();
            SLift*     lift = W && drawsLifts(ctx) ? liftOf(W) : nullptr;
            if (!lift || lift->scale == 1 || !holdsPivot(mon, *lift, W))
                return;

            lifting.open = makeShared<SModifierBeforeLift>();
            const Vector2D PIVOT = (pivotOf(*lift, W) - mon->m_position) * mon->m_scale;
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CLiftScaleElement>(lifting.open, sc<float>(lift->scale), PIVOT));

            if (lift->shadowFrame != lifting.frame) {
                lift->shadowFrame = lifting.frame;
                addExtraShadow(ctx, *lift, W, mon);
            }
        }

        void onWindowEnd(Render::CRenderContext& ctx) {
            if (!lifting.open)
                return;
            auto before = lifting.open;
            lifting.open.reset();
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CLiftRestoreElement>(std::move(before)));
        }

        void onStage(const Event::SRenderStageEvent& e) {
            switch (e.stage) {
                case RENDER_BEGIN: lifting.frame++; break;
                case RENDER_PRE_WINDOW:
                    if (e.context && e.monitor)
                        onWindowStart(e.context->get(), e.monitor);
                    break;
                case RENDER_POST_WINDOW:
                    if (e.context)
                        onWindowEnd(e.context->get());
                    break;
                case RENDER_POST:
                    if (e.monitor)
                        keepFramesComing(e.monitor);
                    break;
                default: break;
            }
        }

        template <typename Fn>
        void fromListener(const char* where, Fn&& fn) {
            ++lifting.listenersActive;
            guarded(where, fn);
            --lifting.listenersActive;
        }

        void listenForFrames() {
            lifting.releasing.reset();
            if (!lifting.framePre) {
                lifting.stepped  = Clock::now();
                lifting.framePre = Event::bus()->m_events.render.pre.listen([](PHLMONITOR mon) { fromListener("lift frame", [&] { onFrameStart(mon); }); });
            }
            if (!lifting.frameStage)
                lifting.frameStage = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) { fromListener("lift drawing", [&] { onStage(e); }); });
        }

        void dropQueuedElements() {
            if (!g_pHyprRenderer)
                return;
            auto& ctx = g_pHyprRenderer->context();
            for (const char* name : {SCALE_PASS_NAME, SHADOW_PASS_NAME, RESTORE_PASS_NAME}) {
                ctx.m_pass.removeAllOfType(name);
                if (ctx.m_currentPass)
                    ctx.m_currentPass->removeAllOfType(name);
            }
        }

    }

    void liftBegin(const PHLWINDOW& w, const Vector2D& grabGlobal) {
        if (!w || mars_hypr::reducedMotion())
            return;
        const CBox MAIN = drawnMainBox(w);
        if (MAIN.w < 1 || MAIN.h < 1)
            return;

        wakeClock();
        SLift* lift = liftOf(w);
        if (!lift) {
            lifting.lifts.push_back(SLift{.window = w});
            lift = &lifting.lifts.back();
        }
        lift->grab = (grabGlobal - MAIN.pos()).clamp({0, 0}, MAIN.size());
        lift->size = MAIN.size();
        lift->peak = std::max(sc<double>(cfg.lift->value()), 1.0);
        lift->goal = lift->peak;
        if (lift->drawn.empty())
            lift->drawn = reachOf(*lift, w);

        listenForFrames();
        damageEverywhere(lift->drawn, nullptr);
    }

    void liftEnd(const PHLWINDOW& w) {
        SLift* lift = w ? liftOf(w) : nullptr;
        if (!lift)
            return;
        wakeClock();
        lift->goal = 1;
        damageEverywhere(lift->drawn, nullptr);
    }

    void liftForget(const PHLWINDOW& w) {
        std::erase_if(lifting.lifts, [&](const SLift& lift) {
            const auto MINE = lift.window.lock();
            if (MINE && MINE != w)
                return false;
            damageEverywhere(lift.drawn, nullptr);
            return true;
        });
        if (lifting.lifts.empty())
            releaseSoon();
    }

    void liftShutdown() {
        for (const auto& lift : lifting.lifts)
            damageEverywhere(lift.drawn, nullptr);
        lifting.lifts.clear();
        lifting.open.reset();
        releaseSoon();
        if (lifting.elementsDrawing == 0)
            dropQueuedElements();
    }

}
