#!/usr/bin/env python3
"""Cross-platform C++ Spine 4.3 oracle builder and runner (Python 3.11+).

Supports both `pose` and `render` modes using `g++` or `clang++` on Windows,
Linux, and macOS without requiring zsh.
"""
from __future__ import annotations

import argparse
import concurrent.futures
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from upstream_baseline import git_head, git_is_dirty, load_baseline

ROOT_DIR = Path(__file__).resolve().parent.parent
PATCH_SCRIPT = ROOT_DIR / "scripts" / "patch_spine_runtimes_oracle.py"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def resolve_runtimes_dir(explicit: str | None, expected_head: str) -> Path:
    if explicit:
        p = Path(explicit).resolve()
        if not p.is_dir():
            raise RuntimeError(f"Missing --runtimes-dir: {p}")
        return p

    env_dir = os.environ.get("SPINE2D_UPSTREAM_RUNTIMES_DIR", "").strip()
    if env_dir:
        p = Path(env_dir).resolve()
        if not p.is_dir():
            raise RuntimeError(f"Missing SPINE2D_UPSTREAM_RUNTIMES_DIR: {p}")
        return p

    candidates = [
        ROOT_DIR / "repo-ref" / "spine-runtimes",
        ROOT_DIR / ".cache" / "spine-runtimes",
        ROOT_DIR / "third_party" / "spine-runtimes",
    ]
    first_existing: Path | None = None
    for cand in candidates:
        if cand.is_dir():
            if first_existing is None:
                first_existing = cand
            if git_head(cand) == expected_head:
                return cand
    if first_existing is not None:
        return first_existing
    raise RuntimeError(
        "Missing upstream spine-runtimes checkout. Set SPINE2D_UPSTREAM_RUNTIMES_DIR "
        "or pass --runtimes-dir."
    )


def resolve_build_dir() -> Path:
    explicit = os.environ.get("SPINE2D_ORACLE_BUILD_DIR", "").strip()
    if explicit:
        return Path(explicit).resolve()
    return (ROOT_DIR / ".cache" / "spine2d-oracle").resolve()


def resolve_compiler() -> tuple[str, str]:
    env_cxx = os.environ.get("SPINE2D_ORACLE_CXX", "").strip()
    candidates = [env_cxx] if env_cxx else (["g++", "clang++"] if os.name == "nt" else ["clang++", "g++"])
    for cand in candidates:
        if not cand:
            continue
        exe = shutil.which(cand)
        if exe:
            proc = subprocess.run(
                [exe, "--version"],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                check=False,
            )
            ver = (proc.stdout or proc.stderr).splitlines()[0].strip() if (proc.stdout or proc.stderr) else "unknown"
            return exe, ver
    raise RuntimeError(
        "No supported C++ compiler found (tried g++/clang++). Set SPINE2D_ORACLE_CXX."
    )


def find_spine_cpp_paths(runtimes_dir: Path) -> tuple[Path, Path, Path, Path]:
    spine_c_include = runtimes_dir / "spine-c" / "include"
    spine_c_src = runtimes_dir / "spine-c" / "src"
    if not (spine_c_include / "spine-c.h").is_file() or not (spine_c_src / "extensions.cpp").is_file():
        raise RuntimeError(f"Missing spine-c sources under: {runtimes_dir / 'spine-c'}")

    for base in (runtimes_dir / "spine-cpp", runtimes_dir / "spine-cpp" / "spine-cpp"):
        inc = base / "include"
        src = base / "src" / "spine"
        if inc.is_dir() and src.is_dir():
            return spine_c_include, spine_c_src, inc, src
    raise RuntimeError(f"Missing spine-cpp sources under: {runtimes_dir / 'spine-cpp'}")


def compile_object(
    cxx: str,
    cxxflags: list[str],
    includes: list[str],
    src: Path,
    obj: Path,
) -> None:
    obj.parent.mkdir(parents=True, exist_ok=True)
    cmd = [cxx, *cxxflags, *includes, "-c", str(src), "-o", str(obj)]
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(
            f"Failed compiling {src}:\nCMD: {' '.join(cmd)}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )


def build_oracle(
    *,
    mode: str,
    runtimes_dir: Path,
    force_rebuild: bool = False,
    allow_mismatch: bool = False,
    allow_dirty: bool = False,
) -> Path:
    baseline = load_baseline()
    upstream_head = git_head(runtimes_dir)
    if not upstream_head:
        raise RuntimeError(f"Upstream runtimes dir is not a git repo (unknown commit): {runtimes_dir}")
    if not allow_dirty and git_is_dirty(runtimes_dir):
        raise RuntimeError(
            f"Upstream runtimes checkout is dirty: {runtimes_dir} (set SPINE2D_ORACLE_ALLOW_DIRTY=1 to override)"
        )
    if upstream_head != baseline.commit and not allow_mismatch:
        raise RuntimeError(
            f"spine-runtimes checkout mismatch: expected {baseline.commit}, got {upstream_head}. "
            "Set SPINE2D_ORACLE_ALLOW_BASELINE_MISMATCH=1 only when intentionally overriding."
        )

    spine_c_inc, spine_c_src, spine_cpp_inc, spine_cpp_src = find_spine_cpp_paths(runtimes_dir)
    driver_cpp = (
        ROOT_DIR / "scripts" / "spine_cpp_lite_oracle.cpp"
        if mode == "pose"
        else ROOT_DIR / "scripts" / "spine_cpp_lite_render_oracle.cpp"
    )
    if not driver_cpp.is_file():
        raise RuntimeError(f"Missing oracle driver: {driver_cpp}")

    cxx, cxx_ver = resolve_compiler()
    debug = os.environ.get("SPINE2D_ORACLE_DEBUG", "0") == "1"
    asan = os.environ.get("SPINE2D_ORACLE_ASAN", "0") == "1"

    cxxflags = (
        ["-std=c++11", "-O0", "-g", "-fno-omit-frame-pointer", "-fno-exceptions", "-fno-rtti"]
        if debug
        else ["-std=c++11", "-O2", "-fno-exceptions", "-fno-rtti"]
    )
    ldflags: list[str] = []
    if asan:
        cxxflags.extend(["-fsanitize=address", "-fno-omit-frame-pointer"])
        ldflags.append("-fsanitize=address")

    build_dir = resolve_build_dir()
    build_dir.mkdir(parents=True, exist_ok=True)
    is_dirty = git_is_dirty(runtimes_dir)

    # Isolate per-invocation staging so concurrent pose/render builds never clobber each other
    # or pollute shared caches when building from a dirty upstream checkout.
    stage_dir = Path(tempfile.mkdtemp(prefix=f"stage-{mode}-", dir=str(build_dir)))
    patched_slider = stage_dir / "Slider.cpp"

    try:
        subprocess.run(
            [
                sys.executable,
                str(PATCH_SCRIPT),
                "--in",
                str(spine_cpp_src / "Slider.cpp"),
                "--out",
                str(patched_slider),
            ],
            check=True,
        )

        key_payload = {
            "mode": mode,
            "upstream_head": upstream_head,
            "dirty": is_dirty,
            "driver_sha256": sha256_file(driver_cpp),
            "patch_script_sha256": sha256_file(PATCH_SCRIPT),
            "patched_slider_sha256": sha256_file(patched_slider),
            "cxx": cxx,
            "cxx_version": cxx_ver,
            "cxxflags": cxxflags,
            "ldflags": ldflags,
        }
        build_hash = hashlib.sha256(
            json.dumps(key_payload, sort_keys=True).encode("utf-8")
        ).hexdigest()[:16]

        exe_suffix = ".exe" if os.name == "nt" else ""
        if is_dirty:
            # Never reuse or populate the shared clean cache from a dirty checkout.
            out_bin = build_dir / f"spine_cpp_lite_{mode}_oracle_dirty_{os.getpid()}_{build_hash}{exe_suffix}"
            meta_file = None
            obj_dir = stage_dir / "obj"
        else:
            out_bin = build_dir / f"spine_cpp_lite_{mode}_oracle_{build_hash}{exe_suffix}"
            meta_file = out_bin.with_suffix(out_bin.suffix + ".meta.json")
            if not force_rebuild and out_bin.is_file() and meta_file.is_file():
                try:
                    if json.loads(meta_file.read_text(encoding="utf-8")) == key_payload:
                        return out_bin
                except Exception:
                    pass
            obj_dir = stage_dir / "obj"

        obj_dir.mkdir(parents=True, exist_ok=True)

        spine_cpp_sources = sorted(
            p for p in spine_cpp_src.glob("*.cpp") if p.name != "Slider.cpp"
        )
        spine_c_gen_sources = sorted((spine_c_src / "generated").glob("*.cpp"))
        lib_sources = [spine_c_src / "extensions.cpp", *spine_c_gen_sources, *spine_cpp_sources, patched_slider]

        includes = [f"-I{spine_c_inc}", f"-I{spine_c_src}", f"-I{spine_cpp_inc}"]

        # Reuse prebuilt clean objects when present (without mutating shared dir mid-compile).
        shared_obj_dir: Path | None = None
        if not is_dirty:
            lib_key_payload = {
                k: key_payload[k]
                for k in ("upstream_head", "patch_script_sha256", "patched_slider_sha256", "cxx", "cxx_version", "cxxflags")
            }
            lib_hash = hashlib.sha256(
                json.dumps(lib_key_payload, sort_keys=True).encode("utf-8")
            ).hexdigest()[:16]
            shared_obj_dir = build_dir / f"obj_{lib_hash}"
            shared_obj_dir.mkdir(parents=True, exist_ok=True)

        lib_objects: list[Path] = []
        compile_jobs: list[tuple[Path, Path, Path | None]] = []
        for idx, src in enumerate(lib_sources):
            rel_tag = hashlib.sha256(str(src.name).encode("utf-8")).hexdigest()[:10]
            obj_name = f"{idx:03d}_{src.stem}_{rel_tag}.o"
            if shared_obj_dir is not None and not force_rebuild and (shared_obj_dir / obj_name).is_file():
                lib_objects.append(shared_obj_dir / obj_name)
            else:
                staged_obj = obj_dir / obj_name
                lib_objects.append(staged_obj)
                publish_obj = (shared_obj_dir / obj_name) if shared_obj_dir is not None else None
                compile_jobs.append((src, staged_obj, publish_obj))

        driver_obj = obj_dir / f"driver_{mode}_{build_hash}.o"
        compile_jobs.append((driver_cpp, driver_obj, None))

        max_workers = max(1, os.cpu_count() or 4)
        if compile_jobs:
            with concurrent.futures.ThreadPoolExecutor(max_workers=max_workers) as pool:
                futs = [
                    (pool.submit(compile_object, cxx, cxxflags, includes, src, staged_obj), staged_obj, publish_obj)
                    for src, staged_obj, publish_obj in compile_jobs
                ]
                for fut, staged_obj, publish_obj in futs:
                    fut.result()
                    if publish_obj is not None:
                        tmp_pub = publish_obj.with_suffix(f".{os.getpid()}.tmp")
                        shutil.copy2(staged_obj, tmp_pub)
                        os.replace(tmp_pub, publish_obj)

        # Link into staging and atomically publish the final executable.
        staged_bin = stage_dir / out_bin.name
        rsp_path = stage_dir / f"link_{mode}_{build_hash}.rsp"
        rsp_lines = [str(driver_obj), *(str(o) for o in lib_objects)]
        rsp_path.write_text("\n".join(f'"{p.replace(chr(92), "/")}"' for p in rsp_lines) + "\n", encoding="utf-8")

        link_cmd = [cxx, f"@{rsp_path}", *ldflags, "-o", str(staged_bin)]
        proc = subprocess.run(link_cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
        if proc.returncode != 0:
            raise RuntimeError(f"Failed linking C++ oracle ({mode}):\n{proc.stdout}\n{proc.stderr}")

        tmp_bin = out_bin.with_suffix(f"{out_bin.suffix}.{os.getpid()}.tmp")
        shutil.copy2(staged_bin, tmp_bin)
        os.replace(tmp_bin, out_bin)
        if meta_file is not None:
            tmp_meta = meta_file.with_suffix(f".{os.getpid()}.tmp")
            tmp_meta.write_text(json.dumps(key_payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            os.replace(tmp_meta, meta_file)
        return out_bin
    finally:
        shutil.rmtree(stage_dir, ignore_errors=True)


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description="Build and run cross-platform Spine C++ oracle.")
    ap.add_argument("--mode", choices=["pose", "render"], required=True)
    ap.add_argument("--runtimes-dir", default=None)
    ap.add_argument("--build-only", action="store_true")
    ap.add_argument("--force-rebuild", action="store_true")
    ap.add_argument("--allow-baseline-mismatch", action="store_true")
    ap.add_argument("--allow-dirty", action="store_true")
    args, forward = ap.parse_known_args(argv)
    if forward and forward[0] == "--":
        forward = forward[1:]

    baseline = load_baseline()
    runtimes_dir = resolve_runtimes_dir(args.runtimes_dir, baseline.commit)
    bin_path = build_oracle(
        mode=args.mode,
        runtimes_dir=runtimes_dir,
        force_rebuild=args.force_rebuild or os.environ.get("SPINE2D_ORACLE_FORCE_REBUILD", "0") == "1",
        allow_mismatch=args.allow_baseline_mismatch or os.environ.get("SPINE2D_ORACLE_ALLOW_BASELINE_MISMATCH", "0") == "1",
        allow_dirty=args.allow_dirty or os.environ.get("SPINE2D_ORACLE_ALLOW_DIRTY", "0") == "1",
    )
    if args.build_only:
        print(str(bin_path))
        return 0

    proc = subprocess.run([str(bin_path), *forward], check=False)
    return proc.returncode


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
