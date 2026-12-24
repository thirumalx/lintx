# LINTX

Cross-platform Linux-style systems utility CLI built in Rust, designed for TB-scale operations with constant-memory streaming and detached background execution.

## Commands

> This document describes the commands available in the project. Each command is listed with its usage, options, and examples.

* [Move](move.md)
* [Calculate Size](calculate-size.md)

## Build

* [Build for RHEL](build-rhel.md)

---

## Project Structure

```text
src/
├── main.rs                    # CLI entrypoint (clap subcommand router)
└── commands/
    ├── mod.rs                 # Subcommand registry
    └── calculate_size.rs      # Iterative directory size calculator
```
