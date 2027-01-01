# Security policy

## Supported versions

Security fixes go into the latest release only.

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Report it privately:

1. Use GitHub's private reporting: the **Security** tab of this repository, then **Report a vulnerability**.
2. If that is not available, email hello@samandsain.com with "SAM Scheduler security" in the subject.

Include the version, what you found, steps to reproduce, and what an attacker could do. If the report involves a file, make it from invented data.

We will acknowledge your report, keep you informed as we investigate, and credit you in the release notes if you wish.

## Scope

In scope: the desktop app, the command-line tool, the shared server (authentication, authorization, shared-edit integrity), file import (MPP, XER, XML, XLSX, MPX), and the installer.

Out of scope: problems that need an attacker who already controls the machine or the workspace file, and findings in third-party dependencies that are not reachable from SAM (report those upstream).
