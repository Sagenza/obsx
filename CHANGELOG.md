# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0](https://github.com/Sagenza/obsx/compare/v0.2.0...v0.3.0) (2026-11-27)


### ⚠ BREAKING CHANGES

* automate releases and remove sapp integration

### Features

* automate releases and remove sapp integration ([1bfae3a](https://github.com/Sagenza/obsx/commit/1bfae3a822a33ceb02f3bed37e8e746133e8913a))
* introduce safe Obsidian automation CLI ([1e38402](https://github.com/Sagenza/obsx/commit/1e38402aa03b93d05273edbdda463c9d94abc841))


### Bug Fixes

* make Inno Setup PATH handling compatible ([dc86bcf](https://github.com/Sagenza/obsx/commit/dc86bcf9ccfcf63a3e58db918c7dcc306bc17bc1))

## [Unreleased]

### Added

- Polished English and Russian documentation, contributor guides, issue templates, and security policy.
- Cross-platform CI for formatting, Clippy, and tests.
- Release-please automation for `main` and `master`, with automatic Windows packaging after release PR merges.
- Per-user Inno Setup installer, portable ZIP, and SHA-256 release checksums.
- Machine-readable `llms.txt` and a checksum-verifying installation guide for AI agents.

## [0.2.0] - 2026-11-27

### Added

- Safe dual-mode CLI for Obsidian vaults with official CLI and headless routing.
- Note CRUD, full-text search, wikilinks, backlinks, properties, and tags.
- Daily notes, core templates, link-aware rename, Bases queries, and a read-only Dataview subset.
- JSON envelopes, stable exit codes, SHA-256 preconditions, atomic writes, verification, backups, and safe deletion.
- JSONL filesystem watching with debounce.
- Kimi `obsidian-headless` plugin adapter.
- Windows installer and repository-local test fixtures.

[Unreleased]: https://github.com/Sagenza/obsx/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/Sagenza/obsx/releases/tag/v0.2.0
