# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.1](https://github.com/Sagenza/obsx/compare/v0.3.0...v0.3.1) (2026-11-27)


### Bug Fixes

* stage Inno Setup installer for release upload ([5074565](https://github.com/Sagenza/obsx/commit/5074565c88357231de37e8c594254aa9173f8163))

## [Unreleased]

## [0.3.0](https://github.com/Sagenza/obsx/compare/v0.2.0...v0.3.0) (2026-11-27)

### ⚠ BREAKING CHANGES

* The legacy task synchronization command has been removed to keep obsx focused on Obsidian vault automation.

### Features

* Automate release-please and Windows packaging workflows.
* Introduce the safe dual-mode Obsidian automation CLI.
* Add a per-user Inno Setup installer and portable release archive.
* Add machine-readable installation and integration guidance for AI agents.

### Bug Fixes

* Make Inno Setup PATH handling compatible with the current compiler.

## [0.2.0] - 2026-11-27

### Added

- Safe dual-mode CLI for Obsidian vaults with official CLI and headless routing.
- Note CRUD, full-text search, wikilinks, backlinks, properties, and tags.
- Daily notes, core templates, link-aware rename, Bases queries, and a read-only Dataview subset.
- JSON envelopes, stable exit codes, SHA-256 preconditions, atomic writes, verification, backups, and safe deletion.
- JSONL filesystem watching with debounce.
- Kimi `obsidian-headless` plugin adapter.
- Windows installer and repository-local test fixtures.

[Unreleased]: https://github.com/Sagenza/obsx/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Sagenza/obsx/releases/tag/v0.3.0
[0.2.0]: https://github.com/Sagenza/obsx/releases/tag/v0.2.0
