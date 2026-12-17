import React from "react";
import { Block, ImageEntry, Rect } from "../types";
import { CropModal } from "./CropModal";
import { Lang, strings } from "../i18n";

interface Props {
  lang: Lang;
  block: Block;
  images: ImageEntry[];
  onClose: () => void;
  onSaveCrop: (blockId: string, rect: Rect) => Promise<void>;
}

export const PictureCropModal: React.FC<Props> = ({
  lang,
  block,
  images,
  onClose,
  onSaveCrop,
}) => {
  const t = strings[lang];
  const ref = block.source_refs[0];
  const imgIndex = images.findIndex((im) => im.id === ref?.image_id);
  const imgEntry = imgIndex >= 0 ? images[imgIndex] : images[0];
  if (!imgEntry) return null;

  return (
    <CropModal
      lang={lang}
      image={imgEntry}
      indexNumber={Math.max(1, imgIndex + 1)}
      initialRect={ref?.box}
      titleOverride={t.picCropTitle}
      hintOverride={t.picCropHint}
      showSameSizeOption={false}
      onClose={onClose}
      onSave={async (rect) => {
        if (rect) {
          await onSaveCrop(block.id, rect);
        }
      }}
    />
  );
};
