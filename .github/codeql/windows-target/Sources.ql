/**
 * @name Windows sources and their analysis state
 * @description Reports whether the extractor resolved each Windows source for the Windows
 *              target. A source that conditional compilation removed has no semantic
 *              information, which is what a scan for another target produces. Sources
 *              removed elsewhere are reported as controls: a Windows scan always has some,
 *              so their absence means this query no longer recognizes removed sources.
 * @kind table
 * @id homelab/windows-target-sources
 */

import rust
import codeql.rust.Diagnostics

private predicate removed(File file) {
  exists(Diagnostic d | d.getTag() = "semantics" and d.getLocation().getFile() = file)
}

from File file, string state
where
  file.getExtension() = "rs" and
  if file.getRelativePath().matches("backend/windows/src/%")
  then if removed(file) then state = "skipped" else state = "analyzed"
  else (
    exists(file.getRelativePath()) and removed(file) and state = "control"
  )
select file.getRelativePath() as path, state order by path
