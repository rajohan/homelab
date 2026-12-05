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

import codeql.files.FileSystem

// Holds for a file without semantic information, whether conditional compilation removed it or
// the analyzer failed on it. The tables are read directly: the location classes build every
// location in the database first.
private predicate unresolved(File file) {
  exists(@location_default location |
    diagnostics(_, _, "semantics", _, _, location) and
    locations_default(location, file, _, _, _, _)
  )
}

from File file, string state
where
  file.getExtension() = "rs" and
  if file.getRelativePath().matches("backend/windows/src/%")
  then if unresolved(file) then state = "skipped" else state = "analyzed"
  else (
    exists(file.getRelativePath()) and unresolved(file) and state = "control"
  )
select file.getRelativePath() as path, state order by path
