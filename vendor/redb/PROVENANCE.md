# redb dependency provenance

Source: https://github.com/cberner/redb/tree/v2.6.1
Git tree: 95ea9c9bb57113c33f4914aac00a2023ad024e39
Version: 2.6.1. License: MIT OR Apache-2.0 (both license files retained).

The build environment cannot resolve registry download hosts. The official source was retrieved through the GitHub connector. All 42 retrieved files were verified against their Git blob SHA-1 from the tagged tree before integration. Rust library sources were unchanged at initial integration. The local compiler-compatibility patch below is now applied.

Cargo.toml.upstream preserves the original manifest. The local Cargo.toml keeps the Rust library, libc and optional logging/cache metrics; it omits Python extension and upstream test/benchmark dependencies and emits only an rlib. This avoids unused network/development dependencies. No database algorithms were modified. No shell/Python publishing scripts were copied. build.rs is the upstream Cargo build hook; its Python feature is not enabled.

## Local compiler compatibility patch (2026-11-28)

`patches/compiler-warnings.patch` records all changes against the verified upstream Rust sources. Rust 1.99 reports 39 mismatched_lifetime_syntaxes diagnostics (47 suggested lifetime annotations); return types now explicitly use the already-elided borrow lifetime. Three repair-verification helpers and their four debug-only imports are compiled under cfg(debug_assertions), matching their existing call sites. No warning suppression or database format/algorithm changes were introduced.

Affected files: src/db.rs, src/multimap_table.rs, src/table.rs, src/transactions.rs, src/tree_store/btree.rs, src/tree_store/page_store/bitmap.rs.
