![hudbar showing GPU, CPU, RAM and VRAM readings](assets/hudbar.png)

# hudbar

[![CI](https://github.com/climashscape/hudbar/actions/workflows/ci.yml/badge.svg)](https://github.com/climashscape/hudbar/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A single-row desktop HUD for Linux that shows GPU, CPU, RAM and VRAM usage as
percentages. It reads kernel counters and NVIDIA NVML directly, runs at 1 Hz,
and stays out of the way: no root, no network, no telemetry.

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

- One horizontal row of labelled readings, with optional temperature,
  power, clock, network and disk slots. Slots that share a `group` form one
  background panel; parameters inside a panel are separated by a thin vertical
  line, while panels themselves sit apart.
- GPU and VRAM readings from NVML; CPU from `/proc/stat`; RAM from
  `MemAvailable`. RAM and VRAM display used/unused GiB rather than
  percentages.
- Network throughput from `/sys/class/net` byte counters. `auto` follows the
  default route, so a TUN does not double-count tunnelled traffic.
- Disk temperature from hwmon; NVMe works out of the box, SATA needs the
  `drivetemp` module.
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
`gpu_fan`, `net_rx`, `net_tx`, `disk_temp`, `fps`, `latency`. The last two are
desktop placeholders and render as `N/A`. `ram_util` renders used and
available RAM in GiB, and `vram_util` renders used and free VRAM in GiB, for
example `5.21/26.79G` and `3.63/8.31G`.

Slots with the same `group` share one background panel; each parameter inside
the panel is separated by a thin vertical line, and `section_gap` blank pixels
(default 12) separate the panels. Slots without a group form one default
panel. This makes a three-panel bar such as GPU / CPU / NET, with RAM in the
GPU panel and the SSD in the CPU panel:

```toml
[[slots]]
metric = "gpu_util"
label = "GPU"
group = "GPU"

[[slots]]
metric = "gpu_temp"
label = "GPU T"
group = "GPU"

[[slots]]
metric = "vram_util"
label = "VRAM"
group = "GPU"

[[slots]]
metric = "ram_util"
label = "RAM"
group = "GPU"

[[slots]]
metric = "fps"
label = "FPS"
group = "GPU"

[[slots]]
metric = "latency"
label = "LAT"
group = "GPU"

[[slots]]
metric = "cpu_util"
label = "CPU"
group = "CPU"

[[slots]]
metric = "cpu_temp"
label = "CPU T"
group = "CPU"

[[slots]]
metric = "disk_temp"
label = "SSD"
group = "CPU"

[[slots]]
metric = "net_rx"
label = "↓"
group = "NET"

[[slots]]
metric = "net_tx"
label = "↑"
group = "NET"
```

Network and disk slots look like this:

```toml
[[slots]]
metric = "net_rx"
label = "↓"

[[slots]]
metric = "net_tx"
label = "↑"

[[slots]]
metric = "disk_temp"
label = "SSD"
disk = "auto"        # the disk backing /; or a kernel name such as "nvme0n1"
```

`network_interface = "auto"` uses the interface that carries the default
route. With a TUN such as Clash or a VPN, that is the physical link, so the
value matches real link throughput rather than application traffic. Set
`network_interface = "Meta"` (or another interface name) to read the TUN
instead. `auto` re-checks the default route every 30 seconds. `hudbar net`
prints every interface with its current rate and marks the selected one;
`hudbar disks` prints disk names, models, temperatures and which disk backs
`/`. Text output from `hudbar once` and `hudbar watch` uses the same section
separators; `--json` keeps the numeric fields stable.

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
- Disk temperature comes from hwmon. SATA disks need the `drivetemp` kernel
  module; when it is missing the value shows `—`. For LVM or md, `auto`
  resolves to the first underlying physical disk.
- Network readings are link counters from `/sys/class/net`. With policy
  routing or a TUN, `auto` follows the IPv4 default route; pick an interface
  explicitly when that is not the traffic you want to watch.
- CPU fan speed is not exposed by the kernel on most desktop boards.
- `interval_ms`, `gpu_index`, `cpu_iowait_as_busy`, `network_interface` and
  `hotkey` are read at startup; restart after changing them.
- If another application owns `Alt+R`, the bar logs a warning and keeps
  running; bind `hudbar toggle` to a desktop shortcut instead.
- NVML reports utilization as the share of the sample window in which a GPU
  kernel was running. It is not SM occupancy.

## License

MIT. See [LICENSE](LICENSE).
