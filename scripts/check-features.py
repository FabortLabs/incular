"""Compile supported facade feature sets and test incular-image without its
optional decoders and incular-segmenter without its Chinese and Japanese
dictionary; no GUI applications are run."""
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def check_desktop_backends(target, expected, extra_features=()):
    command = [
        "cargo", "tree", "--locked", "-p", "incular", "--target", target,
        "-e", "normal", "-i", "incular-wgpu", "--depth", "0", "--format", "{f}",
    ]
    if extra_features:
        command += ["--features", ",".join(extra_features)]
    features = subprocess.check_output(command, cwd=ROOT, text=True).strip().split(",")
    backends = {"d3d11", "dx12", "metal", "vulkan", "gl"}.intersection(features)
    if backends != expected:
        raise RuntimeError(f"{target}: expected {expected}, resolved {backends}")


def main():
    check_desktop_backends("x86_64-pc-windows-msvc", {"d3d11"})
    check_desktop_backends("aarch64-apple-darwin", {"metal"})
    check_desktop_backends("x86_64-unknown-linux-gnu", {"vulkan"})
    check_desktop_backends("x86_64-pc-windows-msvc", {"d3d11", "vulkan", "gl"}, ("vulkan", "gl"))
    for features in ("", "desktop", "d3d11", "dx12", "dx12,static-dxc", "metal", "vulkan", "gl", "desktop-host,vulkan,gl", "controls", "material", "devtools", "desktop,controls,material,devtools", "desktop,testing", "desktop-minimal", "desktop-minimal,audio", "desktop-minimal,updater", "desktop-minimal,biometrics", "desktop-minimal,location", "desktop-minimal,markdown", "desktop-minimal,secrets", "desktop-minimal,bluetooth", "desktop-minimal,sensors", "desktop-minimal,video", "desktop-minimal,camera", "desktop-minimal,codec", "desktop-minimal,screen-capture", "desktop-minimal,pdf", "desktop-minimal,printing", "desktop-minimal,pdf,printing", "desktop-minimal,jpeg", "desktop-minimal,webp", "desktop-minimal,gif", "desktop-minimal,network-images", "desktop-minimal,chinese-japanese-dictionary"):
        command = ["cargo", "check", "-p", "incular", "--lib", "--locked", "--no-default-features"]
        if features:
            command += ["--features", features]
        print("Checking features: " + (features or "none"), flush=True)
        subprocess.run(command, cwd=ROOT, check=True)
    subprocess.run(["cargo", "check", "-p", "incular", "--lib", "--locked"], cwd=ROOT, check=True)
    # Workspace tests turn every decoder on; cover the stand-ins once here.
    print("Testing incular-image without optional decoders", flush=True)
    subprocess.run(["cargo", "test", "-p", "incular-image", "--test", "disabled_formats", "--locked", "--no-default-features"], cwd=ROOT, check=True)
    print("Testing incular-segmenter without the Chinese and Japanese dictionary", flush=True)
    subprocess.run(["cargo", "test", "-p", "incular-segmenter", "--test", "per_character_words", "--locked", "--no-default-features", "--features", "compressed-dictionaries"], cwd=ROOT, check=True)


if __name__ == "__main__":
    main()
