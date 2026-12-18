import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  Bold,
  Check,
  Crop,
  Heading,
  Highlighter,
  List,
  Maximize2,
  Merge,
  Plus,
  RotateCcw,
  RotateCw,
  Scissors,
  Trash2,
} from "lucide-react";
import { api, pickImageFiles } from "../api";
import { AppSnapshot, Block, Issue, Rect, Run } from "../types";
import { Lang, localizeIssueReason, strings } from "../i18n";
import {
  computeIssueCropGeometry,
  utf8ByteLength,
  utf8ByteOffsetToCharIndex,
} from "../utils/issueFocus";
import { CropModal } from "./CropModal";
import { ImageLightboxDialog } from "./ImageLightboxDialog";
import { PictureCropModal } from "./PictureCropModal";

interface Props {
  lang: Lang;
  snapshot: AppSnapshot;
  onRefreshSnapshot: (s: AppSnapshot) => void;
  onContinueToSave: () => void;
}

function blockPlainText(b: Block): string {
  return b.runs.map((r) => r.text).join("");
}

function extractQuotedWord(reason: string): string {
  const m = reason.match(/“([^”]+)”/);
  return m ? m[1] : "";
}

export const CheckView: React.FC<Props> = ({
  lang,
  snapshot,
  onRefreshSnapshot,
  onContinueToSave,
}) => {
  const t = strings[lang];
  const { project } = snapshot;
  const blocks = project.blocks;
  const issues = project.issues;
  const images = project.images;

  const openIssues = useMemo(() => issues.filter((i) => i.state === "open"), [issues]);

  const [cursorIdx, setCursorIdx] = useState<number>(0);
  const [selectedSuggestion, setSelectedSuggestion] = useState<string | null>(null);
  const [typedText, setTypedText] = useState<string>("");
  const [selectedBlockId, setSelectedBlockId] = useState<string | null>(null);
  const [editingBlockId, setEditingBlockId] = useState<string | null>(null);
  const [editingDraft, setEditingDraft] = useState<string>("");
  const [cursorOffset, setCursorOffset] = useState<number | null>(null);

  const [railThumbs, setRailThumbs] = useState<Record<string, string>>({});
  const [picUrls, setPicUrls] = useState<Record<string, string>>({});
  const [zoomedCropUrl, setZoomedCropUrl] = useState<string>("");
  const [miniSourceUrl, setMiniSourceUrl] = useState<string>("");
  const [gapBottomUrl, setGapBottomUrl] = useState<string>("");
  const [gapTopUrl, setGapTopUrl] = useState<string>("");

  const [picCropTarget, setPicCropTarget] = useState<Block | null>(null);
  const [adjustCropIdx, setAdjustCropIdx] = useState<number | null>(null);
  const [lightboxMode, setLightboxMode] = useState<"wide" | "full" | null>(null);

  const blockRefs = useRef<Record<string, HTMLDivElement | null>>({});

  // Clamp cursor cleanly whenever openIssues shrinks
  useEffect(() => {
    if (openIssues.length === 0) {
      setCursorIdx(0);
    } else if (cursorIdx >= openIssues.length) {
      setCursorIdx(openIssues.length - 1);
    }
  }, [openIssues.length, cursorIdx]);

  const currentIssue: Issue | null = openIssues[cursorIdx] ?? null;

  // CRITICAL RULE: NO suggestion preselected and input starts empty on every problem change
  useEffect(() => {
    setSelectedSuggestion(null);
    setTypedText("");
  }, [currentIssue?.id]);

  // Load left-rail thumbnails
  useEffect(() => {
    for (const im of images) {
      if (!railThumbs[im.id]) {
        api.getImagePreview(im.id, null, 180).then((url) => {
          setRailThumbs((prev) => ({ ...prev, [im.id]: url }));
        }).catch(() => {});
      }
    }
  }, [images]);

  // Load cropped images for every Picture block from original pixels
  useEffect(() => {
    for (const blk of blocks) {
      if (blk.kind !== "picture") continue;
      const sr = blk.source_refs[0];
      if (!sr) continue;
      const key = `${blk.id}:${JSON.stringify(sr.box)}`;
      if (!picUrls[key]) {
        api.getImagePreview(sr.image_id, sr.box, 640).then((url) => {
          setPicUrls((prev) => ({ ...prev, [key]: url }));
        }).catch(() => {});
      }
    }
  }, [blocks]);

  // Load zoomed snippet & "Where it came from" preview for current issue
  const sourceBlock = useMemo(() => {
    if (!currentIssue) return null;
    return blocks.find((b) => b.id === currentIssue.block_id) ?? null;
  }, [currentIssue, blocks]);

  const issueGeometry = useMemo(
    () => computeIssueCropGeometry(currentIssue, sourceBlock, snapshot.pages, images),
    [currentIssue, sourceBlock, snapshot.pages, images]
  );

  const activeSourceRef = sourceBlock?.source_refs[0] ?? null;
  const activeSourceImgIdx = useMemo(() => {
    if (issueGeometry) return issueGeometry.imageIndex;
    if (!activeSourceRef) return null;
    const idx = images.findIndex((i) => i.id === activeSourceRef.image_id);
    return idx >= 0 ? idx + 1 : null;
  }, [issueGeometry, activeSourceRef, images]);

  useEffect(() => {
    setLightboxMode(null);
  }, [currentIssue?.id]);

  useEffect(() => {
    let alive = true;
    setZoomedCropUrl("");
    setMiniSourceUrl("");
    setGapBottomUrl("");
    setGapTopUrl("");

    if (!currentIssue || !sourceBlock) return;

    if (currentIssue.kind === "possible_gap") {
      const gapSeam = project.joins.find((s) => s.has_gap);
      if (gapSeam) {
        const leftImg = images.find((i) => i.id === gapSeam.left_image_id);
        const rightImg = images.find((i) => i.id === gapSeam.right_image_id);
        if (leftImg) {
          const botBox: Rect = {
            x: 0,
            y: Math.max(0, leftImg.height - 420),
            width: leftImg.width,
            height: 360,
          };
          api.getImagePreview(leftImg.id, botBox, 380).then((u) => {
            if (alive) setGapBottomUrl(u);
          });
        }
        if (rightImg) {
          const topBox: Rect = {
            x: 0,
            y: 60,
            width: rightImg.width,
            height: 360,
          };
          api.getImagePreview(rightImg.id, topBox, 380).then((u) => {
            if (alive) setGapTopUrl(u);
          });
        }
      }
    }

    if (issueGeometry) {
      api.getImagePreview(issueGeometry.imageId, issueGeometry.focusCropRect, 640).then((u) => {
        if (alive) setZoomedCropUrl(u);
      });
      api.getImagePreview(issueGeometry.imageId, issueGeometry.miniContextRect, 480).then((u) => {
        if (alive) setMiniSourceUrl(u);
      });
    } else if (activeSourceRef) {
      const entry = images.find((i) => i.id === activeSourceRef.image_id);
      const pad = 20;
      const b = activeSourceRef.box;
      const zoomH = Math.min(b.height + pad * 2, 120);
      const zoomRect: Rect = {
        x: Math.max(0, b.x - pad),
        y: Math.max(0, b.y - pad),
        width: Math.min((entry?.width ?? 720) - Math.max(0, b.x - pad), b.width + pad * 2),
        height: Math.min((entry?.height ?? 1600) - Math.max(0, b.y - pad), zoomH),
      };
      api.getImagePreview(activeSourceRef.image_id, zoomRect, 640).then((u) => {
        if (alive) setZoomedCropUrl(u);
      });
      api.getImagePreview(activeSourceRef.image_id, null, 480).then((u) => {
        if (alive) setMiniSourceUrl(u);
      });
    }

    // Auto-scroll left document paper smoothly to show the current issue's block
    const el = blockRefs.current[sourceBlock.id];
    if (el) {
      el.scrollIntoView({ behavior: "smooth", block: "center" });
    }

    return () => {
      alive = false;
    };
  }, [currentIssue?.id, sourceBlock?.id, issueGeometry]);

  const jumpToIssue = (iss: Issue) => {
    const idx = openIssues.findIndex((o) => o.id === iss.id);
    if (idx >= 0) setCursorIdx(idx);
    setSelectedBlockId(iss.block_id);
  };

  const commitInlineEdit = async (blk: Block, newText: string) => {
    setEditingBlockId(null);
    if (newText === blockPlainText(blk)) return;
    const baseStyle: Run = blk.runs[0] ?? {
      text: "",
      bold: blk.kind === "title" || blk.kind === "heading",
      italic: false,
      highlight: null,
      color: null,
    };
    const next = await api.updateBlock({
      block_id: blk.id,
      runs: [{ ...baseStyle, text: newText }],
    });
    onRefreshSnapshot(next);
  };

  const selectedBlock = blocks.find((b) => b.id === selectedBlockId) ?? null;

  const toggleBlockHeading = async () => {
    if (!selectedBlock || selectedBlock.kind === "picture") return;
    const nextKind = selectedBlock.kind === "heading" ? "paragraph" : "heading";
    const next = await api.updateBlock({ block_id: selectedBlock.id, kind: nextKind });
    onRefreshSnapshot(next);
  };

  const toggleBlockBullet = async () => {
    if (!selectedBlock || selectedBlock.kind === "picture") return;
    const nextKind = selectedBlock.kind === "bullet" ? "paragraph" : "bullet";
    const next = await api.updateBlock({ block_id: selectedBlock.id, kind: nextKind });
    onRefreshSnapshot(next);
  };

  const toggleBlockBold = async () => {
    if (!selectedBlock || selectedBlock.kind === "picture") return;
    const allBold = selectedBlock.runs.every((r) => r.bold);
    const runs = selectedBlock.runs.map((r) => ({ ...r, bold: !allBold }));
    const next = await api.updateBlock({ block_id: selectedBlock.id, runs });
    onRefreshSnapshot(next);
  };

  const toggleBlockHighlight = async () => {
    if (!selectedBlock || selectedBlock.kind === "picture") return;
    const anyHl = selectedBlock.runs.some((r) => r.highlight !== null);
    const runs = selectedBlock.runs.map((r) => ({ ...r, highlight: anyHl ? null : "yellow" }));
    const next = await api.updateBlock({ block_id: selectedBlock.id, runs });
    onRefreshSnapshot(next);
  };

  const handleSplitSelected = async () => {
    if (!selectedBlock || selectedBlock.kind === "picture") return;
    const full = blockPlainText(selectedBlock);
    let offset = cursorOffset ?? Math.floor(full.length / 2);
    if (cursorOffset === null) {
      const spaceIdx = full.indexOf(" ", Math.floor(full.length / 2));
      if (spaceIdx > 0) offset = spaceIdx + 1;
    }
    const next = await api.splitBlock(selectedBlock.id, offset);
    onRefreshSnapshot(next);
  };

  // Renders block runs while keeping inline issue mark spans clickable
  const renderBlockContent = (blk: Block) => {
    const blkOpenIssues = openIssues.filter((i) => i.block_id === blk.id);
    if (editingBlockId === blk.id) {
      return (
        <textarea
          className="inline-block-editor"
          autoFocus
          rows={Math.max(1, Math.ceil(editingDraft.length / 56))}
          value={editingDraft}
          onChange={(e) => setEditingDraft(e.target.value)}
          onSelect={(e) => setCursorOffset((e.target as HTMLTextAreaElement).selectionStart)}
          onBlur={() => commitInlineEdit(blk, editingDraft)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              setEditingBlockId(null);
            } else if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              commitInlineEdit(blk, editingDraft);
            }
          }}
        />
      );
    }

    const fullText = blockPlainText(blk);
    if (blkOpenIssues.length === 0) {
      return blk.runs.map((r, ri) => (
        <span
          key={ri}
          style={{
            fontWeight: r.bold ? 700 : undefined,
            fontStyle: r.italic ? "italic" : undefined,
            backgroundColor: r.highlight === "green" ? "#DCFCE7" : r.highlight ? "#FEF08A" : undefined,
            color: r.color ? `#${r.color}` : undefined,
            borderRadius: r.highlight ? "3px" : undefined,
            padding: r.highlight ? "0 2px" : undefined,
          }}
        >
          {r.text}
        </span>
      ));
    }

    // Highlight inline issue mark ranges cleanly
    const totalBytes = utf8ByteLength(fullText);
    const marks = blkOpenIssues
      .filter((i) => i.range[1] > i.range[0] && i.range[1] <= totalBytes)
      .map((i) => ({
        iss: i,
        start: utf8ByteOffsetToCharIndex(fullText, i.range[0]),
        end: utf8ByteOffsetToCharIndex(fullText, i.range[1]),
      }))
      .sort((a, b) => a.start - b.start);

    if (marks.length === 0) {
      const topIssue = blkOpenIssues[0];
      return (
        <span
          className={`inline-mark mark-${topIssue.kind} ${currentIssue?.id === topIssue.id ? "is-active-mark" : ""}`}
          onClick={(e) => {
            e.stopPropagation();
            jumpToIssue(topIssue);
          }}
        >
          {fullText}
        </span>
      );
    }

    const pieces: React.ReactNode[] = [];
    let pos = 0;
    for (const m of marks) {
      if (m.start > pos) {
        pieces.push(<span key={`t-${pos}`}>{fullText.slice(pos, m.start)}</span>);
      }
      if (m.end > m.start) {
        pieces.push(
          <button
            key={m.iss.id}
            type="button"
            className={`inline-mark mark-${m.iss.kind} ${currentIssue?.id === m.iss.id ? "is-active-mark" : ""}`}
            onClick={(e) => {
              e.stopPropagation();
              jumpToIssue(m.iss);
            }}
          >
            {fullText.slice(m.start, m.end)}
          </button>
        );
      }
      pos = Math.max(pos, m.end);
    }
    if (pos < fullText.length) {
      pieces.push(<span key={`tail-${pos}`}>{fullText.slice(pos)}</span>);
    }
    return pieces;
  };

  // Next problem handler: applies ONLY if user clicked a suggestion or typed text; otherwise advances without resolving!
  const handleNextProblem = async () => {
    if (openIssues.length === 0) {
      onContinueToSave();
      return;
    }
    if (!currentIssue) return;

    const chosen = typedText.trim();
    if (chosen.length > 0 || selectedSuggestion !== null) {
      const val = chosen.length > 0 ? chosen : (selectedSuggestion ?? "");
      const next = await api.resolveIssue(currentIssue.id, "accept", val);
      onRefreshSnapshot(next);
    } else {
      // Nothing chosen -> text unchanged, problem stays marked, count unchanged!
      setCursorIdx((prev) => (prev + 1 < openIssues.length ? prev + 1 : 0));
    }
  };

  const handleQuickResolve = async (
    action: "accept" | "fix" | "keep" | "keep_everywhere" | "always_accept" | "undo_join",
    val?: string
  ) => {
    if (!currentIssue) return;
    const next = await api.resolveIssue(currentIssue.id, action, val);
    onRefreshSnapshot(next);
  };

  const totalCount = issues.length;
  const openCount = openIssues.length;
  const segments = Math.min(Math.max(totalCount, 1), 16);
  const resolvedRatio = totalCount > 0 ? (totalCount - openCount) / totalCount : 1;
  const filledSegments = Math.round(resolvedRatio * segments);

  const issueBadge = (kind: Issue["kind"]) => {
    switch (kind) {
      case "unsure":
        return { cls: "pill-unsure", label: t.badgeUnsure };
      case "cut_off":
        return { cls: "pill-cutoff", label: t.badgeCutOff };
      case "possible_gap":
        return { cls: "pill-gap", label: t.badgePossibleGap };
      case "check_layout":
        return { cls: "pill-layout", label: t.badgeCheckLayout };
    }
  };

  const targetWord = currentIssue ? extractQuotedWord(currentIssue.reason) : "";

  return (
    <main className="check-workspace">
      {/* Left Thumbnail Rail */}
      <aside className="left-rail" aria-label="Screenshots">
        {images.map((im, idx) => {
          const isCurrent = activeSourceImgIdx === idx + 1;
          return (
            <button
              key={im.id}
              type="button"
              className={`rail-thumb-btn ${isCurrent ? "is-current" : ""}`}
              onClick={() => {
                const target = blocks.find((b) =>
                  b.source_refs.some((s) => s.image_id === im.id)
                );
                if (target) {
                  setSelectedBlockId(target.id);
                  blockRefs.current[target.id]?.scrollIntoView({
                    behavior: "smooth",
                    block: "center",
                  });
                }
              }}
            >
              <div className="rail-thumb-box">
                {railThumbs[im.id] && <img src={railThumbs[im.id]} alt="" />}
              </div>
              <span className="rail-thumb-num">{idx + 1}</span>
            </button>
          );
        })}
      </aside>

      {/* Center Formatting Toolbar + White-Paper Editable Document */}
      <section className="doc-column">
        <div className="doc-toolbar">
          <div className="toolbar-group">
            <button
              type="button"
              className="tool-btn"
              disabled={!snapshot.can_undo}
              onClick={async () => onRefreshSnapshot(await api.undo())}
            >
              <RotateCcw size={16} />
              <span>{t.undo}</span>
            </button>
            <button
              type="button"
              className="tool-btn"
              disabled={!snapshot.can_redo}
              onClick={async () => onRefreshSnapshot(await api.redo())}
            >
              <RotateCw size={16} />
              <span>{t.redo}</span>
            </button>
          </div>

          <span className="toolbar-sep" />

          <div className="toolbar-group">
            <button
              type="button"
              className={`tool-btn ${selectedBlock?.kind === "heading" ? "is-active" : ""}`}
              disabled={!selectedBlock || selectedBlock.kind === "picture"}
              onClick={toggleBlockHeading}
            >
              <Heading size={16} />
              <span>{t.headingTool}</span>
            </button>
            <button
              type="button"
              className={`tool-btn ${selectedBlock?.kind === "bullet" ? "is-active" : ""}`}
              disabled={!selectedBlock || selectedBlock.kind === "picture"}
              onClick={toggleBlockBullet}
            >
              <List size={16} />
              <span>{t.listTool}</span>
            </button>
            <button
              type="button"
              className="tool-btn"
              disabled={!selectedBlock || selectedBlock.kind === "picture"}
              onClick={toggleBlockBold}
            >
              <Bold size={16} />
              <span>{t.boldTool}</span>
            </button>
            <button
              type="button"
              className="tool-btn"
              disabled={!selectedBlock || selectedBlock.kind === "picture"}
              onClick={toggleBlockHighlight}
            >
              <Highlighter size={16} />
              <span>{t.highlightTool}</span>
            </button>
          </div>

          {selectedBlock && (
            <>
              <span className="toolbar-sep" />
              <div className="toolbar-group">
                {selectedBlock.kind !== "picture" && (
                  <>
                    <button type="button" className="tool-btn" onClick={handleSplitSelected}>
                      <Scissors size={16} />
                      <span>{t.splitBlock}</span>
                    </button>
                    <button
                      type="button"
                      className="tool-btn"
                      onClick={async () =>
                        onRefreshSnapshot(await api.mergeBlockWithNext(selectedBlock.id))
                      }
                    >
                      <Merge size={16} />
                      <span>{t.mergeBlock}</span>
                    </button>
                  </>
                )}
                {selectedBlock.kind === "picture" && (
                  <button
                    type="button"
                    className="tool-btn"
                    onClick={() => setPicCropTarget(selectedBlock)}
                  >
                    <Crop size={16} />
                    <span>{t.cropPicture}</span>
                  </button>
                )}
                <button
                  type="button"
                  className="tool-btn"
                  onClick={async () =>
                    onRefreshSnapshot(await api.moveBlock(selectedBlock.id, -1))
                  }
                >
                  <ArrowUp size={16} />
                  <span>{t.moveUp}</span>
                </button>
                <button
                  type="button"
                  className="tool-btn"
                  onClick={async () =>
                    onRefreshSnapshot(await api.moveBlock(selectedBlock.id, 1))
                  }
                >
                  <ArrowDown size={16} />
                  <span>{t.moveDown}</span>
                </button>
                <button
                  type="button"
                  className="tool-btn is-danger"
                  onClick={async () => {
                    const id = selectedBlock.id;
                    setSelectedBlockId(null);
                    onRefreshSnapshot(await api.deleteBlock(id));
                  }}
                >
                  <Trash2 size={16} />
                  <span>{t.deleteBlock}</span>
                </button>
              </div>
            </>
          )}
        </div>

        <div className="paper-scroll">
          <article className="paper-sheet">
            {blocks.map((blk) => {
              const gapForBlock = openIssues.find(
                (i) => i.kind === "possible_gap" && i.block_id === blk.id
              );
              const isSelected = blk.id === selectedBlockId;
              const sr = blk.source_refs[0];
              const picKey = sr ? `${blk.id}:${JSON.stringify(sr.box)}` : "";

              return (
                <React.Fragment key={blk.id}>
                  <div
                    ref={(el) => {
                      blockRefs.current[blk.id] = el;
                    }}
                    className={`doc-block kind-${blk.kind} ${isSelected ? "is-selected-block" : ""}`}
                    onClick={() => {
                      setSelectedBlockId(blk.id);
                      if (blk.kind !== "picture" && editingBlockId !== blk.id) {
                        setEditingBlockId(blk.id);
                        setEditingDraft(blockPlainText(blk));
                      }
                    }}
                  >
                    {blk.kind === "bullet" && <span className="paper-bullet">•</span>}
                    {blk.kind === "picture" ? (
                      <div className="paper-picture-wrap">
                        {picUrls[picKey] ? (
                          <img src={picUrls[picKey]} alt="Diagram" className="paper-picture-img" />
                        ) : (
                          <div className="paper-picture-placeholder">Picture</div>
                        )}
                        <button
                          type="button"
                          className="secondary-btn compact-btn picture-crop-overlay-btn"
                          onClick={(e) => {
                            e.stopPropagation();
                            setPicCropTarget(blk);
                          }}
                        >
                          <Crop size={15} />
                          <span>{t.cropPicture}</span>
                        </button>
                      </div>
                    ) : (
                      <div className="paper-block-text">{renderBlockContent(blk)}</div>
                    )}
                  </div>

                  {gapForBlock && (
                  <button
                    type="button"
                    className={`gap-inline-banner ${currentIssue?.id === gapForBlock.id ? "is-active-mark" : ""}`}
                    onClick={() => jumpToIssue(gapForBlock)}
                  >
                    <span>⇄ {localizeIssueReason(gapForBlock.reason, lang)}</span>
                  </button>
                  )}
                </React.Fragment>
              );
            })}
          </article>
        </div>
      </section>

      {/* Right Problem Review Panel */}
      <aside className="review-panel">
        <div className="review-header">
          <h2 className="review-count">{t.problemsLeft(openCount, totalCount)}</h2>
          <div className="segment-bar" aria-hidden="true">
            {Array.from({ length: segments }).map((_, i) => (
              <span
                key={i}
                className={`segment-pill ${i < filledSegments ? "is-filled" : ""}`}
              />
            ))}
          </div>
        </div>

        {openIssues.length === 0 ? (
          <div className="review-card">
            <h3 className="card-heading">{t.noProblemsTitle}</h3>
            <p className="soft-text">{t.noProblemsBody}</p>
            <button type="button" className="primary-btn full-btn" onClick={onContinueToSave}>
              <span>{t.continueArrow.replace(" →", "")}</span>
              <ArrowRight size={18} />
            </button>
          </div>
        ) : (
          currentIssue && (
            <div className="review-card">
              <div>
                <span className={`issue-badge ${issueBadge(currentIssue.kind).cls}`}>
                  {issueBadge(currentIssue.kind).label}
                </span>
              </div>

              <p className="issue-prompt">
                {currentIssue.kind === "unsure" && targetWord
                  ? t.unsurePrompt(targetWord)
                  : currentIssue.kind === "unsure" && currentIssue.reason
                    ? localizeIssueReason(currentIssue.reason, lang)
                    : currentIssue.kind === "cut_off"
                      ? t.cutOffPrompt
                      : currentIssue.kind === "possible_gap"
                        ? t.gapPrompt
                        : localizeIssueReason(currentIssue.reason, lang) || t.layoutPrompt}
              </p>

              {/* Zoomed original pixel strip focused on the flagged word (click to see full width) */}
              {currentIssue.kind !== "possible_gap" && zoomedCropUrl && (
                <button
                  type="button"
                  className="zoom-preview-btn"
                  onClick={() => issueGeometry && setLightboxMode("wide")}
                  title={t.clickToEnlarge}
                  aria-label={t.clickToEnlarge}
                >
                  <div className="zoom-preview-stage">
                    <img src={zoomedCropUrl} alt="" className="zoom-preview-img" />
                    {issueGeometry?.wordRect && (
                      <div
                        className="zoom-word-highlight"
                        style={{
                          left: `${((issueGeometry.wordRect.x - issueGeometry.focusCropRect.x) / issueGeometry.focusCropRect.width) * 100}%`,
                          top: `${((issueGeometry.wordRect.y - issueGeometry.focusCropRect.y) / issueGeometry.focusCropRect.height) * 100}%`,
                          width: `${(issueGeometry.wordRect.width / issueGeometry.focusCropRect.width) * 100}%`,
                          height: `${(issueGeometry.wordRect.height / issueGeometry.focusCropRect.height) * 100}%`,
                        }}
                      />
                    )}
                  </div>
                  <span className="preview-enlarge-badge" aria-hidden="true">
                    <Maximize2 size={13} />
                  </span>
                </button>
              )}

              {/* Possible gap two-frame preview */}
              {currentIssue.kind === "possible_gap" && (
                <div className="gap-preview-stack">
                  {gapBottomUrl && <img src={gapBottomUrl} alt="Bottom of previous screenshot" />}
                  {gapTopUrl && <img src={gapTopUrl} alt="Top of next screenshot" />}
                </div>
              )}

              {/* Candidate suggestion pills (NONE preselected!) + Keep buttons */}
              {currentIssue.kind === "unsure" && (
                <>
                  {currentIssue.suggestions.length > 0 && (
                    <div className="suggestion-grid">
                      {currentIssue.suggestions.slice(0, 3).map((sug) => {
                        const isChosen = selectedSuggestion === sug;
                        return (
                          <button
                            key={sug}
                            type="button"
                            className={`choice-pill sug-btn ${isChosen ? "is-selected" : ""}`}
                            onClick={() => {
                              setSelectedSuggestion(sug);
                              setTypedText(sug);
                            }}
                          >
                            {isChosen && <Check size={16} />}
                            <span>{sug}</span>
                          </button>
                        );
                      })}
                      <button
                        type="button"
                        className="secondary-btn compact-btn"
                        onClick={() => handleQuickResolve("keep")}
                      >
                        <span>{t.keepWord(targetWord)}</span>
                      </button>
                    </div>
                  )}

                  {currentIssue.suggestions.length === 0 && (
                    <button
                      type="button"
                      className="secondary-btn full-btn"
                      onClick={() => handleQuickResolve("keep")}
                    >
                      <span>{t.keepWord(targetWord)}</span>
                    </button>
                  )}

                  {targetWord && (
                    <div className="secondary-actions-stack">
                      <button
                        type="button"
                        className="ghost-btn compact-btn"
                        onClick={() => handleQuickResolve("keep_everywhere", targetWord)}
                      >
                        <span>{t.keepEverywhere}</span>
                      </button>
                      <button
                        type="button"
                        className="ghost-btn compact-btn"
                        onClick={() => handleQuickResolve("always_accept", targetWord)}
                      >
                        <span>{t.alwaysAccept}</span>
                      </button>
                    </div>
                  )}
                </>
              )}

              {currentIssue.kind === "cut_off" && (
                <div className="secondary-actions-stack">
                  {activeSourceImgIdx !== null && (
                    <button
                      type="button"
                      className="secondary-btn full-btn"
                      onClick={() => setAdjustCropIdx(activeSourceImgIdx - 1)}
                    >
                      <Crop size={16} />
                      <span>{t.editCropBtn}</span>
                    </button>
                  )}
                  <button
                    type="button"
                    className="secondary-btn full-btn"
                    onClick={() => handleQuickResolve("keep")}
                  >
                    <span>{t.keepWord("")}</span>
                  </button>
                </div>
              )}

              {currentIssue.kind === "possible_gap" && (
                <div className="secondary-actions-stack">
                  <button
                    type="button"
                    className="secondary-btn full-btn"
                    onClick={async () => {
                      const files = await pickImageFiles();
                      if (files.length > 0) {
                        onRefreshSnapshot(await api.addScreenshots(files));
                      }
                    }}
                  >
                    <Plus size={16} />
                    <span>{t.addMissingScreenshot}</span>
                  </button>
                  <button
                    type="button"
                    className="secondary-btn full-btn"
                    onClick={() => handleQuickResolve("keep")}
                  >
                    <span>{t.nothingMissing}</span>
                  </button>
                  <button
                    type="button"
                    className="ghost-btn full-btn"
                    onClick={() => handleQuickResolve("undo_join")}
                  >
                    <span>{t.undoJoin}</span>
                  </button>
                </div>
              )}

              {currentIssue.kind === "check_layout" && (
                <div className="secondary-actions-stack">
                  <div className="suggestion-grid">
                    <button
                      type="button"
                      className="secondary-btn compact-btn"
                      onClick={() => handleQuickResolve("fix", "__make_heading__")}
                    >
                      <span>{t.makeHeading}</span>
                    </button>
                    <button
                      type="button"
                      className="secondary-btn compact-btn"
                      onClick={() => handleQuickResolve("fix", "__make_bullet__")}
                    >
                      <span>{t.makeListItem}</span>
                    </button>
                  </div>
                  <button
                    type="button"
                    className="secondary-btn full-btn"
                    onClick={() => handleQuickResolve("keep")}
                  >
                    <span>{t.keepWord("")}</span>
                  </button>
                </div>
              )}

              {/* Or type it yourself input */}
              {(currentIssue.kind === "unsure" ||
                currentIssue.kind === "cut_off" ||
                currentIssue.kind === "check_layout") && (
                <label className="type-field">
                  <span className="soft-text">{t.orTypeYourself}</span>
                  <input
                    type="text"
                    className="text-input"
                    value={typedText}
                    placeholder={targetWord || ""}
                    onChange={(e) => {
                      setTypedText(e.target.value);
                      setSelectedSuggestion(null);
                    }}
                  />
                </label>
              )}

              {/* Next problem -> (becomes Continue -> at 0 left) */}
              <button type="button" className="primary-btn full-btn" onClick={handleNextProblem}>
                <span>{openCount === 0 ? t.continueArrow : t.nextProblem}</span>
              </button>

              <div className="card-nav-row">
                <button
                  type="button"
                  className="text-link-btn"
                  disabled={openIssues.length <= 1}
                  onClick={() =>
                    setCursorIdx((prev) => (prev - 1 + openIssues.length) % openIssues.length)
                  }
                >
                  <ArrowLeft size={15} />
                  <span>{t.previous.replace("← ", "")}</span>
                </button>
                <button type="button" className="text-link-btn" onClick={onContinueToSave}>
                  <span>{t.skipTheRest}</span>
                </button>
              </div>
            </div>
          )
        )}

        {/* Mini screenshot preview showing where it came from (click to enlarge) */}
        <div className="source-mini-card">
          <div className="source-mini-header">
            <span className="soft-text">{t.whereItCameFrom(activeSourceImgIdx)}</span>
          </div>
          {miniSourceUrl ? (
            <button
              type="button"
              className="source-mini-btn"
              onClick={() => issueGeometry && setLightboxMode("full")}
              title={t.clickToEnlarge}
              aria-label={t.clickToEnlarge}
            >
              <div className="source-mini-stage">
                <img src={miniSourceUrl} alt="" />
                {issueGeometry && (
                  <div
                    className="source-mini-crop-box"
                    style={{
                      left: `${((issueGeometry.focusCropRect.x - issueGeometry.miniContextRect.x) / issueGeometry.miniContextRect.width) * 100}%`,
                      top: `${((issueGeometry.focusCropRect.y - issueGeometry.miniContextRect.y) / issueGeometry.miniContextRect.height) * 100}%`,
                      width: `${(issueGeometry.focusCropRect.width / issueGeometry.miniContextRect.width) * 100}%`,
                      height: `${(issueGeometry.focusCropRect.height / issueGeometry.miniContextRect.height) * 100}%`,
                    }}
                  />
                )}
              </div>
              <span className="preview-enlarge-badge" aria-hidden="true">
                <Maximize2 size={13} />
              </span>
            </button>
          ) : (
            <p className="soft-text">{t.selectBlockHint}</p>
          )}
        </div>
      </aside>

      <ImageLightboxDialog
        open={lightboxMode !== null}
        initialMode={lightboxMode ?? "wide"}
        lang={lang}
        geometry={issueGeometry}
        onClose={() => setLightboxMode(null)}
      />

      {picCropTarget && (
        <PictureCropModal
          lang={lang}
          block={picCropTarget}
          images={images}
          onClose={() => setPicCropTarget(null)}
          onSaveCrop={async (blkId, rect) => {
            const next = await api.updatePictureCrop(blkId, rect);
            onRefreshSnapshot(next);
          }}
        />
      )}

      {adjustCropIdx !== null && images[adjustCropIdx] && (
        <CropModal
          lang={lang}
          image={images[adjustCropIdx]}
          indexNumber={adjustCropIdx + 1}
          onClose={() => setAdjustCropIdx(null)}
          onSave={async (rect, applyAll) => {
            const next = await api.setImageCrop(images[adjustCropIdx].id, rect, applyAll);
            onRefreshSnapshot(next);
          }}
        />
      )}
    </main>
  );
};
