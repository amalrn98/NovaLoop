# Security Policy

NovaLoop is an early-stage research prototype. It has no released versions and is not meant for use with real-world equipment (see the non-goals in `docs/roadmap.md`).

## Reporting a vulnerability

Please do not open a public issue for a security problem. Report it privately:

- Use GitHub's private vulnerability reporting for this repository (Security tab), if it is enabled.
- Otherwise message the maintainer on Discord: @mythicavalon.

Include what you found, how to reproduce it, and the commit you tested. There is no service level agreement. Reports are handled on a best-effort basis by the maintainer.

## Scope

In scope: the Rust crates in this repository, the scripts in `scripts/`, and the CI configuration. Out of scope: the MuJoCo library and any language-model server or model weights, which should be reported to their own projects.

## Secrets

Never commit tokens, keys or personal data. Records written by the example (`record.json`) contain the raw text a model returned; read one before sharing it.
