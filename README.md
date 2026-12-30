# img-convert

[![CI](https://github.com/fabianwimberger/img-convert/actions/workflows/ci.yml/badge.svg)](https://github.com/fabianwimberger/img-convert/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

A small desktop app that resizes and compresses a whole folder of images to JPG, AVIF, JXL or HEIC, on Linux, macOS and Windows.

**[Releases](https://github.com/fabianwimberger/img-convert/releases)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/demo-dark.gif">
  <img src="assets/demo-light.gif" width="100%" alt="img-convert converting a folder of 24 pictures to AVIF, then a terminal showing 135M of originals and 29M of results">
</picture>

## Background

Running a few hundred exports through the same resize-and-compress step before publishing is tedious with the encoder command lines and slow in Photoshop or Lightroom. img-convert puts `cjpeg`, `avifenc`, `cjxl` and `heif-enc` behind a small native window, so a folder is done in a few clicks.

## Features

- **Batch processing** — converts every image in a folder, up to four at a time
- **Format choice** — JPG, AVIF, JXL or HEIC
- **Wide input support** — JPEG, PNG, TIFF, WebP, GIF, BMP, ICO, TGA, QOI, PNM, EXR, HDR, DDS, Farbfeld and JXL
- **Lanczos3 resize** — to a set length of the short side, never enlarging
- **Lossless JPEG to JXL** — transcodes without re-encoding when no resize is needed
- **EXIF preservation** — copies metadata to the new files
- **Drag and drop** — drop a folder on the window, light or dark theme

## Quick Start

### Download

Get the file for your system from [Releases](https://github.com/fabianwimberger/img-convert/releases):

| System                | File                                     |
| --------------------- | ---------------------------------------- |
| Debian / Ubuntu (x86-64) | `img-convert_<version>-1_amd64.deb`   |
| Linux (x86-64)        | `...-x86_64-unknown-linux-gnu.tar.gz`    |
| macOS (Apple Silicon) | `...-aarch64-apple-darwin.tar.gz`        |
| Windows (x86-64)      | `...-x86_64-pc-windows-msvc.zip`         |

On Debian or Ubuntu, this also installs the encoders as recommended packages:

```bash
sudo apt install ./img-convert_*_amd64.deb
```

The other downloads are archives: unpack and run `img-convert` (`img-convert.exe` on Windows).

### Encoders

The encoders are separate programs that need to be on your `PATH`. Install only the ones you need. Formats without one are disabled.

| For        | Command    | Typical package                    |
| ---------- | ---------- | ---------------------------------- |
| JPG output | `cjpeg`    | `mozjpeg` / `libjpeg-turbo`        |
| AVIF output| `avifenc`  | `libavif` / `libavif-utils`        |
| JXL output | `cjxl`     | `libjxl` / `jpeg-xl`               |
| JXL input  | `djxl`     | `libjxl` / `jpeg-xl`               |
| HEIC output| `heif-enc` | `libheif` / `libheif-tools`        |
| EXIF       | `exiftool` | `perl-image-exiftool` / `exiftool` |

### Build from Source

Needs Rust 1.92 or newer.

```bash
git clone https://github.com/fabianwimberger/img-convert.git
cd img-convert
cargo build --release
./target/release/img-convert
```

To install it instead:

```bash
cargo install --path . --root ~/.local --force   # ~/.local/bin/img-convert
cargo install --path . --force                   # or ~/.cargo/bin/img-convert
```

## How It Works

```mermaid
flowchart LR
  S([Folder]):::ext --> D
  D[Decode<br/>and resize] --> E
  E[Encode<br/>external encoder] --> X
  X[Copy EXIF<br/>exiftool] --> O([converted/]):::out
  S -->|JPEG to JXL, no resize| J[Transcode<br/>cjxl, lossless]
  J --> O
  classDef default fill:#868d8614,stroke:#868d86
  classDef ext stroke:#868d86,stroke-dasharray:4 3
  classDef out fill:#3f8fd666,stroke:#3f8fd6
```

- Results go to a `converted/` folder inside the source folder. Existing files are not overwritten; a new one gets `_1`, `_2` and so on.
- Only the chosen folder is read, not its subfolders.
- Lossless JPEG to JXL ignores the quality setting.
- Without `exiftool`, re-encoded images are saved without EXIF data.
- Re-encoded photos are turned upright using their EXIF orientation. The copied EXIF data leaves out the orientation tag and the embedded thumbnail.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshot-dark.webp">
  <img src="assets/screenshot-light.webp" width="100%" alt="img-convert after a run: progress bar at 24 of 24 and a log ending in 24 succeeded, 0 failed">
</picture>

## Configuration

| Setting    | Options                                   | Default |
| ---------- | ----------------------------------------- | ------- |
| Format     | JPG / AVIF / JXL / HEIC                   | first with an encoder |
| Resolution | Original / High (3000 px) / Low (1440 px) | High    |
| Quality    | High / Medium / Low                       | Medium  |
| EXIF       | Preserve / strip                          | Preserve |

Each quality step sets this value on the encoder:

| Format | High | Medium | Low |
| ------ | ---- | ------ | --- |
| JPG    | 95   | 85     | 75  |
| AVIF   | 85   | 75     | 60  |
| JXL    | 90   | 80     | 65  |
| HEIC   | 60   | 50     | 35  |

## License

[MIT](LICENSE).

### Third-Party Licenses

| Tool      | License                                                                  | Source                                  |
| --------- | ------------------------------------------------------------------------ | --------------------------------------- |
| mozjpeg   | [BSD-3-Clause / IJG](https://github.com/mozilla/mozjpeg/blob/master/LICENSE.md) | https://github.com/mozilla/mozjpeg      |
| libavif   | [BSD-2-Clause](https://github.com/AOMediaCodec/libavif/blob/main/LICENSE) | https://github.com/AOMediaCodec/libavif |
| libjxl    | [BSD-3-Clause](https://github.com/libjxl/libjxl/blob/main/LICENSE)        | https://github.com/libjxl/libjxl        |
| libheif   | [LGPL-3.0+](https://github.com/strukturag/libheif/blob/master/COPYING)    | https://github.com/strukturag/libheif   |
| ExifTool  | [Artistic / GPL](https://exiftool.org/#license)                          | https://exiftool.org/                   |
