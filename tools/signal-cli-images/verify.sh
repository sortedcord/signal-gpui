#!/usr/bin/env bash
# Build and verify an experimental overlay without modifying the installed signal-cli.
set -euo pipefail

if [[ $# != 5 ]]; then
    echo "Usage: bash $0 SIGNAL_CLI_GIT SIGNAL_CLI_DISTRIBUTION JAVA_HOME ECJ_JAR NEW_OUTPUT_DIR" >&2
    exit 2
fi

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
source_repo=$(realpath -- "$1")
stock_lib=$(realpath -- "$2/lib")
jre=$(realpath -- "$3")
ecj=$(realpath -- "$4")
out=$(realpath -m -- "$5")
pin=8890c1bb7fd266444e83f6c5a91a7d5b6095d2b3
patch="$here/signal-cli-v0.14.10.patch"

test "$(git -C "$source_repo" rev-parse 'v0.14.10^{commit}')" = "$pin"
test -f "$stock_lib/signal-cli-0.14.10.jar"
test -f "$stock_lib/signal-service-java-2.15.3_unofficial_157.jar"
jars=("$stock_lib"/*.jar)
compile_cp=$(IFS=:; echo "${jars[*]}")
mkdir -m 700 -- "$out"
mkdir -- "$out/source" "$out/overlay" "$out/probe"
git -C "$source_repo" archive "$pin" | tar -xf - -C "$out/source"

(
    cd -- "$out/source"
    # Keep git apply independent of any repository containing the chosen output directory.
    git init -q
    git apply --check "$patch"
    git apply "$patch"
    mapfile -t sources < <(git apply --numstat "$patch" | cut -f3 | grep -E '(^|/)src/main/java/')
    "$jre/bin/java" -jar "$ecj" -25 -proc:none -nowarn -cp "$compile_cp" \
        -d "$out/overlay" "${sources[@]}"
)
"$jre/bin/java" -jar "$ecj" -25 -proc:none -nowarn -cp "$out/overlay:$compile_cp" \
    -d "$out/probe" "$here/ImageCacheProbe.java"

isolate() {
    timeout 30s bwrap --unshare-net --unshare-pid --die-with-parent --clearenv \
        --setenv HOME /tmp --setenv PATH /usr/bin --ro-bind /usr /usr \
        --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc --dev /dev --tmpfs /tmp \
        --ro-bind "$jre" /opt/java --ro-bind "$stock_lib" /opt/libs \
        --ro-bind "$out/overlay" /opt/overlay --ro-bind "$out/probe" /opt/probe --chdir /tmp "$@"
}
isolate /opt/java/bin/java -Djava.awt.headless=true -cp '/opt/probe:/opt/overlay:/opt/libs/*' \
    org.asamk.signal.manager.helper.ImageCacheProbe

cli() {
    isolate /opt/java/bin/java --enable-native-access=ALL-UNNAMED -cp '/opt/overlay:/opt/libs/*' \
        org.asamk.signal.Main "$@"
}
test "$(cli --version)" = "signal-cli 0.14.10"

for mode in default images; do
    flags=()
    if [[ $mode == images ]]; then
        flags+=(--receive-images-only)
    fi
    cli --data-dir /tmp/sgi-accountless --trust-new-identities on-first-use jsonRpc --receive-mode=manual \
        --ignore-attachments --ignore-stories --ignore-avatars --ignore-stickers "${flags[@]}" \
        >"$out/replies.jsonl" <<'EOF'
{"jsonrpc":"2.0","id":1,"method":"listAccounts"}
{"jsonrpc":"2.0","id":2,"method":"subscribeReceive"}
EOF
    python3 - "$out/replies.jsonl" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as replies:
    frames = [json.loads(line) for line in replies]
assert len(frames) == 2
assert {frame["id"]: frame["result"] for frame in frames} == {1: [], 2: 0}
PY
done

printf '#!/usr/bin/env bash\nexec %q --enable-native-access=ALL-UNNAMED -cp %q org.asamk.signal.Main "$@"\n' \
    "$jre/bin/java" "$out/overlay:$stock_lib/*" >"$out/signal-cli-sgi"
chmod 700 "$out/signal-cli-sgi"
echo "Accountless JSON-RPC launch passed with and without image opt-in."
echo "Experimental launcher: $out/signal-cli-sgi"
