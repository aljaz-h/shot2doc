import React, { useEffect, useRef, useState } from "react";
import { RotateCcw, X } from "lucide-react";
import { ImageEntry, Rect } from "../types";
import { api } from "../api";
import { Lang, strings } from "../i18n";

interface Props {
  lang: Lang;
  image: ImageEntry;
  indexNumber: number;
  initialRect?: Rect | null;
  titleOverride?: string;
  hintOverride?: string;
  showSameSizeOption?: boolean;
  onClose: () => void;
  onSave: (crop: Rect | null, applyToSameSize: boolean) => Promise<void>;
}

type DragHandle = "move" | "n" | "s" | "e" | "w" | "nw" | "ne" | "sw" | "se";

export const CropModal: React.FC<Props> = ({
  lang,
  image,
  indexNumber,
  initialRect,
  titleOverride,
  hintOverride,
  showSameSizeOption = true,
  onClose,
  onSave,
}) => {
  const t = strings[lang];
  const baseSuggested: Rect =
    initialRect ||
    image.manual_crop ||
    image.suggested_crop || {
      x: 0,
      y: 0,
      width: image.width,
      height: image.height,
    };

  const [previewUrl, setPreviewUrl] = useState<string>("");
  const [rect, setRect] = useState<Rect>(baseSuggested);
  const [sameSize, setSameSize] = useState<boolean>(false);
  const [saving, setSaving] = useState<boolean>(false);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{
    handle: DragHandle;
    startX: number;
    startY: number;
    startRect: Rect;
    scaleX: number;
    scaleY: number;
  } | null>(null);

  useEffect(() => {
    let alive = true;
    api.getImagePreview(image.id, null, 720).then((url) => {
      if (alive) setPreviewUrl(url);
    });
    return () => {
      alive = false;
    };
  }, [image.id]);

  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      const d = dragRef.current;
      if (!d) return;
      const dx = (e.clientX - d.startX) * d.scaleX;
      const dy = (e.clientY - d.startY) * d.scaleY;
      const sr = d.startRect;
      const minSize = 40;
      let x = sr.x;
      let y = sr.y;
      let r = sr.x + sr.width;
      let b = sr.y + sr.height;

      if (d.handle === "move") {
        x = Math.max(0, Math.min(image.width - sr.width, sr.x + dx));
        y = Math.max(0, Math.min(image.height - sr.height, sr.y + dy));
        setRect({ x: Math.round(x), y: Math.round(y), width: Math.round(sr.width), height: Math.round(sr.height) });
        return;
      }

      if (d.handle.includes("w")) x = Math.max(0, Math.min(r - minSize, sr.x + dx));
      if (d.handle.includes("e")) r = Math.min(image.width, Math.max(x + minSize, sr.x + sr.width + dx));
      if (d.handle.includes("n")) y = Math.max(0, Math.min(b - minSize, sr.y + dy));
      if (d.handle.includes("s")) b = Math.min(image.height, Math.max(y + minSize, sr.y + sr.height + dy));

      setRect({
        x: Math.round(x),
        y: Math.round(y),
        width: Math.round(r - x),
        height: Math.round(b - y),
      });
    };

    const onUp = () => {
      dragRef.current = null;
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
  }, [image.width, image.height]);

  const startDrag = (handle: DragHandle) => (e: React.PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    const box = stageRef.current?.getBoundingClientRect();
    if (!box || box.width === 0 || box.height === 0) return;
    dragRef.current = {
      handle,
      startX: e.clientX,
      startY: e.clientY,
      startRect: rect,
      scaleX: image.width / box.width,
      scaleY: image.height / box.height,
    };
  };

  const pct = (val: number, max: number) => `${Math.max(0, Math.min(100, (val / max) * 100))}%`;

  const handleReset = async () => {
    if (showSameSizeOption) {
      setSaving(true);
      await onSave(null, sameSize);
      setSaving(false);
      onClose();
    } else {
      setRect(baseSuggested);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    await onSave(rect, sameSize);
    setSaving(false);
    onClose();
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true">
      <div className="modal-card modal-crop">
        <div className="modal-header">
          <div>
            <h2>{titleOverride ?? t.cropTitle(indexNumber)}</h2>
            <p className="soft-text">{hintOverride ?? t.cropHint}</p>
          </div>
          <button type="button" className="icon-close-btn" onClick={onClose} aria-label={t.close}>
            <X size={20} />
            <span>{t.close}</span>
          </button>
        </div>

        <div className="crop-stage-wrap">
          <div
            ref={stageRef}
            className="crop-stage"
            style={{ aspectRatio: `${image.width} / ${image.height}` }}
          >
            {previewUrl ? (
              <img src={previewUrl} alt="" className="crop-img" draggable={false} />
            ) : (
              <div className="crop-loading" />
            )}

            {/* Outer dim overlays */}
            <div
              className="crop-shade"
              style={{ top: 0, left: 0, right: 0, height: pct(rect.y, image.height) }}
            />
            <div
              className="crop-shade"
              style={{
                top: pct(rect.y + rect.height, image.height),
                left: 0,
                right: 0,
                bottom: 0,
              }}
            />
            <div
              className="crop-shade"
              style={{
                top: pct(rect.y, image.height),
                height: pct(rect.height, image.height),
                left: 0,
                width: pct(rect.x, image.width),
              }}
            />
            <div
              className="crop-shade"
              style={{
                top: pct(rect.y, image.height),
                height: pct(rect.height, image.height),
                left: pct(rect.x + rect.width, image.width),
                right: 0,
              }}
            />

            {/* Active draggable frame */}
            <div
              className="crop-box"
              style={{
                left: pct(rect.x, image.width),
                top: pct(rect.y, image.height),
                width: pct(rect.width, image.width),
                height: pct(rect.height, image.height),
              }}
              onPointerDown={startDrag("move")}
            >
              {(["nw", "n", "ne", "e", "se", "s", "sw", "w"] as DragHandle[]).map((h) => (
                <span
                  key={h}
                  className={`crop-handle handle-${h}`}
                  onPointerDown={startDrag(h)}
                />
              ))}
            </div>
          </div>
        </div>

        <div className="crop-footer">
          <div className="crop-footer-left">
            {showSameSizeOption && (
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  checked={sameSize}
                  onChange={(e) => setSameSize(e.target.checked)}
                />
                <span>
                  {t.useForAllSameSize} ({image.width} × {image.height})
                </span>
              </label>
            )}
            <span className="crop-dims">
              {rect.x}, {rect.y} · {rect.width} × {rect.height} px
            </span>
          </div>

          <div className="modal-actions">
            <button type="button" className="secondary-btn" onClick={handleReset} disabled={saving}>
              <RotateCcw size={16} />
              <span>{t.resetCrop}</span>
            </button>
            <button type="button" className="secondary-btn" onClick={onClose} disabled={saving}>
              <span>{t.cancel}</span>
            </button>
            <button type="button" className="primary-btn" onClick={handleSave} disabled={saving}>
              <span>{saving ? t.saving : t.saveCrop}</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
