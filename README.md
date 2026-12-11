# hudbar

[![CI](https://github.com/climashscape/hudbar/actions/workflows/ci.yml/badge.svg)](https://github.com/climashscape/hudbar/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A single-row desktop HUD for Linux that shows GPU, CPU, RAM and VRAM usage as
percentages. It reads kernel counters and NVIDIA NVML directly, runs at 1 Hz,
and stays out of the way: no root, no network, no telemetry.

![hudbar showing GPU, CPU, RAM and VRAM readings](assets/hudbar.png)

```text
GPU 5%  |  CPU 12%  |  RAM 43%  |  VRAM 26%
```

GPU readings are not affected by the bar's own rendering.

## Install

Build dependencies:

- Rust 1.85 or newer
- GTK 3 development headers
- `pkg-config`

Debian / Ubuntu:

```sh
sudo apt install build-essential pkg-config libgtk-3-dev
```

Fedora:

```sh
sudo dnf install gcc pkg-config gtk3-devel
```

Arch Linux:

```sh
sudo pacman -S base-devel pkg-config gtk3
```

For GPU rows, install the NVIDIA driver so that `libnvidia-ml.so.1` is
available. CPU temperature and package power are read from `coretemp` and
`intel-rapl` when the kernel exposes them.

Build and install into `~/.local`:

```sh
cargo build --release
make install
```

Run it:

```sh
hudbar
hudbar install-autostart   # optional, starts with the desktop session
```

The configuration file is created on first run at
`~/.config/hudbar/config.toml`. Edit it and run `hudbar reload`.

## Features

- One horizontal row of labelled percentages, with optional temperature,
  power and clock slots.
- GPU and VRAM readings from NVML; CPU from `/proc/stat`; RAM from
  `MemAvailable`.
- Global `Alt+R` toggle, plus `hudbar toggle`, `show`, `hide`, `reload`,
  `quit` and `status`.
- Draggable window; `hudbar reset-position` returns it to the configured
  anchor; click-through mode for a purely decorative overlay.
- Transparent background, configurable opacity, colours, font, bar height and
  nine-grid position.
- Multi-monitor selection and HiDPI-aware layout.
- `hudbar once` and `hudbar watch --json` for scripts.
- `hudbar validate` for comparing readings with `nvidia-smi`, `free`,
  `sensors` and an independent `/proc/stat` pass.
- No root, no daemon, no network access, no telemetry.

## Configuration

The bar renders `[[slots]]` in order. The default layout is:

```toml
[[slots]]
metric = "gpu_util"
label = "GPU"

[[slots]]
metric = "cpu_util"
label = "CPU"

[[slots]]
metric = "ram_util"
label = "RAM"

[[slots]]
metric = "vram_util"
label = "VRAM"
```

Available metrics: `gpu_util`, `cpu_util`, `ram_util`, `vram_util`,
`gpu_temp`, `cpu_temp`, `gpu_power`, `cpu_power`, `gpu_clock`, `cpu_clock`,
`gpu_fan`, `fps`, `latency`. The last two are desktop placeholders and render as `N/A`.

A compact layout matching NVIDIA's statistics bar uses `fps`, `gpu_util`,
`cpu_util` and `latency` in that order. Labels are configurable, so Chinese
labels such as `内存` and `显存` work as well.

Run `hudbar print-default-config` for the full annotated default file.

## Limits

- X11 only. Always-on-top and click-through are not reliable on Wayland.
- GPU rows require an NVIDIA GPU and driver; AMD and Intel GPUs are not
  supported yet.
- FPS and latency are not available on the desktop. Use MangoHud or a similar
  Vulkan layer for in-game frame metrics.
- CPU package power depends on readable RAPL counters. When they are not
  readable, the value shows `—`.
- CPU fan speed is not exposed by the kernel on most desktop boards.
- `interval_ms`, `gpu_index`, `cpu_iowait_as_busy` and `hotkey` are read at
  startup; restart after changing them.
- If another application owns `Alt+R`, the bar logs a warning and keeps
  running; bind `hudbar toggle` to a desktop shortcut instead.
- NVML reports utilization as the share of the sample window in which a GPU
  kernel was running. It is not SM occupancy.

## License

MIT. See [LICENSE](LICENSE).
