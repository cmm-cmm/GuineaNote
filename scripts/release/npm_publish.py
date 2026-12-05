"""Publish one staged npm tarball from the GitHub release workflow."""

import argparse
import io
import json
import subprocess
import tarfile
import tempfile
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


def available_native(packages, version, timeout=600):
    """Return the native packages that npm serves at `version`.

    Packages that npm does not know at all (never published) are dropped at
    once; the others get `timeout` seconds to show the version, since their
    publish jobs run in parallel with the launcher's.
    """
    pending = {name for name in packages if registry_versions(name) is not None}
    for name in sorted(set(packages) - pending):
        print(f"::notice::{name} is not registered on npm; the launcher leaves it out", flush=True)
    print(f"Waiting for {', '.join(sorted(pending)) or 'nothing'} at {version} on npm", flush=True)
    available = set()
    deadline = time.monotonic() + timeout
    while pending:
        for name in sorted(pending):
            if version in (registry_versions(name) or {}):
                print(f"{name}@{version} is available on npm", flush=True)
                available.add(name)
        pending -= available
        if not pending or time.monotonic() >= deadline:
            break
        time.sleep(10)
    for name in sorted(pending):
        print(f"::warning::{name}@{version} is not on npm; the launcher leaves it out", flush=True)
    return available


def without_dependencies(tarball, missing, folder):
    """Repack the staged launcher without optional dependencies npm cannot serve.

    A launcher that pins a missing platform package installs cleanly but then
    fails on that platform; without the entry it says the version has no
    binary there and points to the GitHub release instead.
    """
    repacked = Path(folder) / tarball.name
    with tarfile.open(tarball, "r:gz") as source, tarfile.open(repacked, "w:gz") as target:
        for member in source.getmembers():
            if not member.isfile():
                target.addfile(member)
                continue
            data = source.extractfile(member).read()
            if member.name == "package/package.json":
                metadata = json.loads(data)
                for name in missing:
                    del metadata["optionalDependencies"][name]
                data = (json.dumps(metadata, indent=2) + "\n").encode("utf-8")
                member.size = len(data)
            target.addfile(member, io.BytesIO(data))
    return repacked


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
    with tempfile.TemporaryDirectory() as folder:
        if args.target == "launcher":
            available = available_native(native, version)
            if not available:
                raise SystemExit(f"No native package for {version} is available on npm")
            missing = sorted(set(native) - available)
            if missing:
                tarball = without_dependencies(tarball, missing, folder)
        subprocess.run(["npm", "publish", str(tarball), "--access", "public"], check=True)


if __name__ == "__main__":
    main()
