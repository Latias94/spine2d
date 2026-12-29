#!/usr/bin/env python3
import argparse
import json
import math
from pathlib import Path


CONSTRAINTS = {
    "ikConstraints": ("mix", "softness", "bendDirection", "active"),
    "transformConstraints": ("mixRotate", "mixX", "mixY", "mixScaleX", "mixScaleY", "mixShearY", "active"),
    "pathConstraints": ("position", "spacing", "mixRotate", "mixX", "mixY", "active"),
    "sliderConstraints": ("time", "mix", "active"),
    "physicsConstraints": (
        "inertia", "strength", "damping", "massInverse", "wind", "gravity", "mix", "reset",
        "ux", "uy", "cx", "cy", "tx", "ty", "xOffset", "xVelocity", "yOffset", "yVelocity",
        "rotateOffset", "rotateVelocity", "scaleOffset", "scaleVelocity", "remaining", "lastTime", "active",
    ),
}


DISCRETE_FIELDS = frozenset(
    {
        "active",
        "hasDark",
        "attachment.name",
        "attachment.type",
        "sequenceIndex",
        "reset",
    }
)


def load_pose(path: Path) -> dict:
    root = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(root, dict):
        raise ValueError(f"Expected a pose object in {path}")
    for key in ("bones", "slots", *CONSTRAINTS):
        if key not in root:
            continue
        items = root[key]
        if not isinstance(items, list):
            raise ValueError(f"Expected list at '{key}' in {path}: {items!r}")
        named = {}
        for item in items:
            name = item.get("name") if isinstance(item, dict) else None
            if not isinstance(name, str) or name in named:
                raise ValueError(f"Invalid or duplicate {key} name in {path}: {name!r}")
            named[name] = item
        root[key] = named
    return root


def get_float(obj: dict, key: str, default: float | None = None, *, path: str = "") -> float:
    if key not in obj:
        if default is not None:
            return float(default)
        raise ValueError(f"Missing required numeric field '{path or key}'")
    v = obj[key]
    if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
        return float(v)
    raise ValueError(f"Non-finite or invalid numeric value at '{path or key}': {v!r}")


def diff_one(r: dict, c: dict) -> dict:
    rw = r.get("world", {})
    cw = c.get("world", {})
    ra = r.get("applied", {})
    ca = c.get("applied", {})

    diffs = {}
    r_active = get_float(r, "active")
    c_active = get_float(c, "active")
    diffs["active"] = 0.0 if r_active == c_active else 1.0

    # Inactive bones are not updated by upstream runtimes. Their world/applied values are not
    # meaningful for parity, so only compare transforms for active bones.
    if not r_active or not c_active:
        return diffs

    for label, sub in (("rust.world", rw), ("cpp.world", cw), ("rust.applied", ra), ("cpp.applied", ca)):
        if not isinstance(sub, dict):
            raise ValueError(f"Expected object at '{label}': {sub!r}")

    for k in ["a", "b", "c", "d", "x", "y"]:
        diffs[f"world.{k}"] = abs(get_float(rw, k) - get_float(cw, k))
    for k in ["x", "y", "rotation", "scaleX", "scaleY", "shearX", "shearY"]:
        diffs[f"applied.{k}"] = abs(get_float(ra, k) - get_float(ca, k))
    return diffs


def get_list4(obj, key: str, *, path: str = ""):
    if key not in obj:
        return [0.0, 0.0, 0.0, 0.0]
    v = obj[key]
    if not isinstance(v, list) or len(v) != 4:
        raise ValueError(f"Expected 4-element numeric list at '{path or key}': {v!r}")
    out = []
    for idx, x in enumerate(v):
        if isinstance(x, (int, float)) and not isinstance(x, bool) and math.isfinite(x):
            out.append(float(x))
        else:
            raise ValueError(f"Non-finite or invalid numeric value at '{path or key}[{idx}]': {x!r}")
    return out


def get_str(obj: dict, key: str, default: str = "") -> str:
    if key not in obj:
        return default
    v = obj[key]
    if not isinstance(v, str):
        raise ValueError(f"Expected string at '{key}': {v!r}")
    return v


def diff_slot(r: dict, c: dict) -> dict:
    diffs = {}
    rc = get_list4(r, "color")
    cc = get_list4(c, "color")
    for i, k in enumerate(["r", "g", "b", "a"]):
        diffs[f"color.{k}"] = abs(rc[i] - cc[i])

    rhd = int(get_float(r, "hasDark", 0.0))
    chd = int(get_float(c, "hasDark", 0.0))
    diffs["hasDark"] = 0.0 if rhd == chd else 1.0

    rdc = get_list4(r, "darkColor")
    cdc = get_list4(c, "darkColor")
    for i, k in enumerate(["r", "g", "b", "a"]):
        diffs[f"darkColor.{k}"] = abs(rdc[i] - cdc[i])

    ra = r.get("attachment", None)
    ca = c.get("attachment", None)
    if isinstance(ra, dict) and isinstance(ca, dict):
        diffs["attachment.name"] = 0.0 if get_str(ra, "name") == get_str(ca, "name") else 1.0
        if "type" in ra and "type" in ca:
            diffs["attachment.type"] = abs(get_float(ra, "type", -1) - get_float(ca, "type", -1))
        else:
            diffs["attachment.type"] = 0.0
    elif ra is None and ca is None:
        diffs["attachment.name"] = 0.0
        diffs["attachment.type"] = 0.0
    else:
        diffs["attachment.name"] = 1.0
        diffs["attachment.type"] = 1.0

    rsi = int(get_float(r, "sequenceIndex", -1))
    csi = int(get_float(c, "sequenceIndex", -1))
    diffs["sequenceIndex"] = 0.0 if rsi == csi else 1.0
    return diffs


def field_value(item: dict, path: str):
    value = item
    for key in path.split("."):
        if not isinstance(value, dict) or key not in value:
            return None
        value = value[key]
    return value


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("rust_json", type=Path)
    ap.add_argument("cpp_json", type=Path)
    ap.add_argument("--top", type=int, default=20)
    ap.add_argument("--eps", type=float, default=1e-3)
    ap.add_argument("--bone", type=str, default="")
    ap.add_argument("--check", action="store_true", help="Exit with status 1 on differences or missing fields")
    args = ap.parse_args()
    if not math.isfinite(args.eps) or args.eps < 0:
        ap.error("--eps must be finite and non-negative")
    try:
        rust = load_pose(args.rust_json)
        cpp = load_pose(args.cpp_json)
    except (OSError, ValueError) as error:
        ap.error(str(error))

    failed = False
    for key in ("drawOrder", "rawDrawOrder"):
        if key not in rust and key not in cpp:
            continue
        if key not in rust or key not in cpp or rust[key] != cpp[key]:
            failed = True
            print(f"{key}: mismatch")
            print("  rust:", rust.get(key))
            print("  cpp :", cpp.get(key))
        else:
            print(f"{key}: ok")

    for label in ("bones", "slots", *CONSTRAINTS):
        if (label in rust) != (label in cpp):
            failed = True
            print(f"missing field: {label}")
        left = rust.get(label, {})
        right = cpp.get(label, {})
        names = left.keys() | right.keys()
        if label == "bones" and args.bone:
            names.add(args.bone)
        if not names:
            continue
        worst = []
        for name in sorted(names):
            if name not in left or name not in right:
                failed = True
                print(f"missing {label}: {name}")
                continue
            r, c = left[name], right[name]
            # Optional fields must still be present on both sides, even when their
            # fallback values (e.g. an empty attachment) happen to compare equal.
            missing = r.keys() ^ c.keys()
            if label == "slots" and all(isinstance(x.get("attachment"), dict) for x in (r, c)):
                missing.update(f"attachment.{k}" for k in r["attachment"].keys() ^ c["attachment"].keys())
            if missing:
                failed = True
                print(f"{label}.{name}: missing fields {sorted(missing)}")
            try:
                if label == "bones":
                    diffs = diff_one(r, c)
                elif label == "slots":
                    diffs = diff_slot(r, c)
                else:
                    diffs = {k: abs(get_float(r, k) - get_float(c, k)) for k in CONSTRAINTS[label]}
            except ValueError as error:
                failed = True
                print(f"{label}.{name}: {error}")
                continue
            changed = {
                k: d
                for k, d in diffs.items()
                if d > 0 and (k in DISCRETE_FIELDS or d >= args.eps)
            }
            if changed:
                failed = True
                worst.append((max(changed.values()), name, max(changed, key=changed.get)))
            if label == "bones" and name == args.bone:
                print(f"\n--bone {name}: per-field diffs")
                for key, diff in sorted(changed.items()):
                    print(f"  {key}\tdiff={diff:.6g}\trust={field_value(r, key)}\tcpp={field_value(c, key)}")
        print(f"{label} diff >= {args.eps}: {len(worst)}/{len(names)}")
        for diff, name, field in sorted(worst, reverse=True)[:args.top]:
            print(f"{diff:.6g}\t{name}\t{field}")

    if args.bone:
        n = args.bone
        print("\n--- bone ---")
        print("name:", n)
        print("rust:", json.dumps(rust.get("bones", {}).get(n), indent=2, sort_keys=True))
        print("cpp :", json.dumps(cpp.get("bones", {}).get(n), indent=2, sort_keys=True))

    return int(args.check and failed)


if __name__ == "__main__":
    raise SystemExit(main())
