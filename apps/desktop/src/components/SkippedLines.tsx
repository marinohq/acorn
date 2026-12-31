/** What an import left out, and why. */
export function SkippedLines({ warnings }: { warnings: string[] }) {
  if (warnings.length === 0) return null;
  return (
    <details className="skipped-lines">
      <summary>
        {warnings.length} {warnings.length === 1 ? "entry was" : "entries were"} skipped
      </summary>
      <ul>
        {warnings.map((w, i) => (
          <li key={i}>{w}</li>
        ))}
      </ul>
    </details>
  );
}
