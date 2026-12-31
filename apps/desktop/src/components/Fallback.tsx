import { Component, type ReactNode } from "react";

interface Props {
  /** What failed, as the user knows it: "This page". */
  what: string;
  children: ReactNode;
}

/**
 * Keeps a mistake in one part of the window to that part. Without it React takes everything away,
 * and the user looks at an empty window while their sessions are still connected.
 */
export class Fallback extends Component<Props, { error: string | null }> {
  state = { error: null };

  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error.message : String(error) };
  }

  render() {
    if (this.state.error === null) return this.props.children;
    return (
      <div className="empty" role="alert">
        <h3>{this.props.what} ran into a problem</h3>
        <p className="muted">
          This is a mistake in Acorn. Nothing in your vault was changed.
          <br />
          <code>{this.state.error}</code>
        </p>
        <div className="empty-actions">
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => this.setState({ error: null })}
          >
            Try again
          </button>
          {this.props.what === "Acorn" && (
            <button type="button" className="btn" onClick={() => location.reload()}>
              Reload the window
            </button>
          )}
        </div>
      </div>
    );
  }
}
