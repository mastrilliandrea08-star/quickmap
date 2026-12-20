#!/bin/sh
# Engine test with a virtual mouse (python-evdev). Uses a temporary config and a
# separate socket, so the real configuration is never touched.
# Emitted keys are F21-F24 (harmless) and the modifiers. Usage: ./tests/run_engine_test.sh
set -e
cd "$(dirname "$0")/.."
BIN=${BIN:-target/release/quickmap}
export QM_TEST_DIR=$(mktemp -d)
mkdir -p "$QM_TEST_DIR/cfg/quickmap" "$QM_TEST_DIR/run"
cat > "$QM_TEST_DIR/cfg/quickmap/config.json" <<JSON
{"enabled": true,
 "profiles": [{"name":"Test","device":"QMTest Mouse","active":true,"mappings":[
   {"trigger":275,"action":{"type":"keys","keys":[29,194]}},
   {"trigger":276,"action":{"type":"macro","id":1}},
   {"trigger":4096,"action":{"type":"keys","keys":[193]}},
   {"trigger":274,"action":{"type":"command","cmd":"touch $QM_TEST_DIR/cmd_ok"}},
   {"trigger":273,"action":{"type":"disabled"}}]}],
 "macros": [{"id":1,"name":"M","repeat":false,"steps":[
   {"keys":[192],"hold":40,"delay":30},{"keys":[42,191],"hold":20,"delay":0}]}]}
JSON
QM_KEEP_ENABLED=1 QM_VIRTUAL_NAME="QuickMap Test" XDG_CONFIG_HOME=$QM_TEST_DIR/cfg XDG_RUNTIME_DIR=$QM_TEST_DIR/run DBUS_SESSION_BUS_ADDRESS=disabled: "$BIN" --tray 2>"$QM_TEST_DIR/log" &
PID=$!
sleep 0.8
python3 tests/engine_test.py || true
kill $PID
cat "$QM_TEST_DIR/log"
echo "mouse grabs: $(grep -c remapping "$QM_TEST_DIR/log") (must be 1)"
rm -rf "$QM_TEST_DIR"
