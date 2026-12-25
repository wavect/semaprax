# Candidate Git publication CLI v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, or separately provisioned observations below retain
their narrower scope; public promotion and broader product completion remain
separately gated.

Audience: local host operators and agent integration authors.

The explicit command is:

```text
semaprax project-candidate-git-publish <manifest> <capsule.json> <approved-candidate-digest> <host-policy.json>
```

The host chooses this command and policy independently of the candidate. The
complete-candidate recovery capsule cannot choose a repository, reference,
author, executable, or approval. The digest argument must exactly match the
restored candidate. Unresolved drafts cannot use this recovery or publication
route.

The policy is a regular, bounded JSON file with exactly these fields:

```json
{
  "schema": "semaprax.candidate-git-host-policy.v1",
  "git_executable": "/absolute/path/to/git",
  "repository": "/absolute/canonical/path/to/bare-repository",
  "reference": "refs/heads/approved",
  "base_commit": "<40 SHA1 or 64 SHA256 lowercase hexadecimal digits of the exact commit>",
  "project_prefix": "",
  "author_name": "Project Host",
  "author_email": "host@example.invalid",
  "unix_seconds": 0,
  "message": "Apply the explicitly approved semantic candidate.\n",
  "max_commands": 512,
  "timeout_ms": 60000
}
```

`approved-candidate-digest` is the `candidate_digest` that the reviewer reads in
the capsule of `project-candidate-export` after the review. A repository for this
command comes from `git init --bare` and one fetch, or from a clone without a
remote and without shared object files:

```text
git clone --bare --no-hardlinks <checkout> <repository.git>
git --git-dir <repository.git> remote remove origin
git --git-dir <repository.git> config --unset core.ignorecase
git --git-dir <repository.git> config --unset core.precomposeunicode
```

Git writes the last two settings on macOS only, and the adapter refuses them.

`project_prefix` selects the existing Project directory within the Git tree;
empty means the tree root. Author and committer metadata use the supplied name,
email and UTC timestamp. The message requires a final LF. No ambient user
identity, clock, editor or signing service is consulted. Policy input is limited
to 64 KiB, commands to 1–4096 and adapter lifetime to 1–60000 milliseconds.

After restoring the candidate against independently authenticated source, the
command acquires the explicit Git host adapter and invokes
[Candidate Git Publication v1](PROJECT-CANDIDATE-GIT-PUBLICATION-V1.md). That
authority authenticates the expected Git source tree and full candidate again,
writes immutable Git objects and attempts one old-commit-checked reference
update. The adapter supports its documented Unix bare SHA1 and SHA256 repository
profiles. The exact base OID width must match the independently validated host
repository format; no new policy field selects an algorithm. Ordinary active
checkouts, unsupported hosts and broader repository config remain rejected.

Success prints a receipt naming the previous/new commits, tree, exact candidate
and changed canonical source paths. This is a local Git branch publication,
not a remote push or raw working-tree rewrite. SHA256 receipt bytes retain their
existing format. SHA1 additionally reports a SHA256 observed/prepared-object
content binding and rereads staged objects for exact byte equality before the
ref pivot; it does not claim SHA1 collision detection or collision resistance.
Existing managed `ACTIVE` state
is untouched. Failed object staging can leave unreachable Git objects. Errors
after the reference update is attempted explicitly report possible publication;
the caller must inspect the reported ref/commit instead of assuming rollback.

Policy/capsule input validation precedes process authority. The read-only
candidate restore finishes before publication begins, so a generic outer input
recheck cannot mask the publication API's explicit post-update uncertainty.
No image or candidate NDJSON request can select this command or widen its own
capability. The implemented release regression corpus is HOSTED GREEN.
