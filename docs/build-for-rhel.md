# Build & Deploy for Red Hat (RHEL 8 / 9 / 10)

Cross-compile `lintx` from Windows for Red Hat Enterprise Linux (RHEL) using Docker (`rust:alpine`), producing a **static `musl` binary** with no `glibc` version dependency issues across RHEL 8, 9, and 10.

---

## 1. Build Static Linux Binary with Docker (Windows PowerShell)

```powershell
docker run --rm -v D:\lintx:/work -w /work rust:alpine sh -c "apk add --no-cache musl-dev && cargo build --release --target-dir /work/target-linux"
```

* `--target-dir /work/target-linux` keeps your Windows `target/` cache separate from the Linux build.
* For **ARM64** RHEL servers, add `--platform linux/arm64` to `docker run`.

Output binary:
```text
D:\lintx\target-linux\release\lintx
```

---

## 2. Copy & Install on RHEL

```bash
# From Windows:
scp D:\lintx\target-linux\release\lintx <USER>@<RHEL_IP>:/tmp/

# On RHEL:
chmod +x /tmp/lintx
sudo mv /tmp/lintx /usr/local/bin/lintx
lintx --help
```

---

## 3. Quick Test on RHEL

```bash
# Foreground depth-1 scan
lintx calculate-size /IUShare_DDE/DDE/Pdf --depth-level 1

# Background scan writing CSV output
lintx calculate-size /IUShare_DDE/DDE/Pdf -d 2 -f csv -o /tmp/pdf_sizes.csv --background
```
