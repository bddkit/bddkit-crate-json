# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.2](https://github.com/bddkit/bddkit-crate-json/compare/v0.2.1...v0.2.2) - 2026-12-19

### Added

- *(path)* export ends_in_count, the count-path rule ([#11](https://github.com/bddkit/bddkit-crate-json/pull/11))

### Fixed

- *(path)* keep whole values in path errors so the host can mask them ([#10](https://github.com/bddkit/bddkit-crate-json/pull/10))
- *(matcher)* keep whole values in mismatch messages so the host can mask them ([#10](https://github.com/bddkit/bddkit-crate-json/pull/10))

## [0.2.1](https://github.com/bddkit/bddkit-crate-json/compare/v0.2.0...v0.2.1) - 2026-12-15

### Fixed

- *(deps)* update crates with RustSec advisories or yanked versions

### Other

- check dependencies with cargo deny

## [0.2.0](https://github.com/bddkit/bddkit-crate-json/compare/v0.1.0...v0.2.0) - 2026-12-13

### Added

- *(path)* [**breaking**] filters, selections, counts and conversion functions in JSON paths
