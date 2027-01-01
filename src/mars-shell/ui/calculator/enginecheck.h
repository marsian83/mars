#pragma once

#include <QObject>
#include <chrono>
#include <memory>

#include "engine.h"

using namespace std::chrono_literals;

inline constexpr std::chrono::milliseconds kAnswerWait = 8s;
inline constexpr std::chrono::milliseconds kSlowUnderway = 300ms;
inline constexpr std::chrono::milliseconds kAbortWithin = 1s;
inline const QString kSlowExpression = QStringLiteral("sum(sqrt(x)*sin(x); 1; 10^9)");

class EngineCheck : public QObject
{
public:
    explicit EngineCheck(Engine &engine) : m_engine(engine) {}

protected:
    Answer committed(const QString &text);
    Answer live(const QString &text);

    Engine &m_engine;
};

std::unique_ptr<QObject> requestCheck(Engine &engine);
std::unique_ptr<QObject> featureCheck(Engine &engine);
std::unique_ptr<QObject> matrixCheck(Engine &engine);
std::unique_ptr<QObject> variableCheck(Engine &engine);
std::unique_ptr<QObject> wordCheck(Engine &engine);
std::unique_ptr<QObject> ratesCheck(Engine &engine);
std::unique_ptr<QObject> quitCheck(std::unique_ptr<Engine> engine);
