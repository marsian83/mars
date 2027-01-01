find_package(Qt6 REQUIRED COMPONENTS Network Test)
pkg_check_modules(QALCULATE REQUIRED IMPORTED_TARGET libqalculate)
find_package(JKQTMathText6 REQUIRED CONFIG PATH_SUFFIXES lib/cmake/JKQTPlotter6)

set(engine_sources
    engine.h engine.cpp
    answer.h
    request.h requestkind.h
    evaluator.h evaluator.cpp
    calculation.h calculation.cpp
    newestrequest.h newestrequest.cpp
    brackets.h brackets.cpp
    unknownwords.h unknownwords.cpp
    runtogetherunits.h runtogetherunits.cpp
    resultforms.h resultforms.cpp
    matrixfunctions.h matrixfunctions.cpp
    variablestore.h variablestore.cpp
    variablelist.h variablelist.cpp
    calculatorwords.h calculatorwords.cpp
    exchangerates.h exchangerates.cpp
    ratesfile.h
    ratestries.h ratestries.cpp
    ratesdownload.h ratesdownload.cpp
    tex.h tex.cpp)

set(word_sources
    words.h suggestion.h
    vocabulary.h vocabulary.cpp
    completion.h completion.cpp
    browselist.h browselist.cpp)

set(history_sources
    historyline.h historyline.cpp
    history.h history.cpp)

set(window_sources
    key.h keyblock.h
    keytable.h keytable.cpp
    keypad.h keypad.cpp
    arrangement.h arrangement.cpp
    typedkeys.h typedkeys.cpp
    textchange.h
    edits.h edits.cpp
    shownanswer.h shownanswer.cpp
    shortnumber.h shortnumber.cpp
    matrixcells.h
    memoryname.h
    nameletter.h
    matrixdraft.h matrixdraft.cpp
    variablenaming.h variablenaming.cpp
    ratesnote.h ratesnote.cpp
    entry.h entry.cpp)

set(drawing_sources
    mathview.h mathview.cpp)

qt_add_qml_module(mars-calculator
    URI Mars.Calculator
    VERSION 1.0
    PLUGIN_TARGET mars-calculator
    OUTPUT_DIRECTORY ${PROJECT_BINARY_DIR}/Mars/Calculator
    SOURCES ${engine_sources} ${window_sources} ${drawing_sources} ${word_sources} ${history_sources}
    DEPENDENCIES QtQuick
)
target_compile_definitions(mars-calculator PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-calculator PRIVATE Qt6::Core Qt6::Gui Qt6::Network Qt6::Qml Qt6::Quick
    PkgConfig::QALCULATE
    JKQTPlotter6::JKQTMathText6)

set(calculator_module_dir ${PROJECT_BINARY_DIR}/Mars/Calculator)
set(calculator_install_dir ${MARS_QML_INSTALL_DIR}/Mars/Calculator)
install(TARGETS mars-calculator LIBRARY DESTINATION ${calculator_install_dir} COMPONENT calculator)
install(FILES ${calculator_module_dir}/qmldir ${calculator_module_dir}/mars-calculator.qmltypes
    DESTINATION ${calculator_install_dir} COMPONENT calculator)

qt_add_executable(mars-calculator-check
    enginecheck.h enginecheck.cpp
    requestcheck.cpp
    featurecheck.cpp
    matrixcheck.cpp
    variablecheck.cpp
    wordcheck.cpp
    ratescheck.cpp
    quitcheck.cpp
    matrixdraft.h matrixdraft.cpp
    textchange.h
    ${engine_sources}
    ${word_sources})
set_target_properties(mars-calculator-check PROPERTIES EXCLUDE_FROM_ALL TRUE)
target_compile_definitions(mars-calculator-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-calculator-check PRIVATE Qt6::Core Qt6::Network Qt6::Qml Qt6::Test
    PkgConfig::QALCULATE)

qt_add_executable(mars-calculator-tex-check texcheck.cpp tex.h tex.cpp)
set_target_properties(mars-calculator-tex-check PROPERTIES EXCLUDE_FROM_ALL TRUE)
target_compile_definitions(mars-calculator-tex-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-calculator-tex-check PRIVATE Qt6::Core Qt6::Test PkgConfig::QALCULATE)

qt_add_executable(mars-calculator-window-check
    windowcheck.h windowcheck.cpp
    fielddrawing.h
    keytablecheck.cpp
    arrangementcheck.cpp
    keypadcheck.cpp
    editcheck.cpp
    shownanswercheck.cpp
    shortnumbercheck.cpp
    echocheck.cpp
    entrycheck.cpp
    matrixdraftcheck.cpp
    variablenamingcheck.cpp
    historycheck.cpp
    completioncheck.cpp
    ratesnotecheck.cpp
    answer.h
    ${window_sources}
    ${word_sources}
    ${history_sources})
set_target_properties(mars-calculator-window-check PROPERTIES EXCLUDE_FROM_ALL TRUE)
target_compile_definitions(mars-calculator-window-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-calculator-window-check PRIVATE Qt6::Core Qt6::Qml Qt6::Test)
