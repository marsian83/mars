#include <QElapsedTimer>
#include <QSignalSpy>
#include <QTest>
#include <utility>

#include "enginecheck.h"

using namespace Qt::StringLiterals;

class QuitCheck : public QObject
{
    Q_OBJECT
public:
    explicit QuitCheck(std::unique_ptr<Engine> engine) : m_engine(std::move(engine)) {}

private Q_SLOTS:
    void closingStopsARunningStoreAndTheOneBehindIt();

private:
    std::unique_ptr<Engine> m_engine;
};

void QuitCheck::closingStopsARunningStoreAndTheOneBehindIt()
{
    QSignalSpy failed(m_engine.get(), &Engine::storeFailed);
    m_engine->store(u"Q"_s, kSlowExpression);
    m_engine->addToMemory(kSlowExpression);
    QTest::qWait(kSlowUnderway);
    QCOMPARE(failed.count(), 0);
    QElapsedTimer sinceClose;
    sinceClose.start();
    m_engine.reset();
    QVERIFY(sinceClose.durationElapsed() < kAbortWithin);
}

std::unique_ptr<QObject> quitCheck(std::unique_ptr<Engine> engine)
{
    return std::make_unique<QuitCheck>(std::move(engine));
}

#include "quitcheck.moc"
