import { Component, type ReactNode } from "react";
import { call } from "../lib/bridge";

interface State {
  failed: boolean;
  attempt: number;
}

/** If rendering ever throws, log it and remount after a moment instead of leaving an empty window. */
export default class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { failed: false, attempt: 0 };
  private timer?: number;

  static getDerivedStateFromError(): Partial<State> {
    return { failed: true };
  }

  componentDidCatch(error: Error) {
    void call("log_ui_error", { message: `${error.name}: ${error.message}\n${error.stack ?? ""}` });
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(
      () => this.setState((s) => ({ failed: false, attempt: s.attempt + 1 })),
      1500,
    );
  }

  componentWillUnmount() {
    window.clearTimeout(this.timer);
  }

  render() {
    if (this.state.failed) return null;
    // A new key mounts a fresh subtree, dropping whatever state was broken.
    return <div key={this.state.attempt} style={{ display: "contents" }}>{this.props.children}</div>;
  }
}
