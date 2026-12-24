# LINTX

Cross-platform Linux-style systems utility CLI built in Rust, designed for TB-scale operations with constant-memory streaming and detached background execution.

---

## Commands

### `calculate-size`
Calculates directory sizes with optional depth limiting, formatted output (`text`, `csv`, `json`), and detached background execution.

```bash
# Foreground summary with depth 1
lintx calculate-size /IUShare_DDE/DDE/Pdf --depth-level 1

# Background job writing CSV to a file (prints PID and returns immediately)
lintx calculate-size /IUShare_DDE/DDE/Pdf -d 2 -f csv -o /tmp/pdf_sizes.csv --background
```

| Flag | Description |
| :--- | :--- |
| `-d, --depth-level <N>` | Max directory depth to report (`0` = root total only, `1` = immediate children, omit = all). |
| `-o, --output <FILE>` | Write output to a file instead of `stdout`. |
| `-b, --background` | Spawn a detached background worker process and exit immediately. |
| `-f, --format <FMT>` | Output format: `text` (default), `csv`, or `json`. |
| `--follow-symlinks` | Follow symbolic links while traversing (default: `false`). |

---

## Build Locally

```bash
cargo test
cargo build --release
```

---

## Cross-Compile for Red Hat (RHEL 8 / 9 / 10) Using Docker

Build a static `musl` Linux binary from Windows using `rust:alpine` (avoids `glibc` version mismatches across RHEL releases):

### 1. Build (Windows PowerShell)
```powershell
docker run --rm -v D:\lintx:/work -w /work rust:alpine sh -c "apk add --no-cache musl-dev && cargo build --release --target-dir /work/target-linux"
```
*(Using `--target-dir /work/target-linux` keeps your Windows `target/` cache separate. For ARM64 RHEL servers, add `--platform linux/arm64` to `docker run`.)*

Output binary:
```text
D:\lintx\target-linux\release\lintx
```

### 2. Deploy & Run on RHEL
```bash
scp D:\lintx\target-linux\release\lintx <USER>@<RHEL_IP>:/tmp/
chmod +x /tmp/lintx
sudo mv /tmp/lintx /usr/local/bin/lintx
lintx --help
```

---

## Project Structure

```text
src/
├── main.rs                    # CLI entrypoint (clap subcommand router)
└── commands/
    ├── mod.rs                 # Subcommand registry
    └── calculate_size.rs      # Iterative directory size calculator
```
