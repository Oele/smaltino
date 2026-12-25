import { t } from "./i18n";
import { Component, type ReactNode } from "react";
import { ErrorView } from "./ErrorText";
import { loadAnew } from "./sendOrder";

/**
 * What the user sees if drawing the interface fails: an explanation and a way on, instead
 * of an empty page, in a view's error look (ErrorText.tsx), the page's heading its title. The
 * session and everything stored for it are untouched.
 */
export class ErrorBoundary extends Component<{ children: ReactNode }, { problem?: string }> {
  state: { problem?: string } = {};

  static getDerivedStateFromError(error: unknown) {
    return { problem: error instanceof Error ? error.message : String(error) };
  }

  render() {
    if (this.state.problem === undefined) return this.props.children;
    return (
      <main>
        <ErrorView
          heading
          assertive
          title={t("Something went wrong")}
          words={t("The app ran into a problem it could not recover from. Your messages are safe; loading the page again brings you back to where you were.")}
          reason={this.state.problem}
          retryLabel={t("Load again")}
          onRetry={() => loadAnew()}
        />
      </main>
    );
  }
}
