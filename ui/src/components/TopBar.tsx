import React from "react";
import { Check, Moon, SlidersHorizontal, Sun } from "lucide-react";
import { strings, Lang } from "../i18n";

interface Props {
  lang: Lang;
  theme: "light" | "dark";
  activeStep: "add" | "check" | "save";
  canOpenCheck: boolean;
  onSelectStep: (step: "add" | "check" | "save") => void;
  onToggleTheme: () => void;
  onOpenSettings: () => void;
}

export const TopBar: React.FC<Props> = ({
  lang,
  theme,
  activeStep,
  canOpenCheck,
  onSelectStep,
  onToggleTheme,
  onOpenSettings,
}) => {
  const t = strings[lang];
  const stepOrder = ["add", "check", "save"] as const;
  const activeIdx = stepOrder.indexOf(activeStep);

  const steps: { id: "add" | "check" | "save"; num: number; label: string; enabled: boolean }[] = [
    { id: "add", num: 1, label: t.stepAdd, enabled: true },
    { id: "check", num: 2, label: t.stepCheck, enabled: canOpenCheck },
    { id: "save", num: 3, label: t.stepSave, enabled: canOpenCheck },
  ];

  return (
    <header className="topbar">
      <div className="topbar-left">
        <img src="/shot2doc-icon.svg" alt="" className="brand-icon" />
        <span className="brand-name">{t.appName}</span>
      </div>

      <nav className="stepper" aria-label="Progress">
        {steps.map((s, idx) => {
          const isCurrent = s.id === activeStep;
          const isDone = idx < activeIdx;
          return (
            <React.Fragment key={s.id}>
              {idx > 0 && <span className="stepper-line" aria-hidden="true" />}
              <button
                type="button"
                className={`step-btn ${isCurrent ? "is-current" : ""} ${isDone ? "is-done" : ""}`}
                disabled={!s.enabled}
                onClick={() => onSelectStep(s.id)}
              >
                <span className="step-circle">
                  {isDone ? <Check size={14} strokeWidth={2.6} /> : s.num}
                </span>
                <span className="step-label">{s.label}</span>
              </button>
            </React.Fragment>
          );
        })}
      </nav>

      <div className="topbar-right">
        {(() => {
          const themeLabel = theme === "light" ? t.darkTheme : t.lightTheme;
          return (
            <button
              type="button"
              className="ghost-btn icon-only-btn"
              onClick={onToggleTheme}
              aria-label={themeLabel}
              title={themeLabel}
            >
              {theme === "light" ? <Moon size={19} /> : <Sun size={19} />}
            </button>
          );
        })()}
        <button
          type="button"
          className="ghost-btn icon-only-btn"
          onClick={onOpenSettings}
          aria-label={t.settings}
          title={t.settings}
        >
          <SlidersHorizontal size={19} />
        </button>
      </div>
    </header>
  );
};
