#include "enginecheck.h"

#include <QCoreApplication>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

Answer EngineCheck::committed(const QString &text)
{
    QSignalSpy answers(&m_engine, &Engine::committed);
    m_engine.commit(text);
    if (!answers.wait(kAnswerWait))
        return {.error = u"no answer"_s};
    return answers.takeFirst().at(0).value<Answer>();
}

Answer EngineCheck::live(const QString &text)
{
    m_engine.evaluate(text);
    if (!QTest::qWaitFor([&] { return m_engine.live().expression == text; }, kAnswerWait))
        return {.error = u"no answer"_s};
    return m_engine.live();
}

int main(int argc, char **argv)
{
    QCoreApplication application(argc, argv);
    const QTemporaryDir dataHome;
    qputenv("XDG_DATA_HOME", dataHome.path().toLocal8Bit());
    auto engine = std::make_unique<Engine>();
    engine->setFetchesRates(false);
    const std::unique_ptr<QObject> checks[] = {requestCheck(*engine),       featureCheck(*engine),
                                               matrixCheck(*engine),        variableCheck(*engine),
                                               wordCheck(*engine),          ratesCheck(*engine),
                                               quitCheck(std::move(engine))};
    int failures = 0;
    for (const auto &check : checks)
        failures += QTest::qExec(check.get(), argc, argv);
    return failures;
}
