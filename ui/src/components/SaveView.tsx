import React, { useEffect, useState } from "react";
import { ArrowLeft, Download, ExternalLink, Folder, HelpCircle } from "lucide-react";
import { api, pickFolder } from "../api";
import { AppSnapshot } from "../types";
import { Lang, strings } from "../i18n";

interface Props {
  lang: Lang;
  snapshot: AppSnapshot;
  onBackToCheck: () => void;
  onRefreshSnapshot: (s: AppSnapshot) => void;
}

function folderLabel(path: string): string {
  const parts = path.replace(/\\+$/, "").split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

export const SaveView: React.FC<Props> = ({
  lang,
  snapshot,
  onBackToCheck,
  onRefreshSnapshot,
}) => {
  const t = strings[lang];
  const { project, settings, last_saved_docx, default_documents_dir } = snapshot;

  const [fileName, setFileName] = useState<string>(project.name || "Infekcija");
  const [targetDir, setTargetDir] = useState<string>(
    settings.last_save_dir || default_documents_dir
  );
  const [saving, setSaving] = useState<boolean>(false);

  useEffect(() => {
    setFileName(project.name || "Infekcija");
  }, [project.name]);

  const headingsCount = project.blocks.filter(
    (b) => b.kind === "heading" || b.kind === "title" || b.kind === "subtitle"
  ).length;
  const picturesCount = project.blocks.filter((b) => b.kind === "picture").length;
  const openProblemsCount = project.issues.filter((i) => i.state === "open").length;

  const handleChooseFolder = async () => {
    const picked = await pickFolder(targetDir);
    if (picked) {
      setTargetDir(picked);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const next = await api.exportDocx(fileName, targetDir);
      onRefreshSnapshot(next);
    } finally {
      setSaving(false);
    }
  };

  const isSaved = Boolean(
    last_saved_docx &&
      last_saved_docx.toLowerCase().startsWith(targetDir.replace(/[\\/]+$/, "").toLowerCase())
  );

  return (
    <main className="save-wrap">
      <div className="save-left">
        <div className="doc-stack-preview" aria-hidden="true">
          <svg width="260" height="320" viewBox="0 0 260 320" fill="none">
            <path d="M44 26L212 18L226 32V288L44 294V26Z" fill="#E6EAE7" stroke="#A7B0AC" strokeWidth="2" />
            <path d="M24 22H184L214 52V286H24V22Z" fill="#FFFFFF" stroke="#A7B0AC" strokeWidth="2.2" />
            <path d="M184 22V52H214L184 22Z" fill="#D2ECE8" stroke="#A7B0AC" strokeWidth="1.8" />
            <rect x="46" y="74" width="68" height="10" rx="2" fill="#1C1F1E" />
            <circle cx="50" cy="108" r="3.8" fill="#0F766E" />
            <rect x="62" y="105" width="112" height="5" rx="2" fill="#8C9592" />
            <circle cx="50" cy="126" r="3.8" fill="#0F766E" />
            <rect x="62" y="123" width="90" height="5" rx="2" fill="#8C9592" />
            <circle cx="50" cy="144" r="3.8" fill="#0F766E" />
            <rect x="62" y="141" width="106" height="5" rx="2" fill="#8C9592" />
            <rect x="46" y="182" width="52" height="10" rx="2" fill="#1C1F1E" />
            <circle cx="50" cy="214" r="3.8" fill="#0F766E" />
            <rect x="62" y="211" width="100" height="5" rx="2" fill="#8C9592" />
            <circle cx="50" cy="232" r="3.8" fill="#0F766E" />
            <rect x="62" y="229" width="114" height="5" rx="2" fill="#8C9592" />
            <circle cx="50" cy="250" r="3.8" fill="#0F766E" />
            <rect x="62" y="247" width="76" height="5" rx="2" fill="#8C9592" />
          </svg>
        </div>

        <button type="button" className="text-link-btn save-back-btn" onClick={onBackToCheck}>
          <ArrowLeft size={16} />
          <span>{t.lookWholeDoc.replace("← ", "")}</span>
        </button>
      </div>

      <section className="save-right">
        <div className="save-card">
          <h1 className="page-title">{t.docReadyTitle}</h1>

          <dl className="summary-table">
            <div className="summary-row">
              <dt>{t.screenshotsUsed}</dt>
              <dd>{project.images.length}</dd>
            </div>
            <div className="summary-row">
              <dt>{t.headingsFound}</dt>
              <dd>{headingsCount}</dd>
            </div>
            <div className="summary-row">
              <dt>{t.picturesFound}</dt>
              <dd>{picturesCount}</dd>
            </div>
          </dl>

          {openProblemsCount > 0 && (
            <div className="warn-banner">
              <div className="warn-banner-text">
                <HelpCircle size={18} />
                <span>{t.problemsStillMarked(openProblemsCount)}</span>
              </div>
              <button type="button" className="secondary-btn compact-btn" onClick={onBackToCheck}>
                <span>{t.goBackAndCheck}</span>
              </button>
            </div>
          )}

          <label className="type-field">
            <span className="soft-text">{t.fileNameLabel}</span>
            <input
              type="text"
              className="text-input"
              value={fileName}
              onChange={(e) => setFileName(e.target.value)}
            />
          </label>

          <div className="folder-row">
            <div className="folder-path-text">
              <Folder size={17} />
              <span>
                {isSaved ? `${t.savedInPrefix} ${folderLabel(targetDir)}` : `${t.saveInPrefix} ${folderLabel(targetDir)}`}
              </span>
            </div>
            <button type="button" className="text-link-btn" onClick={handleChooseFolder}>
              <span>{t.changeFolder}</span>
            </button>
          </div>

          <button type="button" className="primary-btn full-btn" disabled={saving} onClick={handleSave}>
            <span>{saving ? t.saving : t.saveAsWord.replace(" ↓", "")}</span>
            <Download size={18} />
          </button>

          {last_saved_docx && (
            <div className="post-save-row">
              <button
                type="button"
                className="secondary-btn"
                onClick={() => api.openFilePath(last_saved_docx)}
              >
                <ExternalLink size={16} />
                <span>{t.openFile}</span>
              </button>
              <button
                type="button"
                className="secondary-btn"
                onClick={() => api.showInFolder(last_saved_docx)}
              >
                <Folder size={16} />
                <span>{t.showInFolder}</span>
              </button>
            </div>
          )}
        </div>
      </section>
    </main>
  );
};
