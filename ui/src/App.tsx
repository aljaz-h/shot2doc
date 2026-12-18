import React, { useEffect, useState } from "react";
import { api, listenUpdates } from "./api";
import { AddView } from "./components/AddView";
import { CheckView } from "./components/CheckView";
import { ErrorReportModal } from "./components/ErrorReportModal";
import { SaveView } from "./components/SaveView";
import { SettingsModal } from "./components/SettingsModal";
import { TopBar } from "./components/TopBar";
import { Lang } from "./i18n";
import { AppSettings, AppSnapshot } from "./types";

function detectWindowsTheme(): "light" | "dark" {
  return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
    ? "dark"
    : "light";
}

function detectWindowsLang(): Lang {
  const nav = (navigator.language || "en").toLowerCase();
  return nav.startsWith("sl") ? "sl" : "en";
}

export const App: React.FC = () => {
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [showSettings, setShowSettings] = useState<boolean>(false);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);
  const [winTheme, setWinTheme] = useState<"light" | "dark">(detectWindowsTheme);
  const [winLang] = useState<Lang>(detectWindowsLang);

  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    if (!mq) return;
    const onChange = (e: MediaQueryListEvent) => setWinTheme(e.matches ? "dark" : "light");
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  }, []);

  useEffect(() => {
    const onWinError = (ev: ErrorEvent) => {
      const msg = ev.message || "Unexpected application error";
      const stack = ev.error?.stack || `${ev.filename || ""}:${ev.lineno || 0}:${ev.colno || 0}`;
      const formatted = `${msg}\n\n${stack}`;
      setRuntimeError(formatted);
      void api.logFrontendError("window.error", msg, stack);
    };
    const onRejection = (ev: PromiseRejectionEvent) => {
      const reason = ev.reason;
      const msg = reason instanceof Error ? reason.message : String(reason);
      const stack = reason instanceof Error ? (reason.stack || "") : "";
      const formatted = stack && !stack.includes(msg) ? `${msg}\n\n${stack}` : (stack || msg);
      setRuntimeError(formatted);
      void api.logFrontendError("unhandledrejection", msg, stack);
    };
    window.addEventListener("error", onWinError);
    window.addEventListener("unhandledrejection", onRejection);
    return () => {
      window.removeEventListener("error", onWinError);
      window.removeEventListener("unhandledrejection", onRejection);
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    api.getInitialState().then(setSnapshot).catch((err) => {
      const msg = err instanceof Error ? err.message : String(err);
      setRuntimeError(msg);
      void api.logFrontendError("get_initial_state", msg, err instanceof Error ? err.stack : undefined);
    });
    listenUpdates((next) => setSnapshot(next))
      .then((fn) => {
        unlisten = fn;
      })
      .catch(console.error);
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  // Resolve effective theme & language (Follow Windows by default)
  const settings = snapshot?.settings;
  const effectiveTheme: "light" | "dark" =
    !settings || settings.theme_mode === "system" ? winTheme : settings.theme_mode;
  const effectiveLang: Lang =
    !settings || settings.ui_language === "system"
      ? winLang
      : settings.ui_language === "sl"
        ? "sl"
        : "en";

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", effectiveTheme);
    document.documentElement.lang = effectiveLang;
  }, [effectiveTheme, effectiveLang]);

  if (!snapshot) {
    return <div className="app-loading" />;
  }

  const handleToggleTheme = async () => {
    const target: "light" | "dark" = effectiveTheme === "light" ? "dark" : "light";
    // Clicking top-bar theme button turns off "Follow the Windows theme" cleanly (§13)
    const nextSettings: AppSettings = { ...snapshot.settings, theme_mode: target };
    setSnapshot(await api.updateSettings(nextSettings));
  };

  const handleStepChange = async (step: "add" | "check" | "save") => {
    setSnapshot(await api.setActiveStep(step));
  };

  const canOpenCheck =
    snapshot.project.images.length > 0 && !snapshot.ocr_progress.running;

  return (
    <div className="app-shell">
      <TopBar
        lang={effectiveLang}
        theme={effectiveTheme}
        activeStep={snapshot.active_step}
        canOpenCheck={canOpenCheck}
        onSelectStep={handleStepChange}
        onToggleTheme={handleToggleTheme}
        onOpenSettings={() => setShowSettings(true)}
      />

      {snapshot.active_step === "add" && (
        <AddView
          lang={effectiveLang}
          snapshot={snapshot}
          onRefreshSnapshot={setSnapshot}
          onContinue={() => handleStepChange("check")}
        />
      )}

      {snapshot.active_step === "check" && (
        <CheckView
          lang={effectiveLang}
          snapshot={snapshot}
          onRefreshSnapshot={setSnapshot}
          onContinueToSave={() => handleStepChange("save")}
        />
      )}

      {snapshot.active_step === "save" && (
        <SaveView
          lang={effectiveLang}
          snapshot={snapshot}
          onBackToCheck={() => handleStepChange("check")}
          onRefreshSnapshot={setSnapshot}
        />
      )}

      {showSettings && (
        <SettingsModal
          lang={effectiveLang}
          settings={snapshot.settings}
          customWords={snapshot.custom_words}
          mediumModelAvailable={Boolean(snapshot.medium_model_available)}
          activeOcrProvider={snapshot.active_ocr_provider || ""}
          onClose={() => setShowSettings(false)}
          onSaveSettings={async (s) => setSnapshot(await api.updateSettings(s))}
          onRemoveCustomWord={async (w) =>
            setSnapshot(await api.removeCustomDictWord(w))
          }
        />
      )}

      {(() => {
        const isCrash = Boolean(snapshot.previous_crash_report);
        const modalDetails =
          snapshot.previous_crash_report || snapshot.last_error || runtimeError || "";
        return (
          <ErrorReportModal
            open={Boolean(modalDetails)}
            isCrash={isCrash}
            details={modalDetails}
            lang={effectiveLang}
            onDismiss={async () => {
              setRuntimeError(null);
              if (snapshot.previous_crash_report || snapshot.last_error) {
                try {
                  setSnapshot(await api.dismissErrorState());
                } catch {
                  // Already dismissed locally
                }
              }
            }}
          />
        );
      })()}
    </div>
  );
};

export default App;
