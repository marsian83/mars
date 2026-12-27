// mars-pinch: the shrinking desktop drawn over the frame, the snapshot it is drawn from, and the screen captures that keep seeing the desktop.
#include "draw.hpp"
#include "gesture.hpp"
#include "spaces.hpp"
#include "state.hpp"
#include "mars_hypr/frame_copy.hpp"
#include "mars_hypr/motion.hpp"

namespace mars_pinch {

    namespace {

        using SaveBufferForMirror = bool (*)(Render::GL::CHyprOpenGLImpl*, Render::CRenderContext&, const CBox&);

        struct SDrawing {
            bool                      active = false;
            PHLMONITORREF             monitor;
            CHyprSignalListener       pre;
            CHyprSignalListener       stage;
            UP<SEventLoopDoLaterLock> unsubscribe;
            SP<Render::IFramebuffer>  snapshot;
            bool                      snapshotFresh = false;
            bool                      leftToShell   = false;
        };

        constexpr double UNZOOMED     = 0.001;
        constexpr double UNMOVED_PX   = 0.01;
        constexpr double GRIP_AT_REST = 0.001;

        SDrawing g;
        SRect    g_slot;

        bool takeSnapshot(Render::CRenderContext& ctx) {
            if (!mars_hypr::copyFrame(ctx, g.snapshot, "mars-pinch snapshot"))
                return false;
            g.snapshotFresh = true;
            return true;
        }

        class CPinchElement : public IPassElement {
          public:
            CPinchElement(std::optional<CRectPassElement::SRectData> backdrop, CTexPassElement::SRenderData card, CBox monitor) :
                m_backdrop(std::move(backdrop)), m_card(std::move(card)), m_monitor(monitor) {}

            std::vector<UP<IPassElement>> draw(Render::CRenderContext& ctx) override {
                std::vector<UP<IPassElement>> out;
                guarded("snapshot", [&] {
                    if (!takeSnapshot(ctx))
                        return;
                    if (m_backdrop)
                        out.emplace_back(makeUnique<CRectPassElement>(*m_backdrop));
                    m_card.tex = g.snapshot->getTexture();
                    out.emplace_back(makeUnique<CTexPassElement>(m_card));
                });
                return out;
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

            std::optional<CBox> boundingBox(Render::CRenderContext&) override {
                return m_monitor;
            }

            const char* passName() override {
                return "CPinchElement";
            }

            ePassElementType type() override {
                return EK_CUSTOM;
            }

          private:
            std::optional<CRectPassElement::SRectData> m_backdrop;
            CTexPassElement::SRenderData               m_card;
            CBox                                       m_monitor;
        };

        void endDrawing() {
            g.active        = false;
            g.snapshotFresh = false;
            g.monitor.reset();
            if (g.unsubscribe)
                return;
            g.unsubscribe = g_pEventLoopManager->doLaterLock([] {
                g.unsubscribe.reset();
                if (g.active)
                    return;
                g.pre.reset();
                g.stage.reset();
                g.snapshot.reset();
            });
        }

        void addFrame(Render::CRenderContext& ctx, const PHLMONITOR& mon) {
            if (overviewShown(mon)) {
                endDrawing();
                handOff();
                return;
            }

            if (g.leftToShell)
                return;

            const int64_t NOW  = pinch::nowNs();
            const double  Z    = pinch::zoomAt(g_data, NOW);
            const double  GRIP = pinch::gripAt(g_data, NOW);
            const double  FADE = pinch::fadeAt(g_data, Z);
            const double  W    = mon->m_size.x;
            const double  H    = mon->m_size.y;
            const double  S    = mon->m_scale;
            const auto    CAM  = pinch::camera(g_slot, W, H, Z, GRIP);
            const auto    HOLD = pinch::holdOffset(Z, FADE, g_data.from, g_data.at, g_slot, W, H, GRIP);
            if (Z <= UNZOOMED && HOLD.length() < UNMOVED_PX)
                return;
            const SRect CARD = pinch::placed(g_slot, CAM, HOLD);

            static auto PROUNDINGPOWER = CConfigValue<Config::FLOAT>("decoration:rounding_power");

            std::optional<CRectPassElement::SRectData> backdrop;
            if (Z > UNZOOMED) {
                CRectPassElement::SRectData rect;
                rect.box   = {0, 0, mon->m_transformedSize.x, mon->m_transformedSize.y};
                rect.color = CHyprColor{sc<uint64_t>(cfg.dim->value())};
                rect.blur  = true;
                backdrop   = rect;
            }

            CTexPassElement::SRenderData card;
            card.box           = CBox{CARD.x * S, CARD.y * S, CARD.w * S, CARD.h * S};
            card.round         = sc<int>(std::round(pinch::corner(Z, CAM.lens) * S));
            card.roundingPower = sc<float>(*PROUNDINGPOWER);

            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CRendererHintsPassElement>(CRendererHintsPassElement::SData{Render::SRenderModifData{}}));
            Render::IHyprRenderer::addPassElement(ctx, makeUnique<CPinchElement>(std::move(backdrop), std::move(card), CBox{{}, mon->m_size}));
        }

        void onFrame(const PHLMONITOR& mon) {
            mon->m_damage.damageEntire();
            advance(pinch::nowNs());
        }

        bool movingOnItsOwn(int64_t now) {
            switch (g_data.phase) {
                case ePhase::OPENING:
                case ePhase::CLOSING: return true;
                case ePhase::OPEN: return pinch::gripAt(g_data, now) > GRIP_AT_REST;
                default: return false;
            }
        }

        void onStage(const Event::SRenderStageEvent& e) {
            if (e.stage == RENDER_LAST_MOMENT && e.context)
                addFrame(e.context->get(), e.monitor);
            else if (e.stage == RENDER_POST) {
                g.snapshotFresh = false;
                if (movingOnItsOwn(pinch::nowNs()))
                    g_pHyprRenderer->damageMonitor(e.monitor);
            }
        }

        bool drawsOn(const PHLMONITOR& mon) {
            return g.active && !g_broken && mon && mon == g.monitor.lock();
        }

    }

    void startDrawing(const PHLMONITOR& mon) {
        stopDrawing();
        g_slot          = activeSlot(mon);
        g.monitor       = mon;
        g.active        = true;
        g.snapshotFresh = false;
        g.leftToShell   = mars_hypr::reducedMotion();
        g.unsubscribe.reset();
        if (!g.pre)
            g.pre = Event::bus()->m_events.render.pre.listen([](PHLMONITOR m) {
                if (g.active && !g_broken && !g.monitor.lock())
                    guarded("monitor gone", [] { dropGesture(); });
                else if (drawsOn(m))
                    guarded("frame", [&] { onFrame(m); });
            });
        if (!g.stage)
            g.stage = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
                if (drawsOn(e.monitor))
                    guarded("drawing", [&] { onStage(e); });
            });
        g_pHyprRenderer->damageMonitor(mon);
    }

    void stopDrawing() {
        if (!g.active)
            return;
        if (const auto MON = g.monitor.lock())
            g_pHyprRenderer->damageMonitor(MON);
        endDrawing();
    }

    void redraw() {
        if (const auto MON = g.monitor.lock(); g.active && MON)
            g_pHyprRenderer->damageMonitor(MON);
    }

    void exitDraw() {
        g.active        = false;
        g.snapshotFresh = false;
        g.unsubscribe.reset();
        g.pre.reset();
        g.stage.reset();
        if (const auto MON = g.monitor.lock())
            g_pHyprRenderer->damageMonitor(MON);
        g.monitor.reset();
        g.snapshot.reset();
    }

    bool onSaveBufferForMirror(Render::GL::CHyprOpenGLImpl* self, Render::CRenderContext& ctx, const CBox& box) {
        const auto ORIGINAL = reinterpret_cast<SaveBufferForMirror>(g_mirrorHook->m_original);
        if (!g.snapshotFresh || !g.snapshot || g_broken || ctx.m_data.pMonitor != g.monitor)
            return ORIGINAL(self, ctx, box);
        const auto FRAME     = ctx.m_data.currentFB;
        ctx.m_data.currentFB = g.snapshot;
        const bool SAVED     = ORIGINAL(self, ctx, box);
        ctx.m_data.currentFB = FRAME;
        return SAVED;
    }

}
