# Security

Please report a vulnerability privately: [open a report](https://github.com/ahmetenesdur/whodo/security/advisories/new).
Do not open a public issue for it. You will get an answer within a week.

What matters most here:

- anything that makes whodo act on an agent without your confirmation, or on an agent other than the one shown;
- a permission request that shows something other than what is actually allowed;
- a name, log or machine that makes whodo run a command or control your terminal;
- anything that reaches a session of Claude Code, Codex or omp in a terminal: whodo only looks at these;
- a password or key that shows up where it should be masked.

Fixes go into the latest release only.

The downloads come with checksums and proof of where they were built: `gh attestation verify FILE -R ahmetenesdur/whodo`.
