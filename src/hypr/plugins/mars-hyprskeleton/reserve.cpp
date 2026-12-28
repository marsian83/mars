// Reservations: the layout slot kept for a launch, its card, and the claim by the window that opens.
#include "reserve.hpp"
#include "pointer.hpp"
#include "draw.hpp"
#include "focus.hpp"
#include "hooks.hpp"
#include "in_use.hpp"
#include "scroll.hpp"
#include "waiting.hpp"

namespace mars_hyprskeleton {

CBox windowBoxFor(const CBox& node, const SP<Layout::CSpace>& space) {
    static auto PGAPSIN = CConfigValue<Config::IComplexConfigValue>("general:gaps_in");
    auto        gaps    = *sc<Config::CCssGapData*>(PGAPSIN.ptr());
    if (const auto RULE = Config::workspaceRuleMgr()->getWorkspaceRuleFor(space->workspace()); RULE && RULE->m_gapsIn)
        gaps = *RULE->m_gapsIn;
    const auto& AREA  = space->workArea();
    const bool  LEFT  = STICKS(node.x, AREA.x);
    const bool  RIGHT = STICKS(node.x + node.w, AREA.x + AREA.w);
    const bool  TOP   = STICKS(node.y, AREA.y);
    const bool  BOT   = STICKS(node.y + node.h, AREA.y + AREA.h);
    const auto  TL    = Vector2D(sc<double>(LEFT ? 0 : gaps.m_left), sc<double>(TOP ? 0 : gaps.m_top));
    const auto  BR    = Vector2D(sc<double>(RIGHT ? 0 : gaps.m_right), sc<double>(BOT ? 0 : gaps.m_bottom));
    CBox        b     = {node.pos() + TL, node.size() - TL - BR};
    b.round();
    return b;
}

void CPlaceholder::setPositionGlobal(const Layout::STargetBox& box, uint8_t flags) {
    ITarget::setPositionGlobal(box, flags);
    if (!m_space || !m_space->workspace() || m_box.logicalBox.empty())
        return;
    const auto B = m_box.visualBox.empty() ? windowBoxFor(m_box.logicalBox, m_space) : m_box.visualBox;
    if (m_announced && B == m_lastBox)
        return;
    post(std::format("{},{},{},tiled", m_announced ? "moved" : "reserved", m_token, boxText(B)));
    m_announced = true;
    m_lastBox   = B;
    if (const auto CARD = m_card.lock()) {
        CARD->workspace = m_space->workspace();
        slideCard(*CARD, B);
    }
}

void CPlaceholder::warpPositionSize() {
    if (const auto CARD = m_card.lock())
        endSlide(*CARD);
}

SReservation* find(const std::string& token) {
    for (auto& r : g_reservations)
        if (r.token == token)
            return &r;
    return nullptr;
}

void stopShowTimer(SReservation& r) {
    if (!r.showTimer)
        return;
    r.showTimer->cancel();
    g_pEventLoopManager->removeTimer(r.showTimer);
    r.showTimer.reset();
}

bool placedAny() {
    return std::ranges::any_of(g_reservations, [](const auto& r) { return !r.held; });
}

void drop(const std::string& token, bool relayout) {
    const auto IT = std::ranges::find_if(g_reservations, [&](const auto& r) { return r.token == token; });
    if (IT == g_reservations.end())
        return;
    stopShowTimer(*IT);
    const auto HOME   = std::move(IT->home);
    const auto TARGET = IT->target;
    const auto CARD   = IT->card.lock();
    const bool PLACED = TARGET ? TARGET->space() && TARGET->workspace() : !!IT->workspace();
    g_reservations.erase(IT);
    letFocusGo(CARD, relayout);
    if (CARD && CARD->floating)
        refreshPointerSoon();
    if (relayout && PLACED) {
        if (TARGET)
            g_layoutManager->removeTarget(TARGET->self());
        startLeaving(CARD);
    } else
        dropCard(CARD);
    post("released," + token);
    setHooks(!g_cards.empty(), placedAny());
}

bool isDwindle(const Layout::ITiledAlgorithm* algo) {
    return algo && std::string{typeid(*algo).name()}.contains("CDwindleAlgorithm");
}

bool isDwindle(const SP<Layout::CSpace>& space) {
    return space && space->algorithm() && isDwindle(space->algorithm()->tiledAlgo().get());
}

PHLWORKSPACE predictedWorkspace() {
    const auto MON = Desktop::focusState()->monitor();
    if (!MON || !MON->m_activeWorkspace)
        return nullptr;
    return MON->m_activeSpecialWorkspace ? MON->m_activeSpecialWorkspace : MON->m_activeWorkspace;
}

std::string cgroupOf(pid_t pid) {
    if (pid <= 0)
        return "";
    std::ifstream in(std::format("/proc/{}/cgroup", pid));
    std::string   line;
    while (std::getline(in, line))
        if (line.starts_with("0::"))
            return line.substr(3);
    return "";
}

bool launchedBy(const SReservation& r, SNewWindow& w) {
    if (!r.claim)
        return false;
    if (std::regex_search(w.appClass, *r.claim))
        return true;
    if (r.launch.scope.empty())
        return false;
    if (!w.cgroup)
        w.cgroup = cgroupOf(w.pid);
    return std::ranges::any_of(std::views::split(*w.cgroup, '/'), [&](const auto& part) { return std::string_view{part} == r.launch.scope; });
}

PHLWORKSPACE workspaceNamed(const std::string& name) {
    if (!name.empty()) {
        const auto TARGET = State::Workspace::resolver()->getWorkspaceTargetFromString(name);
        return TARGET.valid() ? State::Workspace::state()->find(TARGET) : nullptr;
    }
    const auto MON = Desktop::focusState()->monitor();
    if (!MON)
        return nullptr;
    return MON->m_activeSpecialWorkspace ? MON->m_activeSpecialWorkspace : MON->m_activeWorkspace;
}

std::vector<CBox> floatingCards(const PHLWORKSPACE& ws, const SP<SCard>& except) {
    std::vector<CBox> boxes;
    for (const auto& r : g_reservations)
        if (const auto CARD = r.card.lock(); r.floating && CARD && CARD != except && CARD->workspace.lock() == ws)
            boxes.push_back(CARD->box.copy().expand(-borderSize()));
    return boxes;
}

std::expected<SPlace, std::string> placeFor(const SLaunch& launch) {
    const auto WS = workspaceNamed(launch.workspace);
    if (!WS || !WS->m_monitor)
        return std::unexpected("no such workspace");
    if (!WS->space())
        return std::unexpected("workspace has no layout");
    const auto COVERED_BY = Fullscreen::controller()->getFullscreenModes(WS, std::nullopt).internal;
    if (COVERED_BY == Fullscreen::FSMODE_FULLSCREEN)
        return std::unexpected("workspace has a fullscreen window");
    SPlace place{.ws = WS, .plan = {}, .floatBox = {}};
    if (!launch.appClass.empty()) {
        const auto FOUND = placementFor(launch.appClass, WS);
        if (!FOUND)
            return std::unexpected(FOUND.error());
        place.plan = *FOUND;
    }
    if (place.plan.floating) {
        const auto BOX = floatingBox(place.plan, WS, floatingCards(WS, nullptr));
        if (!BOX)
            return std::unexpected(BOX.error());
        place.floatBox = *BOX;
    } else if (COVERED_BY != Fullscreen::FSMODE_NONE)
        return std::unexpected("tiles under a maximized window");
    else if (!isDwindle(WS->space()) && !isScrolling(WS->space()))
        return std::unexpected("layout is neither dwindle nor scrolling");
    return place;
}

void show(const std::string& token, const SPlace& place, bool delayed) {
    auto* r = find(token);
    if (!r)
        return;
    const auto& WS     = place.ws;
    const auto  LAUNCH = r->launch;
    auto        card   = makeShared<SCard>();
    card->token        = token;
    card->workspace    = WS;
    card->mars         = LAUNCH.mars;
    card->appClass     = LAUNCH.appClass;
    card->iconScale    = WS->m_monitor->m_scale;
    card->iconPixels   = rasterIcon(LAUNCH.icon, card->iconScale);
    card->letter       = card->iconPixels ? "" : firstLetter(LAUNCH.name);
    if (!card->mars && !LAUNCH.caption.empty()) {
        card->caption   = LAUNCH.caption;
        card->captionAt = Time::steadyNow();
    }
    Animation::mgr()->createAnimation(0.F, card->focus, Config::animationTree()->getAnimationPropertyConfig("border"), AVARDAMAGE_NONE);
    Animation::mgr()->createAnimation(Vector2D{}, card->slidePos, Config::animationTree()->getAnimationPropertyConfig("windowsMove"), AVARDAMAGE_NONE);
    Animation::mgr()->createAnimation(Vector2D{}, card->slideSize, Config::animationTree()->getAnimationPropertyConfig("windowsMove"), AVARDAMAGE_NONE);
    g_cards.push_back(card);

    const auto FOCUSED      = Desktop::focusState()->window();
    const bool FOCUS_STAYED = !delayed || !FOCUSED || FOCUSED == r->focusedAtReserve.lock();
    r->held                 = false;
    r->home                 = WS;
    r->card                 = card;
    r->focusedAtReserve.reset();
    if (place.plan.floating) {
        card->floating = true;
        card->box      = place.floatBox;
        r->floating    = place.plan;
        r->floatArea   = WS->space()->workArea(true);
        setHooks(true, true);
        refreshPointerSoon();
        post(std::format("reserved,{},{},floating", token, boxText(place.floatBox)));
    } else {
        r->floating.reset();
        setHooks(true, true);
        if (isScrolling(WS->space()) && !hooked(g_scrollingNewTargetHook))
            return drop(token, false);
        auto target = CPlaceholder::create(token, card, place.plan.columnWidth);
        r->target   = target;
        g_layoutManager->newTarget(target, WS->space());
    }
    card->bornAt = Time::steadyNow();
    if (LAUNCH.from)
        growFrom(*card, *LAUNCH.from);
    if (const auto USED = windowUsedSince(r->askedAt))
        putCardBehind(*card, USED);
    else if (WS == predictedWorkspace() && FOCUS_STAYED)
        holdFocus(card);
    ensureStageListener();
}

void appear(const std::string& token) {
    auto* r = find(token);
    if (!r || !r->held)
        return;
    stopShowTimer(*r);
    if (const auto PLACE = placeFor(r->launch))
        show(token, *PLACE, true);
}

bool wouldAutoGroup(const PHLWINDOW& w) {
    const auto FOCUSED = Desktop::focusState()->window();
    return FOCUSED && FOCUSED->grouping().group() && FOCUSED->m_workspace == w->m_workspace;
}

void slideFrom(const PHLWINDOW& w, const CBox& from, const CBox& to) {
    w->presentation().setAnimationsToMove();
    w->positionAnimation()->setValueAndWarp(from.pos());
    w->sizeAnimation()->setValueAndWarp(from.size());
    *w->positionAnimation() = to.pos();
    *w->sizeAnimation()     = to.size();
}

void checkLandings() {
    for (const auto& c : g_cards) {
        if (!c->landing)
            continue;
        c->landing   = false;
        const auto W = c->handoff.lock();
        if (!W || !W->mapped())
            continue;
        const auto GOAL = W->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
        if (c->floating)
            rememberSize(c->appClass, GOAL.size());
        const auto GOT = GOAL.copy().expand(borderSize());
        if (std::abs(GOT.x - c->box.x) < 1 && std::abs(GOT.y - c->box.y) < 1 && std::abs(GOT.w - c->box.w) < 1 && std::abs(GOT.h - c->box.h) < 1)
            continue;
        post(std::format("mismatch,{},{},{}", c->token, boxText(c->box), boxText(GOT)));
        if (c->floating)
            moveCard(*c, GOT);
        else if (!Fullscreen::controller()->isFullscreen(W)) {
            slideFrom(W, shownBox(*c, Time::steadyNow()).expand(-borderSize()), GOAL);
            slideCard(*c, GOT);
        }
    }
}

void openedElsewhere(const std::string& token, const PHLWINDOW& w) {
    post(std::format("claimed,{},{:x}", token, rc<uintptr_t>(w.get())));
    if (const auto* r = find(token))
        letFocusGo(r->card.lock(), false);
    drop(token, true);
}

PHLWINDOW windowOf(const Desktop::Rule::CWindowRuleApplicator* rules) {
    for (const auto& w : Desktop::windowState()->windows())
        if (w->m_ruleApplicator.get() == rules)
            return w;
    return nullptr;
}

std::string ruleName(const PHLWORKSPACE& ws) {
    if (ws->type() == Workspace::eWorkspaceType::SPECIAL || ws->numberedID())
        return ws->addressableName();
    return "name:" + ws->addressableName();
}

void sendHome(Desktop::Rule::CWindowRuleApplicator* rules) {
    if (!rules->static_.workspace.empty() || !rules->static_.monitor.empty())
        return;
    const auto W = windowOf(rules);
    if (!W || !W->windowTarget())
        return;
    const bool FLOATING = rules->static_.floating.value_or(W->windowTarget()->floating());
    SNewWindow facts{.appClass = W->metadata().appID(), .pid = W->backend().pid(), .cgroup = std::nullopt};
    PHLWORKSPACE home;
    for (const auto& r : g_reservations) {
        if (r.held || !r.home || (r.target && !r.target->space()) || r.floating.has_value() != FLOATING || !launchedBy(r, facts))
            continue;
        if (r.home == W->m_workspace)
            return;
        if (!home)
            home = r.home;
    }
    if (home)
        rules->static_.workspace = ruleName(home) + " silent";
}

void onOpenEarly(PHLWINDOW w) {
    if (!w || g_reservations.empty())
        return;
    const auto WT = w->windowTarget();
    if (!WT)
        return;
    SNewWindow  facts{.appClass = w->metadata().appID(), .pid = w->backend().pid(), .cgroup = std::nullopt};
    std::string elsewhere;
    for (auto& r : g_reservations) {
        if (r.floating.has_value() != WT->floating() || !launchedBy(r, facts))
            continue;
        if (r.held || (r.target && !r.target->space()) || r.workspace() != w->m_workspace || WT->space() || wouldAutoGroup(w)) {
            if (elsewhere.empty())
                elsewhere = r.token;
            continue;
        }
        const auto TARGET = r.target;
        const auto TOKEN  = r.token;
        const auto CARD   = r.card.lock();
        std::erase_if(g_reservations, [&](const auto& x) { return x.token == TOKEN; });
        if (TARGET) {
            fitColumn(TARGET, w);
            TARGET->swap(WT);
        }
        w->m_ruleApplicator->animationStyle().set("popin 100%", Desktop::Types::PRIORITY_SET_PROP);
        if (CARD) {
            if (g_hold.card.lock() == CARD)
                stopHold();
            g_snapping = w;
            setHook(g_setGradientHook, true);
            g_snapTidy = g_pEventLoopManager->doLaterLock([] {
                setHook(g_setGradientHook, false);
                g_snapping.reset();
            });
            CARD->claimed = true;
            CARD->handoff = w;
            if (CARD->floating)
                refreshPointerSoon();
            if (CARD->floating || isScrolling(WT->space())) {
                CARD->landing  = true;
                g_landingCheck = g_pEventLoopManager->doLaterLock([] { checkLandings(); });
            }
            setHook(g_borderDrawHook, true);
            ensureStageListener();
        }
        post(std::format("claimed,{},{:x}", TOKEN, rc<uintptr_t>(w.get())));
        setHooks(!g_cards.empty(), placedAny());
        return;
    }
    if (!elsewhere.empty())
        openedElsewhere(elsewhere, w);
}

void refreshFloating() {
    bool lost = false;
    for (auto& r : g_reservations) {
        const auto WS   = r.workspace();
        const auto CARD = r.card.lock();
        if (!r.floating || r.lost || !WS || !WS->space() || !CARD)
            continue;
        const auto AREA = WS->space()->workArea(true);
        if (AREA == r.floatArea)
            continue;
        r.floatArea    = AREA;
        const auto BOX = floatingBox(*r.floating, WS, floatingCards(WS, CARD));
        if (!BOX) {
            r.lost = lost = true;
            continue;
        }
        if (*BOX == CARD->box)
            continue;
        damageCard(*CARD);
        CARD->box = *BOX;
        damageCard(*CARD);
        post(std::format("moved,{},{},floating", r.token, boxText(*BOX)));
    }
    if (lost)
        g_lostTidy = g_pEventLoopManager->doLaterLock([] {
            std::vector<std::string> gone;
            for (const auto& r : g_reservations)
                if (r.lost)
                    gone.push_back(r.token);
            for (const auto& t : gone)
                drop(t, true);
        });
}

void onWorkspaceRemoved() {
    std::vector<std::string> gone;
    for (const auto& r : g_reservations)
        if (!r.held && !r.workspace())
            gone.push_back(r.token);
    for (const auto& t : gone)
        drop(t, false);
    std::erase_if(g_cards, [](const SP<SCard>& c) {
        if (c->workspace.lock())
            return false;
        liftOpenStyle(*c);
        return true;
    });
    setHooks(!g_cards.empty(), placedAny());
}

}
