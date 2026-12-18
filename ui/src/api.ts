import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { AppSettings, AppSnapshot, BlockKind, Rect, Run } from "./types";

declare global {
  interface Window {
    __SHOT2DOC_MOCK__?: {
      invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
      listen: (event: string, cb: (payload: AppSnapshot) => void) => Promise<UnlistenFn>;
      pickFiles?: () => Promise<string[]>;
    };
  }
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (window.__SHOT2DOC_MOCK__) {
    return (await window.__SHOT2DOC_MOCK__.invoke(cmd, args)) as T;
  }
  return await invoke<T>(cmd, args);
}

export async function listenUpdates(cb: (snap: AppSnapshot) => void): Promise<UnlistenFn> {
  if (window.__SHOT2DOC_MOCK__) {
    return await window.__SHOT2DOC_MOCK__.listen("project-updated", cb);
  }
  return await listen<AppSnapshot>("project-updated", (e) => cb(e.payload));
}

export async function pickImageFiles(): Promise<string[]> {
  if (window.__SHOT2DOC_MOCK__?.pickFiles) {
    return await window.__SHOT2DOC_MOCK__.pickFiles();
  }
  const selected = await open({
    multiple: true,
    filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] }],
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickFolder(defaultPath?: string): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    defaultPath,
  });
  if (!selected || Array.isArray(selected)) return null;
  return selected;
}

export const api = {
  getAppVersion: async (): Promise<string> => {
    if (window.__SHOT2DOC_MOCK__) return "0.2.0";
    try {
      return await getVersion();
    } catch {
      return "0.2.0";
    }
  },
  getInitialState: () => call<AppSnapshot>("get_initial_state"),
  newProject: () => call<AppSnapshot>("new_project"),
  setActiveStep: (step: "add" | "check" | "save") => call<AppSnapshot>("set_active_step", { step }),
  addScreenshots: (paths: string[]) => call<AppSnapshot>("add_screenshots", { paths }),
  cancelOcr: () => call<AppSnapshot>("cancel_ocr"),
  reorderImages: (orderedIds: string[], manual: boolean) =>
    call<AppSnapshot>("reorder_images", { orderedIds, manual }),
  applySuggestedOrder: () => call<AppSnapshot>("apply_suggested_order"),
  dismissAutoReorderNotice: () => call<AppSnapshot>("dismiss_auto_reorder_notice"),
  removeImage: (imageId: string) => call<AppSnapshot>("remove_image", { imageId }),
  dismissDuplicate: (keepImageId: string, duplicateImageId: string) =>
    call<AppSnapshot>("dismiss_duplicate", { keepImageId, duplicateImageId }),
  setImageCrop: (imageId: string, crop: Rect | null, applyToSameSize: boolean) =>
    call<AppSnapshot>("set_image_crop", { imageId, crop, applyToSameSize }),
  updateBlock: (payload: {
    block_id: string;
    kind?: BlockKind;
    runs?: Run[];
    cut_off?: boolean;
  }) => call<AppSnapshot>("update_block", { payload }),
  splitBlock: (blockId: string, charOffset: number) =>
    call<AppSnapshot>("split_block", { blockId, charOffset }),
  mergeBlockWithNext: (blockId: string) =>
    call<AppSnapshot>("merge_block_with_next", { blockId }),
  moveBlock: (blockId: string, delta: number) =>
    call<AppSnapshot>("move_block", { blockId, delta }),
  deleteBlock: (blockId: string) => call<AppSnapshot>("delete_block", { blockId }),
  updatePictureCrop: (blockId: string, cropBox: Rect) =>
    call<AppSnapshot>("update_picture_crop", { blockId, cropBox }),
  resolveIssue: (
    issueId: string,
    action: "accept" | "fix" | "keep" | "keep_everywhere" | "always_accept" | "undo_join",
    replacement?: string
  ) => call<AppSnapshot>("resolve_issue", { issueId, action, replacement }),
  undo: () => call<AppSnapshot>("undo"),
  redo: () => call<AppSnapshot>("redo"),
  getImagePreview: (imageId: string, cropBox?: Rect | null, maxWidth?: number) =>
    call<string>("get_image_preview", {
      imageId,
      cropBox: cropBox ?? null,
      maxWidth: maxWidth ?? null,
    }),
  exportDocx: (fileName: string, folderPath?: string | null) =>
    call<AppSnapshot>("export_docx", { fileName, folderPath: folderPath ?? null }),
  updateSettings: (settings: AppSettings) => call<AppSnapshot>("update_settings", { settings }),
  removeCustomDictWord: (word: string) =>
    call<AppSnapshot>("remove_custom_dict_word", { word }),
  showInFolder: (path: string) => call<void>("show_in_folder", { path }),
  openFilePath: (path: string) => call<void>("open_file_path", { path }),
  logFrontendError: async (source: string, message: string, stack?: string) => {
    try {
      await call<void>("log_frontend_error", { source, message, stack: stack ?? null });
    } catch {
      // Avoid cascading loops if backend logging itself fails
    }
  },
  dismissErrorState: () => call<AppSnapshot>("dismiss_error_state"),
  getDiagnosticReport: () => call<string>("get_diagnostic_report"),
  openLogsFolder: () => call<void>("open_logs_folder"),
};
