import React, { useEffect, useState } from "react";
import { Check, Copy, Folder, RotateCcw, Trash2, X } from "lucide-react";
import { api } from "../api";
import { AppSettings } from "../types";
import { strings, Lang } from "../i18n";
import { copyTextToClipboard } from "../utils/clipboard";

interface Props {
  lang: Lang;
  settings: AppSettings;
  customWords: string[];
  mediumModelAvailable?: boolean;
  activeOcrProvider?: string;
  onClose: () => void;
  onSaveSettings: (s: AppSettings) => Promise<void>;
  onRemoveCustomWord: (word: string) => Promise<void>;
}

const DEFAULT_ALLOWED =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzčšžČŠŽćđĆĐ0123456789 .,;:!?-–—()[]{}/\\'\"„“”‚‘’«»+=*%&@#°±×÷≤≥<>_|~^€$§…·•▪○●²³µμ→←↑↓↔⇒⇐➜➔➤";

export const SettingsModal: React.FC<Props> = ({
  lang,
  settings,
  customWords,
  mediumModelAvailable = false,
  activeOcrProvider = "",
  onClose,
  onSaveSettings,
  onRemoveCustomWord,
}) => {
  const t = strings[lang];
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [appVersion, setAppVersion] = useState<string>("");
  const [copiedDiag, setCopiedDiag] = useState<boolean>(false);

  useEffect(() => {
    let alive = true;
    api.getAppVersion().then((v) => {
      if (alive && v) setAppVersion(v);
    });
    return () => {
      alive = false;
    };
  }, []);

  const patch = async (partial: Partial<AppSettings>) => {
    const next = { ...draft, ...partial };
    setDraft(next);
    await onSaveSettings(next);
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true">
      <div className="modal-card modal-settings">
        <div className="modal-header">
          <div className="settings-title-row">
            <h2>{t.settingsTitle}</h2>
            {appVersion && <span className="version-badge">v{appVersion}</span>}
          </div>
          <button type="button" className="icon-close-btn" onClick={onClose} aria-label={t.close}>
            <X size={20} />
            <span>{t.close}</span>
          </button>
        </div>

        <div className="settings-body">
          <section className="settings-section">
            <h3>{t.themeSection}</h3>
            <div className="pill-group">
              {(
                [
                  { id: "system", label: t.followWindowsTheme },
                  { id: "light", label: t.themeLight },
                  { id: "dark", label: t.themeDark },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  className={`choice-pill ${draft.theme_mode === opt.id ? "is-selected" : ""}`}
                  onClick={() => patch({ theme_mode: opt.id })}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </section>

          <section className="settings-section">
            <h3>{t.languageSection}</h3>
            <div className="pill-group">
              {(
                [
                  { id: "system", label: t.followWindowsLang },
                  { id: "sl", label: "Slovenščina" },
                  { id: "en", label: "English" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  className={`choice-pill ${draft.ui_language === opt.id ? "is-selected" : ""}`}
                  onClick={() => patch({ ui_language: opt.id })}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </section>

          <section className="settings-section">
            <h3>{t.ocrSection}</h3>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={draft.restrict_charset}
                onChange={(e) => patch({ restrict_charset: e.target.checked })}
              />
              <span>{t.restrictCharsetLabel}</span>
            </label>
            {draft.restrict_charset && (
              <div className="chars-editor">
                <div className="chars-label-row">
                  <span className="soft-text">{t.allowedCharsLabel}</span>
                  <button
                    type="button"
                    className="text-action-btn"
                    onClick={() => patch({ allowed_chars: DEFAULT_ALLOWED })}
                  >
                    <RotateCcw size={14} />
                    <span>{t.resetChars}</span>
                  </button>
                </div>
                <textarea
                  className="chars-input"
                  rows={2}
                  value={draft.allowed_chars}
                  onChange={(e) => setDraft({ ...draft, allowed_chars: e.target.value })}
                  onBlur={() => patch({ allowed_chars: draft.allowed_chars })}
                />
              </div>
            )}
          </section>

          <section className="settings-section">
            <h3>{t.wordExportSection}</h3>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={draft.keep_arrow_bullets}
                onChange={(e) => patch({ keep_arrow_bullets: e.target.checked })}
              />
              <span>{t.keepArrowBulletsLabel}</span>
            </label>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={draft.keep_original_text_colors}
                onChange={(e) => patch({ keep_original_text_colors: e.target.checked })}
              />
              <span>{t.keepColorsLabel}</span>
            </label>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={draft.use_directml}
                onChange={(e) => patch({ use_directml: e.target.checked })}
              />
              <span>{t.directMlLabel}</span>
            </label>
            {activeOcrProvider && (
              <p className="soft-text">{t.activeProviderLabel(activeOcrProvider)}</p>
            )}
            <div className="chars-editor">
              <span className="soft-text">{t.ocrModelLabel}</span>
              <div className="pill-group">
                <button
                  type="button"
                  className={`choice-pill ${(draft.ocr_model ?? "small") === "small" ? "is-selected" : ""}`}
                  onClick={() => patch({ ocr_model: "small" })}
                >
                  {t.ocrModelSmall}
                </button>
                <button
                  type="button"
                  className={`choice-pill ${draft.ocr_model === "medium" ? "is-selected" : ""}`}
                  disabled={!mediumModelAvailable}
                  title={!mediumModelAvailable ? t.ocrModelMediumHint : undefined}
                  onClick={() => patch({ ocr_model: "medium" })}
                >
                  {t.ocrModelMedium}
                </button>
              </div>
              {!mediumModelAvailable && (
                <p className="soft-text">{t.ocrModelMediumHint}</p>
              )}
            </div>
          </section>

          <section className="settings-section">
            <h3>{t.customDictSection}</h3>
            {customWords.length === 0 ? (
              <p className="soft-text">{t.customDictEmpty}</p>
            ) : (
              <div className="word-tags">
                {customWords.map((w) => (
                  <span key={w} className="word-tag">
                    <span>{w}</span>
                    <button
                      type="button"
                      className="word-tag-del"
                      onClick={() => onRemoveCustomWord(w)}
                      aria-label={`Remove ${w}`}
                    >
                      <Trash2 size={14} />
                    </button>
                  </span>
                ))}
              </div>
            )}
          </section>

          <section className="settings-section">
            <h3>{t.aboutSection}</h3>
            {appVersion && (
              <p className="soft-text">
                <strong>{t.appName}</strong> — {t.versionLabel(appVersion)}
              </p>
            )}
            <p className="soft-text">{t.aboutText}</p>
          </section>

          <section className="settings-section">
            <h3>{t.diagnosticsSection}</h3>
            <div className="pill-group">
              <button
                type="button"
                className="secondary-btn"
                onClick={async () => {
                  const report = await api.getDiagnosticReport();
                  const ok = await copyTextToClipboard(report);
                  if (ok) {
                    setCopiedDiag(true);
                    window.setTimeout(() => setCopiedDiag(false), 2200);
                  }
                }}
              >
                {copiedDiag ? <Check size={16} /> : <Copy size={16} />}
                <span>{copiedDiag ? t.diagnosticsCopied : t.copyDiagnosticsBtn}</span>
              </button>
              <button
                type="button"
                className="secondary-btn"
                onClick={() => {
                  void api.openLogsFolder().catch(() => {});
                }}
              >
                <Folder size={16} />
                <span>{t.openLogsFolderBtn}</span>
              </button>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
};
