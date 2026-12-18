import React from "react";
import { AlertTriangle, Check, Copy, Folder, RotateCw } from "lucide-react";
import { api } from "../api";
import { Lang, strings } from "../i18n";
import { copyTextToClipboard } from "../utils/clipboard";

interface Props {
  children: React.ReactNode;
}

interface State {
  errorText: string | null;
  copied: boolean;
}

function detectFallbackLang(): Lang {
  const nav = (navigator.language || "en").toLowerCase();
  return nav.startsWith("sl") ? "sl" : "en";
}

export class ErrorBoundary extends React.Component<Props, State> {
  state: State = {
    errorText: null,
    copied: false,
  };

  static getDerivedStateFromError(error: Error): Partial<State> {
    const stack = error.stack || "";
    const detail = stack && !stack.includes(error.message) ? `${error.message}\n\n${stack}` : (stack || error.message);
    return { errorText: detail || String(error), copied: false };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo): void {
    const fullStack = [error.stack, info.componentStack].filter(Boolean).join("\n");
    void api.logFrontendError("react-error-boundary", error.message || String(error), fullStack);
  }

  render() {
    if (!this.state.errorText) {
      return this.props.children;
    }

    const lang = (document.documentElement.lang === "sl" ? "sl" : detectFallbackLang()) as Lang;
    const t = strings[lang];

    return (
      <div className="error-boundary-shell" role="alert">
        <div className="error-boundary-card">
          <div className="error-title-row">
            <AlertTriangle size={24} className="error-title-icon" />
            <h1>{t.errorRuntimeTitle}</h1>
          </div>

          <p className="soft-text">{t.errorAutosaveNote}</p>

          <pre className="error-details-pre">{this.state.errorText}</pre>

          <div className="error-actions-row">
            <button
              type="button"
              className="primary-btn"
              onClick={async () => {
                if (this.state.errorText) {
                  const ok = await copyTextToClipboard(this.state.errorText);
                  if (ok) {
                    this.setState({ copied: true });
                    window.setTimeout(() => this.setState({ copied: false }), 2200);
                  }
                }
              }}
            >
              {this.state.copied ? <Check size={17} /> : <Copy size={17} />}
              <span>{this.state.copied ? t.errorCopied : t.copyErrorDetails}</span>
            </button>

            <button
              type="button"
              className="secondary-btn"
              onClick={() => {
                void api.openLogsFolder().catch(() => {});
              }}
            >
              <Folder size={17} />
              <span>{t.openLogsFolderBtn}</span>
            </button>

            <button
              type="button"
              className="secondary-btn"
              onClick={() => window.location.reload()}
            >
              <RotateCw size={17} />
              <span>{t.errorReloadApp}</span>
            </button>
          </div>
        </div>
      </div>
    );
  }
}
