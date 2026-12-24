# Calculate Size

## Usage

```
calculate-size <path>
```

Calculates directory sizes with optional depth limiting, formatted output (`text`, `csv`, `json`), and detached background execution.

```bash
# Foreground summary with depth 1
lintx calculate-size /home/Pdf --depth-level 1

# Background job writing CSV to a file (prints PID and returns immediately)
lintx calculate-size /home/Pdf -d 2 -f csv -o /tmp/pdf_sizes.csv --background
```

| Flag | Description |
| :--- | :--- |
| `-d, --depth-level <N>` | Max directory depth to report (`0` = root total only, `1` = immediate children, omit = all). |
| `-o, --output <FILE>` | Write output to a file instead of `stdout`. |
| `-b, --background` | Spawn a detached background worker process and exit immediately. |
| `-f, --format <FMT>` | Output format: `text` (default), `csv`, or `json`. |
| `--follow-symlinks` | Follow symbolic links while traversing (default: `false`). |

---


## Examples

```
calculate-size /path/to/directory
```

## Dry-run calculate-size capped at 1000 files in foreground

```
lintx calculate-size /IUShare_DDE/DDE/Pdf --dry-run --limit 1000 --mode foreground
```

