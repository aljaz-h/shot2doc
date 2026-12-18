import { Block, ImageEntry, Issue, OcrLine, ParsedImageOutput, Rect, SourceRef } from "../types";

export interface IssueCropGeometry {
  imageId: string;
  imageIndex: number;
  imageWidth: number;
  imageHeight: number;
  lineBox: Rect;
  wordRect: Rect | null;
  focusCropRect: Rect;
  wideLineRect: Rect;
  miniContextRect: Rect;
}

const textEncoder = new TextEncoder();

export function utf8ByteLength(str: string): number {
  return textEncoder.encode(str).length;
}

export function utf8ByteOffsetToCharIndex(str: string, byteOffset: number): number {
  let bytes = 0;
  let chars = 0;
  for (const ch of str) {
    const bLen = textEncoder.encode(ch).length;
    if (bytes + bLen > byteOffset) break;
    bytes += bLen;
    chars += ch.length;
  }
  return chars;
}

export function extractQuotedWord(reason: string): string {
  const m = reason.match(/“([^”]+)”/);
  return m ? m[1] : "";
}

function clampRect(r: Rect, imgW: number, imgH: number): Rect {
  const w = Math.max(1, Math.min(r.width, imgW));
  const h = Math.max(1, Math.min(r.height, imgH));
  const x = Math.max(0, Math.min(r.x, imgW - w));
  const y = Math.max(0, Math.min(r.y, imgH - h));
  return { x, y, width: w, height: h };
}

function findMatchingOcrLine(
  sr: SourceRef,
  pages: Record<string, ParsedImageOutput> | undefined
): OcrLine | null {
  const lines = pages?.[sr.image_id]?.page?.lines;
  if (!lines || lines.length === 0) return null;

  let best: OcrLine | null = null;
  let bestDist = Infinity;
  for (const ln of lines) {
    const dist = Math.hypot(ln.box.x - sr.box.x, ln.box.y - sr.box.y);
    if (dist < bestDist) {
      bestDist = dist;
      best = ln;
    }
  }
  return bestDist < 12 ? best : null;
}

function codePointIndexFromUtf16(str: string, utf16Idx: number): number {
  return [...str.slice(0, utf16Idx)].length;
}

function findWordInLineText(lineText: string, needle: string): { cpStart: number; cpLen: number } | null {
  if (!needle) return null;

  let idx = lineText.indexOf(needle);
  if (idx >= 0) {
    return {
      cpStart: codePointIndexFromUtf16(lineText, idx),
      cpLen: [...needle].length,
    };
  }

  const lowerLine = lineText.toLowerCase();
  const lowerNeedle = needle.toLowerCase();
  idx = lowerLine.indexOf(lowerNeedle);
  if (idx >= 0) {
    return {
      cpStart: codePointIndexFromUtf16(lineText, idx),
      cpLen: [...needle].length,
    };
  }

  const strippedNeedle = needle.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "");
  if (strippedNeedle && strippedNeedle !== needle) {
    idx = lowerLine.indexOf(strippedNeedle.toLowerCase());
    if (idx >= 0) {
      return {
        cpStart: codePointIndexFromUtf16(lineText, idx),
        cpLen: [...strippedNeedle].length,
      };
    }
  }

  return null;
}

function mapCodePointRangeToRect(lineBox: Rect, line: OcrLine | null, cpStart: number, cpLen: number): Rect {
  const totalChars = Math.max(1, line ? [...line.text].length : cpStart + cpLen);
  const cpEnd = Math.max(cpStart + 1, cpStart + cpLen);

  const spans = line?.char_spans ?? [];
  let normLeft: number;
  let normRight: number;

  if (spans.length > 0 && cpStart < spans.length) {
    const endIdx = Math.min(spans.length - 1, Math.max(cpStart, cpEnd - 1));
    normLeft = spans[cpStart].left;
    normRight = spans[endIdx].right;
    if (!(normRight > normLeft)) {
      normLeft = cpStart / totalChars;
      normRight = Math.min(1, cpEnd / totalChars);
    }
  } else {
    normLeft = cpStart / totalChars;
    normRight = Math.min(1, cpEnd / totalChars);
  }

  normLeft = Math.max(0, Math.min(1, normLeft));
  normRight = Math.max(normLeft + 0.01, Math.min(1, normRight));

  return {
    x: lineBox.x + normLeft * lineBox.width,
    y: lineBox.y,
    width: Math.max(10, (normRight - normLeft) * lineBox.width),
    height: lineBox.height,
  };
}

export function computeIssueCropGeometry(
  issue: Issue | null,
  block: Block | null,
  pages: Record<string, ParsedImageOutput> | undefined,
  images: ImageEntry[]
): IssueCropGeometry | null {
  if (!issue || !block || block.source_refs.length === 0) return null;

  const fullText = block.runs.map((r) => r.text).join("");
  const totalBytes = utf8ByteLength(fullText);
  const hasRange = issue.range[1] > issue.range[0] && issue.range[1] <= totalBytes;
  const charStart = hasRange ? utf8ByteOffsetToCharIndex(fullText, issue.range[0]) : 0;
  const charEnd = hasRange ? utf8ByteOffsetToCharIndex(fullText, issue.range[1]) : 0;

  const rangeText = hasRange ? fullText.slice(charStart, charEnd) : "";
  const quoted = extractQuotedWord(issue.reason);
  const needle = (rangeText || quoted).trim();

  const candidates = block.source_refs.map((sr) => ({
    sr,
    line: findMatchingOcrLine(sr, pages),
  }));

  let chosen = candidates[0];
  let wordRect: Rect | null = null;

  if (needle.length > 0) {
    let bestScore = Infinity;
    let runningOffset = 0;

    for (const c of candidates) {
      const lText = c.line?.text ?? "";
      const match = findWordInLineText(lText, needle);
      if (match) {
        const approxPos = runningOffset + match.cpStart;
        const dist = hasRange ? Math.abs(approxPos - charStart) : 0;
        if (dist < bestScore) {
          bestScore = dist;
          chosen = c;
          wordRect = mapCodePointRangeToRect(c.sr.box, c.line, match.cpStart, match.cpLen);
        }
      }
      runningOffset += lText.length + 1;
    }

    // Fallback when line text differs slightly from edited/joined block text
    if (!wordRect && hasRange && fullText.length > 0) {
      const last = candidates[candidates.length - 1];
      const frac = charStart / fullText.length;
      const fracEnd = Math.min(1, Math.max(frac + 0.04, charEnd / fullText.length));
      // Pick ref proportionally if multiple lines
      const refIdx = Math.min(candidates.length - 1, Math.floor(frac * candidates.length));
      chosen = candidates[refIdx];
      const refBox = chosen.sr.box;
      const localStart = (frac * candidates.length - refIdx);
      const localSpan = Math.max(0.12, (fracEnd - frac) * candidates.length);
      const lx = Math.max(0, Math.min(0.88, localStart));
      const lw = Math.min(1 - lx, Math.max(0.1, localSpan));
      wordRect = {
        x: refBox.x + lx * refBox.width,
        y: refBox.y,
        width: Math.max(12, lw * refBox.width),
        height: refBox.height,
      };
      void last;
    }
  } else if (issue.kind === "cut_off") {
    const cutCand = candidates.find((c) => c.line?.cut_off) ?? candidates[candidates.length - 1];
    chosen = cutCand;
    const b = cutCand.sr.box;
    if (b.width > b.height * 6) {
      wordRect = {
        x: b.x + b.width * 0.65,
        y: b.y,
        width: b.width * 0.35,
        height: b.height,
      };
    }
  }

  const imgIdx0 = images.findIndex((i) => i.id === chosen.sr.image_id);
  const imgEntry = imgIdx0 >= 0 ? images[imgIdx0] : images[0];
  if (!imgEntry) return null;

  const imgW = Math.max(1, imgEntry.width);
  const imgH = Math.max(1, imgEntry.height);
  const lineBox = chosen.sr.box;

  let focusCropRect: Rect;
  if (wordRect) {
    const charWidthEst = Math.max(7, wordRect.height * 0.52);
    const sideContext = Math.max(70, Math.round(charWidthEst * 9));
    const desiredW = Math.min(imgW, Math.max(wordRect.width + sideContext * 2, wordRect.height * 14));
    const cx = wordRect.x + wordRect.width * 0.5;
    const padY = Math.max(18, Math.round(wordRect.height * 1.15));
    focusCropRect = clampRect(
      {
        x: cx - desiredW * 0.5,
        y: wordRect.y - padY,
        width: desiredW,
        height: wordRect.height + padY * 2,
      },
      imgW,
      imgH
    );
  } else {
    const pad = 24;
    focusCropRect = clampRect(
      {
        x: lineBox.x - pad,
        y: lineBox.y - pad,
        width: lineBox.width + pad * 2,
        height: lineBox.height + pad * 2,
      },
      imgW,
      imgH
    );
  }

  const widePadY = Math.max(80, Math.round(lineBox.height * 3.5));
  const wideLineRect = clampRect(
    {
      x: 0,
      y: lineBox.y - widePadY,
      width: imgW,
      height: lineBox.height + widePadY * 2,
    },
    imgW,
    imgH
  );

  const bandH = Math.min(imgH, Math.max(focusCropRect.height + 160, Math.round(imgW * 0.72)));
  const focusCenterY = focusCropRect.y + focusCropRect.height * 0.5;
  const miniContextRect = clampRect(
    {
      x: 0,
      y: focusCenterY - bandH * 0.5,
      width: imgW,
      height: bandH,
    },
    imgW,
    imgH
  );

  return {
    imageId: chosen.sr.image_id,
    imageIndex: imgIdx0 >= 0 ? imgIdx0 + 1 : 1,
    imageWidth: imgW,
    imageHeight: imgH,
    lineBox,
    wordRect,
    focusCropRect,
    wideLineRect,
    miniContextRect,
  };
}
