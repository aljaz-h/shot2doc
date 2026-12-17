import React, { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ArrowRight, Crop, GripVertical, Lock, Plus, RotateCcw, Square, Trash2, Upload } from "lucide-react";
import { api, pickImageFiles } from "../api";
import { AppSnapshot, ImageEntry, Rect } from "../types";
import { Lang, localizeDuplicateReason, strings } from "../i18n";
import { CropModal } from "./CropModal";

interface Props {
  lang: Lang;
  snapshot: AppSnapshot;
  onContinue: () => void;
  onRefreshSnapshot: (s: AppSnapshot) => void;
}

export const AddView: React.FC<Props> = ({
  lang,
  snapshot,
  onContinue,
  onRefreshSnapshot,
}) => {
  const t = strings[lang];
  const { project, duplicates, order_suggestion, auto_reordered_notice, ocr_progress } = snapshot;
  const images = project.images;

  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [cropTargetIdx, setCropTargetIdx] = useState<number | null>(null);
  const [dragIdx, setDragIdx] = useState<number | null>(null);
  const [overIdx, setOverIdx] = useState<number | null>(null);
  const [dropActive, setDropActive] = useState<boolean>(false);

  const requestedThumbsRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (window.__SHOT2DOC_MOCK__) return;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (event.payload.type === "over" || event.payload.type === "enter") {
          setDropActive(true);
        } else if (event.payload.type === "leave") {
          setDropActive(false);
        } else if (event.payload.type === "drop") {
          setDropActive(false);
          const imgs = event.payload.paths.filter((p) =>
            /\.(png|jpe?g|webp)$/i.test(p)
          );
          if (imgs.length > 0) {
            const next = await api.addScreenshots(imgs);
            onRefreshSnapshot(next);
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, [onRefreshSnapshot]);

  useEffect(() => {
    for (const im of images) {
      const cacheKey = `${im.id}::${JSON.stringify(im.manual_crop || im.suggested_crop || null)}`;
      if (requestedThumbsRef.current.has(cacheKey)) continue;
      requestedThumbsRef.current.add(cacheKey);
      api
        .getImagePreview(im.id, null, 240)
        .then((url) => {
          setThumbs((prev) => ({ ...prev, [im.id]: url }));
        })
        .catch(() => {});
    }
  }, [images]);

  const handleChooseFiles = async () => {
    const paths = await pickImageFiles();
    if (paths.length > 0) {
      const next = await api.addScreenshots(paths);
      onRefreshSnapshot(next);
    }
  };

  const handleDropFiles = async (e: React.DragEvent) => {
    e.preventDefault();
    setDropActive(false);
    // Tauri File objects expose .path when dropped from Explorer
    const paths: string[] = [];
    for (const f of Array.from(e.dataTransfer.files)) {
      const p = (f as File & { path?: string }).path;
      if (p) paths.push(p);
    }
    if (paths.length > 0) {
      const next = await api.addScreenshots(paths);
      onRefreshSnapshot(next);
    }
  };

  const handleThumbDragStart = (idx: number) => () => {
    setDragIdx(idx);
  };

  const handleThumbDragOver = (idx: number) => (e: React.DragEvent) => {
    e.preventDefault();
    if (dragIdx !== null && overIdx !== idx) {
      setOverIdx(idx);
    }
  };

  const handleThumbDrop = (idx: number) => async (e: React.DragEvent) => {
    e.preventDefault();
    if (dragIdx === null || dragIdx === idx) {
      setDragIdx(null);
      setOverIdx(null);
      return;
    }
    const nextOrder = [...images];
    const [moved] = nextOrder.splice(dragIdx, 1);
    nextOrder.splice(idx, 0, moved);
    setDragIdx(null);
    setOverIdx(null);
    const next = await api.reorderImages(
      nextOrder.map((x) => x.id),
      true
    );
    onRefreshSnapshot(next);
  };

  const dupIndices = new Set<number>();
  for (const d of duplicates) {
    dupIndices.add(d.keep_index);
    dupIndices.add(d.duplicate_index);
  }

  const allDone = images.length > 0 && !ocr_progress.running && images.every((i) => i.status === "done" || i.status === "failed");
  const canContinue = images.length > 0 && !ocr_progress.running;

  const statusLabel = (im: ImageEntry) => {
    if (im.id === selectedId) return t.statusSelected;
    switch (im.status) {
      case "done":
        return t.statusDone;
      case "reading":
        return t.statusReading;
      case "failed":
        return t.statusFailed;
      default:
        return t.statusReady;
    }
  };

  if (images.length === 0) {
    return (
      <main
        className="add-empty-wrap"
        onDragOver={(e) => {
          e.preventDefault();
          setDropActive(true);
        }}
        onDragLeave={() => setDropActive(false)}
        onDrop={handleDropFiles}
      >
        <div className={`drop-card ${dropActive ? "is-dragover" : ""}`}>
          <div className="hero-illustration" aria-hidden="true">
            <svg width="248" height="128" viewBox="0 0 248 128" fill="none">
              <g transform="rotate(-7 54 68)">
                <rect x="24" y="14" width="56" height="98" rx="7" fill="#1C1F1E" stroke="#3A403E" strokeWidth="1.5" />
                <rect x="31" y="26" width="38" height="4" rx="2" fill="#7D88CE" />
                <rect x="31" y="36" width="42" height="3" rx="1.5" fill="#636CC2" />
                <rect x="31" y="44" width="34" height="3" rx="1.5" fill="#636CC2" />
                <rect x="31" y="52" width="40" height="3" rx="1.5" fill="#636CC2" />
                <rect x="31" y="64" width="30" height="3" rx="1.5" fill="#636CC2" />
                <rect x="31" y="72" width="42" height="3" rx="1.5" fill="#636CC2" />
                <rect x="65" y="92" width="10" height="12" rx="2" fill="#7B5624" />
              </g>
              <rect x="52" y="12" width="56" height="98" rx="7" fill="#1C1F1E" stroke="#3A403E" strokeWidth="1.5" />
              <g transform="rotate(6 92 64)">
                <rect x="74" y="14" width="56" height="98" rx="7" fill="#1C1F1E" stroke="#DCE0DD" strokeWidth="1.5" />
                <rect x="81" y="24" width="34" height="4" rx="2" fill="#8C97DB" />
                <rect x="81" y="35" width="42" height="3" rx="1.5" fill="#6872C9" />
                <rect x="81" y="43" width="36" height="3" rx="1.5" fill="#6872C9" />
                <rect x="81" y="51" width="40" height="3" rx="1.5" fill="#6872C9" />
                <rect x="81" y="61" width="28" height="3" rx="1.5" fill="#6872C9" />
                <rect x="81" y="69" width="42" height="3" rx="1.5" fill="#6872C9" />
                <rect x="81" y="77" width="34" height="3" rx="1.5" fill="#6872C9" />
                <rect x="115" y="91" width="10" height="12" rx="2" fill="#805926" />
              </g>
              <path d="M142 64H162M162 64L155 57M162 64L155 71" stroke="#0F766E" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" />
              <path d="M174 10H222L236 24V116H174V10Z" fill="#FFFFFF" stroke="#B6BEBA" strokeWidth="1.5" />
              <path d="M222 10V24H236L222 10Z" fill="#CFEAE6" stroke="#B6BEBA" strokeWidth="1.2" />
              <rect x="184" y="28" width="28" height="5" rx="2" fill="#1C1F1E" />
              <circle cx="186" cy="43" r="2.2" fill="#0F766E" />
              <rect x="193" y="41.5" width="32" height="3" rx="1.5" fill="#9AA3A0" />
              <circle cx="186" cy="52" r="2.2" fill="#0F766E" />
              <rect x="193" y="50.5" width="24" height="3" rx="1.5" fill="#9AA3A0" />
              <circle cx="186" cy="61" r="2.2" fill="#0F766E" />
              <rect x="193" y="59.5" width="30" height="3" rx="1.5" fill="#9AA3A0" />
              <rect x="184" y="75" width="24" height="4.5" rx="2" fill="#1C1F1E" />
              <circle cx="186" cy="88" r="2.2" fill="#0F766E" />
              <rect x="193" y="86.5" width="32" height="3" rx="1.5" fill="#9AA3A0" />
              <circle cx="186" cy="97" r="2.2" fill="#0F766E" />
              <rect x="193" y="95.5" width="26" height="3" rx="1.5" fill="#9AA3A0" />
            </svg>
          </div>

          <h1 className="hero-title">{t.heroTitle}</h1>
          <p className="hero-subtitle">{t.heroHint}</p>

          <button type="button" className="primary-btn hero-cta" onClick={handleChooseFiles}>
            <span>{t.addScreenshots}</span>
            <Plus size={18} />
          </button>

          <p className="privacy-line">
            <Lock size={15} />
            <span>{t.privacyNote}</span>
          </p>
        </div>
      </main>
    );
  }

  return (
    <main
      className="add-grid-wrap"
      onDragOver={(e) => {
        if (dragIdx === null) {
          e.preventDefault();
          setDropActive(true);
        }
      }}
      onDragLeave={() => setDropActive(false)}
      onDrop={(e) => {
        if (dragIdx === null) handleDropFiles(e);
      }}
    >
      <div className="add-container">
        <div className="add-header-row">
          <div>
            <h1 className="page-title">{t.addedHeading(images.length)}</h1>
            <p className="soft-text">{t.dragOrderHint}</p>
          </div>

          <div className="add-header-actions">
            <button
              type="button"
              className="ghost-btn"
              disabled={!snapshot.can_undo}
              onClick={async () => onRefreshSnapshot(await api.undo())}
            >
              <RotateCcw size={17} />
              <span>{t.undo}</span>
            </button>
            <button type="button" className="secondary-btn" onClick={handleChooseFiles}>
              <Upload size={17} />
              <span>{t.addMore}</span>
            </button>
            <button
              type="button"
              className="ghost-btn"
              onClick={async () => onRefreshSnapshot(await api.newProject())}
            >
              <Trash2 size={17} />
              <span>{t.newProject}</span>
            </button>
          </div>
        </div>

        {/* Live OCR Progress Bar */}
        {ocr_progress.running && (
          <div className="progress-banner">
            <div className="progress-banner-top">
              <strong>{t.readingProgress(Math.min(ocr_progress.current + 1, ocr_progress.total), ocr_progress.total)}</strong>
              <button
                type="button"
                className="secondary-btn compact-btn"
                onClick={async () => onRefreshSnapshot(await api.cancelOcr())}
              >
                <Square size={15} />
                <span>{t.stopReading}</span>
              </button>
            </div>
            <div className="progress-track">
              <div
                className="progress-fill"
                style={{
                  width: `${
                    ocr_progress.total > 0
                      ? Math.round((ocr_progress.current / ocr_progress.total) * 100)
                      : 0
                  }%`,
                }}
              />
            </div>
          </div>
        )}

        {/* Auto-reordered Undo Notice or Reorder Suggestion */}
        {!ocr_progress.running && auto_reordered_notice && (
          <div className="notice-banner">
            <span>{t.autoOrderedBanner}</span>
            <div className="notice-actions">
              <button
                type="button"
                className="secondary-btn compact-btn"
                onClick={async () => onRefreshSnapshot(await api.undo())}
              >
                <RotateCcw size={15} />
                <span>{t.undo}</span>
              </button>
            </div>
          </div>
        )}

        {!ocr_progress.running && order_suggestion?.improved && (
          <div className="notice-banner">
            <span>{t.suggestedOrderBanner}</span>
            <div className="notice-actions">
              <button
                type="button"
                className="primary-btn compact-btn"
                onClick={async () => onRefreshSnapshot(await api.applySuggestedOrder())}
              >
                <span>{t.applySuggestedOrder}</span>
              </button>
            </div>
          </div>
        )}

        {/* Duplicate Warning Banners */}
        {duplicates.map((d) => {
          const leftEntry = images[d.keep_index];
          const rightEntry = images[d.duplicate_index];
          if (!leftEntry || !rightEntry) return null;
          return (
            <div key={`${leftEntry.id}-${rightEntry.id}`} className="notice-banner is-warning">
              <span>{localizeDuplicateReason(d.keep_index, d.duplicate_index, d.reason, lang)}</span>
              <div className="notice-actions">
                <button
                  type="button"
                  className="secondary-btn compact-btn"
                  onClick={async () => onRefreshSnapshot(await api.removeImage(rightEntry.id))}
                >
                  <span>{t.duplicateRemove(d.duplicate_index + 1)}</span>
                </button>
                <button
                  type="button"
                  className="ghost-btn compact-btn"
                  onClick={async () =>
                    onRefreshSnapshot(await api.dismissDuplicate(leftEntry.id, rightEntry.id))
                  }
                >
                  <span>{t.keepBoth}</span>
                </button>
              </div>
            </div>
          );
        })}

        {/* Screenshot Grid */}
        <div className={`thumb-grid ${dropActive ? "is-dragover" : ""}`}>
          {images.map((im, idx) => {
            const isDup = dupIndices.has(idx);
            const isSelected = im.id === selectedId;
            const hasManualCrop = im.manual_crop !== null;
            return (
              <div
                key={im.id}
                draggable
                onDragStart={handleThumbDragStart(idx)}
                onDragOver={handleThumbDragOver(idx)}
                onDrop={handleThumbDrop(idx)}
                onDragEnd={() => {
                  setDragIdx(null);
                  setOverIdx(null);
                }}
                onClick={() => setSelectedId(im.id === selectedId ? null : im.id)}
                className={`thumb-card ${isSelected ? "is-selected" : ""} ${isDup ? "is-dup" : ""} ${overIdx === idx ? "is-drop-target" : ""}`}
              >
                <div className="thumb-frame">
                  {thumbs[im.id] ? (
                    <img src={thumbs[im.id]} alt={im.id} className="thumb-img" draggable={false} />
                  ) : (
                    <div className="thumb-placeholder" />
                  )}
                  <span className="thumb-drag-hint" title={t.dragOrderHint}>
                    <GripVertical size={14} />
                  </span>
                  {hasManualCrop && <span className="crop-dot" title={t.crop} />}
                </div>

                <div className="thumb-meta">
                  <span className="thumb-num">{idx + 1}</span>
                  <span className={`thumb-status status-${im.status}`}>{statusLabel(im)}</span>
                </div>

                <div className="thumb-actions" onClick={(e) => e.stopPropagation()}>
                  <button
                    type="button"
                    className="thumb-mini-btn"
                    onClick={() => setCropTargetIdx(idx)}
                  >
                    <Crop size={14} />
                    <span>{t.crop}</span>
                  </button>
                  <button
                    type="button"
                    className="thumb-mini-btn is-danger"
                    onClick={async () => onRefreshSnapshot(await api.removeImage(im.id))}
                  >
                    <Trash2 size={14} />
                    <span>{t.remove}</span>
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {/* Bottom Action Footer */}
      <footer className="add-footer">
        <span className="soft-text">
          {ocr_progress.running
            ? t.readingWaitHint
            : allDone
              ? t.readyFooterHint
              : t.dragOrderHint}
        </span>

        <button
          type="button"
          className="primary-btn continue-cta"
          disabled={!canContinue}
          onClick={onContinue}
        >
          <span>{t.continueArrow.replace(" →", "")}</span>
          <ArrowRight size={18} />
        </button>
      </footer>

      {cropTargetIdx !== null && images[cropTargetIdx] && (
        <CropModal
          lang={lang}
          image={images[cropTargetIdx]}
          indexNumber={cropTargetIdx + 1}
          onClose={() => setCropTargetIdx(null)}
          onSave={async (rect: Rect | null, applyAll: boolean) => {
            const target = images[cropTargetIdx];
            if (!target) return;
            const next = await api.setImageCrop(target.id, rect, applyAll);
            onRefreshSnapshot(next);
          }}
        />
      )}
    </main>
  );
};
