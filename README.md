# dupfind

Fast parallel duplicate file finder written in Rust.

## Build

```
cargo build --release
```

## Usage

```
dupfind [OPTIONS] [PATHS]...

  -L, --follow-links       Follow symbolic links
  -m, --min-size <BYTES>   Ignore files smaller than this many bytes
      --json               Print results as JSON
```

Files are grouped by size, then by a BLAKE3 hash of their first 16 KiB, then by a
full BLAKE3 hash. Hashing runs in parallel on all cores.
