#!/usr/bin/env python3
"""Verify the pinned upstream Spine runtime baseline (Python 3.11+)."""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

from upstream_baseline import git_is_dirty, load_baseline, load_upstream_baseline


def run(argv: list[str], *, cwd: Path | None = None) -> str:
    proc = subprocess.run(
        argv,
        cwd=str(cwd) if cwd else None,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            "Command failed:\n"
            f"  cwd: {cwd}\n"
            f"  cmd: {' '.join(argv)}\n"
            f"  code: {proc.returncode}\n"
            f"  stdout:\n{proc.stdout}\n"
            f"  stderr:\n{proc.stderr}\n"
        )
    return proc.stdout.strip()


def resolve_local_ref(repo: Path, ref: str) -> str:
    for candidate in (ref, f"refs/heads/{ref}", f"refs/remotes/origin/{ref}", f"{ref}^{{commit}}"):
        proc = subprocess.run(
            ["git", "-C", str(repo), "rev-parse", "--verify", f"{candidate}^{{commit}}"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        if proc.returncode == 0:
            return proc.stdout.strip()
    raise RuntimeError(f"Could not resolve ref '{ref}' in local repo {repo}")


def ensure_checkout(repo_url: str, cache: Path) -> None:
    if (cache / ".git").is_dir():
        return
    if cache.exists():
        raise RuntimeError(f"Cache exists but is not a git checkout: {cache}")
    cache.parent.mkdir(parents=True, exist_ok=True)
    run(["git", "clone", "--filter=blob:none", "--no-checkout", repo_url, str(cache)])


def fetch_ref(cache: Path, ref: str) -> str:
    run(["git", "-C", str(cache), "fetch", "--depth", "1", "origin", ref])
    return run(["git", "-C", str(cache), "rev-parse", "FETCH_HEAD^{commit}"])


def main(argv: list[str]) -> int:
    toml_baseline = load_baseline()
    baseline = load_upstream_baseline()

    if toml_baseline.commit != baseline.target_commit:
        raise RuntimeError(
            "Baseline mismatch between spine-upstream.toml and scripts/upstream_baseline.json: "
            f"{toml_baseline.commit} != {baseline.target_commit}"
        )

    ap = argparse.ArgumentParser(
        description="Verify the pinned upstream Spine runtime baseline.",
        allow_abbrev=False,
    )
    ap.add_argument(
        "--repo",
        default=None,
        help="Offline read-only check against an existing local spine-runtimes git checkout.",
    )
    ap.add_argument("--allow-dirty", action="store_true", help="Allow dirty local --repo tree.")
    ap.add_argument("--cache", default=".cache/spine-runtimes-baseline")
    ap.add_argument("--repo-url", default=baseline.repo_url)
    ap.add_argument("--ref", default=baseline.upstream_ref)
    ap.add_argument("--comparison-branch", default=baseline.comparison_branch)
    args = ap.parse_args(argv)

    if args.repo:
        repo_path = Path(args.repo).resolve()
        if not (repo_path / ".git").exists():
            raise RuntimeError(f"Local --repo is not a git checkout: {repo_path}")
        if not args.allow_dirty and git_is_dirty(repo_path):
            raise RuntimeError(
                f"Local --repo checkout is dirty: {repo_path} (pass --allow-dirty to override)"
            )
        pinned_commit = resolve_local_ref(repo_path, args.ref)
        head_commit = resolve_local_ref(repo_path, "HEAD")
        if head_commit != pinned_commit:
            raise RuntimeError(
                f"Local --repo HEAD ({head_commit}) does not match pinned ref {args.ref} ({pinned_commit})"
            )
        branch_commit = resolve_local_ref(repo_path, args.comparison_branch)
        git_dir = repo_path
        source_desc = f"local:{repo_path}"
    else:
        cache = Path(args.cache).resolve()
        ensure_checkout(args.repo_url, cache)
        pinned_commit = fetch_ref(cache, args.ref)
        branch_commit = fetch_ref(cache, args.comparison_branch)
        git_dir = cache
        source_desc = args.repo_url

    if args.ref == baseline.upstream_ref and pinned_commit != baseline.target_commit:
        raise RuntimeError(
            f"Configured ref {args.ref} resolved to {pinned_commit}, "
            f"expected {baseline.target_commit}"
        )

    diff = run(
        [
            "git",
            "-C",
            str(git_dir),
            "diff",
            "--name-status",
            f"{pinned_commit}..{branch_commit}",
            "--",
            *baseline.runtime_paths,
        ]
    )
    if diff:
        print(diff, file=sys.stderr)
        raise RuntimeError(
            f"Runtime paths drifted between {pinned_commit} and {args.comparison_branch} ({branch_commit})"
        )

    print("Upstream Spine runtime baseline verified:")
    print(f"  source:            {source_desc}")
    print(f"  target version:    {baseline.target_version}")
    print(f"  pinned commit:     {pinned_commit}")
    print(f"  comparison branch: {args.comparison_branch}")
    print(f"  comparison commit: {branch_commit}")
    if baseline.latest_tag:
        print(f"  latest tag (info): {baseline.latest_tag}")
    print(f"  runtime paths:     {', '.join(baseline.runtime_paths)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
