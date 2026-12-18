import React, { useEffect, useRef, useState } from "react";
import { AlertTriangle, Check, Copy, Folder, X } from "lucide-react";
import { api } from "../api";
import { Lang, strings } from "../i18n";
import { copyTextToClipboard } from "../utils/clipboard";

interface Props {
  open: boolean;
  isCrash: boolean;
  details: string;
  lang: Lang;
  onDismiss: () => void;
}

export const ErrorReportModal: React.FC<Props> = ({
  open,
  isCrash,
  details,
  lang,
  onDismiss,
}) => {
  const t = strings[lang];
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    setCopied(false);
  }, [details, open]);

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

  // Fallback light dismiss when <dialog closedby="any"> is unsupported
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

  if (!details) return null;

  return (
    <dialog
      ref={dialogRef}
      className="modal-card modal-error"
      aria-labelledby="error-modal-title"
      onClose={() => {
        if (dialogRef.current) dialogRef.current.returnValue = "";
        onDismiss();
      }}
      {...({ closedby: "any" } as Record<string, string>)}
    >
      <div className="modal-header">
        <div className="error-title-row">
          <AlertTriangle size={20} className="error-title-icon" />
          <h1 id="error-modal-title" className="modal-heading-title">
            {isCrash ? t.errorCrashTitle : t.errorRuntimeTitle}
          </h1>
        </div>
        <form method="dialog">
          <button type="submit" className="icon-close-btn" aria-label={t.errorDismiss}>
            <X size={18} />
            <span>{t.errorDismiss}</span>
          </button>
        </form>
      </div>

      <div className="error-modal-body">
        <p className="soft-text">{t.errorAutosaveNote}</p>
        <pre className="error-details-pre">{details}</pre>

        <div className="error-actions-row">
          <button
            type="button"
            className="primary-btn"
            autoFocus
            onClick={async () => {
              const ok = await copyTextToClipboard(details);
              if (ok) {
                setCopied(true);
                window.setTimeout(() => setCopied(false), 2200);
              }
            }}
          >
            {copied ? <Check size={17} /> : <Copy size={17} />}
            <span>{copied ? t.errorCopied : t.copyErrorDetails}</span>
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

          <form method="dialog" className="error-dismiss-form">
            <button type="submit" className="ghost-btn">
              <span>{t.errorDismiss}</span>
            </button>
          </form>
        </div>
      </div>
    </dialog>
  );
};
