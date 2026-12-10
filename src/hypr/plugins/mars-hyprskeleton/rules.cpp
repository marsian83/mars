// Window rules read ahead: whether a launch can be placed, and where a floating window will land.
#include "rules.hpp"
#include "reserve.hpp"

namespace mars_hyprskeleton {

struct SRuleEngines : Desktop::Rule::IRule {
    static Desktop::Rule::IMatchEngine* of(Desktop::Rule::IRule& rule, Desktop::Rule::eRuleProperty prop) {
        auto&      engines = rule.*(&SRuleEngines::m_matchEngines);
        const auto IT      = engines.find(prop);
        return IT == engines.end() ? nullptr : IT->second.get();
    }
};

struct SStaticRules {
    std::optional<bool>                  floating, fullscreen, maximize, pseudo, center;
    std::optional<int>                   fullscreenInternal, fullscreenClient;
    std::optional<Math::SExpressionVec2> size, position;
    std::string                          monitor, workspace, group;
    bool                                 reshaped = false;
};

template <typename T>
bool readEffect(const Desktop::Rule::SWindowRuleEffect& e, T& out) {
    const auto* V = std::get_if<T>(&e.value);
    if (V)
        out = *V;
    return V;
}

bool applyEffect(SStaticRules& s, const Desktop::Rule::SWindowRuleEffect& e) {
    using namespace Desktop::Rule;
    bool                  flag = false;
    Math::SExpressionVec2 expr;
    std::string           text;
    switch (e.key) {
        case WINDOW_RULE_EFFECT_FLOAT:
        case WINDOW_RULE_EFFECT_TILE:
            if (!readEffect(e, flag))
                return false;
            s.floating = e.key == WINDOW_RULE_EFFECT_FLOAT ? flag : !flag;
            return true;
        case WINDOW_RULE_EFFECT_FULLSCREEN: return readEffect(e, flag) && (s.fullscreen = flag, true);
        case WINDOW_RULE_EFFECT_MAXIMIZE: return readEffect(e, flag) && (s.maximize = flag, true);
        case WINDOW_RULE_EFFECT_PSEUDO: return readEffect(e, flag) && (s.pseudo = flag, true);
        case WINDOW_RULE_EFFECT_FULLSCREENSTATE: {
            SFullscreenStateRule fs;
            if (!readEffect(e, fs))
                return false;
            s.fullscreenInternal = fs.internal;
            if (fs.client)
                s.fullscreenClient = *fs.client;
            return true;
        }
        case WINDOW_RULE_EFFECT_MOVE:
            if (!readEffect(e, expr))
                return false;
            s.center.reset();
            s.position = expr.empty() ? std::nullopt : std::optional{expr};
            return true;
        case WINDOW_RULE_EFFECT_SIZE:
            if (!readEffect(e, expr))
                return false;
            s.size = expr.empty() ? std::nullopt : std::optional{expr};
            return true;
        case WINDOW_RULE_EFFECT_CENTER:
            if (!readEffect(e, flag))
                return false;
            s.position.reset();
            s.center = flag;
            return true;
        case WINDOW_RULE_EFFECT_MONITOR: return readEffect(e, s.monitor);
        case WINDOW_RULE_EFFECT_WORKSPACE: return readEffect(e, s.workspace);
        case WINDOW_RULE_EFFECT_GROUP: return readEffect(e, s.group);
        case WINDOW_RULE_EFFECT_BORDER_SIZE:
        case WINDOW_RULE_EFFECT_DECORATE:
        case WINDOW_RULE_EFFECT_MIN_SIZE:
        case WINDOW_RULE_EFFECT_MAX_SIZE: s.reshaped = true; return true;
        default: return true;
    }
}

bool placesWindow(Desktop::Rule::CWindowRuleEffectContainer::storageType e) {
    using namespace Desktop::Rule;
    switch (e) {
        case WINDOW_RULE_EFFECT_FLOAT:
        case WINDOW_RULE_EFFECT_TILE:
        case WINDOW_RULE_EFFECT_FULLSCREEN:
        case WINDOW_RULE_EFFECT_MAXIMIZE:
        case WINDOW_RULE_EFFECT_FULLSCREENSTATE:
        case WINDOW_RULE_EFFECT_PSEUDO:
        case WINDOW_RULE_EFFECT_MONITOR:
        case WINDOW_RULE_EFFECT_WORKSPACE:
        case WINDOW_RULE_EFFECT_GROUP: return true;
        default: return false;
    }
}

bool shapesFloat(Desktop::Rule::CWindowRuleEffectContainer::storageType e) {
    using namespace Desktop::Rule;
    switch (e) {
        case WINDOW_RULE_EFFECT_MOVE:
        case WINDOW_RULE_EFFECT_SIZE:
        case WINDOW_RULE_EFFECT_CENTER:
        case WINDOW_RULE_EFFECT_BORDER_SIZE:
        case WINDOW_RULE_EFFECT_DECORATE:
        case WINDOW_RULE_EFFECT_MIN_SIZE:
        case WINDOW_RULE_EFFECT_MAX_SIZE: return true;
        default: return false;
    }
}

bool placesFloat(Desktop::Rule::CWindowRuleEffectContainer::storageType e) {
    using namespace Desktop::Rule;
    return e == WINDOW_RULE_EFFECT_FLOAT || e == WINDOW_RULE_EFFECT_MOVE || e == WINDOW_RULE_EFFECT_SIZE || e == WINDOW_RULE_EFFECT_CENTER;
}

bool marsFloatLoaded() {
    return g_pPluginSystem && std::ranges::any_of(g_pPluginSystem->getAllPlugins(), [](const CPlugin* p) { return p && p->m_name == "mars-float"; });
}

std::string propName(uint32_t mask) {
    for (const auto& NAME : Desktop::Rule::allMatchPropStrings())
        if (const auto P = Desktop::Rule::matchPropFromString(NAME); P && (mask & *P))
            return std::string{NAME};
    return "an unknown property";
}

std::string tagName(std::string tag) {
    if (tag.starts_with('+') || tag.starts_with('-'))
        tag.erase(0, 1);
    if (tag.ends_with('*'))
        tag.pop_back();
    return tag;
}

struct SRuleWalk {
    std::string           appClass;
    PHLWORKSPACE          ws;
    bool                  focused = false;
    bool                  tagged  = false;
    CTagKeeper            tags;
    std::set<std::string> unsureTags;
    SStaticRules          rules;
    std::string           unsurePlace, unsureShape, unreadable;
    bool                  ownPlacement = false;
};

enum eWalk : uint8_t {
    WALK_FIRST = 0,
    WALK_RECHECK,
    WALK_MAYBE_RECHECK,
};

enum eVerdict : uint8_t {
    VERDICT_NO = 0,
    VERDICT_YES,
    VERDICT_UNSURE,
};

eVerdict verdict(SRuleWalk& walk, const SP<Desktop::Rule::CWindowRule>& rule, uint32_t mask, std::string& why) {
    using namespace Desktop::Rule;
    constexpr uint32_t KNOWN = RULE_PROP_CLASS | RULE_PROP_INITIAL_CLASS | RULE_PROP_ON_WORKSPACE | RULE_PROP_TAG;
    if (mask & (RULE_PROP_TITLE | RULE_PROP_INITIAL_TITLE))
        return VERDICT_NO;
    if (((mask & RULE_PROP_CLASS) && !rule->matches(RULE_PROP_CLASS, walk.appClass)) ||
        ((mask & RULE_PROP_INITIAL_CLASS) && !rule->matches(RULE_PROP_INITIAL_CLASS, walk.appClass)))
        return VERDICT_NO;
    if (mask & RULE_PROP_ON_WORKSPACE) {
        auto* engine = SRuleEngines::of(*rule, RULE_PROP_ON_WORKSPACE);
        if (!engine || !engine->match(walk.ws))
            return VERDICT_NO;
    }
    bool unsureTag = false;
    if (mask & RULE_PROP_TAG) {
        auto* engine = SRuleEngines::of(*rule, RULE_PROP_TAG);
        if (!engine)
            return VERDICT_NO;
        const bool NOW = engine->match(walk.tags);
        for (const auto& t : walk.unsureTags) {
            for (const auto* op : {"+", "-"}) {
                auto other = walk.tags;
                other.applyTag(op + t, true);
                unsureTag = unsureTag || engine->match(other) != NOW;
            }
        }
        if (!NOW && !unsureTag)
            return VERDICT_NO;
    }
    if (mask & ~KNOWN)
        why = propName(mask & ~KNOWN);
    else if (unsureTag)
        why = "a tag another rule may set";
    else if ((mask & RULE_PROP_ON_WORKSPACE) && !walk.focused)
        why = "workspace";
    else
        return VERDICT_YES;
    return VERDICT_UNSURE;
}

void walkRules(SRuleWalk& walk, eWalk pass) {
    using namespace Desktop::Rule;
    size_t index = 0;
    for (const auto& r : ruleEngine()->rules()) {
        ++index;
        if (r->type() != RULE_TYPE_WINDOW || r->isExecRule() || !r->isEnabled())
            continue;
        const auto RULE = reinterpretPointerCast<CWindowRule>(r);
        const auto MASK = RULE->getPropertiesMask();
        if (!MASK || (pass != WALK_FIRST && !(MASK & RULE_PROP_TAG)))
            continue;
        std::string why;
        auto        v     = verdict(walk, RULE, MASK, why);
        const auto  LABEL = RULE->name().empty() ? std::format("#{}", index) : RULE->name();
        if (v == VERDICT_NO)
            continue;
        if (v == VERDICT_YES && pass == WALK_MAYBE_RECHECK) {
            v   = VERDICT_UNSURE;
            why = "a tag another rule may set";
        }
        if (v == VERDICT_UNSURE) {
            const auto WHY = std::format("rule {} matches on {}", LABEL, why);
            for (const auto& e : RULE->effects()) {
                if (placesWindow(e.key) && walk.unsurePlace.empty())
                    walk.unsurePlace = WHY;
                if (shapesFloat(e.key) && walk.unsureShape.empty())
                    walk.unsureShape = WHY;
                if (const auto* TAG = std::get_if<std::string>(&e.value); TAG && e.key == WINDOW_RULE_EFFECT_TAG && pass == WALK_FIRST)
                    walk.unsureTags.insert(tagName(*TAG));
            }
            continue;
        }
        for (const auto& e : RULE->effects()) {
            if (placesFloat(e.key) && RULE->name() != MARS_FLOAT_RULE)
                walk.ownPlacement = true;
            if (!applyEffect(walk.rules, e) && walk.unreadable.empty())
                walk.unreadable = std::format("rule {} is unreadable", LABEL);
            if (const auto* TAG = std::get_if<std::string>(&e.value); TAG && e.key == WINDOW_RULE_EFFECT_TAG && pass == WALK_FIRST) {
                walk.tags.applyTag(*TAG, true);
                walk.tagged = true;
            }
        }
    }
}

std::expected<SPlacement, std::string> placementFor(const std::string& appClass, const PHLWORKSPACE& ws) {
    SRuleWalk walk;
    walk.appClass = appClass;
    walk.ws       = ws;
    walk.focused  = ws == predictedWorkspace();
    walkRules(walk, WALK_FIRST);
    if (walk.tagged)
        walkRules(walk, WALK_RECHECK);
    else if (!walk.unsureTags.empty())
        walkRules(walk, WALK_MAYBE_RECHECK);
    const auto& s = walk.rules;
    if (!walk.unreadable.empty())
        return std::unexpected(walk.unreadable);
    if (!walk.unsurePlace.empty())
        return std::unexpected(walk.unsurePlace);
    if (s.fullscreen.value_or(false) || s.maximize.value_or(false) || s.fullscreenInternal.value_or(0) || s.fullscreenClient.value_or(0))
        return std::unexpected("fullscreen rule");
    if (!s.group.empty())
        return std::unexpected("group rule");
    if (!s.monitor.empty() && s.monitor != "unset")
        return std::unexpected("monitor rule");
    if (!s.workspace.empty() && s.workspace != "unset") {
        const auto NAME   = s.workspace.substr(0, s.workspace.find(' '));
        const auto TARGET = State::Workspace::resolver()->getWorkspaceTargetFromString(NAME, ws->m_monitor.lock());
        if (!walk.focused || !TARGET.valid() || State::Workspace::state()->find(TARGET) != ws)
            return std::unexpected("workspace rule");
    }
    if (!s.floating.value_or(false)) {
        if (s.pseudo.value_or(false))
            return std::unexpected("pseudo rule");
        return SPlacement{};
    }
    if (!walk.unsureShape.empty())
        return std::unexpected(walk.unsureShape);
    if (!walk.focused)
        return std::unexpected("floats, but not on the focused workspace");
    if (s.reshaped)
        return std::unexpected("floats with a border, decorate or size limit rule");
    return SPlacement{.floating = true, .size = s.size, .position = s.position, .byMarsFloat = !walk.ownPlacement && marsFloatLoaded(), .appClass = appClass};
}

std::vector<std::pair<std::string, Vector2D>> g_sizes;

void rememberSize(const std::string& appClass, const Vector2D& size) {
    if (appClass.empty() || size.x < 1 || size.y < 1)
        return;
    std::erase_if(g_sizes, [&](const auto& e) { return e.first == appClass; });
    g_sizes.emplace_back(appClass, size);
    if (g_sizes.size() > SIZES_KEPT)
        g_sizes.erase(g_sizes.begin());
}

void forgetSizes() {
    g_sizes.clear();
    g_sizes.shrink_to_fit();
}

std::optional<Vector2D> rememberedSize(const std::string& appClass) {
    const auto IT = std::ranges::find_if(g_sizes, [&](const auto& e) { return e.first == appClass; });
    return IT == g_sizes.end() ? std::nullopt : std::optional{IT->second};
}

std::optional<CBox> marsFloatPlace(const std::string& appClass) {
    std::filesystem::path state;
    if (const char* dir = std::getenv("XDG_STATE_HOME"); dir && dir[0] == '/')
        state = dir;
    else if (const char* home = std::getenv("HOME"); home && home[0] == '/')
        state = std::filesystem::path{home} / ".local" / "state";
    else
        return std::nullopt;
    std::ifstream       in(state / "mars" / "float-places");
    std::string         line;
    std::optional<CBox> found;
    while (std::getline(in, line)) {
        std::istringstream row{line};
        double             x = 0, y = 0, w = 0, h = 0;
        std::string        name;
        if (!(row >> x >> y >> w >> h) || w < 1 || h < 1)
            continue;
        std::getline(row >> std::ws, name);
        if (name == appClass)
            found = CBox{x, y, w, h};
    }
    return found;
}

std::optional<CBox> newestOfClass(const std::string& appClass, const PHLWORKSPACE& ws) {
    const auto HISTORY = Desktop::History::windowTracker()->historyForWorkspace(ws);
    for (const auto& ref : HISTORY | std::views::reverse) {
        const auto W = ref.lock();
        if (W && W->mapped() && !W->isHidden() && W->isFloating() && W->metadata().appID() == appClass)
            return W->geometricBox(Desktop::View::IGeometric::GEOMETRIC_GOAL);
    }
    return std::nullopt;
}

CBox clampInto(const CBox& box, const CBox& area) {
    const double W = std::min(box.w, area.w);
    const double H = std::min(box.h, area.h);
    return CBox{std::clamp(box.x, area.x, area.x + area.w - W), std::clamp(box.y, area.y, area.y + area.h - H), W, H};
}

std::optional<Vector2D> evaluate(const Math::SExpressionVec2& expr, const PHLMONITOR& mon, std::optional<Vector2D> windowSize) {
    std::optional<Vector2D> first;
    for (const double SEED : {0.0, 1.0}) {
        const auto AT = [&](const std::string& text) {
            Math::CExpression e;
            e.addVariable("window_w", windowSize ? windowSize->x : 640 + 977 * SEED);
            e.addVariable("window_h", windowSize ? windowSize->y : 400 + 613 * SEED);
            e.addVariable("window_x", 37 + 1153 * SEED);
            e.addVariable("window_y", 23 + 719 * SEED);
            e.addVariable("monitor_w", mon->m_size.x);
            e.addVariable("monitor_h", mon->m_size.y);
            e.addVariable("cursor_x", 101 + 887 * SEED);
            e.addVariable("cursor_y", 59 + 431 * SEED);
            return e.compute(text);
        };
        const auto X = AT(expr.x);
        const auto Y = AT(expr.y);
        if (!X || !Y || !std::isfinite(*X) || !std::isfinite(*Y))
            return std::nullopt;
        const Vector2D V{*X, *Y};
        if (first && *first != V)
            return std::nullopt;
        first = V;
    }
    return first;
}

CBox guessedBox(const SPlacement& plan, const PHLWORKSPACE& ws, const PHLMONITOR& mon, const SP<Layout::CSpace>& space) {
    const CBox AREA = plan.byMarsFloat ? mon->logicalBoxMinusReserved() : space->workArea(true);
    const auto SIZE = rememberedSize(plan.appClass).value_or(Vector2D{AREA.w * GUESS_W, AREA.h * GUESS_H});
    CBox       box{AREA.middle() - SIZE / 2.0, SIZE};
    if (plan.byMarsFloat) {
        if (const auto PLACE = marsFloatPlace(plan.appClass))
            box = CBox{AREA.pos() + PLACE->pos(), PLACE->size()};
        if (const auto NEWEST = newestOfClass(plan.appClass, ws))
            box = CBox{NEWEST->pos() + Vector2D{CASCADE_PX, CASCADE_PX}, box.size()};
    } else if (plan.position) {
        if (const auto POS = evaluate(*plan.position, mon, SIZE))
            box = CBox{*POS + mon->logicalBox().pos(), SIZE};
    }
    return clampInto(box, AREA).round().expand(borderSize());
}

std::expected<CBox, std::string> floatingBox(const SPlacement& plan, const PHLWORKSPACE& ws) {
    static auto PONSCREEN = CConfigValue<Config::INTEGER>("misc:new_float_force_onscreen");
    static auto PGRAB     = CConfigValue<Config::INTEGER>("general:extend_border_grab_area");
    const auto  MON       = ws ? ws->m_monitor.lock() : nullptr;
    const auto  SPACE     = ws ? ws->space() : nullptr;
    if (!MON || !SPACE)
        return std::unexpected("no monitor");
    if (!plan.size)
        return guessedBox(plan, ws, MON, SPACE);
    const auto SIZE = evaluate(*plan.size, MON, std::nullopt);
    if (!SIZE || SIZE->x < 1 || SIZE->y < 1)
        return std::unexpected("size rule depends on the window or cursor");
    const auto& AREA = SPACE->workArea(true);
    CBox        box{AREA.middle() - *SIZE / 2.F, *SIZE};
    if (plan.position) {
        const auto POS = evaluate(*plan.position, MON, *SIZE);
        if (!POS)
            return std::unexpected("move rule depends on the window or cursor");
        box.x = POS->x + MON->logicalBox().x;
        box.y = POS->y + MON->logicalBox().y;
    }
    const CBox OUTER = box.copy().expand(2.0 * borderSize() + std::max<Config::INTEGER>(0, *PGRAB));
    if (*PONSCREEN == 2 && (OUTER.x < AREA.x || OUTER.y < AREA.y || OUTER.x + OUTER.w > AREA.x + AREA.w || OUTER.y + OUTER.h > AREA.y + AREA.h))
        return std::unexpected("too close to the screen edge");
    if (*PONSCREEN == 1 && box.intersection(AREA).empty())
        return std::unexpected("off screen");
    return box.round().expand(borderSize());
}

}
