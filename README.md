# Process Treemap

A Windows desktop tool that shows which processes are using memory and CPU. Each tile is a process, and its area is the memory or CPU that it uses. Built with Rust and [GPUI](https://gpui.rs/docs/).

![CPU use of example processes, grouped by name](assets/screenshot.png)

## Installing

Download the installer from the [latest release](https://github.com/webprofusion/process-treemap/releases/latest). It needs 64-bit Windows 10 version 1703 or later. It installs for you alone unless you choose to install for everyone, which needs administrator rights.

The installer is not signed, so Windows may warn you before it runs.

## Using it

| Control | Effect |
| --- | --- |
| Group | **Name** puts processes with the same executable together. **Process tree** nests each process inside the one that started it. **None** shows every process separately. |
| Show | **RAM** is the private working set, the figure in Task Manager's Memory column. **Committed** is all private memory promised to the process, including what is in the page file. **CPU** is the share of all the PC's processors that the process used since the last refresh. |
| Colour | **Size** runs from dark to bright blue. **Change** shows growth in red and shrinkage in blue since the baseline, which helps to find leaks. The baseline is taken at startup. **Reset baseline** takes a new one. |
| Pause | Stops the refresh, which otherwise runs every two seconds. |

- Click a group to open it. Press Esc, right-click or use the path at the top to go back.
- Type to filter by part of a name, or by an exact PID. Esc clears the filter.
- Hover over a tile for its PID, memory, CPU, threads, handles and command line. Command lines can contain secrets, so check before you share a screenshot.

## What the numbers cover

Private memory belongs to one process only, so the tiles add up without counting shared pages twice. The total is lower than the RAM in use for the whole system, which also includes shared pages, the kernel, drivers and the file cache.

CPU use is a share of all processors together, so on a PC with 16 logical processors, a process that keeps one of them busy shows about 6%. Processes that used no CPU have no tile. Task Manager can show different figures, because it also allows for changes in processor speed.

Administrator rights are not needed. Without them, Windows withholds the command lines of some protected processes.

In the process tree, a process whose parent has exited appears at the top level.

## Code

| File | Contents |
| --- | --- |
| `src/process.rs` | Reads all processes with one `NtQuerySystemInformation` call |
| `src/tree.rs` | Grouping, filtering and change since the baseline |
| `src/layout.rs` | Squarified treemap layout |
| `src/ui.rs` | Window, tiles and tooltips |

## Building

You need Rust and the Visual Studio C++ build tools.

```powershell
cargo run --release
cargo test
```

To build the installer as well, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and [cargo-about](https://github.com/EmbarkStudios/cargo-about), then:

```powershell
cargo build --release
.\notices\generate.ps1
& "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" installer\process-treemap.iss
```

The installer goes in `dist`.

## Releasing

The `VERSION` file sets the version of the executable, the installer and the release.

1. Change `VERSION` and push to `main`.
2. Run the **Build** workflow on `main`, from the Actions tab or with `gh workflow run build.yml`.

The workflow tags the commit and publishes the installer. It stops if that version has already been released.

## Licence

[MIT](LICENSE). The installer also includes the licences of the libraries that the program uses. `notices\about.toml` lists the licences that are allowed, and the build stops if a library has any other.
