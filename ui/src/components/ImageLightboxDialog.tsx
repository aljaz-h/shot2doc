import React, { useEffect, useRef, useState } from "react";
import { Maximize2, Minimize2, X } from "lucide-react";
import { api } from "../api";
import { Lang, strings } from "../i18n";
import { Rect } from "../types";
import { IssueCropGeometry } from "../utils/issueFocus";

interface Props {
  open: boolean;
  initialMode: "wide" | "full";
  lang: Lang;
  geometry: IssueCropGeometry | null;
  onClose: () => void;
}

export const ImageLightboxDialog: React.FC<Props> = ({
  open,
  initialMode,
  lang,
  geometry,
  onClose,
}) => {
  const t = strings[lang];
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const highlightBoxRef = useRef<HTMLDivElement | null>(null);

  const [mode, setMode] = useState<"wide" | "full">(initialMode);
  const [imgUrl, setImgUrl] = useState<string>("");

  useEffect(() => {
    setMode(initialMode);
  }, [initialMode, geometry?.imageId, geometry?.focusCropRect.x, geometry?.focusCropRect.y]);

  // Open / close native modal dialog cleanly
  useEffect(() => {
    const dlg = dialogRef.current;
    if (!dlg) return;
    if (open) {
      if (!dlg.open) {
        dlg.showModal();
      }
    } else if (dlg.open) {
      dlg.close();
    }
  }, [open]);

  // Progressive fallback for browsers without <dialog closedby="any">
  useEffect(() => {
    const dlg = dialogRef.current;
    if (!dlg || "closedBy" in HTMLDialogElement.prototype) return;

    const outside = (e: PointerEvent) => {
      const r = dlg.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };

    let pressedOutside = false;
    const onDown = (e: PointerEvent) => {
      pressedOutside = outside(e);
    };
    const onUp = (e: PointerEvent) => {
      if (pressedOutside && outside(e) && dlg.open) {
        dlg.close();
      }
      pressedOutside = false;
    };

    dlg.addEventListener("pointerdown", onDown);
    dlg.addEventListener("pointerup", onUp);
    return () => {
      dlg.removeEventListener("pointerdown", onDown);
      dlg.removeEventListener("pointerup", onUp);
    };
  }, []);

  // Load either wide line-width crop or full screenshot
  useEffect(() => {
    if (!open || !geometry) {
      setImgUrl("");
      return;
    }
    let alive = true;
    const cropBox: Rect | null = mode === "wide" ? geometry.wideLineRect : null;
    const maxWidth = mode === "wide" ? 1400 : 1200;

    api
      .getImagePreview(geometry.imageId, cropBox, maxWidth)
      .then((u) => {
        if (alive) setImgUrl(u);
      })
      .catch(() => {});

    return () => {
      alive = false;
    };
  }, [
    open,
    mode,
    geometry?.imageId,
    geometry?.wideLineRect.x,
    geometry?.wideLineRect.y,
    geometry?.wideLineRect.width,
    geometry?.wideLineRect.height,
  ]);

  // Scroll the highlighted crop border into view when full screenshot finishes loading
  useEffect(() => {
    if (!open || mode !== "full" || !imgUrl) return;
    const id = requestAnimationFrame(() => {
      highlightBoxRef.current?.scrollIntoView({ behavior: "smooth", block: "center" });
    });
    return () => cancelAnimationFrame(id);
  }, [open, mode, imgUrl]);

  if (!geometry) return null;

  const containerRect: Rect =
    mode === "wide"
      ? geometry.wideLineRect
      : { x: 0, y: 0, width: geometry.imageWidth, height: geometry.imageHeight };

  const toPctBox = (r: Rect) => ({
    left: `${((r.x - containerRect.x) / containerRect.width) * 100}%`,
    top: `${((r.y - containerRect.y) / containerRect.height) * 100}%`,
    width: `${(r.width / containerRect.width) * 100}%`,
    height: `${(r.height / containerRect.height) * 100}%`,
  });

  const titleText =
    mode === "wide"
      ? t.lightboxWideTitle(geometry.imageIndex)
      : t.lightboxFullTitle(geometry.imageIndex);

  return (
    <dialog
      ref={dialogRef}
      className="modal-card modal-lightbox"
      aria-labelledby="lightbox-title"
      onClose={() => {
        if (dialogRef.current) dialogRef.current.returnValue = "";
        onClose();
      }}
      {...({ closedby: "any" } as Record<string, string>)}
    >
      <div className="modal-header">
        <div className="lightbox-title-group">
          <h1 id="lightbox-title" className="modal-heading-title">
            {titleText}
          </h1>
          <span className="lightbox-legend">
            <span className="lightbox-legend-swatch" aria-hidden="true" />
            <span>{t.cropRegionLegend}</span>
          </span>
        </div>

        <div className="modal-actions">
          <button
            type="button"
            className="secondary-btn compact-btn"
            onClick={() => setMode((m) => (m === "wide" ? "full" : "wide"))}
          >
            {mode === "wide" ? <Maximize2 size={15} /> : <Minimize2 size={15} />}
            <span>{mode === "wide" ? t.showFullScreenshot : t.showLineWidth}</span>
          </button>

          <form method="dialog">
            <button type="submit" className="icon-close-btn" autoFocus>
              <X size={17} />
              <span>{t.close}</span>
            </button>
          </form>
        </div>
      </div>

      <div className="lightbox-body">
        {imgUrl && (
          <div className={`lightbox-stage ${mode === "wide" ? "is-wide" : "is-full"}`}>
            <img src={imgUrl} alt="" className="lightbox-img" />
            <div
              ref={highlightBoxRef}
              className="lightbox-crop-outline"
              style={toPctBox(geometry.focusCropRect)}
            />
            {geometry.wordRect && (
              <div
                className="lightbox-word-outline"
                style={toPctBox(geometry.wordRect)}
              />
            )}
          </div>
        )}
      </div>
    </dialog>
  );
};
