# Security policy

vkey sees every key you type, so we treat security reports as top priority.

## Reporting a vulnerability

Please report privately through GitHub: **Security → Report a vulnerability** on
[github.com/thaithienvanid/vkey](https://github.com/thaithienvanid/vkey/security/advisories/new).
Do not open a public issue for security problems.

Include what you found, how to reproduce it, and the vkey and OS versions. We aim to
acknowledge reports within 3 days and to ship a fix or mitigation within 30 days.

## Scope

In scope: the typing engine, the platform input sources, the settings app, the config
files they read, and the build and release pipeline.

## What vkey does with your typing

- Only the word being typed is held in memory; the engine zeroes its key buffer at
  every word boundary.
- Nothing is logged, and nothing leaves your device: the input source links no
  network code and there is no telemetry.
- Password fields never reach vkey (macOS secure input).
