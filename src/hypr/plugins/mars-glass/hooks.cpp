// mars-glass: the function hooks that swap a surface's blurred backdrop for the lens.
#include "hooks.hpp"
#include "lens.hpp"
#include "region.hpp"
#include "sharp.hpp"
#include "mars_hypr/hooks.hpp"
#include "mars_hypr/status.hpp"

#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/desktop/view/LayerSurface.hpp>
#include <hyprland/src/desktop/view/View.hpp>
#include <hyprland/src/desktop/view/WLSurface.hpp>
#include <hyprland/src/desktop/view/window/WindowEffectsController.hpp>
#include <hyprland/src/helpers/cm/ColorManagement.hpp>
#include <hyprland/src/protocols/ColorManagement.hpp>
#include <hyprland/src/protocols/core/Compositor.hpp>
#include <hyprland/src/render/ElementRenderer.hpp>
#include <hyprland/src/render/SceneResources.hpp>
#include <hyprland/src/render/pass/Pass.hpp>
#include <hyprland/src/render/pass/TransformedWindowPassElement.hpp>
#include <hyprland/src/render/transformer/TransformerList.hpp>

#include <array>
#include <optional>
#include <unordered_map>
#include <utility>

namespace mars_glass {

    using Render::CRenderContext;
    using Render::GL::CHyprOpenGLImpl;

    using TextureFn     = void (*)(CHyprOpenGLImpl*, CRenderContext&, SP<Render::ITexture>, const CBox&, const STextureData&);
    using RectFn        = void (*)(CHyprOpenGLImpl*, CRenderContext&, const CBox&, const CHyprColor&, const SRectData&);
    using BlurMainFn    = SP<Render::IFramebuffer> (*)(Render::IHyprRenderer*, CRenderContext&, float, const CRegion&, const Render::SBlurContext&);
    using ExpandFn      = void (*)(const void*, CRegion&, float);
    using PassFn        = CRegion (*)(Render::CRenderPass*, CRenderContext&, const CRegion&);
    using PreBlurFn     = void (*)(Render::IHyprRenderer*, CRenderContext&, const CRegion&);
    using TransformedFn = void (*)(Render::IElementRenderer*, CRenderContext&, WP<CTransformedWindowPassElement>, const CRegion&);

    namespace {

        // arms g_pending for one blurred draw and puts the previous state back after it
        class CArm {
          public:
            CArm(bool rect, const Render::ITexture* tex, const SLook& look, std::vector<SCardDraw>&& cards = {}) : m_saved(std::move(g_pending)) {
                g_pending = {.armed = true, .rect = rect, .tex = tex, .look = look, .cards = std::move(cards)};
            }
            ~CArm() {
                g_pending = std::move(m_saved);
            }
            CArm(const CArm&)            = delete;
            CArm& operator=(const CArm&) = delete;

          private:
            SPending m_saved;
        };

        // per monitor, the live-blurred elements' boxes of its last frame, in monitor px
        std::unordered_map<MONITORID, CRegion> g_liveGlass;
        CRegion*                               g_captureGlass = nullptr;
        int                                    g_passDepth    = 0;

        bool g_hooked = false;

        CHyprSignalListener g_monitorRemoved;

        bool isPanel(const STextureData& data, const SP<Desktop::View::CWLSurface>& surface) {
            if (data.currentLS.valid())
                return true;
            const auto VIEW = surface ? surface->view() : nullptr;
            return VIEW && VIEW->type() == Desktop::View::VIEW_TYPE_LAYER_SURFACE;
        }

        // The sides of a layer's card that lie on the screen's edge: the card reaches the layer's own edge,
        // and Hyprland placed that edge of the layer on its monitor's edge. A window's card never has one.
        // No card: the whole layer.
        SOpenSides openSidesOf(const SP<Desktop::View::CWLSurface>& surface, std::optional<CBox> layerCard) {
            const auto LAYER   = Desktop::View::CLayerSurface::fromView(surface->view());
            const auto MONITOR = LAYER ? LAYER->m_monitor.lock() : nullptr;
            if (!MONITOR)
                return {};
            const auto& PLACED = LAYER->m_geometry;
            const auto  card   = layerCard.value_or(CBox{{0, 0}, PLACED.size()});
            const auto  SCREEN = MONITOR->logicalBox();
            const auto  FLUSH  = [](double cardGap, double layerGap) { return cardGap <= 0.5 && layerGap <= 0.5; };
            return {
                .left   = FLUSH(card.x, PLACED.x - SCREEN.x),
                .top    = FLUSH(card.y, PLACED.y - SCREEN.y),
                .right  = FLUSH(PLACED.w - card.x - card.w, SCREEN.x + SCREEN.w - PLACED.x - PLACED.w),
                .bottom = FLUSH(PLACED.h - card.y - card.h, SCREEN.y + SCREEN.h - PLACED.y - PLACED.h),
            };
        }

        // The cards of the surface's background-effect region, placed as Hyprland places that region
        // for its clip (renderTextureWithBlurInternal): scaled, moved to the box, render modifiers on.
        // A card covering the whole surface keeps the surface's own rounding when that is rounder.
        // A surface blurred whole is one card, so a layer blurred by a rule has open sides too.
        std::vector<SCardDraw> cardsToDraw(CRenderContext& ctx, const SP<Desktop::View::CWLSurface>& surface, const CBox& box, const STextureData& data) {
            if (!surface)
                return {};
            if (!hasOwnCards(*surface)) {
                const auto OPEN = openSidesOf(surface, std::nullopt);
                if (!OPEN.any())
                    return {};
                SCardDraw whole{.box = box, .clip = CRegion{box}, .radius = sc<float>(data.round), .power = data.roundingPower, .open = OPEN};
                ctx.m_data.renderModif.applyToRegion(whole.clip);
                return {whole};
            }
            const auto             SCALE = ctx.m_data.pMonitor->m_scale;
            std::vector<SCardDraw> out;
            for (const auto& card : cardsOf(surface.get(), surface->m_blurRegion)) {
                SCardDraw draw{.box    = card.box.copy().scale(SCALE).translate(box.pos()),
                               .clip   = {},
                               .radius = card.radius * SCALE,
                               .power  = card.power,
                               .open   = openSidesOf(surface, card.box)};
                draw.clip = CRegion{draw.box};
                ctx.m_data.renderModif.applyToRegion(draw.clip);
                const bool WHOLE = std::abs(draw.box.x - box.x) <= SCALE && std::abs(draw.box.y - box.y) <= SCALE && std::abs(draw.box.w - box.w) <= SCALE &&
                    std::abs(draw.box.h - box.h) <= SCALE;
                if (WHOLE && data.round > draw.radius) {
                    draw.radius = data.round;
                    draw.power  = data.roundingPower;
                }
                out.push_back(std::move(draw));
            }
            return out;
        }

        bool isPendingBackdrop(const SP<Render::ITexture>& tex, const STextureData& data) {
            if (!g_pending.armed || !tex)
                return false;
            return g_pending.rect ? !data.allowDim : tex.get() == g_pending.tex;
        }

        // the stock draw also writes the unmodified copy a mirrored or recorded output reads (globalFeatures' SH_FEAT_MIRROR)
        bool writesMirror(CRenderContext& ctx) {
            return ctx.m_data.pMonitor->needsUnmodifiedCopy() && ctx.m_data.currentFB && ctx.m_data.currentFB->getMirrorTexture();
        }

        // renderToFBInternal's skipCM for a backdrop draw (no cmBackToSRGB, no finalMonitorCM), short of
        // m_cmSupported, which is private: where CM is unsupported this only gives up the lens
        bool stockColourManages(CRenderContext& ctx, const SP<Render::ITexture>& tex) {
            static auto PENABLECM = CConfigValue<Config::INTEGER>("render:cm_enabled");
            if (!*PENABLECM)
                return false;
            const bool EXPLICIT_SCENE = ctx.sceneResources() && ctx.sceneResources()->bufferDescription().has_value();
            if (!EXPLICIT_SCENE && ctx.m_data.pMonitor->doesNoShaderCM())
                return false;
            const auto                          SURFACE = ctx.m_data.surface;
            NColorManagement::PImageDescription source  = tex->m_imageDescription;
            if (!source)
                source = SURFACE.valid() && SURFACE->m_colorManagement.valid() ? NColorManagement::CImageDescription::from(SURFACE->m_colorManagement->imageDescription()) :
                                                                                  NColorManagement::getDefaultImageDescription();
            NColorManagement::PImageDescription target = ctx.m_data.currentFB ? ctx.m_data.currentFB->imageDescription() : NColorManagement::PImageDescription{};
            if (!target)
                target = g_pHyprRenderer->workBufferImageDescription(ctx);
            return source->needsCM(target);
        }

        bool lensCanDraw(CRenderContext& ctx, const SP<Render::ITexture>& tex, const STextureData& data) {
            return !ctx.m_gl.applyFinalShader && data.damage && !stockColourManages(ctx, tex) && shaderReady();
        }

        // the draw of a window under transformers that mixes its blur in through the matte (renderTexture with forceBlurBlend)
        bool isMatteDraw(const STextureData& data) {
            return g_matte.armed && data.blur && data.forceBlurBlend && data.blurredBG && data.blurAlphaMatte && !data.motionBlur.enabled;
        }

        // The stock shader adds blurredBG * (1 - window alpha) * matte * blurA under the window, the same as the backdrop drawn
        // through the matte's rounded box at blurA and the window over it. The backdrop is drawn as the window's untransformed
        // draw draws it (its alpha, rounding, tint and focus), clipped to the transformed draw's box.
        void drawMatteLens(CHyprOpenGLImpl* self, CRenderContext& ctx, const CBox& box, const STextureData& data, const SMatte& matte) {
            const auto& BG    = data.blurredBG;
            CBox        drawn = matte.box;
            ctx.m_data.renderModif.applyToBox(drawn);
            const auto SIZE = Vector2D{std::max(BG->m_size.x, 1.0), std::max(BG->m_size.y, 1.0)};
            CRegion    clip{box};
            ctx.m_data.renderModif.applyToRegion(clip);
            const SLensShape SHAPE{
                .box    = matte.box,
                .uv0    = drawn.pos() / SIZE,
                .uv1    = (drawn.pos() + drawn.size()) / SIZE,
                .radius = matte.radius,
                .power  = matte.power,
                .clip   = &clip,
                .open   = {},
            };
            STextureData backdrop;
            backdrop.damage     = data.damage;
            backdrop.a          = matte.alpha;
            backdrop.wrapX      = data.wrapX;
            backdrop.wrapY      = data.wrapY;
            backdrop.clipRegion = data.clipRegion;
            const auto SHARP    = matte.look.bend > 0 ? sharpFor(ctx, BG) : nullptr;
            const auto WINDOW   = std::exchange(ctx.m_data.currentWindow, matte.owner);
            drawLens(self, ctx, BG, SHARP, {&SHAPE, 1}, backdrop, matte.look, writesMirror(ctx));
            ctx.m_data.currentWindow = WINDOW;
        }

        void onTexture(CHyprOpenGLImpl* self, CRenderContext& ctx, SP<Render::ITexture> tex, const CBox& box, const STextureData& data) {
            if (isMatteDraw(data)) {
                const auto MATTE = std::exchange(g_matte, {});
                if (lensCanDraw(ctx, data.blurredBG, data)) {
                    drawMatteLens(self, ctx, box, data, MATTE);
                    auto window           = data;
                    window.blur           = false;
                    window.forceBlurBlend = false;
                    window.blurAlphaMatte.reset();
                    reinterpret_cast<TextureFn>(g_textureHook->m_original)(self, ctx, tex, box, window);
                    return;
                }
            }
            if (isPendingBackdrop(tex, data)) {
                const auto LOOK  = g_pending.look;
                const auto CARDS = std::move(g_pending.cards);
                g_pending.armed  = false;
                g_pending.cards.clear();
                if (lensCanDraw(ctx, tex, data)) {
                    const auto WHOLE  = wholeShape(box, data);
                    const bool MIRROR = writesMirror(ctx);
                    const auto SHARP  = LOOK.bend > 0 ? sharpFor(ctx, tex) : nullptr;
                    if (CARDS.empty()) {
                        drawLens(self, ctx, tex, SHARP, {&WHOLE, 1}, data, LOOK, MIRROR);
                        return;
                    }
                    std::vector<SLensShape> shapes;
                    shapes.reserve(CARDS.size());
                    for (const auto& card : CARDS)
                        shapes.push_back(cardShape(WHOLE, card));
                    drawLens(self, ctx, tex, SHARP, shapes, data, LOOK, MIRROR);
                    return;
                }
            }
            reinterpret_cast<TextureFn>(g_textureHook->m_original)(self, ctx, tex, box, data);
        }

        void onBlurTexture(CHyprOpenGLImpl* self, CRenderContext& ctx, SP<Render::ITexture> tex, const CBox& box, const STextureData& data) {
            if (!data.blurredBG) {
                reinterpret_cast<TextureFn>(g_blurTextureHook->m_original)(self, ctx, tex, box, data);
                return;
            }
            const auto SURFACE = Desktop::View::CWLSurface::fromResource(data.surface);
            const auto LOOK    = look(isPanel(data, SURFACE) ? eSet::PANELS : eSet::WINDOWS);
            if (!LOOK.active) {
                reinterpret_cast<TextureFn>(g_blurTextureHook->m_original)(self, ctx, tex, box, data);
                return;
            }
            CArm arm{false, data.blurredBG.get(), LOOK, cardsToDraw(ctx, SURFACE, box, data)};
            reinterpret_cast<TextureFn>(g_blurTextureHook->m_original)(self, ctx, tex, box, data);
        }

        // Whether the draw that asked for a blur bends. A blurred rect's draw is armed by then. A surface is blurred before its draw
        // (IElementRenderer::drawTex), so its set is read from the context: a window's surfaces and popups carry their window,
        // the rest of the surfaces are a layer's.
        bool bendsHere(CRenderContext& ctx) {
            if (g_pending.armed)
                return g_pending.look.bend > 0;
            const bool WINDOWS = look(eSet::WINDOWS).bend > 0;
            const bool PANELS  = look(eSet::PANELS).bend > 0;
            if (WINDOWS == PANELS)
                return WINDOWS;
            return ctx.m_data.currentWindow.expired() && !ctx.m_data.surface.expired() ? PANELS : WINDOWS;
        }

        // The blurred rects that are a window's glass: the fill under a window smaller than its box (it
        // names the window as blurOwner), and rounded ones, which in 0.57.2 are a closing window's
        // backdrop (a fadeout pre-blur: only window fadeouts add one) and mars-hyprskeleton's cards.
        // Never one over the whole monitor, such as the special workspace's backdrop (also unrounded
        // and unowned) or a fullscreen window's.
        bool isWindowGlass(CRenderContext& ctx, const CBox& box, const SRectData& data) {
            const auto MON = ctx.m_data.pMonitor.lock();
            if (!MON)
                return false;
            const auto SIZE  = MON->m_transformedSize;
            const bool WHOLE = box.x <= 1 && box.y <= 1 && box.x + box.w >= SIZE.x - 1 && box.y + box.h >= SIZE.y - 1;
            return !WHOLE && (data.blurOwner.valid() || data.round > 0);
        }

        void onBlurRect(CHyprOpenGLImpl* self, CRenderContext& ctx, const CBox& box, const CHyprColor& col, const SRectData& data) {
            const auto LOOK = look(eSet::WINDOWS);
            if (!LOOK.active || !isWindowGlass(ctx, box, data)) {
                reinterpret_cast<RectFn>(g_blurRectHook->m_original)(self, ctx, box, col, data);
                return;
            }
            CArm arm{true, nullptr, LOOK};
            reinterpret_cast<RectFn>(g_blurRectHook->m_original)(self, ctx, box, col, data);
        }

        // the backdrop's alpha in the window's untransformed draw: its main surface's blurred draw (drawSurface) as
        // renderTextureWithBlurInternal draws its backdrop
        float settledBackdropAlpha(const CTransformedWindowPassElement::SData& d, const PHLWINDOW& w) {
            static auto PIGNOREOPACITY = CConfigValue<Config::INTEGER>("decoration:blur:ignore_opacity");
            const auto  SURFACE        = w->wlSurface();
            const float MODIFIER       = SURFACE ? SURFACE->m_alphaModifier : 1.F;
            const float OVERALL        = SURFACE ? SURFACE->m_overallOpacity : 1.F;
            const float ALPHA = (w->m_ruleApplicator->opaque().valueOrDefault() ? 1.F : d.workspacePresentation.alpha) * d.workspacePresentation.fadeAlpha * MODIFIER;
            return (*PIGNOREOPACITY ? d.blurA : ALPHA * d.blurA) * OVERALL;
        }

        // A window whose transformers all keep its geometry: each keeps the extents and draws into the buffer it is given
        // (no output buffer of its own) and none blurs motion, so the matte stays the window's rounded box where it is.
        std::optional<SMatte> matteOf(const CTransformedWindowPassElement::SData& d) {
            const auto W = d.window.lock();
            if (!d.blur || !W || d.standalone || d.renderingSnapshot || d.motionBlur.enabled || d.transformedBox != d.currentBox)
                return std::nullopt;
            const auto LOOK = look(eSet::WINDOWS);
            if (!LOOK.active)
                return std::nullopt;
            const auto PLAN = W->effects().transformers()->plan(d.currentBox, d.transformedBox);
            if (std::ranges::any_of(PLAN.stages, [](const auto& s) { return s.allocatesOutputBuffer || s.fullOutputBox != s.fullInputBox; }))
                return std::nullopt;
            return SMatte{
                .armed  = true,
                .owner  = W,
                .box    = d.blurBox,
                .radius = sc<float>(d.blurRound),
                .power  = d.blurRoundingPower,
                .alpha  = settledBackdropAlpha(d, W),
                .look   = LOOK,
            };
        }

        void onTransformed(Render::IElementRenderer* self, CRenderContext& ctx, WP<CTransformedWindowPassElement> element, const CRegion& damage) {
            const auto ORIGINAL = reinterpret_cast<TransformedFn>(g_transformedHook->m_original);
            const auto MATTE    = element ? matteOf(element->m_data) : std::nullopt;
            if (!MATTE) {
                ORIGINAL(self, ctx, element, damage);
                return;
            }
            const auto SAVED = std::exchange(g_matte, *MATTE);
            ORIGINAL(self, ctx, element, damage);
            g_matte = SAVED;
        }

        // The finish pass writes only the damage it is given, so a backdrop pulled in from
        // beyond the box would read an unwritten work buffer: blur that much further out.
        // The same area of what it read is kept unblurred for the edge.
        SP<Render::IFramebuffer> onBlurMain(Render::IHyprRenderer* self, CRenderContext& ctx, float strength, const CRegion& damage, const Render::SBlurContext& context) {
            const auto MON   = ctx.m_data.pMonitor.lock();
            const auto REACH = MON ? reachPx(MON->m_scale) : 0;
            if (REACH <= 0)
                return reinterpret_cast<BlurMainFn>(g_blurMainHook->m_original)(self, ctx, strength, damage, context);
            const auto TARGET  = ctx.m_data.projectionType == Render::RPT_MONITOR || ctx.m_data.fbSize.x <= 0 ? MON->m_transformedSize : ctx.m_data.fbSize;
            CRegion    grown   = damage.copy().expand(REACH).intersect(0, 0, TARGET.x, TARGET.y).add(damage);
            auto       blurred = reinterpret_cast<BlurMainFn>(g_blurMainHook->m_original)(self, ctx, strength, grown, context);
            if (blurred) {
                const bool BENDS = bendsHere(ctx);
                keepSharp(ctx, BENDS ? sharpArea(ctx, grown, context, REACH) : grown, blurred, BENDS);
            }
            return blurred;
        }

        // the monitor's pre-blur runs through blurMainFramebuffer; its unblurred copy lasts as long as the pre-blur does
        void onPreBlur(Render::IHyprRenderer* self, CRenderContext& ctx, const CRegion& fakeDamage) {
            beginPreBlur(ctx);
            reinterpret_cast<PreBlurFn>(g_preBlurHook->m_original)(self, ctx, fakeDamage);
            endPreBlur(ctx);
        }

        // a change redraws the glass that reads it from up to the lens's reach away
        void onExpand(const void* self, CRegion& damage, float multiplier) {
            if (g_captureGlass && multiplier == 2.F) {
                *g_captureGlass = damage.copy();
                g_captureGlass  = nullptr;
            }
            reinterpret_cast<ExpandFn>(g_expandHook->m_original)(self, damage, multiplier);
            const auto REACH = reachPx(largestScale());
            if (REACH > 0)
                damage.expand(REACH * multiplier);
        }

        // The pass redraws live glass only where damage meets its box, and the lens reads up to its
        // reach outside it. The boxes are the last frame's, from the pass's expandBlurDamage(…, 2):
        // glass that moved or appeared is damaged whole anyway. A nested pass is canvas space, and an
        // off-screen render (snapshot, screencopy, RENDER_MODE_* other than NORMAL) is not the
        // monitor's frame: both pass through and leave the monitor's boxes as they are.
        CRegion onPass(Render::CRenderPass* self, CRenderContext& ctx, const CRegion& damage) {
            const auto ORIGINAL = reinterpret_cast<PassFn>(g_passHook->m_original);
            const auto MON      = ctx.m_data.pMonitor.lock();
            const auto REACH    = MON ? reachPx(MON->m_scale) : 0;
            const bool FRAME    = g_passDepth == 0 && ctx.m_mode == Render::RENDER_MODE_NORMAL;
            if (!FRAME || REACH <= 0) {
                if (MON && FRAME)
                    g_liveGlass.erase(MON->m_id);
                const auto SAVED = std::exchange(g_captureGlass, nullptr);
                ++g_passDepth;
                auto result = ORIGINAL(self, ctx, damage);
                --g_passDepth;
                g_captureGlass = SAVED;
                if (g_passDepth == 0)
                    releaseLive(ctx);
                return result;
            }

            auto&   glass = g_liveGlass[MON->m_id];
            CRegion grown = damage.copy();
            if (!glass.empty()) {
                CRegion near = damage.copy().intersect(glass.copy().expand(REACH)).subtract(glass);
                if (!near.empty())
                    grown.add(near.expand(REACH).intersect(glass));
            }
            glass.clear();

            g_captureGlass = &glass;
            ++g_passDepth;
            auto result = ORIGINAL(self, ctx, grown);
            --g_passDepth;
            g_captureGlass = nullptr;
            releaseLive(ctx);
            return result;
        }

    } // namespace

    namespace {

        // the draw hook in first and out last, so an armed draw always finds it
        std::array<CFunctionHook*, 8> inOrder() {
            return {g_textureHook, g_expandHook, g_blurMainHook, g_preBlurHook, g_passHook, g_blurTextureHook, g_blurRectHook, g_transformedHook};
        }

        void unhookAll() {
            auto hooks = inOrder();
            for (auto it = hooks.rbegin(); it != hooks.rend(); ++it)
                (*it)->unhook();
            g_hooked = false;
            g_monitorRemoved.reset();
            g_pending      = {};
            g_matte        = {};
            g_captureGlass = nullptr;
            g_passDepth    = 0;
            g_liveGlass.clear();
            forgetCards();
            dropSharp();
        }

        bool hookAll() {
            for (auto* hook : inOrder()) {
                if (hook->hook())
                    continue;
                unhookAll();
                return false;
            }
            g_hooked = true;
            // a monitor that goes away takes its copies along; one that comes back has them made again when asked
            g_monitorRemoved = Event::bus()->m_events.monitor.removed.listen([](PHLMONITOR m) {
                if (!m)
                    return;
                g_liveGlass.erase(m->m_id);
                dropSharp(m->m_id);
            });
            return true;
        }

        std::array<SLook, 2> g_lastLooks;

    } // namespace

    void createHooks() {
        g_textureHook = mars_hypr::createHook(PHANDLE, PLUGIN, "renderTextureInternal", "Render::GL::CHyprOpenGLImpl::renderTextureInternal(", rc<void*>(&onTexture));
        g_blurTextureHook =
            mars_hypr::createHook(PHANDLE, PLUGIN, "renderTextureWithBlurInternal", "Render::GL::CHyprOpenGLImpl::renderTextureWithBlurInternal(", rc<void*>(&onBlurTexture));
        g_blurRectHook = mars_hypr::createHook(PHANDLE, PLUGIN, "renderRectWithBlurInternal", "Render::GL::CHyprOpenGLImpl::renderRectWithBlurInternal(", rc<void*>(&onBlurRect));
        g_blurMainHook = mars_hypr::createHook(PHANDLE, PLUGIN, "blurMainFramebuffer", "Render::IHyprRenderer::blurMainFramebuffer(", rc<void*>(&onBlurMain));
        g_expandHook   = mars_hypr::createHook(PHANDLE, PLUGIN, "expandBlurDamage", "Render::GL::CHyprGLRenderer::expandBlurDamage(", rc<void*>(&onExpand));
        g_passHook     = mars_hypr::createHook(PHANDLE, PLUGIN, "render", "Render::CRenderPass::render(", rc<void*>(&onPass));
        g_preBlurHook  = mars_hypr::createHook(PHANDLE, PLUGIN, "preBlurForCurrentMonitor", "Render::IHyprRenderer::preBlurForCurrentMonitor(", rc<void*>(&onPreBlur));
        g_transformedHook =
            mars_hypr::createHook(PHANDLE, PLUGIN, "drawTransformedWindow", "Render::IElementRenderer::drawTransformedWindow(", rc<void*>(&onTransformed));
        // hooked once now, so a function that can't be hooked fails the load rather than the first time glass is turned on
        if (!hookAll()) {
            removeHooks();
            throw std::runtime_error("[mars-glass] hooking Hyprland's blur draws failed");
        }
        g_lastLooks = {look(eSet::WINDOWS), look(eSet::PANELS)};
        if (!anyActive())
            unhookAll();
    }

    void syncHooks() {
        const std::array<SLook, 2> LOOKS = {look(eSet::WINDOWS), look(eSet::PANELS)};
        const bool                 WANT  = LOOKS[0].active || LOOKS[1].active;
        if (WANT != g_hooked) {
            if (!WANT)
                unhookAll();
            else if (!hookAll())
                HyprlandAPI::addNotification(PHANDLE, "[mars-glass] hooking Hyprland's blur draws failed; blur stays plain", CHyprColor{1.0, 0.2, 0.2, 1.0}, 5000);
            if (WANT == g_hooked)
                mars_hypr::status::announce(PLUGIN);
        }
        if (LOOKS == g_lastLooks)
            return;
        g_lastLooks = LOOKS;
        if (LOOKS[0].bend <= 0 && LOOKS[1].bend <= 0)
            dropSharp();
        // the options are read each frame, but nothing else redraws the glass when only they change
        for (const auto& m : State::monitorState()->monitors())
            if (m)
                g_pHyprRenderer->damageMonitor(m);
    }

    bool hooksIn() {
        return g_hooked;
    }

    void removeHooks() {
        for (auto* hook : {g_transformedHook, g_passHook, g_blurTextureHook, g_blurRectHook, g_preBlurHook, g_blurMainHook, g_expandHook, g_textureHook})
            if (hook)
                HyprlandAPI::removeFunctionHook(PHANDLE, hook);
        g_textureHook = g_blurTextureHook = g_blurRectHook = g_blurMainHook = g_expandHook = g_passHook = g_preBlurHook = g_transformedHook = nullptr;
        g_hooked = false;
        g_monitorRemoved.reset();
        g_pending      = {};
        g_matte        = {};
        g_captureGlass = nullptr;
        g_passDepth    = 0;
        g_liveGlass.clear();
        forgetCards();
        dropSharp();
    }

} // namespace mars_glass
