// Placeholder card state: the cards, their animation and the frame listener that repaints them.
#include "cards.hpp"
#include "card_buttons.hpp"
#include "draw.hpp"
#include "hooks.hpp"
#include "pointer.hpp"
#include "reserve.hpp"
#include "mars_hypr/minimize_end.hpp"
#include "mars_hypr/motion.hpp"
#include "mars_hypr/spring_config.hpp"

namespace mars_hyprskeleton {

double glideMs() {
    static const double MS = settleMs(FEEL_FIT);
    return MS;
}

bool gliding(const SCard& c, const Time::steady_tp& now) {
    return c.boxAt && sinceMs(*c.boxAt, now) < glideMs();
}

bool sliding(const SCard& c) {
    return c.slidePos->isBeingAnimated() || c.slideSize->isBeingAnimated();
}

CBox slidBox(const SCard& c) {
    return sliding(c) ? CBox{c.slidePos->value(), c.slideSize->value()} : c.box;
}

CBox shownBox(const SCard& c, const Time::steady_tp& now) {
    if (!gliding(c, now) || c.box.empty())
        return slidBox(c);
    const double K = spring(FEEL_FIT, sinceMs(*c.boxAt, now));
    const auto&  A = c.boxFrom;
    const auto   B = slidBox(c);
    return {A.x + (B.x - A.x) * K, A.y + (B.y - A.y) * K, std::max(1.0, A.w + (B.w - A.w) * K), std::max(1.0, A.h + (B.h - A.h) * K)};
}

CBox around(const CBox& a, const CBox& b) {
    const double X0 = std::min(a.x, b.x), Y0 = std::min(a.y, b.y);
    return {X0, Y0, std::max(a.x + a.w, b.x + b.w) - X0, std::max(a.y + a.h, b.y + b.h) - Y0};
}

CBox tuckedBox(const SCard& c, const CBox& box) {
    const auto WS  = c.workspace.lock();
    const auto MON = WS ? WS->m_monitor.lock() : nullptr;
    const auto END = mars_hypr::minimizeEnd(box, c.icon, MON ? std::optional{MON->logicalBox()} : std::nullopt);
    return {END.centre - box.size() * END.scale / 2.0, box.size() * END.scale};
}

bool tucking(const SCard& c) {
    return c.tucked->isBeingAnimated();
}

void damageCard(const SCard& c) {
    if (c.box.empty())
        return;
    const auto AT = sliding(c) ? around(c.box, slidBox(c)) : c.box;
    CBox       b  = AT.copy().expand(std::ceil(AT.w * 0.02) + 4);
    if (gliding(c, Time::steadyNow())) {
        b = around(AT, c.boxFrom);
        b.expand(std::ceil(std::max(b.w, b.h) * 0.05) + 4);
    }
    if (tucking(c))
        b = around(b, tuckedBox(c, AT));
    if (const auto WS = c.workspace.lock(); WS && WS->m_renderOffset)
        b.translate(WS->m_renderOffset->value());
    g_pHyprRenderer->damageBox(b);
}

void moveCard(SCard& c, const CBox& to) {
    if (to == c.box)
        return;
    const auto NOW = Time::steadyNow();
    damageCard(c);
    if (!c.box.empty() && !mars_hypr::reducedMotion()) {
        c.boxFrom = shownBox(c, NOW);
        c.boxAt   = NOW;
    }
    c.box = to;
    damageCard(c);
    ensureStageListener();
}

void placeCard(SCard& c, const CBox& to) {
    if (to == c.box)
        return;
    damageCard(c);
    c.boxFrom = {c.boxFrom.x + to.x - c.box.x, c.boxFrom.y + to.y - c.box.y, c.boxFrom.w + to.w - c.box.w, c.boxFrom.h + to.h - c.box.h};
    c.box     = to;
    damageCard(c);
}

void slideCard(SCard& c, const CBox& to) {
    const bool SHOWN = !c.box.empty() && c.bornAt != Time::steady_tp{};
    damageCard(c);
    *c.slidePos  = to.pos();
    *c.slideSize = to.size();
    c.box        = to;
    if (!SHOWN)
        return endSlide(c);
    damageCard(c);
    ensureStageListener();
}

void slideAsWindow(SCard& c, const CBox& to) {
    if (!sliding(c)) {
        c.slidePos->setValueAndWarp(c.box.pos());
        c.slideSize->setValueAndWarp(c.box.size());
    }
    slideCard(c, to);
}

void tellMoved(const SCard& c) {
    post(std::format("moved,{},{},floating", c.token, boxText(c.box)));
}

void tuck(SCard& c, bool away) {
    c.tuckSpring = away ? mars_hypr::springOn("windowsOut", "mars_hyprskeleton_tuck", mars_hypr::springOf(FEEL_LEAVE.response, FEEL_LEAVE.damping)) :
                          mars_hypr::springOn("windowsIn", "mars_hyprskeleton_untuck", mars_hypr::springOf(FEEL_ENTER.response, 1.0));
    c.tucked->setConfig(c.tuckSpring);
    *c.tucked = away ? 1.F : 0.F;
    ensureStageListener();
}

void endSlide(SCard& c) {
    damageCard(c);
    c.slidePos->warp();
    c.slideSize->warp();
    damageCard(c);
}

void growFrom(SCard& c, const CBox& from) {
    if (mars_hypr::reducedMotion())
        return;
    c.grows       = true;
    c.boxFrom     = from;
    c.boxAt       = c.bornAt;
    c.contentFrom = std::clamp(std::min(from.w, from.h) / ICON_PX, 0.2, 1.0);
}

double smallScale() {
    return mars_hypr::reducedMotion() ? 1 : FROM_SCALE;
}

SPresence arrival(const SCard& c, double t) {
    static const double ARRIVE_MS = std::max(settleMs(FEEL_ENTER), settleMs(FEEL_FADE));
    const double        A         = t >= ARRIVE_MS ? 1 : std::clamp(spring(FEEL_FADE, t), 0.0, 1.0);
    if (c.grows) {
        const double K = t >= glideMs() ? 1 : spring(FEEL_FIT, t);
        return {.box = {}, .scale = 1, .alpha = A, .content = c.contentFrom + (1 - c.contentFrom) * K};
    }
    const double S = t >= ARRIVE_MS ? 1 : smallScale() + (1 - smallScale()) * spring(FEEL_ENTER, t);
    return {.box = {}, .scale = S, .alpha = A, .content = S};
}

void tuckAway(SPresence& p, const SCard& c, double t) {
    p.alpha *= 1 - std::clamp(t, 0.0, 1.0);
    if (mars_hypr::reducedMotion() || p.box.empty())
        return;
    const CBox   END = tuckedBox(c, p.box);
    const double K   = 1 + (END.w / p.box.w - 1) * t;
    p.box.translate((END.middle() - p.box.middle()) * std::clamp(t, 0.0, 1.0));
    p.scale *= K;
    p.content *= K;
}

SPresence presence(const SCard& c, const Time::steady_tp& now) {
    auto p = arrival(c, sinceMs(c.bornAt, now));
    if (c.leaveAt) {
        const double OUT = sinceMs(*c.leaveAt, now);
        const auto   P0  = arrival(c, sinceMs(c.bornAt, *c.leaveAt));
        p.scale          = P0.scale + (smallScale() - P0.scale) * spring(FEEL_LEAVE, OUT);
        p.alpha          = OUT > LEAVE_LIMIT_MS ? 0 : P0.alpha * (1 - std::clamp(spring(FEEL_FADE, OUT), 0.0, 1.0));
        p.content        = P0.content * p.scale / P0.scale;
    }
    p.box = shownBox(c, now);
    if (const double TUCKED = c.tucked->value(); TUCKED > 0)
        tuckAway(p, c, TUCKED);
    return p;
}

double handoffAlpha(const SCard& c) {
    if (!c.claimed)
        return 1;
    const auto W = c.handoff.lock();
    if (!W || !W->mapped())
        return 0;
    return std::clamp(1.0 - W->presentation().alphaValue(Desktop::View::WINDOW_ALPHA_FADE), 0.0, 1.0);
}

bool animating(const SCard& c, const Time::steady_tp& now) {
    static const double ARRIVE_MS  = std::max(settleMs(FEEL_ENTER), settleMs(FEEL_FADE));
    static const double CAPTION_MS = settleMs(FEEL_FADE);
    if (c.leaveAt || c.claimed || c.focus->isBeingAnimated() || tucking(c) || sliding(c) || gliding(c, now))
        return true;
    if (sinceMs(c.bornAt, now) < ARRIVE_MS)
        return true;
    return !c.caption.empty() && sinceMs(c.captionAt, now) < CAPTION_MS;
}

bool finished(const SCard& c, const Time::steady_tp& now) {
    if (c.claimed)
        return handoffAlpha(c) <= 0;
    return c.leaveAt && (sinceMs(*c.leaveAt, now) > LEAVE_LIMIT_MS && sinceMs(*c.leaveAt, now) > settleMs(FEEL_LEAVE));
}

SP<SCard> cardFor(const std::string& token) {
    for (const auto& c : g_cards)
        if (c->token == token && !c->leaveAt && !c->claimed)
            return c;
    return nullptr;
}

SP<SCard> cardBecoming(const PHLWINDOW& w) {
    const auto IT = std::ranges::find_if(g_cards, [&](const auto& c) { return c->claimed && c->handoff.lock() == w; });
    return IT == g_cards.end() ? nullptr : *IT;
}

void startLeaving(const SP<SCard>& card) {
    if (!card || card->leaveAt || card->claimed)
        return;
    card->leaveAt = Time::steadyNow();
    ensureStageListener();
    damageCard(*card);
}

void liftOpenStyle(const SCard& c) {
    if (const auto W = c.claimed ? c.handoff.lock() : nullptr)
        W->m_ruleApplicator->animationStyle().unset(Desktop::Types::PRIORITY_SET_PROP);
}

void dropCard(const SP<SCard>& card) {
    if (!card)
        return;
    damageCard(*card);
    card_buttons::forget(*card);
    std::erase(g_cards, card);
}

bool handingOff() {
    return std::ranges::any_of(g_cards, [](const auto& c) { return c->claimed; });
}

void afterFrame() {
    const auto NOW = Time::steadyNow();
    bool       any = false;
    for (const auto& c : g_cards) {
        if (animating(*c, NOW)) {
            damageCard(*c);
            c->settledFrameOwed = true;
            any                 = true;
        } else if (c->settledFrameOwed) {
            damageCard(*c);
            c->settledFrameOwed = false;
        }
    }
    const auto BEFORE = g_cards.size();
    std::erase_if(g_cards, [&](const SP<SCard>& c) {
        if (!finished(*c, NOW))
            return false;
        liftOpenStyle(*c);
        return true;
    });
    if (g_cards.size() != BEFORE)
        setHooks(!g_cards.empty(), placedAny());
    if (!any)
        g_tidy = g_pEventLoopManager->doLaterLock([] {
            const auto NOW = Time::steadyNow();
            if (std::ranges::none_of(g_cards, [&](const auto& c) { return animating(*c, NOW) || c->settledFrameOwed || c->under; }))
                g_stageListener.reset();
            dropIdleHooks();
        });
}

void ensureStageListener() {
    if (!g_stageListener)
        g_stageListener = Event::bus()->m_events.render.stage.listen([](const Event::SRenderStageEvent& e) {
            if (e.stage == RENDER_POST)
                afterFrame();
            else if (e.stage == RENDER_PRE_WINDOW || e.stage == RENDER_POST_WINDOW)
                drawAroundWindow(e);
        });
    for (const auto& c : g_cards)
        damageCard(*c);
}

}
