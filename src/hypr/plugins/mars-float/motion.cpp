#include "motion.hpp"
#include "listen.hpp"
#include "minimize.hpp"
#include "mars_hypr/reach.hpp"
#include "mars_hypr/icon_rect.hpp"
#include "mars_hypr/spring.hpp"

#include <hyprland/src/animation/AnimationManager.hpp>
#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/shared/animation/AnimationTree.hpp>
#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/render/Context.hpp>
#include <hyprland/src/render/WindowRenderPresentation.hpp>
#include <hyprland/src/render/pass/PassElement.hpp>
#include <hyprland/src/state/MonitorState.hpp>
#include <hyprutils/animation/AnimatedVariable.hpp>
#include <hyprutils/animation/AnimationConfig.hpp>
#include <hyprutils/animation/Spring.hpp>

#include <any>
#include <array>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <format>
#include <unordered_map>

namespace mars_float {
#include "feels.hpp"
    using Hyprutils::Animation::CBaseAnimatedVariable;
    using SEndCallback = mars_hypr::SPrivate<struct EndCallback, CBaseAnimatedVariable::CallbackFun CBaseAnimatedVariable::*>;
}

template struct mars_hypr::SReach<mars_float::SEndCallback, &Hyprutils::Animation::CBaseAnimatedVariable::m_fEndCallback>;

namespace mars_float {

    namespace {

        using Hyprutils::Animation::SAnimationPropertyConfig;
        using Modifier = std::pair<Render::SRenderModifData::eRenderModifType, std::any>;

        using Clock = std::chrono::steady_clock;

        constexpr double      PLAIN_SCALE       = 0.85;
        constexpr double      OVERSHOOT         = 0.03;
        constexpr double      DAMAGE_MARGIN     = 2;
        constexpr double      ALPHA_STEPS       = 255;
        constexpr double      REST_PROGRESS     = 0.0005;
        constexpr double      REST_SPEED        = 0.01;
        constexpr float       SETTLED           = 0.001F;
        constexpr const char* LEAVE_SPRING      = "mars_float_leave";
        constexpr const char* ARRIVE_SPRING     = "mars_float_arrive";
        constexpr const char* SCALE_PASS_NAME   = "CMarsFloatMinimizeScale";
        constexpr const char* RESTORE_PASS_NAME = "CMarsFloatMinimizeRestore";

        const auto            MINIMIZING = sc<Desktop::View::eFocusBlockReason>(1U << 7);

        enum class eWay : uint8_t {
            LEAVING,
            ARRIVING,
        };

        struct SMotionEnded {
            void operator()(WP<CBaseAnimatedVariable> var) const;
        };

        struct SPose {
            double scale  = 1;
            double travel = 0;
        };

        struct SEnd {
            Vector2D centre;
            double   scale = 1;
        };

        struct SMap {
            double   scale = 1;
            Vector2D shift;
        };

        struct SMotion {
            PHLWINDOWREF                       window;
            SP<SAnimationPropertyConfig>       config;
            eWay                               way      = eWay::LEAVING;
            double                             progress = 0;
            double                             speed    = 0;
            Hyprutils::Animation::SSpringCurve pose;
            std::optional<CBox>                target;
            std::optional<SMap>                map;
            CBox                               drawn;
            bool                               lost = false;
        };

        struct SModifierBefore {
            Render::SRenderModifData value;
            bool                     saved = false;
        };

        struct SMoving {
            std::vector<SMotion>                motions;
            std::unordered_map<uintptr_t, CBox> targets;
            int                                 listenersActive = 0;
            int                                 elementsDrawing = 0;
            SP<SModifierBefore>                 open;
            CHyprSignalListener                 framePre;
            CHyprSignalListener                 frameStage;
            SP<CEventLoopTimer>                 sweep;
            Clock::time_point                   stepped;
        };

        SMoving moving;

        template <typename Fn>
        void drawGuarded(const char* where, Fn&& fn) {
            ++moving.elementsDrawing;
            guarded(where, fn);
            --moving.elementsDrawing;
        }

        class CMotionScaleElement : public IPassElement {
          public:
            CMotionScaleElement(SP<SModifierBefore> before, float scale, const Vector2D& shift) : m_before(std::move(before)), m_scale(scale), m_shift(shift) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                drawGuarded("drawing the minimize motion", [&] { moveInto(ctx.m_data.renderModif); });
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
            SP<SModifierBefore> m_before;
            float               m_scale;
            Vector2D            m_shift;

            void                moveInto(Render::SRenderModifData& modif) {
                m_before->value = modif;
                m_before->saved = true;
                const std::array<Modifier, 2> MOVE = {
                    Modifier{Render::SRenderModifData::RMOD_TYPE_SCALE, m_scale},
                    Modifier{Render::SRenderModifData::RMOD_TYPE_TRANSLATE, m_shift},
                };
                modif.modifs.insert(modif.modifs.begin(), MOVE.begin(), MOVE.end());
            }
        };

        class CMotionRestoreElement : public IPassElement {
          public:
            explicit CMotionRestoreElement(SP<SModifierBefore> before) : m_before(std::move(before)) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                drawGuarded("ending the minimize motion's drawing", [&] {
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
            SP<SModifierBefore> m_before;
        };

        PHLANIMVAR<float>& fadeOf(const PHLWINDOW& w) {
            return w->presentation().alpha(Desktop::View::WINDOW_ALPHA_FADE);
        }

        bool endsWithUs(CBaseAnimatedVariable* var) {
            return (var->*reach(SEndCallback{})).target<SMotionEnded>() != nullptr;
        }

        bool owns(const SMotion& m, const PHLWINDOW& w) {
            return m.config && fadeOf(w)->getConfig().lock() == m.config;
        }

        std::vector<SMotion>::iterator findMotion(const PHLWINDOW& w) {
            return std::ranges::find_if(moving.motions, [&](const SMotion& m) { return m.window.lock() == w; });
        }

        SMotion* motionOf(const PHLWINDOW& w) {
            const auto IT = findMotion(w);
            return IT == moving.motions.end() ? nullptr : &*IT;
        }

        Vector2D drawnOffset(const PHLWINDOW& w) {
            const auto PRESENTATION = w->presentation().renderPresentation();
            return PRESENTATION.floatingOffset + PRESENTATION.workspaceOffset;
        }

        CBox mainBox(const PHLWINDOW& w) {
            return w->getWindowMainSurfaceBox().translate(drawnOffset(w));
        }

        CBox fullBox(const PHLWINDOW& w) {
            return w->getFullWindowBoundingBox().translate(drawnOffset(w));
        }

        std::optional<CBox> targetOf(const PHLWINDOW& w) {
            const auto IT = moving.targets.find(rc<uintptr_t>(w.get()));
            if (IT == moving.targets.end())
                return std::nullopt;
            return IT->second;
        }

        void followTarget(SMotion& m, const PHLWINDOW& w) {
            if (const auto TARGET = targetOf(w))
                m.target = TARGET;
        }

        SEnd endOf(const SMotion& m, const PHLWINDOW& w, const CBox& main) {
            const Vector2D CENTRE = main.middle();
            if (m.target)
                return {.centre = m.target->middle(), .scale = std::min({m.target->w / main.w, m.target->h / main.h, 1.0})};
            const auto MONITOR = w->m_monitor.lock();
            if (!MONITOR)
                return {.centre = CENTRE, .scale = PLAIN_SCALE};
            const CBox     AREA  = MONITOR->logicalBox();
            const Vector2D PIVOT = {AREA.x + AREA.w / 2, AREA.y + AREA.h};
            return {.centre = PIVOT + (CENTRE - PIVOT) * PLAIN_SCALE, .scale = PLAIN_SCALE};
        }

        double goalOf(const SMotion& m) {
            return m.way == eWay::LEAVING ? 1 : 0;
        }

        bool atRest(const SMotion& m) {
            return m.progress == goalOf(m) && m.speed == 0;
        }

        void stepPose(SMotion& m, double seconds) {
            if (atRest(m))
                return;
            const double GOAL  = goalOf(m);
            float        value = sc<float>(1 + m.progress - GOAL);
            float        speed = sc<float>(m.speed);
            Hyprutils::Animation::advanceSpring(value, speed, m.pose, std::chrono::duration<float>(seconds));
            m.progress = GOAL + value - 1;
            m.speed    = speed;
            if (std::abs(m.progress - GOAL) < REST_PROGRESS && std::abs(m.speed) < REST_SPEED) {
                m.progress = GOAL;
                m.speed    = 0;
            }
        }

        void advancePoses() {
            const auto   NOW     = Clock::now();
            const double SECONDS = std::chrono::duration<double>(NOW - moving.stepped).count();
            moving.stepped       = NOW;
            if (SECONDS <= 0)
                return;
            for (auto& m : moving.motions)
                stepPose(m, SECONDS);
        }

        void wakeClock() {
            if (std::ranges::all_of(moving.motions, atRest))
                moving.stepped = Clock::now();
        }

        SPose poseOf(const SMotion& m, const SEnd& end) {
            return {.scale = 1 + (end.scale - 1) * m.progress, .travel = std::clamp(m.progress, 0.0, 1.0)};
        }

        mars_hypr::SSpring leaveShape() {
            return mars_hypr::springOf(FEEL_LEAVE.response, FEEL_LEAVE.damping);
        }

        mars_hypr::SSpring arriveShape(double scaleSpan) {
            const double DAMPING = scaleSpan > 0 ? mars_hypr::dampingForOvershoot(OVERSHOOT / scaleSpan) : FEEL_ENTER.damping;
            return mars_hypr::springOf(FEEL_ENTER.response, DAMPING);
        }

        SMap mapOf(const CBox& main, const SEnd& end, const SPose& pose) {
            const Vector2D MIDDLE = main.middle();
            const Vector2D CENTRE = MIDDLE + (end.centre - MIDDLE) * pose.travel;
            return {.scale = pose.scale, .shift = CENTRE - MIDDLE * pose.scale};
        }

        CBox mapped(const CBox& box, const SMap& map) {
            return {box.pos() * map.scale + map.shift, box.size() * map.scale};
        }

        CBox monitorPixels(const CBox& global, const PHLMONITOR& mon) {
            return global.copy().translate(-mon->m_position).scale(mon->m_scale).round();
        }

        bool showsOn(const PHLMONITOR& mon, const CBox& global) {
            return mon && mon->m_enabled && !global.empty() && global.overlaps(mon->logicalBox());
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

        void place(SMotion& m, const PHLWINDOW& w, const PHLMONITOR& rendering) {
            followTarget(m, w);
            const CBox MAIN = mainBox(w);
            if (MAIN.w < 1 || MAIN.h < 1) {
                m.map.reset();
                return;
            }
            const SEnd  END  = endOf(m, w, MAIN);
            const SPose POSE = poseOf(m, END);
            const SMap  MAP  = mapOf(MAIN, END, POSE);
            if (POSE.scale == 1 && POSE.travel == 0)
                m.map.reset();
            else
                m.map = MAP;
            const CBox REACH = mapped(fullBox(w), MAP).expand(DAMAGE_MARGIN);
            if (REACH == m.drawn)
                return;
            damageEverywhere(m.drawn, rendering);
            damageEverywhere(REACH, rendering);
            m.drawn = REACH;
        }

        void forget(const SMotion& m, bool fullAlpha) {
            damageEverywhere(m.drawn, nullptr);
            const auto W = m.window.lock();
            if (!W)
                return;
            auto& var = fadeOf(W);
            if (endsWithUs(var.get()))
                var->setCallbackOnEnd(nullptr);
            if (owns(m, W))
                var->setConfig(Config::animationTree()->getAnimationPropertyConfig("fadeIn"));
            if (fullAlpha)
                var->setValueAndWarp(1.F);
            if (W->isInputBlockedReasonAnyOf(MINIMIZING))
                W->setInputBlocked(MINIMIZING, false);
        }

        void releaseListeners() {
            moving.framePre.reset();
            moving.frameStage.reset();
            if (moving.sweep && g_pEventLoopManager)
                g_pEventLoopManager->removeTimer(moving.sweep);
            moving.sweep.reset();
        }

        void releaseSoon() {
            if (!moving.motions.empty())
                return;
            if (moving.listenersActive == 0)
                releaseListeners();
            else if (moving.sweep)
                moving.sweep->updateTimeout(std::chrono::milliseconds(0));
        }

        void dropQueuedElements() {
            if (!g_pHyprRenderer)
                return;
            auto& ctx = g_pHyprRenderer->context();
            for (const char* name : {SCALE_PASS_NAME, RESTORE_PASS_NAME}) {
                ctx.m_pass.removeAllOfType(name);
                if (ctx.m_currentPass)
                    ctx.m_currentPass->removeAllOfType(name);
            }
        }

        bool stillMoving(SMotion& m, const PHLMONITOR& mon) {
            const auto W = m.window.lock();
            if (!W || !W->mapped()) {
                forget(m, false);
                return false;
            }
            if (owns(m, W)) {
                if (m.way == eWay::ARRIVING && atRest(m) && !fadeOf(W)->isBeingAnimated()) {
                    forget(m, false);
                    return false;
                }
                place(m, W, mon);
                return true;
            }
            if (m.way == eWay::ARRIVING) {
                forget(m, false);
                return false;
            }
            m.map.reset();
            m.progress = 1;
            m.speed    = 0;
            if (!m.lost) {
                m.lost = true;
                damageEverywhere(m.drawn, mon);
                later(W, eLater::LEFT);
            }
            return true;
        }

        void onFrameStart(const PHLMONITOR& mon) {
            if (!mon)
                return;
            advancePoses();
            std::erase_if(moving.motions, [&](SMotion& m) { return !stillMoving(m, mon); });
            releaseSoon();
        }

        bool drawsMotion(const Render::CRenderContext& ctx) {
            return ctx.m_mode == Render::RENDER_MODE_NORMAL && !ctx.m_renderingSnapshot;
        }

        void onWindowStart(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            moving.open.reset();
            const auto     W = ctx.m_data.currentWindow.lock();
            const SMotion* m = W && drawsMotion(ctx) ? motionOf(W) : nullptr;
            if (!m || !m->map)
                return;
            moving.open          = makeShared<SModifierBefore>();
            const double   SCALE = m->map->scale;
            const Vector2D SHIFT = (m->map->shift + mon->m_position * (SCALE - 1)) * mon->m_scale;
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CMotionScaleElement>(moving.open, sc<float>(SCALE), SHIFT));
        }

        void onWindowEnd(Render::CRenderContext& ctx) {
            if (!moving.open)
                return;
            auto before = moving.open;
            moving.open.reset();
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CMotionRestoreElement>(std::move(before)));
        }

        void keepFramesComing(const PHLMONITOR& mon) {
            for (const auto& m : moving.motions)
                if (!atRest(m) && showsOn(mon, m.drawn))
                    mon->addDamage(monitorPixels(m.drawn, mon));
        }

        void onStage(const Event::SRenderStageEvent& e) {
            switch (e.stage) {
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
            if (g_broken)
                return;
            ++moving.listenersActive;
            guarded(where, fn);
            --moving.listenersActive;
        }

        void listenForFrames() {
            if (!moving.sweep) {
                moving.sweep = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
                    if (moving.motions.empty() && moving.listenersActive == 0)
                        releaseListeners();
                }, nullptr);
                g_pEventLoopManager->addTimer(moving.sweep);
            }
            if (!moving.framePre)
                moving.framePre = Event::bus()->m_events.render.pre.listen([](PHLMONITOR mon) { fromListener("the minimize motion", [&] { onFrameStart(mon); }); });
            if (!moving.frameStage)
                moving.frameStage =
                    Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) { fromListener("drawing the minimize motion", [&] { onStage(e); }); });
        }

        bool animationsOn(const char* node) {
            static auto PENABLED = CConfigValue<Config::INTEGER>("animations:enabled");
            if (!*PENABLED)
                return false;
            const auto CONFIG = Config::animationTree()->getAnimationPropertyConfig(node);
            const auto VALUES = CONFIG ? CONFIG->pValues.lock() : nullptr;
            return !VALUES || VALUES->internalEnabled != 0;
        }

        bool canPlay(const PHLWINDOW& w, const char* node) {
            return w->mapped() && w->m_workspace && w->m_workspace->visible() && animationsOn(node);
        }

        SP<SAnimationPropertyConfig> valuesOf(const char* node) {
            const auto CONFIG = Config::animationTree()->getAnimationPropertyConfig(node);
            const auto VALUES = CONFIG ? CONFIG->pValues.lock() : nullptr;
            return VALUES ? VALUES : CONFIG;
        }

        bool fade(SMotion& m, const PHLWINDOW& w, std::optional<float> from) {
            const bool  LEAVING = m.way == eWay::LEAVING;
            const float GOAL    = LEAVING ? 0.F : 1.F;
            auto&       var     = fadeOf(w);
            const float START   = from.value_or(var->value());
            const auto  VALUES  = valuesOf(LEAVING ? "windowsOut" : "windowsIn");
            if (std::abs(GOAL - START) < SETTLED || !VALUES)
                return false;
            const char* SPRING = LEAVING ? LEAVE_SPRING : ARRIVE_SPRING;
            const auto  FEEL   = LEAVING ? FEEL_LEAVE : FEEL_FADE;
            mars_hypr::registerSpring(SPRING, mars_hypr::springOf(FEEL.response, FEEL.damping), ALPHA_STEPS);
            m.config = mars_hypr::springConfig(VALUES, std::format("spring:{}", SPRING));
            m.lost   = false;
            mars_hypr::startSpring(*var, START, GOAL, m.config, 0.F);
            var->setCallbackOnEnd(SMotionEnded{});
            return true;
        }

        SMotion& motionFor(const PHLWINDOW& w) {
            if (auto* m = motionOf(w))
                return *m;
            auto& m  = moving.motions.emplace_back();
            m.window = w;
            m.drawn  = fullBox(w);
            return m;
        }

        void drop(const PHLWINDOW& w, bool fullAlpha) {
            const auto IT = findMotion(w);
            if (IT == moving.motions.end())
                return;
            const SMotion GONE = std::move(*IT);
            moving.motions.erase(IT);
            forget(GONE, fullAlpha);
            releaseSoon();
        }

        void SMotionEnded::operator()(WP<CBaseAnimatedVariable> var) const {
            if (g_broken)
                return;
            guarded("ending the minimize motion", [&] {
                const auto IT = std::ranges::find_if(moving.motions, [&](const SMotion& m) {
                    const auto W = m.window.lock();
                    return W && fadeOf(W).get() == var.get();
                });
                if (IT == moving.motions.end())
                    return;
                const auto W = IT->window.lock();
                if (IT->way == eWay::LEAVING) {
                    later(W, eLater::LEFT);
                    return;
                }
                if (atRest(*IT))
                    drop(W, false);
            });
        }

        void readTarget(std::string_view line, std::unordered_map<uintptr_t, CBox>& into) {
            const auto SPACE = line.find(' ');
            if (SPACE == std::string_view::npos)
                return;
            const std::string ADDRESS_TEXT{line.substr(0, SPACE)};
            char*             end     = nullptr;
            const auto        ADDRESS = std::strtoull(ADDRESS_TEXT.c_str(), &end, 16);
            if (ADDRESS == 0 || !end || *end != '\0')
                return;
            if (const auto RECT = mars_hypr::iconRectOf(line.substr(SPACE + 1)))
                into[sc<uintptr_t>(ADDRESS)] = *RECT;
        }

    }

    void setTargets(std::string_view text) {
        std::unordered_map<uintptr_t, CBox> read;
        size_t                              start = 0;
        while (start < text.size()) {
            const size_t END = std::min(text.find('\n', start), text.size());
            readTarget(text.substr(start, END - start), read);
            start = END + 1;
        }
        moving.targets = std::move(read);
    }

    bool leaving(const PHLWINDOW& w) {
        const auto* M = motionOf(w);
        return M && M->way == eWay::LEAVING;
    }

    bool playLeaving(const PHLWINDOW& w) {
        if (!canPlay(w, "windowsOut"))
            return false;
        const CBox MAIN = mainBox(w);
        if (MAIN.w < 1 || MAIN.h < 1)
            return false;
        wakeClock();
        auto& m = motionFor(w);
        m.way   = eWay::LEAVING;
        m.pose  = mars_hypr::springCurve(leaveShape(), 1);
        followTarget(m, w);
        if (!fade(m, w, std::nullopt)) {
            drop(w, true);
            return false;
        }
        w->setInputBlocked(MINIMIZING, true);
        listenForFrames();
        return true;
    }

    bool playArriving(const PHLWINDOW& w, bool fromHidden) {
        auto* existing = motionOf(w);
        if (!fromHidden && (!existing || existing->way != eWay::LEAVING))
            return false;
        const CBox MAIN = mainBox(w);
        if (!canPlay(w, "windowsIn") || MAIN.w < 1 || MAIN.h < 1)
            return false;
        wakeClock();
        auto& m = motionFor(w);
        followTarget(m, w);
        if (fromHidden || m.lost) {
            m.progress = 1;
            m.speed    = 0;
        }
        m.way  = eWay::ARRIVING;
        m.pose = mars_hypr::springCurve(arriveShape(1 - endOf(m, w, MAIN).scale), 1);
        if (w->isInputBlockedReasonAnyOf(MINIMIZING))
            w->setInputBlocked(MINIMIZING, false);
        if (!fade(m, w, fromHidden ? std::optional<float>{0.F} : std::nullopt)) {
            drop(w, true);
            return false;
        }
        listenForFrames();
        return true;
    }

    void finishLeaving(const PHLWINDOW& w) {
        const auto IT = findMotion(w);
        if (IT == moving.motions.end() || IT->way != eWay::LEAVING)
            return;
        if (owns(*IT, w) && fadeOf(w)->isBeingAnimated())
            return;
        const SMotion DONE = std::move(*IT);
        moving.motions.erase(IT);
        hideMinimized(w);
        forget(DONE, true);
        releaseSoon();
    }

    void stopMotion(const PHLWINDOW& w) {
        drop(w, true);
    }

    void dropMotionOfClosed(const PHLWINDOW& w) {
        moving.targets.erase(rc<uintptr_t>(w.get()));
        drop(w, false);
    }

    void stopEveryMotion() {
        const auto ALL = std::move(moving.motions);
        moving.motions.clear();
        for (const auto& m : ALL)
            forget(m, true);
        moving.open.reset();
        releaseSoon();
        if (moving.elementsDrawing == 0)
            dropQueuedElements();
    }

}
