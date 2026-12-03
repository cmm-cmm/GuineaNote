"""Publish one staged npm tarball from the GitHub release workflow."""

import argparse
import json
import subprocess
import tarfile
import time
from pathlib import Path
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import Request, urlopen

from npm import PLATFORMS, platform_package, sha256

LAUNCHER = "guinea-note"
TARGETS = {"win32": "windows", "linux": "linux"}
NATIVE = {
    TARGETS[os_name]: (platform_package(suffix), target, exe)
    for suffix, os_name, _, target, _, exe in PLATFORMS
}
REGISTRY = "https://registry.npmjs.org"


def registry_versions(name):
    request = Request(
        f"{REGISTRY}/{quote(name, safe='@')}",
        headers={
            "Accept": "application/vnd.npm.install-v1+json",
            "Cache-Control": "no-cache",
        },
    )
    try:
        with urlopen(request, timeout=20) as response:
            return json.load(response)["versions"]
    except HTTPError as error:
        if error.code == 404:
            return None
        raise


def wait_for_native(packages, version):
    print(f"Waiting for a native package at {version} to become available on npm", flush=True)
    deadline = time.monotonic() + 600
    while True:
        for name in packages:
            if version in (registry_versions(name) or {}):
                print(f"{name}@{version} is available on npm", flush=True)
                return
        if time.monotonic() >= deadline:
            raise SystemExit(f"No native package for {version} is visible on npm yet")
        time.sleep(10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=[*NATIVE, "launcher"])
    parser.add_argument("--version", required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--defer-unregistered-linux", action="store_true")
    args = parser.parse_args()
    version = args.version
    npm_dir = args.artifacts / "npm"
    release = json.loads((args.artifacts / "dist/release-manifest.json").read_text(encoding="utf-8"))
    manifest = json.loads((npm_dir / "npm-manifest.json").read_text(encoding="utf-8"))
    if any(entry["version"] != version or entry["tag"] != f"v{version}" for entry in (release, manifest)):
        raise SystemExit(f"Artifact metadata must match release v{version}")

    if args.target == "launcher":
        name = LAUNCHER
    else:
        name, target, exe = NATIVE[args.target]
    package = manifest["packages"].get(name)
    if package is None:
        raise SystemExit(f"No staged tarball for {name}@{version}")
    filename = f"{name.removeprefix('@').replace('/', '-')}-{version}.tgz"
    tarball = npm_dir / filename
    if package["tarball"] != filename or sha256(tarball.read_bytes()) != package["sha256"]:
        raise SystemExit(f"Staged tarball does not match metadata for {name}@{version}")

    with tarfile.open(tarball, "r:gz") as archive:
        metadata = json.load(archive.extractfile("package/package.json"))
        if (metadata["name"], metadata["version"]) != (name, version):
            raise SystemExit(f"Unexpected package identity in {filename}")
        if args.target == "launcher":
            native = {platform: version for platform, release_target, _ in NATIVE.values()
                      if release_target in release["targets"]}
            if not native or metadata.get("optionalDependencies") != native:
                raise SystemExit(f"Launcher dependencies do not match release v{version}")
        else:
            binary = f"guinea{exe}"
            digest = release["targets"][target]["contents"][binary]["sha256"]
            if sha256(archive.extractfile(f"package/bin/{binary}").read()) != digest:
                raise SystemExit(f"{filename} contains a binary that differs from the GitHub release")

    versions = registry_versions(name)
    if version in (versions or {}):
        print(f"{name}@{version} is already on npm", flush=True)
        return
    if args.target == "linux" and versions is None and args.defer_unregistered_linux:
        print(f"::notice::{name} is not registered on npm; Linux publication is deferred", flush=True)
        return
    if args.target == "launcher":
        wait_for_native(native, version)
    subprocess.run(["npm", "publish", str(tarball), "--access", "public"], check=True)


if __name__ == "__main__":
    main()
