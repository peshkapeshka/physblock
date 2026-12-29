#!/bin/sh
# Помощник автора аддона.
#   tools/addon.sh check ПАПКА_АДДОНА            — быстрая проверка типов против этого physblock, без лаунчера
#   tools/addon.sh pack  ПАПКА_АДДОНА КУДА.hmod  — собрать пакет
# Зависимость physblock в Cargo.toml аддона вписывать нельзя (её добавляет лаунчер), поэтому
# check работает с копией Cargo.toml в target/addon-check/.
set -e
here=$(cd "$(dirname "$0")/.." && pwd)
what=$1; addon=$(cd "$2" && pwd)
case "$what" in
check)
    work="$addon/target/addon-check"
    mkdir -p "$work"
    sed "s#\"\.horizon/sdk/#\"$here/.horizon/sdk/#" "$addon/Cargo.toml" > "$work/Cargo.toml"
    printf 'physblock = { package = "mod-physblock", path = "%s" }\n\n[workspace]\n' "$here" >> "$work/Cargo.toml"
    ln -sfn "$addon/src" "$work/src"
    [ -f "$work/Cargo.lock" ] || cp "$here/Cargo.lock" "$work/Cargo.lock"
    cd "$work"
    # Предупреждения самого physblock здесь ни к чему.
    exec cargo check --message-format short 2>&1 | grep -v "^$here/src/"
    ;;
pack)
    exec python3 -I - "$addon" "$3" <<'PY'
import os, sys, zipfile
root, out = sys.argv[1:]
keep = {"Cargo.toml", "Cargo.lock", "horizon-mod.toml", "README.md", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md", "src", "assets", "data"}
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for d, dirs, files in os.walk(root):
        dirs[:] = sorted(x for x in dirs if d != root or x in keep)
        for f in sorted(files):
            if d == root and f not in keep and not f.startswith("LICENSE"):
                continue
            p = os.path.join(d, f)
            name = os.path.relpath(p, root)
            # Лаунчер принимает список чужого кода только под именем NOTICE.
            name = "NOTICE" if name == "THIRD_PARTY_NOTICES.md" else name
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            with open(p, "rb") as fh:
                z.writestr(info, fh.read())
print(out)
PY
    ;;
*) sed -n 2,6p "$0"; exit 2 ;;
esac
