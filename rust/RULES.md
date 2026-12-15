# PredatorSense RS — `rust-anything` Parity Rules

1. **Exact JSON key casing & types**: `predator-protocol` must match Electron `app.asar` `fnName`, `param`, and `result` schemas byte-for-byte (including camelCase/PascalCase keys and numeric vs string types).
2. **PHN16-71 INI OC offsets**: `GpuOcTable` must preserve exact signed MHz offsets (`Quiet`, `Default`, `Extreme`, `Turbo`, `RAM_*`) per PCI hardware ID.
3. **Dry-run safety**: `predator-service` must default to `ServiceMode::DryRun` in all automated tests and `rust-anything` replay runs; live hardware writes require explicit opt-in and a `StateSnapshot` for rollback.
