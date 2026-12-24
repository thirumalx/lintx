# Move

## Usage

```
move <source> <destination>
```

## Options

- `-h, --help`: Show help message
- `-v, --verbose`: Show verbose output

## Examples

```
move file.txt /path/to/destination/
```

## Dry-run move-files for first 50 CSV rows

```bash
lintx move-files files.csv /backup/pdfs --has-header --column file_path --dry-run --limit 50
```

## Run full move in background

```bash
lintx move-files files.csv /backup/pdfs --has-header --column file_path --mode background -o /tmp/move.log
```