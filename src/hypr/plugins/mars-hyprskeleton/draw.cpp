// Drawing of the cards: icon raster, letter tile, caption, glass and border passes.
#include "draw.hpp"
#include "card_buttons.hpp"

namespace mars_hyprskeleton {

SP<Hyprgraphics::CCairoSurface> rasterIcon(const std::string& path, double scale) {
    const int PX = std::max(1, sc<int>(std::round(ICON_PX * scale)));
    if (path.empty() || access(path.c_str(), R_OK) != 0)
        return nullptr;
    Hyprgraphics::CImage image(path, Vector2D{sc<double>(PX), sc<double>(PX)});
    if (!image.success() || !image.cairoSurface() || !image.cairoSurface()->cairo())
        return nullptr;
    const auto SRC  = image.cairoSurface();
    const auto SIZE = SRC->size();
    if (SIZE.x < 1 || SIZE.y < 1)
        return nullptr;
    auto*        out = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, PX, PX);
    auto*        cr  = cairo_create(out);
    const double K   = std::min(PX / SIZE.x, PX / SIZE.y);
    cairo_translate(cr, (PX - SIZE.x * K) / 2, (PX - SIZE.y * K) / 2);
    cairo_scale(cr, K, K);
    cairo_set_source_surface(cr, SRC->cairo(), 0, 0);
    cairo_pattern_set_filter(cairo_get_source(cr), CAIRO_FILTER_GOOD);
    cairo_paint(cr);
    cairo_destroy(cr);
    cairo_surface_flush(out);
    return makeShared<Hyprgraphics::CCairoSurface>(out);
}

std::string firstLetter(const std::string& name) {
    if (name.empty())
        return "";
    const auto LEAD = sc<unsigned char>(name[0]);
    if (LEAD < 0x80)
        return std::string(1, sc<char>(std::toupper(LEAD)));
    const size_t LEN = LEAD >= 0xF0 ? 4 : LEAD >= 0xE0 ? 3 : 2;
    return name.substr(0, LEN);
}

CBox scaledAbout(const CBox& b, double s) {
    return {b.x + b.w * (1 - s) / 2, b.y + b.h * (1 - s) / 2, b.w * s, b.h * s};
}

CBox toLocal(const CBox& global, const PHLMONITOR& mon) {
    return global.copy().translate(-mon->m_position).scale(mon->m_scale).round();
}

CBox pixelBox(const Vector2D& topLeft, const Vector2D& size) {
    return {std::round(topLeft.x), std::round(topLeft.y), std::round(size.x), std::round(size.y)};
}

void addTexture(Render::CRenderContext& ctx, const SP<Render::ITexture>& tex, const CBox& box, double alpha) {
    if (!tex || box.empty() || alpha <= 0)
        return;
    CTexPassElement::SRenderData data;
    data.tex = tex;
    data.box = box;
    data.a   = alpha;
    Render::IHyprRenderer::addPassElement(ctx, makeUnique<CTexPassElement>(std::move(data)));
}

bool fitsWhole(const SCard& c, int room, double scale) {
    const double SHORTENED_ABOVE = c.captionRoom - 2 * CAPTION_PX * scale;
    return c.captionTex->m_size.x < SHORTENED_ABOVE && c.captionTex->m_size.x <= room;
}

void ensureTextures(SCard& c, double scale) {
    if (c.textScale != scale) {
        c.letterTex.reset();
        c.captionTex.reset();
        c.textScale = scale;
    }
    const auto FONT = cfg.font->value();
    if (!c.iconPixels && !c.letter.empty() && !c.letterTex)
        c.letterTex = g_pHyprRenderer->renderText(c.letter, colorOf(cfg.fg, 1), sc<int>(std::round(LETTER_PX * scale)), false, FONT, 0, 500);
    if (c.iconPixels && !c.iconTex)
        c.iconTex = g_pHyprRenderer->createTexture(c.iconPixels->cairo());
    const int ROOM = sc<int>(std::max(1.0, (c.box.w - 48) * scale));
    if (!c.caption.empty() && (!c.captionTex || (c.captionRoom != ROOM && !fitsWhole(c, ROOM, scale)))) {
        c.captionTex  = g_pHyprRenderer->renderText(c.caption, colorOf(cfg.fg, 1), sc<int>(std::round(CAPTION_PX * scale)), false, FONT, ROOM);
        c.captionRoom = ROOM;
    }
}

bool hangsOver(const SCard& c, const PHLWORKSPACE& cardWs, const PHLMONITOR& mon, const PHLWORKSPACE& ws, Render::eSceneMode mode) {
    return c.floating && mode == Render::eSceneMode::MONITOR && cardWs->m_monitor.lock() != mon && cardWs->visible() && ws == mon->m_activeWorkspace;
}

bool shownOn(const PHLWORKSPACE& cardWs, const PHLMONITOR& mon, const PHLWORKSPACE& ws, Render::eSceneMode mode) {
    if (cardWs == ws)
        return true;
    if (mode != Render::eSceneMode::MONITOR || cardWs->m_monitor.lock() != mon)
        return false;
    if (ws->type() == Workspace::eWorkspaceType::SPECIAL || cardWs->type() == Workspace::eWorkspaceType::SPECIAL)
        return false;
    return cardWs->visible() || cardWs->m_renderOffset->isBeingAnimated() || cardWs->m_alpha->isBeingAnimated();
}

struct SShape {
    double power, inner, outer, border;
};

SShape shapeOf(const SCard& c) {
    static auto  PROUNDING      = CConfigValue<Config::INTEGER>("decoration:rounding");
    static auto  PROUNDINGPOWER = CConfigValue<Config::FLOAT>("decoration:rounding_power");
    const double POWER          = std::clamp(sc<double>(*PROUNDINGPOWER), 1.0, 10.0);
    const double INNER          = *PROUNDING * (POWER / 2.0);
    const double BORDER         = borderSize();
    if (c.fill && c.fill->mode == Fullscreen::FSMODE_FULLSCREEN)
        return {POWER, 0, 0, BORDER};
    return {POWER, INNER, INNER > 0 ? INNER + BORDER - BORDER * (M_SQRT2 - 1) * std::max(2.0 - POWER, 0.0) : 0, BORDER};
}

CBox insideBox(const SPresence& p, const PHLWORKSPACE& cardWs, double border) {
    return scaledAbout(p.box.copy().translate(cardWs->m_renderOffset->value()).expand(-border), p.scale);
}

SInside insideOf(const SCard& c, const Time::steady_tp& now) {
    const auto WS = c.workspace.lock();
    if (!WS)
        return {};
    const auto P     = presence(c, now);
    const auto SHAPE = shapeOf(c);
    return {insideBox(P, WS, SHAPE.border), P.alpha * handoffAlpha(c) * WS->m_alpha->value(), SHAPE.inner * P.scale, SHAPE.power};
}

void drawBorder(Render::CRenderContext& ctx, const SCard& c, const PHLMONITOR& mon, const PHLWORKSPACE& cardWs, const SPresence& p) {
    static auto PACTIVE   = CConfigValue<Config::IComplexConfigValue>("general:col.active_border");
    static auto PINACTIVE = CConfigValue<Config::IComplexConfigValue>("general:col.inactive_border");
    const auto  SHAPE     = shapeOf(c);
    const auto  ALPHA     = p.alpha * cardWs->m_alpha->value();
    const auto  INSIDE    = toLocal(insideBox(p, cardWs, SHAPE.border), mon);
    if (SHAPE.border <= 0 || ALPHA <= 0.001 || INSIDE.w < 1 || INSIDE.h < 1)
        return;
    CBorderPassElement::SBorderData edge;
    edge.box           = INSIDE;
    edge.grad1         = *sc<Config::CGradientValueData*>(PINACTIVE.ptr());
    edge.grad2         = *sc<Config::CGradientValueData*>(PACTIVE.ptr());
    edge.hasGrad2      = true;
    edge.lerp          = std::clamp(c.focus->value(), 0.F, 1.F);
    if (const auto W = c.claimed ? c.handoff.lock() : nullptr) {
        edge.grad1 = W->m_ruleApplicator->inactiveBorderColor().valueOr(edge.grad1);
        edge.grad2 = W->m_ruleApplicator->activeBorderColor().valueOr(edge.grad2);
        edge.lerp  = W == Desktop::focusState()->window() ? 1.F : 0.F;
    }
    const double HALF  = std::min(INSIDE.w, INSIDE.h) / 2;
    edge.round         = sc<int>(std::min(SHAPE.inner * p.scale * mon->m_scale, HALF));
    edge.outerRound    = sc<int>(std::min(SHAPE.outer * p.scale * mon->m_scale, HALF + SHAPE.border * mon->m_scale));
    edge.roundingPower = SHAPE.power;
    edge.borderSize    = sc<int>(SHAPE.border);
    edge.a             = ALPHA;
    Render::IHyprRenderer::addPassElement(ctx, makeUnique<CBorderPassElement>(edge));
}

void drawCard(Render::CRenderContext& ctx, SCard& c, const PHLMONITOR& mon, const PHLWORKSPACE& cardWs, const Time::steady_tp& now) {
    const auto P     = presence(c, now);
    const auto ALPHA = P.alpha * handoffAlpha(c) * cardWs->m_alpha->value();
    if (ALPHA <= 0.001 || c.box.empty() || P.box.empty())
        return;

    const double SCALE  = mon->m_scale;
    const auto   SHAPE  = shapeOf(c);
    const double POWER  = SHAPE.power;
    const CBox   GLOBAL = scaledAbout(P.box.copy().translate(cardWs->m_renderOffset->value()), P.scale);
    const CBox   BOX    = toLocal(GLOBAL, mon);
    const double ROUND  = std::min(SHAPE.outer * P.scale * SCALE, std::min(BOX.w, BOX.h) / 2);

    CRectPassElement::SRectData rect;
    rect.box           = BOX;
    rect.color         = colorOf(cfg.bg, cfg.glassAlpha->value() * ALPHA);
    rect.round         = sc<int>(std::round(ROUND));
    rect.roundingPower = POWER;
    static auto PXRAY  = CConfigValue<Config::INTEGER>("decoration:blur:xray");
    rect.blur          = true;
    rect.xray          = !c.floating || *PXRAY;
    rect.blurA         = ALPHA;
    Render::IHyprRenderer::addPassElement(ctx, makeUnique<CRectPassElement>(rect));

    if (!c.claimed)
        drawBorder(ctx, c, mon, cardWs, P);

    ensureTextures(c, cardWs->m_monitor ? cardWs->m_monitor->m_scale : SCALE);

    const double S        = P.content;
    const double TEXT_S   = S * (SCALE / c.textScale);
    const double GROUP_H  = ICON_PX + CAPTION_GAP + CAPTION_PX * CAPTION_LINE;
    const auto   CENTER   = GLOBAL.middle();
    const auto   ICON_AT  = (Vector2D{CENTER.x - ICON_PX * S / 2, CENTER.y - GROUP_H * S / 2} - mon->m_position) * SCALE;
    const CBox   ICON_LOC = pixelBox(ICON_AT, Vector2D{ICON_PX, ICON_PX} * S * SCALE);

    if (c.iconTex)
        addTexture(ctx, c.iconTex, ICON_LOC, ALPHA);
    else if (!c.letter.empty()) {
        CRectPassElement::SRectData tile;
        tile.box           = ICON_LOC;
        tile.color         = colorOf(cfg.fg, TILE_A * ALPHA);
        tile.round         = sc<int>(std::round(TILE_RADIUS * S * SCALE));
        tile.roundingPower = POWER;
        Render::IHyprRenderer::addPassElement(ctx, makeUnique<CRectPassElement>(tile));
        if (c.letterTex) {
            const auto SZ = c.letterTex->m_size * TEXT_S;
            addTexture(ctx, c.letterTex, pixelBox(ICON_LOC.middle() - SZ / 2, SZ), ALPHA);
        }
    }

    if (c.captionTex && !c.mars) {
        const double CAP_A = CAPTION_A * std::clamp(spring(FEEL_FADE, sinceMs(c.captionAt, now)), 0.0, 1.0);
        const auto   SZ    = c.captionTex->m_size * TEXT_S;
        const double LINE  = CAPTION_PX * CAPTION_LINE * S * SCALE;
        const double TOP   = ICON_LOC.y + ICON_LOC.h + CAPTION_GAP * S * SCALE;
        addTexture(ctx, c.captionTex, pixelBox(Vector2D{ICON_LOC.middle().x - SZ.x / 2, TOP + (LINE - SZ.y) / 2}, SZ), ALPHA * CAP_A);
    }

    card_buttons::queue(c, ctx, mon);
}

struct SWindowScene {
    Render::CRenderContext& ctx;
    PHLMONITOR              mon;
    PHLWORKSPACE            ws;
    Render::eSceneMode      mode;
    Time::steady_tp         now;
    std::set<const SCard*>  drawn, bordered;
};

SWindowScene* g_scene = nullptr;

PHLWORKSPACE workspaceInScene(const SWindowScene& scene, const SCard& c) {
    const auto CARD_WS = c.workspace.lock();
    return CARD_WS && (shownOn(CARD_WS, scene.mon, scene.ws, scene.mode) || hangsOver(c, CARD_WS, scene.mon, scene.ws, scene.mode)) ? CARD_WS : nullptr;
}

void drawCardOnce(SWindowScene& scene, SCard& c) {
    if (const auto CARD_WS = workspaceInScene(scene, c); CARD_WS && scene.drawn.insert(&c).second)
        drawCard(scene.ctx, c, scene.mon, CARD_WS, scene.now);
}

void drawHandoffBorderOnce(SWindowScene& scene, const SCard& c) {
    if (!c.claimed || handoffAlpha(c) <= 0)
        return;
    if (const auto CARD_WS = workspaceInScene(scene, c); CARD_WS && scene.bordered.insert(&c).second)
        drawBorder(scene.ctx, c, scene.mon, CARD_WS, presence(c, scene.now));
}

void drawWithCards(Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& ws, Render::eSceneMode mode, const std::function<void()>& drawWindows) {
    SWindowScene scene{.ctx = ctx, .mon = mon, .ws = ws, .mode = mode, .now = Time::steadyNow(), .drawn = {}, .bordered = {}};
    const auto   OUTER = std::exchange(g_scene, &scene);
    for (const auto& c : g_cards)
        if (!c->floating)
            drawCardOnce(scene, *c);
    drawWindows();
    for (const auto& c : g_cards) {
        drawCardOnce(scene, *c);
        drawHandoffBorderOnce(scene, *c);
    }
    g_scene = OUTER;
}

void drawAroundWindow(const Event::SRenderStageEvent& e) {
    if (!g_scene || !e.context || &e.context->get() != &g_scene->ctx)
        return;
    const auto W = g_scene->ctx.m_data.currentWindow.lock();
    if (!W)
        return;
    for (const auto& c : g_cards) {
        if (!c->claimed && c->under == W && e.stage == RENDER_PRE_WINDOW)
            drawCardOnce(*g_scene, *c);
        if (!c->claimed || c->handoff.lock() != W)
            continue;
        if (e.stage == RENDER_PRE_WINDOW)
            drawCardOnce(*g_scene, *c);
        else if (e.stage == RENDER_POST_WINDOW)
            drawHandoffBorderOnce(*g_scene, *c);
    }
}

}
