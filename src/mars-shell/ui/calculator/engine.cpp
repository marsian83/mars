#include "engine.h"

#include "evaluator.h"
#include "request.h"

using namespace Qt::StringLiterals;

Engine::Engine(QObject *parent)
    : QObject(parent)
    , m_evaluator(std::make_unique<Evaluator>(m_newest))
{
    m_evaluator->moveToThread(&m_thread);
    connect(&m_thread, &QThread::started, m_evaluator.get(), &Evaluator::load);
    connect(&m_thread, &QThread::finished, m_evaluator.get(), &Evaluator::unload);
    connect(m_evaluator.get(), &Evaluator::answered, this, &Engine::receive);
    connect(m_evaluator.get(), &Evaluator::variablesListed, this, &Engine::list);
    connect(m_evaluator.get(), &Evaluator::stored, this, &Engine::stored);
    connect(m_evaluator.get(), &Evaluator::storeFailed, this, &Engine::storeFailed);
    connect(m_evaluator.get(), &Evaluator::deleteFailed, this, &Engine::deleteFailed);
    connect(m_evaluator.get(), &Evaluator::wordsListed, &m_vocabulary, &Vocabulary::replace);
    connect(m_evaluator.get(), &Evaluator::commitRenewed, this, &Engine::commitRenewed);
    m_thread.setObjectName(u"calculator"_s);
    m_thread.start();
}

Engine::~Engine()
{
    m_newest.stopAll();
    m_thread.quit();
    m_thread.wait();
}

void Engine::setAngle(Angle angle)
{
    if (angle == m_angle)
        return;
    m_angle = angle;
    Q_EMIT angleChanged();
}

void Engine::setNumberFormat(NumberFormat numberFormat)
{
    if (numberFormat == m_numberFormat)
        return;
    m_numberFormat = numberFormat;
    Q_EMIT numberFormatChanged();
}

void Engine::setPrecision(int precision)
{
    if (precision == m_precision)
        return;
    m_precision = precision;
    Q_EMIT precisionChanged();
}

void Engine::setDecimals(int decimals)
{
    if (decimals == m_decimals)
        return;
    m_decimals = decimals;
    Q_EMIT decimalsChanged();
}

void Engine::setFetchesRates(bool fetches)
{
    Evaluator *evaluator = m_evaluator.get();
    QMetaObject::invokeMethod(evaluator,
                              [evaluator, fetches] { evaluator->setFetchesRates(fetches); });
}

void Engine::evaluate(const QString &text)
{
    ask(requestFor(RequestKind::Live, text));
}

void Engine::commit(const QString &text)
{
    ask(requestFor(RequestKind::Commit, text));
}

void Engine::cancel()
{
    m_newest.cancel(++m_lastSerial);
}

void Engine::store(const QString &name, const QString &expression)
{
    Evaluator *evaluator = m_evaluator.get();
    const Request request = requestFor(RequestKind::Store, expression);
    QMetaObject::invokeMethod(evaluator,
                              [evaluator, name, request] { evaluator->store(name, request); });
}

void Engine::addToMemory(const QString &expression)
{
    changeMemory(MemoryChange::Add, expression);
}

void Engine::subtractFromMemory(const QString &expression)
{
    changeMemory(MemoryChange::Subtract, expression);
}

void Engine::deleteVariable(const QString &name)
{
    Evaluator *evaluator = m_evaluator.get();
    QMetaObject::invokeMethod(evaluator, [evaluator, name] { evaluator->deleteVariable(name); });
}

void Engine::changeMemory(MemoryChange change, const QString &expression)
{
    Evaluator *evaluator = m_evaluator.get();
    const Request request = requestFor(RequestKind::Store, expression);
    QMetaObject::invokeMethod(
        evaluator, [evaluator, change, request] { evaluator->changeMemory(change, request); });
}

Request Engine::requestFor(RequestKind kind, const QString &text) const
{
    return {.kind = kind,
            .text = text,
            .angle = m_angle,
            .numberFormat = m_numberFormat,
            .precision = m_precision,
            .decimals = m_decimals};
}

void Engine::ask(Request request)
{
    request.serial = ++m_lastSerial;
    m_newest.arrived(request.kind, request.serial);
    Evaluator *evaluator = m_evaluator.get();
    QMetaObject::invokeMethod(evaluator, [evaluator, request] { evaluator->answer(request); });
}

void Engine::receive(const Request &request, const Answer &answer)
{
    if (request.kind == RequestKind::Commit) {
        Q_EMIT committed(answer);
        return;
    }
    if (request.serial != m_lastSerial)
        return;
    const Answer shown = answer.error.isEmpty() ? answer : Answer{.expression = answer.expression};
    if (shown == m_live)
        return;
    m_live = shown;
    Q_EMIT liveChanged();
}

void Engine::list(const VariablesSnapshot &snapshot)
{
    m_variables.replace(snapshot.variables);
    if (snapshot.freeLetters == m_freeLetters && snapshot.memory == m_memory)
        return;
    m_freeLetters = snapshot.freeLetters;
    m_memory = snapshot.memory;
    Q_EMIT variablesChanged();
}
