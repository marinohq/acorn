import { InTurn } from "./later";
import { Spinner } from "./ui";

/** A panel whose session is still connecting. The terminal takes its place. */
export function OpeningPane({ title, onCancel }: { title: string; onCancel: () => void }) {
  return (
    <div className="opening" role="status" aria-label={`Opening a session on ${title}`}>
      <InTurn>
        <Spinner size={16} />
        <span className="muted">Opening a session on {title}</span>
        <button type="button" className="btn btn-sm" onClick={onCancel}>
          Cancel
        </button>
      </InTurn>
    </div>
  );
}
