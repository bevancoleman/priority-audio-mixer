#!/bin/sh
# Run the QML unit tests (tests/qml/tst_*.qml) with Qt's qmltestrunner, offscreen.
#
# The app's QML is compiled into a module by cxx-qt, which qmltestrunner cannot see. So the files
# are copied to a scratch directory next to a hand-written qmldir that makes `Format` a singleton
# again, and the tests import that directory. The tests give the pages a mock `backend`, so none of
# the Rust code runs.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir "$work/qml"
cp "$root"/qml/*.qml "$work/qml/"
rm "$work/qml/Main.qml"
{
    echo "singleton Format 1.0 Format.qml"
    for f in "$work"/qml/*Page.qml; do
        name=$(basename "$f" .qml)
        echo "$name 1.0 $name.qml"
    done
} >"$work/qml/qmldir"
cp -r "$here" "$work/tests"

export QT_QPA_PLATFORM=offscreen QT_QPA_PLATFORMTHEME= QT_NO_XDG_DESKTOP_PORTAL=1
export QT_QUICK_BACKEND=software
export QT_LOGGING_RULES="kf.iconthemes.warning=false"
# A test that prints a warning has gone wrong somewhere, so warnings fail the run.
export QT_FATAL_WARNINGS=1
exec timeout 120 /usr/lib/qt6/bin/qmltestrunner -input "$work/tests" -import /usr/lib/qt6/qml "$@"
