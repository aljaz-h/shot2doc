import React, { useEffect, useState } from "react";
import { api, listenUpdates } from "./api";
import { AddView } from "./components/AddView";
import { CheckView } from "./components/CheckView";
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
    let unlisten: (() => void) | undefined;
    api.getInitialState().then(setSnapshot).catch(console.error);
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
          onClose={() => setShowSettings(false)}
          onSaveSettings={async (s) => setSnapshot(await api.updateSettings(s))}
          onRemoveCustomWord={async (w) =>
            setSnapshot(await api.removeCustomDictWord(w))
          }
        />
      )}
    </div>
  );
};

export default App;
