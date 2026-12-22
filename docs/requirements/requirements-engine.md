# Requirements engine

The rules `grepum req` itself follows, written in its own format. CI runs
`grepum req check grepum` on them.

## Id and sentence
`req~grepum.req.format~1`

WHEN a Markdown heading is followed by a line holding only an id (`req~`, a
name, `~`, a revision number), grepum SHALL treat the section as a requirement and report a missing or malformed
SHALL sentence, id or field in `req check`.

A field name one letter off (`Depnds:`) is reported too, because it would be read as text.

## Rules kept as JSON
`req~grepum.req.json~1`

WHEN `grepum.json` maps JSON files and their fields to requirements, grepum SHALL build each rule's
id, EARS sentence and fields from them and treat it like a requirement in Markdown in every command.

## Examples in documentation
`req~grepum.req.fences~1`

WHILE reading fenced code, indented code or front matter, grepum SHALL ignore ids and headings,
so documentation can show the format.

## Tags only in comments
`req~grepum.req.tags~1`

WHEN a comment contains `[impl->...]` or `[test->...]` with a requirement id,
grepum SHALL link the definition below the comment, or else the one around it,
to that requirement; a tag inside a string SHALL be ignored.

## Coverage
`req~grepum.req.coverage~1`

WHEN `req check` finds an active requirement without the code or tests it
needs, grepum SHALL report an error and exit with status 1.

- Depends: req~grepum.req.tags~1

## Stale references
`req~grepum.req.stale~1`

WHEN a tag or `Depends:` names a revision that no longer exists while another
revision does, grepum SHALL report it as stale and name the current revision.

- Depends: req~grepum.req.tags~1

## Revisions side by side
`req~grepum.req.validity~1`

WHEN two revisions of a requirement apply on the same day, grepum SHALL report
the overlap; revisions with separate `Valid:` ranges SHALL both stay active.

## Reviews
`req~grepum.req.review~1`

WHEN a requirement has a `Reviewed:` field with a revision, a day and a name or role, grepum SHALL
show the review, and warn that it is stale once the requirement has another revision.

`req check --reviewed` makes a missing or stale review an error, for projects that need every
rule confirmed. Without it nobody has to use reviews.

## Parameterized tests
`req~grepum.req.parameterized~1`

WHEN a `[test->...]` tag stands on a test that runs once per case, grepum SHALL mark the link as
parameterized, because the tag does not say which case covers the requirement.

A tag on one row of the list of cases links that row, and isn't marked.

- Depends: req~grepum.req.tags~1

## Impact
`req~grepum.req.impact~2`

WHEN asked for the impact of a requirement, grepum SHALL list every requirement
that depends on it, directly or not, with the code and tests tagged with each, and the code that
uses the tagged code, marked as inferred.

An object that only collects functions doesn't run them, so what uses the object is listed too.

- Depends: req~grepum.req.tags~1

## Code queries stay code queries
`req~grepum.req.isolation~1`

The code graph and the results of code queries SHALL be the same with and
without requirements in the repository.

## Bounded cache
`req~grepum.cache.bounded~1`

WHEN a graph is added to the cache, grepum SHALL keep at most the 50 most
recently used graphs and remove caches of other versions idle for 14 days.

## Complete clear
`req~grepum.cache.clear~1`

WHEN `grepum clear` runs in any worktree, grepum SHALL delete the shared cache
and the private cache of every worktree.

## Same content, same facts
`req~grepum.cache.content~1`

WHEN a file differs from its blob only in CRLF line endings or a UTF-8 byte order mark, grepum SHALL
extract the same facts from both, because facts are cached by blob id.

## Session hook in every shell
`req~grepum.claude.hook~1`

WHEN Claude Code runs the installed session hook in sh, Git Bash or Windows PowerShell, the hook SHALL
print the summary, and outside a repository print nothing and still succeed.

## Settings are never lost
`req~grepum.claude.settings~1`

IF an existing `settings.json` cannot be read, THEN `grepum install claude` SHALL stop with an error
and change nothing.
