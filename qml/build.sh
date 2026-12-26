#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
out=target/qml/WindowSource
ryo=/usr/lib/qt6/qml/Ryoku/Ryogami
mkdir -p "$out"
/usr/lib/qt6/moc $(pkg-config --cflags Qt6Quick) qml/windows.cpp -o "$out/windows.moc"
c++ -std=c++20 -O2 -shared -fPIC -I"$out" qml/windows.cpp -o "$out/libwindows.so.tmp" \
    -L"$ryo" -Wl,-rpath,"$ryo" -lryogami-picker $(pkg-config --cflags --libs Qt6Quick)
mv "$out/libwindows.so.tmp" "$out/libwindows.so"
printf 'module WindowSource\nplugin windows\n' > "$out/qmldir"
